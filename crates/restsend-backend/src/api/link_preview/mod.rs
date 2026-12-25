//! Link preview metadata extraction with bounded, SSRF-safe HTTP fetching.

use std::time::Duration;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth_ctx::AuthCtx;
use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;

mod cache;
mod fetch;
mod parse;

const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HTML_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct LinkPreviewRequest {
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreviewResponse {
    pub url: String,
    #[serde(default)]
    pub final_url: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub site_name: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub favicon: Option<String>,
    #[serde(default)]
    pub cached: bool,
}

pub async fn preview(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Json(request): Json<LinkPreviewRequest>,
) -> ApiResult<Json<LinkPreviewResponse>> {
    if !state.config.link_preview_enabled {
        return Err(ApiError::Forbidden);
    }
    let raw = request.url.trim();
    if raw.is_empty() || raw.len() > 2048 {
        return Err(ApiError::bad_request("invalid url"));
    }
    let url = crate::infra::netguard::validate_url(raw, &state.outbound_options)
        .map_err(|_| ApiError::bad_request("url is not allowed"))?;
    let key = url.to_string();
    if let Some(cached) = cache::get(&key) {
        let mut response = cached;
        response.cached = true;
        return Ok(Json(response));
    }

    let page = fetch::fetch_html(&url, &state.outbound_options, FETCH_TIMEOUT, MAX_HTML_BYTES)
        .await
        .map_err(ApiError::bad_request)?;
    let meta = parse::parse_metadata(&page.html, &page.final_url);
    let final_url = page.final_url;
    let domain = final_url
        .host_str()
        .unwrap_or("")
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    let response = LinkPreviewResponse {
        url: key.clone(),
        final_url: final_url.to_string(),
        domain,
        title: meta.title,
        description: meta.description,
        site_name: meta.site_name,
        image: meta.image,
        favicon: meta.favicon,
        cached: false,
    };
    cache::put(key, response.clone());
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_serializes_camel_case() {
        let value = serde_json::to_value(LinkPreviewResponse {
            url: "https://example.com".into(),
            site_name: "Example".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(value["siteName"], "Example");
        assert_eq!(value["finalUrl"], "");
    }
}
