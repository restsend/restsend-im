use std::sync::OnceLock;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::{StatusCode, Url};
use tokio::sync::Semaphore;

use crate::infra::netguard::{self, Options};

const MAX_CONCURRENT_FETCHES: usize = 16;
const MAX_REDIRECTS: usize = 3;
const MAX_LOCATION_CHARS: usize = 2048;

pub struct FetchedPage {
    pub final_url: Url,
    pub html: String,
}

fn fetch_slots() -> &'static Semaphore {
    static SLOTS: OnceLock<Semaphore> = OnceLock::new();
    SLOTS.get_or_init(|| Semaphore::new(MAX_CONCURRENT_FETCHES))
}

pub async fn fetch_html(
    initial: &Url,
    opts: &Options,
    timeout: Duration,
    max_bytes: usize,
) -> Result<FetchedPage, String> {
    let permit = tokio::time::timeout(timeout, fetch_slots().acquire())
        .await
        .map_err(|_| "preview fetch timed out".to_string())?
        .map_err(|_| "preview fetch unavailable".to_string())?;
    let result = tokio::time::timeout(timeout, fetch_html_inner(initial, opts, timeout, max_bytes))
        .await
        .map_err(|_| "preview fetch timed out".to_string())?;
    drop(permit);
    result
}

async fn fetch_html_inner(
    initial: &Url,
    opts: &Options,
    timeout: Duration,
    max_bytes: usize,
) -> Result<FetchedPage, String> {
    let mut current = initial.clone();
    for redirects in 0..=MAX_REDIRECTS {
        let client = netguard::client_for_url(&current, opts, timeout)
            .await
            .map_err(|_| "target url is not allowed".to_string())?;
        let resp = client
            .get(current.clone())
            .header(ACCEPT, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1")
            .send()
            .await
            .map_err(|_| "preview request failed".to_string())?;
        let status = resp.status();
        if status.is_redirection() {
            if redirects == MAX_REDIRECTS {
                return Err("too many redirects".into());
            }
            let Some(location) = resp.headers().get(LOCATION) else {
                return Err("redirect without location".into());
            };
            let location = location
                .to_str()
                .map_err(|_| "invalid redirect location".to_string())?;
            if location.is_empty() || location.len() > MAX_LOCATION_CHARS {
                return Err("invalid redirect location".into());
            }
            let next = current
                .join(location)
                .map_err(|_| "invalid redirect url".to_string())?;
            current = netguard::validate_url(next.as_str(), opts)
                .map_err(|_| "redirect target not allowed".to_string())?;
            continue;
        }
        if status != StatusCode::OK {
            return Err("upstream returned an error".into());
        }
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !(content_type.contains("text/html") || content_type.contains("application/xhtml+xml")) {
            return Err("upstream is not html".into());
        }
        if let Some(length) = resp.content_length() {
            if length as usize > max_bytes {
                return Err("response too large".into());
            }
        }
        let mut stream = resp.bytes_stream();
        let mut body = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "preview read failed".to_string())?;
            if body.len().saturating_add(chunk.len()) > max_bytes {
                return Err("response too large".into());
            }
            body.extend_from_slice(&chunk);
        }
        let html = String::from_utf8_lossy(&body).into_owned();
        return Ok(FetchedPage {
            final_url: current,
            html,
        });
    }
    Err("too many redirects".into())
}
