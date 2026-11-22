use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::connect_info::ConnectInfo;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Request};
use axum::middleware::Next;
use axum::response::Response;

use crate::app::AppState;

#[derive(Clone, Debug)]
pub struct AccessLogUserId(pub Arc<Mutex<Option<String>>>);

#[derive(Clone, Debug)]
pub struct ClientIp(pub String);

#[axum::async_trait]
impl FromRequestParts<AppState> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(ClientIp(client_ip_from_parts(parts, state)))
    }
}

fn forwarded_ip(headers: &HeaderMap) -> Option<String> {
    ["x-forwarded-for", "x-real-ip", "forwarded"]
        .iter()
        .find_map(|key| {
            headers
                .get(*key)
                .and_then(|v| v.to_str().ok())
                .and_then(|raw| raw.split(',').next())
                .map(str::trim)
                .filter(|ip| !ip.is_empty())
                .map(str::to_string)
        })
}

pub fn client_ip_from_headers(headers: &HeaderMap, trust_proxy_headers: bool) -> String {
    if trust_proxy_headers {
        if let Some(ip) = forwarded_ip(headers) {
            return ip;
        }
    }
    "unknown".to_string()
}

fn client_ip_from_parts(parts: &Parts, state: &AppState) -> String {
    if state.config.trust_proxy_headers {
        if let Some(ip) = forwarded_ip(&parts.headers) {
            return ip;
        }
    }
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn client_ip_from_request(req: &Request<axum::body::Body>, state: &AppState) -> String {
    if state.config.trust_proxy_headers {
        if let Some(ip) = forwarded_ip(req.headers()) {
            return ip;
        }
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub async fn request_access_log(
    State(state): State<AppState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let started = Instant::now();
    let method = req.method().to_string();
    let path = req.uri().path().to_string();

    let client_ip = client_ip_from_request(&req, &state);

    let user_slot = Arc::new(Mutex::new(None));
    req.extensions_mut()
        .insert(AccessLogUserId(user_slot.clone()));

    let resp = next.run(req).await;
    let status = resp.status().as_u16();
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let user_id = user_slot
        .lock()
        .ok()
        .and_then(|v| v.clone())
        .unwrap_or_else(|| "-".to_string());
    let is_openapi = path.starts_with(&state.config.openapi_prefix);

    if is_openapi {
        tracing::info!(
            kind = "openapi",
            method = %method,
            path = %path,
            status = status,
            user_id = %user_id,
            client_ip = %client_ip,
            elapsed_ms = elapsed_ms,
            "openapi request"
        );
    } else {
        tracing::info!(
            kind = "http",
            method = %method,
            path = %path,
            status = status,
            user_id = %user_id,
            client_ip = %client_ip,
            elapsed_ms = elapsed_ms,
            "http request"
        );
    }

    resp
}

pub fn extract_client_ip(req: &Request<axum::body::Body>) -> Option<String> {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
}
