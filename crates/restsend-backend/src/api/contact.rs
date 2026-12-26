use axum::extract::{Path, State};
use axum::Json;

use crate::api::auth_ctx::AuthCtx;
use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::services::{config::ALLOW_ADD_CONTACT, DomainError};
use crate::{
    Contact, ContactAddForm, ContactAddResult, ContactListForm, ContactRequest,
    ContactRequestRespondForm, ContactRequestsResult, ContactSettings, ContactSettingsUpdateForm,
    ContactUpdateForm, ListContactsResult,
};

async fn ensure_add_contact_allowed(state: &AppState) -> ApiResult<()> {
    let allow = state
        .config_service
        .get(ALLOW_ADD_CONTACT)
        .await
        .unwrap_or_else(|_| "true".to_string());
    let allow = !matches!(
        allow.trim().to_ascii_lowercase().as_str(),
        "false" | "0" | "no" | "off"
    );
    if !allow {
        return Err(ApiError::Forbidden);
    }
    Ok(())
}

pub async fn contacts_list(
    State(state): State<AppState>,
    auth: AuthCtx,
    payload: Option<Json<ContactListForm>>,
) -> ApiResult<Json<ListContactsResult>> {
    let form = payload.map(|value| value.0).unwrap_or_default();
    let offset = form.offset.unwrap_or(0);
    let limit = form.limit.unwrap_or(50).clamp(1, 1000);
    let (items, total) = state
        .relation_service
        .list_contacts(
            auth.user_id(),
            offset,
            limit,
            &form.keyword,
            &form.source,
        )
        .await
        .map_err(map_domain_error)?;
    let next_offset = offset.saturating_add(items.len() as u64);
    Ok(Json(ListContactsResult {
        total,
        offset: next_offset,
        limit,
        has_more: next_offset < total,
        items,
    }))
}

pub async fn contact_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(mut form): Json<ContactUpdateForm>,
) -> ApiResult<Json<Contact>> {
    if user_id.trim().is_empty() {
        return Err(ApiError::bad_request("user id is required"));
    }
    if user_id == auth.user_id() {
        return Err(ApiError::bad_request("invalid contact user id"));
    }
    if form.is_star == Some(true) && form.is_contact.is_none() {
        form.is_contact = Some(true);
    }
    if form.is_contact == Some(true) {
        ensure_add_contact_allowed(&state).await?;
    }
    let contact = state
        .relation_service
        .update_contact(auth.user_id(), &user_id, form)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(contact))
}

pub async fn contact_add(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    payload: Option<Json<ContactAddForm>>,
) -> ApiResult<Json<ContactAddResult>> {
    if user_id.trim().is_empty() {
        return Err(ApiError::bad_request("user id is required"));
    }
    if user_id == auth.user_id() {
        return Err(ApiError::bad_request("invalid contact user id"));
    }
    ensure_add_contact_allowed(&state).await?;
    let form = payload.map(|value| value.0).unwrap_or_default();
    let result = state
        .relation_service
        .add_contact(auth.user_id(), &user_id, &form.reason)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(result))
}

pub async fn contacts_settings_get(
    State(state): State<AppState>,
    auth: AuthCtx,
) -> ApiResult<Json<ContactSettings>> {
    let settings = state
        .relation_service
        .get_contact_settings(auth.user_id())
        .await
        .map_err(map_domain_error)?;
    Ok(Json(settings))
}

pub async fn contacts_settings_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Json(form): Json<ContactSettingsUpdateForm>,
) -> ApiResult<Json<ContactSettings>> {
    let settings = state
        .relation_service
        .update_contact_settings(auth.user_id(), form)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(settings))
}

pub async fn contact_requests_list(
    State(state): State<AppState>,
    auth: AuthCtx,
) -> ApiResult<Json<ContactRequestsResult>> {
    let result = state
        .relation_service
        .list_contact_requests(auth.user_id())
        .await
        .map_err(map_domain_error)?;
    Ok(Json(result))
}

pub async fn contact_request_respond(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(request_id): Path<String>,
    Json(form): Json<ContactRequestRespondForm>,
) -> ApiResult<Json<ContactRequest>> {
    let request = state
        .relation_service
        .respond_contact_request(auth.user_id(), &request_id, form.accept)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(request))
}

pub async fn contact_request_cancel(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(request_id): Path<String>,
) -> ApiResult<Json<ContactRequest>> {
    let request = state
        .relation_service
        .cancel_contact_request(auth.user_id(), &request_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(request))
}

pub async fn contact_remove(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
) -> ApiResult<Json<Contact>> {
    if user_id.trim().is_empty() {
        return Err(ApiError::bad_request("user id is required"));
    }
    if user_id == auth.user_id() {
        return Err(ApiError::bad_request("invalid contact user id"));
    }
    let contact = state
        .relation_service
        .remove_contact(auth.user_id(), &user_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(contact))
}

fn map_domain_error(err: DomainError) -> ApiError {
    match err {
        DomainError::NotFound => ApiError::NotFound,
        DomainError::Validation(msg) => ApiError::bad_request(msg),
        DomainError::Conflict => ApiError::bad_request("resource already exists"),
        DomainError::Forbidden => ApiError::Forbidden,
        DomainError::Storage(msg) => ApiError::internal(msg),
    }
}
