use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::{StatusCode, Url};

use crate::infra::netguard::{self, Options};

pub struct FetchedPage {
    pub final_url: Url,
    pub html: String,
}

pub async fn fetch_html(
    initial: &Url,
    opts: &Options,
    timeout: Duration,
    max_bytes: usize,
) -> Result<FetchedPage, String> {
    let mut current = initial.clone();
    for _ in 0..=3 {
        let client = netguard::client_for_url(&current, opts, timeout)
            .await
            .map_err(|err| err.to_string())?;
        let resp = client
            .get(current.clone())
            .header(ACCEPT, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1")
            .send()
            .await
            .map_err(|err| format!("request failed: {err}"))?;
        let status = resp.status();
        if status.is_redirection() {
            let Some(location) = resp.headers().get(LOCATION) else {
                return Err("redirect without location".into());
            };
            let location = location
                .to_str()
                .map_err(|_| "invalid redirect location".to_string())?;
            let next = current
                .join(location)
                .map_err(|_| "invalid redirect url".to_string())?;
            let next = netguard::validate_url(next.as_str(), opts)
                .map_err(|_| "redirect target not allowed".to_string())?;
            current = next;
            continue;
        }
        if status != StatusCode::OK {
            return Err(format!("upstream returned {status}"));
        }
        if let Some(content_type) = resp.headers().get(CONTENT_TYPE) {
            let content_type = content_type.to_str().unwrap_or("").to_ascii_lowercase();
            let is_html = content_type.contains("text/html")
                || content_type.contains("application/xhtml+xml");
            if !is_html {
                return Err("upstream is not html".into());
            }
        }
        if let Some(length) = resp.content_length() {
            if length as usize > max_bytes {
                return Err("response too large".into());
            }
        }
        let mut stream = resp.bytes_stream();
        let mut body = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|err| format!("read failed: {err}"))?;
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
