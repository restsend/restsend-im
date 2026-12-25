use super::api_call;
use crate::models::LinkPreview;
use crate::Result;

pub async fn preview_link(endpoint: &str, token: &str, url: &str) -> Result<LinkPreview> {
    let data = serde_json::json!({ "url": url }).to_string();
    api_call(endpoint, "/link/preview", token, Some(data)).await
}
