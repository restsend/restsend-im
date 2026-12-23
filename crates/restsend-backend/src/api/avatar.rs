//! Avatar endpoints: user letter avatars and composed topic member grids.

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use std::path::{Component, Path as FsPath, PathBuf};
use std::time::Duration;

use crate::api::error::ApiError;
use crate::app::AppState;
use crate::infra::netguard;
use sea_orm::EntityTrait;

#[derive(Debug, Deserialize)]
pub struct AvatarQuery {
    pub size: Option<u32>,
}

/// GET /api/avatar/:userid — deterministic letter avatar (no auth, mirrors Go).
pub async fn user_avatar(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
    Query(query): Query<AvatarQuery>,
) -> Result<Response, ApiError> {
    // user must exist (404 otherwise)
    let user = state
        .user_service
        .get_any_by_user_id(&user_id)
        .await
        .map_err(|_| ApiError::NotFound)?;
    if !user.enabled {
        return Err(ApiError::NotFound);
    }

    let size = query.size.unwrap_or(128).clamp(16, 1024);
    let key = (format!("user:{user_id}"), size);
    let bytes = state.avatar_cache.get_or_insert(key, || {
        crate::infra::letter_avatar::letter_avatar_png(&user_id, size)
    });
    Ok(png_response(bytes, 86400))
}

/// GET /api/topic/icon/:topicid — group icon composed from member avatars.
pub async fn topic_icon(
    State(state): State<AppState>,
    Path(topic_id): Path<String>,
    Query(query): Query<AvatarQuery>,
) -> Result<Response, ApiError> {
    let topic = state
        .topic_service
        .get_by_id(&topic_id)
        .await
        .map_err(|_| ApiError::NotFound)?;
    // This endpoint is public. Never expose or fetch icons for private topics.
    if topic.private {
        return Err(ApiError::NotFound);
    }
    let size = query.size.unwrap_or(256).clamp(64, 512);

    if !topic.icon.is_empty() {
        // Explicit icon set: cache the normalized PNG per topic revision so a
        // remote URL is not fetched on every public request.
        let icon_key = (
            format!(
                "topic-icon:{}:{}:{}",
                topic.id, topic.updated_at, topic.icon
            ),
            size,
        );
        if let Some(bytes) = state.avatar_cache.get(&icon_key) {
            return Ok(png_response(bytes, 86400));
        }
        if let Some(bytes) = fetch_avatar_bytes(&state, &topic.icon).await {
            state.avatar_cache.insert(icon_key, bytes.clone());
            return Ok(png_response(bytes, 86400));
        }
    }

    let grid_key = (
        format!(
            "topic-grid:{}:{}:{}:{}",
            topic.id, topic.updated_at, topic.members, topic.icon
        ),
        size,
    );
    if let Some(bytes) = state.avatar_cache.get(&grid_key) {
        return Ok(png_response(bytes, 3600));
    }

    let member_ids = state
        .topic_service
        .list_members(&topic_id)
        .await
        .unwrap_or_default();

    let mut cells = Vec::new();
    for user_id in member_ids.iter().take(9) {
        let key = (format!("user:{user_id}"), size);
        let bytes = state.avatar_cache.get_or_insert(key, || {
            crate::infra::letter_avatar::letter_avatar_png(user_id, size)
        });
        if let Ok(img) = image::load_from_memory(&bytes) {
            cells.push(img);
        }
    }

    let bytes = crate::infra::letter_avatar::pack_grid(cells, size);
    state.avatar_cache.insert(grid_key, bytes.clone());
    Ok(png_response(bytes, 3600))
}

/// Resolve an avatar URL into raw image bytes.
/// Supports generated avatars (`/api/avatar/uid`), local attachments and
/// remote http(s) URLs.
async fn fetch_avatar_bytes(state: &AppState, url: &str) -> Option<Vec<u8>> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if let Some(uid) = url
        .strip_prefix("/api/avatar/")
        .or_else(|| url.strip_prefix("/avatar/"))
    {
        let uid = uid.split('/').next().unwrap_or(uid);
        let key = (format!("user:{uid}"), 128);
        return Some(state.avatar_cache.get_or_insert(key, || {
            crate::infra::letter_avatar::letter_avatar_png(uid, 128)
        }));
    }
    if let Some(path) = url.strip_prefix("/api/attachment/") {
        // Only serve files that are registered, non-private attachments (and
        // not linked to a private topic) through the public topic-icon route.
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let attachment = crate::entity::attachment::Entity::find_by_id(path.to_string())
            .one(&state.db)
            .await
            .ok()
            .flatten()?;
        if attachment.private || attachment.external {
            return None;
        }
        if !attachment.topic_id.is_empty() {
            if let Ok(topic) = state
                .topic_service
                .get_any_by_id(&attachment.topic_id)
                .await
            {
                if topic.private {
                    return None;
                }
            }
        }
        let store_root = std::env::temp_dir().join("restsend-backend-uploads");
        let sanitized = sanitize_relative_path(&attachment.path)?;
        let bytes = tokio::fs::read(store_root.join(sanitized)).await.ok()?;
        return netguard::normalize_image(&bytes);
    }

    let parsed = netguard::validate_url(url, &state.outbound_options).ok()?;
    netguard::fetch_image(&parsed, &state.outbound_options, Duration::from_secs(10))
        .await
        .ok()
}

fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for component in FsPath::new(raw).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn png_response(bytes: Vec<u8>, max_age_secs: u64) -> Response {
    let mut resp = (StatusCode::OK, bytes).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, "image/png".parse().expect("mime"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        format!("public, max-age={max_age_secs}")
            .parse()
            .expect("cache header"),
    );
    resp
}
