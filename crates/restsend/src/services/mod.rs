use crate::error::ClientError::{Forbidden, InvalidPassword, RateLimited, HTTP};
use crate::Result;
#[cfg(not(target_family = "wasm"))]
use crate::USER_AGENT;
use log::{debug, error, warn};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
    ClientBuilder, RequestBuilder, Response,
};
use std::time::Duration;

pub mod auth;
pub mod conversation;
pub mod link_preview;
pub mod response;
#[cfg(test)]
mod tests;
pub mod topic;
pub mod topic_admin;
pub mod user;

#[cfg(not(target_family = "wasm"))]
const API_TIMEOUT_SECS: u64 = 60; // 1 minute
const API_PREFIX: &str = "/api";
const LOGS_LIMIT: u32 = 100;
const USERS_LIMIT: u32 = 100;

#[allow(unused_variables)]
pub(super) fn make_get_request(
    endpoint: &str,
    uri: &str,
    auth_token: Option<String>,
    timeout: Option<Duration>,
) -> RequestBuilder {
    let url = format!("{}{}", endpoint.trim_end_matches("/"), uri);
    #[cfg(not(target_family = "wasm"))]
    let req = ClientBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(timeout.unwrap_or(Duration::from_secs(API_TIMEOUT_SECS)));

    #[cfg(target_family = "wasm")]
    let req = ClientBuilder::new();

    let req = req.build().unwrap().get(&url).header(
        CONTENT_TYPE,
        HeaderValue::from_bytes(b"application/json").unwrap(),
    );

    match auth_token {
        Some(token) => req.header(AUTHORIZATION, format!("Bearer {}", token)),
        None => req,
    }
}

#[allow(unused_variables)]
pub(super) fn make_post_request(
    endpoint: &str,
    uri: &str,
    auth_token: Option<&str>,
    content_type: Option<&str>,
    body: Option<String>,
    timeout: Option<Duration>,
) -> RequestBuilder {
    let url = format!("{}{}", endpoint.trim_end_matches("/"), uri);
    #[cfg(not(target_family = "wasm"))]
    let req = ClientBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(timeout.unwrap_or(Duration::from_secs(API_TIMEOUT_SECS)));

    #[cfg(target_family = "wasm")]
    let req = ClientBuilder::new();

    let req = req.build().unwrap().post(&url);

    let req = match content_type {
        Some(content_type) => req.header(CONTENT_TYPE, content_type),
        None => req,
    };

    let req = match auth_token {
        Some(token) => req.header(AUTHORIZATION, format!("Bearer {}", token)),
        None => req,
    };
    match body {
        Some(body) => req.body(body),
        None => req,
    }
}

pub(crate) async fn handle_response<T>(resp: Response) -> Result<T>
where
    T: serde::de::DeserializeOwned,
{
    let status = resp.status();
    let url = resp.url().to_string();
    // Headers must be read before the body is consumed below.
    let header_retry_after_ms = retry_after_ms_from_header(resp.headers().get(RETRY_AFTER));

    match status {
        reqwest::StatusCode::OK => {
            let full = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    error!("read body from {} error: {}", url, e);
                    return Err(HTTP(format!("read body error: {}", e)));
                }
            };
            let r = serde_json::from_slice(&full);
            match r {
                Ok(v) => Ok(v),
                Err(e) => {
                    let body = String::from_utf8_lossy(&full);
                    let preview: String = body.chars().take(500).collect();
                    error!(
                        "decode {} error: {} body:{}",
                        url,
                        e,
                        body,
                    );
                    Err(HTTP(format!("decode body error: {} body: {}", e, preview)))
                }
            }
        }
        _ => {
            let body = resp.text().await?;
            let json = serde_json::from_str::<serde_json::Value>(&body).ok();
            let msg = json
                .as_ref()
                .map(|v| {
                    let msg = v["error"].as_str().unwrap_or_default();
                    msg.to_string()
                })
                .unwrap_or(status.to_string());

            warn!("response with {} error: {} {}", url, msg, body);

            match status {
                reqwest::StatusCode::FORBIDDEN => Err(Forbidden(msg.to_string())),
                reqwest::StatusCode::UNAUTHORIZED => Err(InvalidPassword(msg.to_string())),
                reqwest::StatusCode::BAD_REQUEST => Err(HTTP(msg.to_string())),
                reqwest::StatusCode::TOO_MANY_REQUESTS => {
                    // Prefer the millisecond body hint (restsend backend) over
                    // the whole-second header (generic proxies); with neither
                    // the caller backs off on its own.
                    let retry_after_ms = json
                        .as_ref()
                        .and_then(|v| v.get("retryAfterMs").or_else(|| v.get("retry_after_ms")))
                        .and_then(|v| v.as_u64())
                        .or(header_retry_after_ms);
                    Err(RateLimited { retry_after_ms })
                }
                _ => Err(HTTP(msg.to_string())),
            }
        }
    }
}

/// `Retry-After` (RFC 9110 §10.2.3) as milliseconds from now: either
/// delta-seconds or an HTTP-date. `None` when absent or unparsable.
pub(crate) fn retry_after_ms_from_header(value: Option<&HeaderValue>) -> Option<u64> {
    let raw = value?.to_str().ok()?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(secs.saturating_mul(1000));
    }
    let at = chrono::DateTime::parse_from_rfc2822(raw)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(raw))
        .ok()?;
    Some((at.timestamp_millis() - crate::utils::now_millis()).max(0) as u64)
}

pub(super) async fn api_call<R>(
    endpoint: &str,
    uri: &str,
    auth_token: &str,
    body: Option<String>,
) -> Result<R>
where
    R: serde::de::DeserializeOwned,
{
    let req = make_post_request(
        endpoint,
        &format!("{}{}", API_PREFIX, uri),
        Some(auth_token),
        Some("application/json"),
        body,
        None,
    );

    let st = crate::utils::now_millis();
    let resp = req.send().await.map_err(|e| HTTP(e.to_string()))?;
    debug!(
        "response with {} status: {} usage: {:?}",
        resp.url(),
        resp.status(),
        crate::utils::elapsed(st)
    );
    handle_response::<R>(resp).await
}
