//! Browser-facing CSRF origin checks and conservative security headers.

use axum::extract::State;
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{Method, Request};
use axum::middleware::Next;
use axum::response::Response;
use reqwest::Url;

use crate::api::error::ApiError;
use crate::app::AppState;

/// Blocks cross-origin browser form/fetch CSRF for cookie-authenticated calls.
/// Requests carrying an explicit Bearer token are API clients (not ambient
/// browser cookies) and bypass this guard. Same-origin requests and explicit
/// credentialless/non-browser clients (no Origin/Referer) remain allowed.
pub async fn origin_guard(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let method = req.method();
    let path = req.uri().path().to_ascii_lowercase();
    let protected_get = method == Method::GET
        && (path.ends_with("/connect") || path.ends_with("/ws") || path == "/auth/logout");
    if matches!(
        *method,
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    ) && !protected_get
    {
        return Ok(next.run(req).await);
    }
    let has_bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("bearer ")
        });
    if has_bearer {
        return Ok(next.run(req).await);
    }
    let candidate = req
        .headers()
        .get(header::ORIGIN)
        .or_else(|| req.headers().get(header::REFERER))
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(candidate) = candidate else {
        // Native/CLI clients and legacy same-site requests have no Origin;
        // cookies are already SameSite=Lax, so do not break those clients.
        return Ok(next.run(req).await);
    };
    if candidate.len() > 4096 || candidate.eq_ignore_ascii_case("null") {
        return Err(ApiError::Forbidden);
    }
    let Ok(origin) = Url::parse(candidate) else {
        return Err(ApiError::Forbidden);
    };
    if origin.scheme() != "http" && origin.scheme() != "https" {
        return Err(ApiError::Forbidden);
    }
    let host_header = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| req.uri().authority().map(|authority| authority.to_string()));
    if let Some(host_header) = host_header {
        if same_origin_host(&origin, &host_header) {
            return Ok(next.run(req).await);
        }
    }
    let explicitly_allowed = state.config.cors_allowed_origins.iter().any(|allowed| {
        let allowed = allowed.trim();
        if allowed.is_empty() || allowed == "*" {
            return false;
        }
        Url::parse(allowed).ok().is_some_and(|allowed_url| {
            allowed_url.scheme() == origin.scheme()
                && allowed_url.host_str() == origin.host_str()
                && allowed_url.port_or_known_default() == origin.port_or_known_default()
        })
    });
    if explicitly_allowed {
        return Ok(next.run(req).await);
    }
    Err(ApiError::Forbidden)
}

fn same_origin_host(origin: &Url, host_header: &str) -> bool {
    if host_header.contains(['/', '\\', '@', ' ', '\t', '\r', '\n']) {
        return false;
    }
    let Ok(host_url) = Url::parse(&format!("{}://{}", origin.scheme(), host_header)) else {
        return false;
    };
    host_url.host_str().is_some_and(|host| {
        origin
            .host_str()
            .is_some_and(|origin_host| host.eq_ignore_ascii_case(origin_host))
    }) && host_url.port_or_known_default() == origin.port_or_known_default()
}

/// Adds low-risk browser hardening headers to every response.
pub async fn security_headers(req: Request<axum::body::Body>, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static("frame-ancestors 'none'; object-src 'none'; base-uri 'self'"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_matches_host_and_rejects_siblings() {
        let origin = Url::parse("https://app.example.com:8443").unwrap();
        assert!(same_origin_host(&origin, "app.example.com:8443"));
        assert!(!same_origin_host(&origin, "evil.example.com:8443"));
        assert!(!same_origin_host(&origin, "app.example.com:9999"));
        assert!(!same_origin_host(&origin, "app.example.com/path"));
    }
}
