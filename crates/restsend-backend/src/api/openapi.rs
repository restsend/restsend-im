use axum::extract::{Path, State};
use axum::http::header::{self, HeaderMap};
use axum::Json;
use axum::response::{Html, IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::auth_ctx::AuthCtx;
use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::infra::event::{
    BackendEvent, ChatEvent, ConversationRemovedEvent, ConversationUpdateEvent,
    TopicChangeOwnerEvent, TopicSilentEvent, TopicSimpleEvent, TopicUserEvent,
};
use crate::services::DomainError;
use crate::{
    ChatLogSyncForm, Contact, ContactListForm, ContactUpdateForm, ListContactsResult,
    ListUserResult, OpenApiAuthForm, OpenApiChatMessageForm,
    OpenApiCreateTopicForm, OpenApiDocItem, OpenApiDocSchema, OpenApiFieldDoc,
    OpenApiImportTopicMessageForm, OpenApiParamDoc, OpenApiPushForm, OpenApiRelationEditForm,
    OpenApiSchemaDoc, OpenApiSendChatMessageForm,
    OpenApiSendChatMessageWithFormatForm, OpenApiSendMessageResponse, OpenApiSendTopicMessageForm,
    OpenApiSendTopicMessageWithFormatForm, OpenApiSilentTopicForm, OpenApiSilentTopicMembersForm,
    OpenApiUpdateConversationForm, OpenApiUpdateTopicExtraForm, OpenApiUpdateTopicForm,
    OpenApiUpdateTopicMemberForm, OpenApiUserForm, OpenApiUserListForm, Relation, UserOnlineResult,
    UserPublicProfile,
};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OpenApiListPageForm {
    pub offset: Option<u64>,
    pub limit: Option<u64>,
    #[serde(default)]
    pub keyword: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenApiPagedUsers {
    pub total: u64,
    pub offset: u64,
    pub limit: u64,
    pub items: Vec<crate::User>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenApiPagedTopics {
    pub total: u64,
    pub offset: u64,
    pub limit: u64,
    pub items: Vec<crate::Topic>,
}

pub async fn user_online(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
) -> ApiResult<Json<UserOnlineResult>> {
    auth.ensure_user_or_staff(&user_id)?;
    if user_id.trim().is_empty() {
        return Err(ApiError::bad_request("userid is required"));
    }
    let snapshot = state.presence_hub.snapshot(&user_id).await;
    Ok(Json(UserOnlineResult {
        online: snapshot.online,
        devices: snapshot.devices,
    }))
}

pub async fn user_push(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<OpenApiPushForm>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    let payload = if !form.message.is_empty() {
        form.message
    } else if form.payload.is_null() {
        format!("push:{}:{}", form.r#type, form.chat_id)
    } else {
        form.payload.to_string()
    };
    crate::api::push::push_local_user(&state, &user_id, &payload).await;
    Ok(Json(true))
}

pub async fn user_push_with_cid(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, cid)): Path<(String, String)>,
    Json(form): Json<OpenApiPushForm>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    let payload = if !form.message.is_empty() {
        form.message
    } else {
        form.payload.to_string()
    };
    crate::api::push::push_local_device(&state, &user_id, &cid, &payload).await;
    Ok(Json(true))
}

pub async fn user_register(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    payload: Option<Json<OpenApiUserForm>>,
) -> ApiResult<Json<UserPublicProfile>> {
    auth.ensure_staff()?;
    let form = payload.map(|v| v.0).unwrap_or_default();
    let password = form.password.clone();
    let user = state
        .user_service
        .register(&user_id, form)
        .await
        .map_err(map_domain_error)?;

    if !password.is_empty() {
        state
            .user_service
            .update(
                &user_id,
                OpenApiUserForm {
                    password,
                    ..OpenApiUserForm::default()
                },
            )
            .await
            .map_err(map_domain_error)?;
    }

    let auth_token = state
        .auth_service
        .issue_token(&user_id)
        .await
        .map_err(map_domain_error)?;

    Ok(Json(UserPublicProfile { user, auth_token }))
}

pub async fn user_list(
    State(state): State<AppState>,
    auth: AuthCtx,
    payload: Option<Json<OpenApiListPageForm>>,
) -> ApiResult<Json<OpenApiPagedUsers>> {
    auth.ensure_staff()?;
    let form = payload.map(|v| v.0).unwrap_or_default();
    let offset = form.offset.unwrap_or(0);
    let limit = form.limit.unwrap_or(20).clamp(1, 100);
    let (items, total) = state
        .user_service
        .list_users(offset, limit, Some(&form.keyword))
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        keyword = %form.keyword,
        offset,
        limit,
        total,
        "openapi user list"
    );
    Ok(Json(OpenApiPagedUsers {
        total,
        offset,
        limit,
        items,
    }))
}

pub async fn user_set_enabled(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<serde_json::Value>,
) -> ApiResult<Json<crate::User>> {
    auth.ensure_staff()?;
    let enabled = form
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| ApiError::bad_request("enabled is required"))?;
    let user = state
        .user_service
        .set_enabled(&user_id, enabled)
        .await
        .map_err(map_domain_error)?;
    let _ = state.auth_service.revoke_by_user(&user_id).await;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        target_user_id = %user_id,
        enabled,
        "openapi user enabled updated"
    );
    Ok(Json(user))
}

pub async fn user_set_staff(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<serde_json::Value>,
) -> ApiResult<Json<crate::User>> {
    auth.ensure_staff()?;
    let is_staff = form
        .get("isStaff")
        .or_else(|| form.get("is_staff"))
        .and_then(|v| v.as_bool())
        .ok_or_else(|| ApiError::bad_request("isStaff is required"))?;
    let user = state
        .user_service
        .set_staff(&user_id, is_staff)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        target_user_id = %user_id,
        is_staff,
        "openapi user staff updated"
    );
    Ok(Json(user))
}

pub async fn user_auth(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    payload: Option<Json<OpenApiAuthForm>>,
) -> ApiResult<Json<UserPublicProfile>> {
    auth.ensure_user_or_staff(&user_id)?;
    let form = payload.map(|v| v.0).unwrap_or_default();

    let user = state
        .user_service
        .get_or_create_for_auth(&user_id, form.create_when_not_exist)
        .await
        .map_err(map_domain_error)?;

    let auth_token = state
        .auth_service
        .issue_token(&user_id)
        .await
        .map_err(map_domain_error)?;

    Ok(Json(UserPublicProfile { user, auth_token }))
}

pub async fn user_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<OpenApiUserForm>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    crate::api::topic::validate_topic_icon(&state, &form.avatar)?;
    let has_password = !form.password.is_empty();
    state
        .user_service
        .update(&user_id, form)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        target_user_id = %user_id,
        password_updated = has_password,
        "openapi user updated"
    );
    Ok(Json(true))
}

pub async fn user_relation_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, target_id)): Path<(String, String)>,
    Json(form): Json<OpenApiRelationEditForm>,
) -> ApiResult<Json<Relation>> {
    auth.ensure_user_or_staff(&user_id)?;
    if user_id == target_id {
        return Err(ApiError::bad_request(
            "userid and targetid cannot be the same",
        ));
    }
    let relation = state
        .relation_service
        .update_relation(&user_id, &target_id, form)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(relation))
}

pub async fn user_contacts(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    payload: Option<Json<ContactListForm>>,
) -> ApiResult<Json<ListContactsResult>> {
    auth.ensure_user_or_staff(&user_id)?;
    let form = payload.map(|value| value.0).unwrap_or_default();
    let offset = form.offset.unwrap_or(0);
    let limit = form.limit.unwrap_or(50).clamp(1, 1000);
    let (items, total) = state
        .relation_service
        .list_contacts(&user_id, offset, limit, &form.keyword, &form.source)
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

pub async fn user_contact_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, target_id)): Path<(String, String)>,
    Json(mut form): Json<ContactUpdateForm>,
) -> ApiResult<Json<Contact>> {
    auth.ensure_user_or_staff(&user_id)?;
    if user_id == target_id {
        return Err(ApiError::bad_request(
            "userid and targetid cannot be the same",
        ));
    }
    if form.is_star == Some(true) && form.is_contact.is_none() {
        form.is_contact = Some(true);
    }
    let contact = state
        .relation_service
        .update_contact(&user_id, &target_id, form)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(contact))
}

pub async fn user_deactive(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    state
        .user_service
        .deactive(&user_id)
        .await
        .map_err(map_domain_error)?;
    let _ = state
        .auth_service
        .revoke_by_user(&user_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(true))
}

pub async fn user_blacklist_get(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_user_or_staff(&user_id)?;
    let users = state
        .relation_service
        .list_blocked(&user_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(users))
}

pub async fn user_blacklist_add(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_user_or_staff(&user_id)?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let users = state
        .relation_service
        .update_blocked(&user_id, &form.user_ids, true)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(users))
}

pub async fn user_blacklist_remove(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(user_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_user_or_staff(&user_id)?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let users = state
        .relation_service
        .update_blocked(&user_id, &form.user_ids, false)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(users))
}

pub async fn topic_create(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    payload: Option<Json<OpenApiCreateTopicForm>>,
) -> ApiResult<Json<crate::Topic>> {
    let mut payload = payload.map(|v| v.0).unwrap_or_default();
    if payload.sender_id.is_empty() {
        payload.sender_id = auth.user_id().to_string();
    }
    if payload.members.len() > 2000 {
        return Err(ApiError::bad_request("too many members"));
    }
    crate::api::topic::validate_topic_icon(&state, &payload.icon)?;
    crate::api::topic::validate_webhooks(&state, &payload.webhooks)?;

    let topic = state
        .topic_service
        .create_topic(Some(topic_id), payload)
        .await
        .map_err(map_domain_error)?;
    ensure_member_conversations(&state, &topic).await;
    state
        .event_bus
        .publish(BackendEvent::TopicCreate(TopicSimpleEvent {
            topic_id: topic.id.clone(),
            admin_id: topic.owner_id.clone(),
            source: topic.source.clone(),
            webhooks: topic.webhooks.clone(),
        }));
    Ok(Json(topic))
}

pub async fn topic_create_auto(
    State(state): State<AppState>,
    auth: AuthCtx,
    payload: Option<Json<OpenApiCreateTopicForm>>,
) -> ApiResult<Json<crate::Topic>> {
    let mut payload = payload.map(|v| v.0).unwrap_or_default();
    if payload.sender_id.is_empty() {
        payload.sender_id = auth.user_id().to_string();
    }
    if payload.members.len() > 2000 {
        return Err(ApiError::bad_request("too many members"));
    }
    crate::api::topic::validate_topic_icon(&state, &payload.icon)?;
    crate::api::topic::validate_webhooks(&state, &payload.webhooks)?;

    let topic = state
        .topic_service
        .create_topic(None, payload)
        .await
        .map_err(map_domain_error)?;
    ensure_member_conversations(&state, &topic).await;
    state
        .event_bus
        .publish(BackendEvent::TopicCreate(TopicSimpleEvent {
            topic_id: topic.id.clone(),
            admin_id: topic.owner_id.clone(),
            source: topic.source.clone(),
            webhooks: topic.webhooks.clone(),
        }));
    Ok(Json(topic))
}

pub async fn topic_info(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path(topic_id): Path<String>,
) -> ApiResult<Json<crate::Topic>> {
    let topic = state
        .topic_service
        .get_by_id(&topic_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(topic))
}

pub async fn topic_list(
    State(state): State<AppState>,
    auth: AuthCtx,
    payload: Option<Json<OpenApiListPageForm>>,
) -> ApiResult<Json<OpenApiPagedTopics>> {
    auth.ensure_staff()?;
    let form = payload.map(|v| v.0).unwrap_or_default();
    let offset = form.offset.unwrap_or(0);
    let limit = form.limit.unwrap_or(20).clamp(1, 100);
    let (items, total) = state
        .topic_service
        .list_topics(offset, limit, Some(&form.keyword))
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        keyword = %form.keyword,
        offset,
        limit,
        total,
        "openapi topic list"
    );
    Ok(Json(OpenApiPagedTopics {
        total,
        offset,
        limit,
        items,
    }))
}

pub async fn topic_set_enabled(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<serde_json::Value>,
) -> ApiResult<Json<crate::Topic>> {
    auth.ensure_staff()?;
    let enabled = form
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| ApiError::bad_request("enabled is required"))?;
    let topic = state
        .topic_service
        .set_enabled(&topic_id, enabled)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        enabled,
        "openapi topic enabled updated"
    );
    Ok(Json(topic))
}

pub async fn topic_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    payload: Option<Json<OpenApiUpdateTopicForm>>,
) -> ApiResult<Json<crate::Topic>> {
    auth.ensure_staff()?;
    let form = payload.map(|v| v.0).unwrap_or_default();
    crate::api::topic::validate_topic_icon(&state, &form.icon)?;
    crate::api::topic::validate_webhooks(&state, &form.webhooks)?;
    let topic = state
        .topic_service
        .update_topic(&topic_id, form)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        "openapi topic updated"
    );
    state
        .event_bus
        .publish(BackendEvent::TopicUpdate(TopicSimpleEvent {
            topic_id: topic.id.clone(),
            admin_id: auth.user_id().to_string(),
            source: topic.source.clone(),
            webhooks: topic.webhooks.clone(),
        }));
    Ok(Json(topic))
}

pub async fn topic_update_extra(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiUpdateTopicExtraForm>,
) -> ApiResult<Json<crate::Topic>> {
    auth.ensure_staff()?;
    let topic = state
        .topic_service
        .update_topic_extra(&topic_id, form)
        .await
        .map_err(map_domain_error)?;
    state
        .event_bus
        .publish(BackendEvent::TopicUpdate(TopicSimpleEvent {
            topic_id: topic.id.clone(),
            admin_id: auth.user_id().to_string(),
            source: topic.source.clone(),
            webhooks: topic.webhooks.clone(),
        }));
    Ok(Json(topic))
}

pub async fn topic_logs(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path(topic_id): Path<String>,
    payload: Option<Json<ChatLogSyncForm>>,
) -> ApiResult<Json<crate::ChatLogSyncResult>> {
    let result = state
        .chat_service
        .topic_logs(&topic_id, &payload.map(|v| v.0).unwrap_or_default())
        .await
        .map_err(map_domain_error)?;
    Ok(Json(result))
}

pub async fn topic_import_message(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiImportTopicMessageForm>,
) -> ApiResult<Json<crate::OpenApiImportTopicMessageResponse>> {
    auth.ensure_staff()?;
    let result = state
        .chat_service
        .import_topic_logs(&topic_id, form)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(result))
}

pub async fn topic_send_message(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiSendTopicMessageForm>,
) -> ApiResult<Json<OpenApiSendMessageResponse>> {
    if form.ensure {
        ensure_topic_exists_for_send(&state, &topic_id, &form).await?;
    }

    let sender_id = if form.sender_id.is_empty() {
        return Err(ApiError::bad_request("senderId is required"));
    } else {
        form.sender_id.clone()
    };
    crate::api::chat::validate_chat_message_form(&form.message)?;

    let resp = state
        .chat_service
        .send_to_topic(&topic_id, &sender_id, &form.message)
        .await
        .map_err(map_domain_error)?;

    fanout_topic_message(&state, &topic_id, &resp, &form.message).await;
    state.event_bus.publish(BackendEvent::Chat(ChatEvent {
        topic_id: topic_id.clone(),
        sender_id,
        chat_id: resp.chat_id.clone(),
        seq: resp.seq,
        created_at: form.message.created_at.clone().unwrap_or_else(now),
        content: form.message.content.clone(),
    }));
    Ok(Json(resp))
}

pub async fn topic_send_message_with_format(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path((topic_id, format)): Path<(String, String)>,
    Json(form): Json<OpenApiSendTopicMessageWithFormatForm>,
) -> ApiResult<Json<serde_json::Value>> {
    if form.ensure {
        ensure_topic_exists_for_converter_send(&state, &topic_id, &form).await?;
    }
    if form.sender_id.trim().is_empty() {
        return Err(ApiError::bad_request("senderId is required"));
    }

    let Some(message) = convert_message(&format, form.message)? else {
        return Ok(Json(json!({})));
    };
    crate::api::chat::validate_chat_message_form(&message)?;

    let resp = state
        .chat_service
        .send_to_topic(&topic_id, &form.sender_id, &message)
        .await
        .map_err(map_domain_error)?;

    fanout_topic_message(&state, &topic_id, &resp, &message).await;
    state.event_bus.publish(BackendEvent::Chat(ChatEvent {
        topic_id: topic_id.clone(),
        sender_id: form.sender_id.clone(),
        chat_id: resp.chat_id.clone(),
        seq: resp.seq,
        created_at: message.created_at.clone().unwrap_or_else(now),
        content: message.content.clone(),
    }));
    Ok(Json(
        serde_json::to_value(resp).unwrap_or_else(|_| json!({})),
    ))
}

pub async fn chat_send_message(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path(sender_id): Path<String>,
    Json(form): Json<OpenApiSendChatMessageForm>,
) -> ApiResult<Json<Vec<OpenApiSendMessageResponse>>> {
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    if form.user_ids.len() > 500 {
        return Err(ApiError::bad_request("too many userIds"));
    }
    crate::api::chat::validate_chat_message_form(&form.message)?;

    let mut responses = Vec::with_capacity(form.user_ids.len());
    for attendee_id in form.user_ids {
        let result = state
            .chat_service
            .send_to_user(&sender_id, &attendee_id, &form.message)
            .await;
        match result {
            Ok(resp) => {
                // Same fanout as the client send path: push the chat event
                // first, then maintain conversation last_message/unread.
                crate::api::chat::broadcast_chat_message(&state, &sender_id, &form.message, &resp)
                    .await;
                crate::api::chat::update_topic_conversations(
                    &state,
                    &resp.topic_id,
                    &resp,
                    &form.message,
                )
                .await;
                responses.push(resp);
            }
            Err(err) => responses.push(OpenApiSendMessageResponse {
                sender_id: sender_id.clone(),
                attendee_id,
                chat_id: form.message.chat_id.clone(),
                code: 500,
                message: err.to_string(),
                ..OpenApiSendMessageResponse::default()
            }),
        }
    }

    Ok(Json(responses))
}

pub async fn chat_send_message_with_format(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path((sender_id, format)): Path<(String, String)>,
    Json(form): Json<OpenApiSendChatMessageWithFormatForm>,
) -> ApiResult<Json<serde_json::Value>> {
    if form.user_ids.len() > 500 {
        return Err(ApiError::bad_request("too many userIds"));
    }
    let Some(message) = convert_message(&format, form.message)? else {
        return Ok(Json(json!([])));
    };
    crate::api::chat::validate_chat_message_form(&message)?;

    let mut responses = Vec::with_capacity(form.user_ids.len());
    for attendee_id in form.user_ids {
        let result = state
            .chat_service
            .send_to_user(&sender_id, &attendee_id, &message)
            .await;
        match result {
            Ok(resp) => {
                // Same fanout as the client send path: push the chat event
                // first, then maintain conversation last_message/unread.
                crate::api::chat::broadcast_chat_message(&state, &sender_id, &message, &resp).await;
                crate::api::chat::update_topic_conversations(
                    &state,
                    &resp.topic_id,
                    &resp,
                    &message,
                )
                .await;
                responses.push(resp);
            }
            Err(err) => responses.push(OpenApiSendMessageResponse {
                sender_id: sender_id.clone(),
                attendee_id,
                chat_id: message.chat_id.clone(),
                code: 500,
                message: err.to_string(),
                ..OpenApiSendMessageResponse::default()
            }),
        }
    }

    Ok(Json(
        serde_json::to_value(responses).unwrap_or_else(|_| json!([])),
    ))
}

pub async fn topic_members(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path(topic_id): Path<String>,
) -> ApiResult<Json<ListUserResult>> {
    let result = state
        .topic_service
        .list_members_detailed(&topic_id, None, Some(100))
        .await
        .map_err(map_domain_error)?;
    Ok(Json(result))
}

pub async fn topic_join(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_staff()?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let members = state
        .topic_service
        .join_members(&topic_id, form.user_ids, form.source)
        .await
        .map_err(map_domain_error)?;
    for user_id in &members {
        state
            .event_bus
            .publish(BackendEvent::TopicJoin(TopicUserEvent {
                topic_id: topic_id.clone(),
                admin_id: auth.user_id().to_string(),
                user_id: user_id.clone(),
                source: "openapi".to_string(),
            }));
    }
    Ok(Json(members))
}

pub async fn topic_quit(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_staff()?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let members = state
        .topic_service
        .quit_members(&topic_id, form.user_ids)
        .await
        .map_err(map_domain_error)?;
    for user_id in &members {
        state
            .event_bus
            .publish(BackendEvent::TopicQuit(TopicUserEvent {
                topic_id: topic_id.clone(),
                admin_id: auth.user_id().to_string(),
                user_id: user_id.clone(),
                source: "openapi".to_string(),
            }));
    }
    Ok(Json(members))
}

pub async fn topic_dismiss(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    let topic = state
        .topic_service
        .get_by_id(&topic_id)
        .await
        .map_err(map_domain_error)?;
    state
        .topic_service
        .dismiss_topic(&topic_id)
        .await
        .map_err(map_domain_error)?;
    state
        .event_bus
        .publish(BackendEvent::TopicDismiss(TopicSimpleEvent {
            topic_id,
            admin_id: auth.user_id().to_string(),
            source: "openapi".to_string(),
            webhooks: topic.webhooks.clone(),
        }));
    Ok(Json(true))
}

pub async fn topic_update_member(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
    payload: Option<Json<OpenApiUpdateTopicMemberForm>>,
) -> ApiResult<Json<crate::TopicMember>> {
    auth.ensure_staff()?;
    let member = state
        .topic_service
        .update_member(
            &topic_id,
            &user_id,
            payload.map(|v| v.0).unwrap_or_default(),
        )
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        target_user_id = %user_id,
        "openapi topic member updated"
    );
    Ok(Json(member))
}

pub async fn topic_member_info(
    State(state): State<AppState>,
    _auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<crate::TopicMember>> {
    let member = state
        .topic_service
        .get_member(&topic_id, &user_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(member))
}

pub async fn topic_kickout_member(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    let _ = state
        .topic_service
        .quit_members(&topic_id, vec![user_id.clone()])
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        target_user_id = %user_id,
        "openapi topic member kicked"
    );
    state
        .event_bus
        .publish(BackendEvent::TopicKickout(TopicUserEvent {
            topic_id,
            admin_id: auth.user_id().to_string(),
            user_id,
            source: "openapi".to_string(),
        }));
    Ok(Json(true))
}

pub async fn topic_transfer_owner(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    state
        .topic_service
        .transfer_owner(&topic_id, &user_id)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        target_user_id = %user_id,
        "openapi topic owner transferred"
    );
    state
        .event_bus
        .publish(BackendEvent::TopicChangeOwner(TopicChangeOwnerEvent {
            topic_id,
            admin_id: auth.user_id().to_string(),
            user_id,
            source: "openapi".to_string(),
        }));
    Ok(Json(true))
}

pub async fn topic_add_admin(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    state
        .topic_service
        .add_admin(&topic_id, &user_id)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        target_user_id = %user_id,
        "openapi topic admin added"
    );
    Ok(Json(true))
}

pub async fn topic_remove_admin(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((topic_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    state
        .topic_service
        .remove_admin(&topic_id, &user_id)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        target_user_id = %user_id,
        "openapi topic admin removed"
    );
    Ok(Json(true))
}

pub async fn topic_silent_member(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiSilentTopicMembersForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_staff()?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let users = state
        .topic_service
        .silent_member(&topic_id, form)
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        count = users.len(),
        "openapi topic members silenced"
    );
    for user_id in &users {
        state
            .event_bus
            .publish(BackendEvent::TopicSilentMember(TopicSilentEvent {
                topic_id: topic_id.clone(),
                admin_id: auth.user_id().to_string(),
                user_id: user_id.clone(),
                duration: String::new(),
                source: "openapi".to_string(),
            }));
    }
    Ok(Json(users))
}

pub async fn topic_add_silent_whitelist(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_staff()?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let users = state
        .topic_service
        .add_silent_whitelist(&topic_id, form.user_ids)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(users))
}

pub async fn topic_remove_silent_whitelist(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    Json(form): Json<OpenApiUserListForm>,
) -> ApiResult<Json<Vec<String>>> {
    auth.ensure_staff()?;
    if form.user_ids.is_empty() {
        return Err(ApiError::bad_request("userIds is required"));
    }
    let users = state
        .topic_service
        .remove_silent_whitelist(&topic_id, form.user_ids)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(users))
}

pub async fn topic_silent(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path(topic_id): Path<String>,
    payload: Option<Json<OpenApiSilentTopicForm>>,
) -> ApiResult<Json<bool>> {
    auth.ensure_staff()?;
    state
        .topic_service
        .silent_topic(&topic_id, payload.map(|v| v.0).unwrap_or_default())
        .await
        .map_err(map_domain_error)?;
    tracing::info!(
        admin_user_id = %auth.user_id(),
        topic_id = %topic_id,
        "openapi topic silent updated"
    );
    state
        .event_bus
        .publish(BackendEvent::TopicSilent(TopicSilentEvent {
            topic_id,
            admin_id: auth.user_id().to_string(),
            user_id: String::new(),
            duration: String::new(),
            source: "openapi".to_string(),
        }));
    Ok(Json(true))
}

pub async fn conversation_info(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, topic_id)): Path<(String, String)>,
) -> ApiResult<Json<crate::Conversation>> {
    auth.ensure_user_or_staff(&user_id)?;
    let conversation = state
        .conversation_service
        .get_conversation(&user_id, &topic_id)
        .await
        .map_err(map_domain_error)?;
    Ok(Json(conversation))
}

pub async fn conversation_update(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, topic_id)): Path<(String, String)>,
    Json(form): Json<OpenApiUpdateConversationForm>,
) -> ApiResult<Json<crate::Conversation>> {
    auth.ensure_user_or_staff(&user_id)?;
    let fields = crate::api::chat::conversation_update_fields(&form);
    let conversation = state
        .conversation_service
        .update_conversation(&user_id, &topic_id, form)
        .await
        .map_err(map_domain_error)?;
    if !fields.as_object().is_some_and(|v| v.is_empty()) {
        state
            .event_bus
            .publish(BackendEvent::ConversationUpdate(ConversationUpdateEvent {
                topic_id: topic_id.clone(),
                owner_id: user_id.clone(),
                fields: fields.clone(),
            }));
        let payload =
            crate::api::chat::build_conversation_update_payload(&user_id, &topic_id, &fields);
        crate::api::push::broadcast_to_user(&state, &user_id, &payload).await;
    }
    Ok(Json(conversation))
}

pub async fn conversation_remove(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, topic_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    state
        .conversation_service
        .remove_conversation(&user_id, &topic_id)
        .await
        .map_err(map_domain_error)?;
    state.event_bus.publish(BackendEvent::ConversationRemoved(
        ConversationRemovedEvent {
            topic_id: topic_id.clone(),
            owner_id: user_id.clone(),
            source: "openapi".to_string(),
        },
    ));
    let payload = crate::api::chat::build_conversation_removed_payload(&user_id, &topic_id);
    crate::api::push::broadcast_to_user(&state, &user_id, &payload).await;
    Ok(Json(true))
}

pub async fn conversation_mark_unread(
    State(state): State<AppState>,
    auth: AuthCtx,
    Path((user_id, topic_id)): Path<(String, String)>,
) -> ApiResult<Json<bool>> {
    auth.ensure_user_or_staff(&user_id)?;
    state
        .conversation_service
        .mark_unread(&user_id, &topic_id)
        .await
        .map_err(map_domain_error)?;
    state
        .event_bus
        .publish(BackendEvent::ConversationUpdate(ConversationUpdateEvent {
            topic_id: topic_id.clone(),
            owner_id: user_id.clone(),
            fields: serde_json::json!({"markUnread": true}),
        }));
    let payload = crate::api::chat::build_conversation_update_payload(
        &user_id,
        &topic_id,
        &serde_json::json!({"markUnread": true}),
    );
    crate::api::push::broadcast_to_user(&state, &user_id, &payload).await;
    Ok(Json(true))
}

fn documented_endpoints(openapi_prefix: &str, api_prefix: &str) -> Vec<OpenApiDocItem> {
    let mut items = vec![
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/online/:userid",
            "Get user online status",
            false,
            None,
            OpenApiDocSchema::UserOnlineResult,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/push/:userid",
            "Push message to user all devices",
            false,
            Some(OpenApiDocSchema::OpenApiPushForm),
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/push/:userid/:cid",
            "Push message to user with cid",
            false,
            Some(OpenApiDocSchema::OpenApiPushForm),
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/register/:userid",
            "Register new user",
            false,
            Some(OpenApiDocSchema::OpenApiUserForm),
            OpenApiDocSchema::UserPublicProfile,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/list",
            "List users with paging",
            false,
            Some(OpenApiDocSchema::OpenApiListPageForm),
            OpenApiDocSchema::OpenApiPagedUsers,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/update/:userid",
            "Update user profile",
            false,
            Some(OpenApiDocSchema::OpenApiUserForm),
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/enabled/:userid",
            "Enable or disable user",
            false,
            Some(OpenApiDocSchema::EnabledForm),
            OpenApiDocSchema::User,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/staff/:userid",
            "Grant or revoke staff",
            false,
            Some(OpenApiDocSchema::StaffForm),
            OpenApiDocSchema::User,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/relation/:userid/:targetid",
            "Update user relation",
            false,
            Some(OpenApiDocSchema::OpenApiRelationEditForm),
            OpenApiDocSchema::Relation,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/contacts/:userid",
            "List user contacts",
            false,
            Some(OpenApiDocSchema::ContactListForm),
            OpenApiDocSchema::ListContactsResult,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/contact/:userid/:targetid",
            "Update user contact",
            false,
            Some(OpenApiDocSchema::ContactUpdateForm),
            OpenApiDocSchema::Contact,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/auth/:userid",
            "Login with user",
            false,
            Some(OpenApiDocSchema::OpenApiAuthForm),
            OpenApiDocSchema::UserPublicProfile,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/blacklist/get/:userid",
            "Get user blacklist",
            false,
            None,
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/blacklist/add/:userid",
            "Add users to blacklist",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/blacklist/remove/:userid",
            "Remove users from blacklist",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/create",
            "Create topic with users",
            false,
            Some(OpenApiDocSchema::OpenApiCreateTopicForm),
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/create/:topicid",
            "Create topic with users",
            false,
            Some(OpenApiDocSchema::OpenApiCreateTopicForm),
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/list",
            "List topics with paging",
            false,
            Some(OpenApiDocSchema::OpenApiListPageForm),
            OpenApiDocSchema::OpenApiPagedTopics,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/info/:topicid",
            "Get topic detail",
            false,
            None,
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/update/:topicid",
            "Update topic meta",
            false,
            Some(OpenApiDocSchema::OpenApiUpdateTopicForm),
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/enabled/:topicid",
            "Enable or disable topic",
            false,
            Some(OpenApiDocSchema::EnabledForm),
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/update_extra/:topicid",
            "Update topic extra",
            false,
            Some(OpenApiDocSchema::OpenApiUpdateTopicExtraForm),
            OpenApiDocSchema::Topic,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/logs/:topicid",
            "Get topic chat logs",
            false,
            Some(OpenApiDocSchema::ChatLogSyncForm),
            OpenApiDocSchema::ChatLogSyncResult,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/import/:topicid",
            "Import messages to topic",
            false,
            Some(OpenApiDocSchema::OpenApiImportTopicMessageForm),
            OpenApiDocSchema::OpenApiImportTopicMessageResponse,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/send/:topicid",
            "Send message to topic",
            false,
            Some(OpenApiDocSchema::OpenApiSendTopicMessageForm),
            OpenApiDocSchema::OpenApiSendMessageResponse,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/send/:topicid/:format",
            "Send message with converter",
            false,
            Some(OpenApiDocSchema::OpenApiSendTopicMessageWithFormatForm),
            OpenApiDocSchema::OpenApiSendMessageResponse,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/chat/:senderid",
            "Send chat message to users",
            false,
            Some(OpenApiDocSchema::OpenApiSendChatMessageForm),
            OpenApiDocSchema::OpenApiSendMessageResponseArray,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/chat/:senderid/:format",
            "Send chat with converter",
            false,
            Some(OpenApiDocSchema::OpenApiSendChatMessageWithFormatForm),
            OpenApiDocSchema::DynamicJson,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/conversation/update/:userid/:topicid",
            "Update conversation",
            false,
            Some(OpenApiDocSchema::OpenApiUpdateConversationForm),
            OpenApiDocSchema::Conversation,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/conversation/info/:userid/:topicid",
            "Get conversation",
            false,
            None,
            OpenApiDocSchema::Conversation,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/members/:topicid",
            "Get topic members",
            false,
            None,
            OpenApiDocSchema::ListUserResult,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/join/:topicid",
            "Join topic with users",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/quit/:topicid",
            "Quit topic with users",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/dismiss/:topicid",
            "Dismiss a topic",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/member/:topicid/:userid",
            "Update topic member",
            false,
            Some(OpenApiDocSchema::OpenApiUpdateTopicMemberForm),
            OpenApiDocSchema::TopicMember,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/member_info/:topicid/:userid",
            "Get topic member",
            false,
            None,
            OpenApiDocSchema::TopicMember,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/transfer/:topicid/:userid",
            "Transfer topic owner",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/kickout/:topicid/:userid",
            "Kickout topic member",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/admin/add/:topicid/:userid",
            "Add admin",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/admin/remove/:topicid/:userid",
            "Remove admin",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/silent/member/:topicid",
            "Silent members",
            false,
            Some(OpenApiDocSchema::OpenApiSilentTopicMembersForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/silent/whitelist/add/:topicid",
            "Add silent whitelist",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/silent/whitelist/remove/:topicid",
            "Remove silent whitelist",
            false,
            Some(OpenApiDocSchema::OpenApiUserListForm),
            OpenApiDocSchema::StringArray,
        ),
        doc(
            "OpenAPI - Topic",
            "POST",
            "/open/topic/silent/topic/:topicid",
            "Silent topic",
            false,
            Some(OpenApiDocSchema::OpenApiSilentTopicForm),
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Attachment",
            "POST",
            "/api/attachment/upload",
            "Upload attachment",
            false,
            Some(OpenApiDocSchema::AttachmentUploadForm),
            OpenApiDocSchema::AttachmentUploadResponse,
        ),
        doc(
            "Bot & Agent",
            "POST",
            "/api/bot/webhook/:token",
            "Post text, Markdown or interactive agent card to a group bot webhook",
            false,
            Some(OpenApiDocSchema::DynamicJson),
            OpenApiDocSchema::BotWebhookResponse,
        ),
        doc(
            "Bot & Agent",
            "POST",
            "/api/bot/action",
            "Handle an interactive bot card approval/automation action as a user",
            true,
            Some(OpenApiDocSchema::BotActionForm),
            OpenApiDocSchema::BotActionResponse,
        ),
        doc(
            "Telemetry",
            "POST",
            "/api/telemetry/report",
            "Ingest gzip/plain desktop or agent telemetry report",
            false,
            Some(OpenApiDocSchema::DynamicJson),
            OpenApiDocSchema::TelemetryReportResponse,
        ),
        doc(
            "OpenAPI - User",
            "POST",
            "/open/user/delete/:userid",
            "Deactivate a user and revoke its tokens",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/conversation/remove/:userid/:topicid",
            "Remove a conversation for a user",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "OpenAPI - Conversation",
            "POST",
            "/open/conversation/unread/:userid/:topicid",
            "Mark a conversation unread for a user",
            false,
            None,
            OpenApiDocSchema::Bool,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/list",
            "List the signed-in user's contacts with paging, keyword and source filters",
            true,
            Some(OpenApiDocSchema::ContactListForm),
            OpenApiDocSchema::ListContactsResult,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/add/:userid",
            "Add a contact directly or send a contact request when approval is required",
            true,
            Some(OpenApiDocSchema::ContactAddForm),
            OpenApiDocSchema::ContactAddResult,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/update/:userid",
            "Update contact, star, block, remark and source fields",
            true,
            Some(OpenApiDocSchema::ContactUpdateForm),
            OpenApiDocSchema::Contact,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/remove/:userid",
            "Remove a contact",
            true,
            None,
            OpenApiDocSchema::Contact,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/settings/get",
            "Get the signed-in user's contact privacy settings",
            true,
            None,
            OpenApiDocSchema::ContactSettings,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/settings/update",
            "Update whether others can add this user and whether approval is required",
            true,
            Some(OpenApiDocSchema::ContactSettingsUpdateForm),
            OpenApiDocSchema::ContactSettings,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/requests/list",
            "List incoming and outgoing contact requests",
            true,
            None,
            OpenApiDocSchema::ContactRequestsResult,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/requests/respond/:requestid",
            "Accept or reject an incoming contact request",
            true,
            Some(OpenApiDocSchema::ContactRequestRespondForm),
            OpenApiDocSchema::ContactRequest,
        ),
        doc(
            "Contacts",
            "POST",
            "/api/contacts/requests/cancel/:requestid",
            "Cancel an outgoing pending contact request",
            true,
            None,
            OpenApiDocSchema::ContactRequest,
        ),
    ];

    for item in &mut items {
        item.path = remap_documented_path(&item.path, openapi_prefix, api_prefix);
    }
    items
}

/// Browser requests get a readable index; API clients continue to receive the
/// legacy JSON payload. `Accept: application/json` always wins over HTML.
pub async fn docs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let items = documented_endpoints(
        &state.config.openapi_prefix,
        &state.config.api_prefix,
    );
    if accepts_html(&headers) {
        Html(docs_html(
            &items,
            &state.config.openapi_prefix,
            &state.config.api_prefix,
        ))
        .into_response()
    } else {
        Json(items).into_response()
    }
}

pub async fn docs_json(State(state): State<AppState>) -> Json<Vec<OpenApiDocItem>> {
    Json(documented_endpoints(
        &state.config.openapi_prefix,
        &state.config.api_prefix,
    ))
}

fn accepts_html(headers: &HeaderMap) -> bool {
    let Some(value) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let mut html_rank = None;
    let mut json_rank = None;
    for (index, part) in value.split(',').enumerate() {
        let media = part.split(';').next().unwrap_or_default().trim();
        let quality = part
            .split(';')
            .find_map(|parameter| {
                let parameter = parameter.trim();
                parameter
                    .strip_prefix("q=")
                    .and_then(|value| value.parse::<f32>().ok())
            })
            .unwrap_or(1.0);
        if quality <= 0.0 {
            continue;
        }
        let rank = (quality, -(index as i32));
        if media.eq_ignore_ascii_case("text/html") || media.eq_ignore_ascii_case("*/*") {
            html_rank = Some(html_rank.unwrap_or(rank));
        }
        if media.eq_ignore_ascii_case("application/json")
            || media.eq_ignore_ascii_case("application/*")
        {
            json_rank = Some(json_rank.unwrap_or(rank));
        }
    }
    // */* alone keeps the historical JSON contract for curl/SDK callers.
    let wildcard_only = value.split(',').all(|part| {
        let media = part.split(';').next().unwrap_or_default().trim();
        media.eq_ignore_ascii_case("*/*") || media.is_empty()
    });
    if wildcard_only {
        return false;
    }
    match (html_rank, json_rank) {
        (Some(html), Some(json)) => html > json,
        (Some(_), None) => true,
        _ => false,
    }
}

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn schema_label(schema: Option<&OpenApiDocSchema>) -> String {
    let Some(schema) = schema else {
        return "—".to_string();
    };
    let label = format!("{schema:?}")
        .replace("OpenApi", "")
        .chars()
        .enumerate()
        .fold(String::new(), |mut acc, (index, character)| {
            if index > 0
                && character.is_ascii_uppercase()
                && !acc.ends_with(|previous: char| previous.is_ascii_uppercase())
            {
                acc.push(' ');
            }
            acc.push(character);
            acc
        });
    label
}

fn json_block(value: &serde_json::Value) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string());
    escape_html(&text)
}

fn details_block(title: &str, body: &str, open: bool) -> String {
    format!(
        r#"<details class="details"{open}><summary>{title}</summary><div class="details-body">{body}</div></details>"#,
        open = if open { " open" } else { "" },
    )
}

fn fields_table(fields: &[OpenApiFieldDoc]) -> String {
    if fields.is_empty() {
        return r#"<p class="muted">No JSON body.</p>"#.to_string();
    }
    let mut rows = String::new();
    for field in fields {
        rows.push_str(&format!(
            r#"<tr><td><code>{name}</code></td><td>{kind}</td><td>{required}</td><td>{desc}</td></tr>"#,
            name = escape_html(&field.name),
            kind = escape_html(&field.kind),
            required = if field.required { "yes" } else { "optional" },
            desc = escape_html(&field.desc),
        ));
    }
    format!(
        r#"<table class="fields"><thead><tr><th>Field</th><th>Type</th><th>Required</th><th>Description</th></tr></thead><tbody>{rows}</tbody></table>"#
    )
}

fn params_table(params: &[OpenApiParamDoc]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut rows = String::new();
    for param in params {
        rows.push_str(&format!(
            r#"<tr><td><code>{name}</code></td><td>{location}</td><td>{kind}</td><td>{desc}</td></tr>"#,
            name = escape_html(&param.name),
            location = escape_html(&param.location),
            kind = escape_html(&param.kind),
            desc = escape_html(&param.desc),
        ));
    }
    format!(
        r#"<details class="details" open><summary>Path parameters</summary><div class="details-body"><table class="fields"><thead><tr><th>Name</th><th>In</th><th>Type</th><th>Description</th></tr></thead><tbody>{rows}</tbody></table></div></details>"#
    )
}

fn common_guides(openapi_prefix: &str, api_prefix: &str) -> String {
    let host = "https://your-restsend-host";
    let token = "$RESTSEND_TOKEN";
    let user_token = "$USER_TOKEN";
    format!(
        r#"<section class="guides">
<h2>Common API recipes</h2>
<p class="muted">OpenAPI calls accept <code>Authorization: Bearer {token}</code>. User-scoped APIs accept a user token issued by the register/auth endpoints.</p>
<div class="guide">
<h3>1. Create a user and issue a user token</h3>
<p>Create an enabled account, then mint a token for user APIs and WebSocket.</p>
<pre><code>curl -X POST '{host}{openapi_prefix}/user/register/alice@example.com' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"displayName":"Alice","password":"a-strong-password","locale":"zh-CN","source":"openapi"}}'

curl -X POST '{host}{openapi_prefix}/user/auth/alice@example.com' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"createWhenNotExist":false}}'</code></pre>
</div>
<div class="guide">
<h3>2. Create a group and send a message</h3>
<p><code>ensure</code> can also create the topic during the first send.</p>
<pre><code>curl -X POST '{host}{openapi_prefix}/topic/create' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"senderId":"alice@example.com","members":["alice@example.com","bob@example.com"],"name":"Release","multiple":true,"ensureConversation":true}}'

curl -X POST '{host}{openapi_prefix}/topic/send/topic_1' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"senderId":"alice@example.com","type":"chat","chatId":"release-1","message":"Release is ready"}}'</code></pre>
</div>
<div class="guide">
<h3>3. Send direct messages to several users</h3>
<p>The path sender is the sender; each recipient gets a sender-centric pair topic.</p>
<pre><code>curl -X POST '{host}{openapi_prefix}/chat/alice@example.com' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"userIds":["bob@example.com","carol@example.com"],"type":"chat","chatId":"hello-1","message":"hello"}}'</code></pre>
</div>
<div class="guide">
<h3>4. Pin, mute, remark, tag or set a conversation source</h3>
<pre><code>curl -X POST '{host}{openapi_prefix}/conversation/update/alice@example.com/topic_1' \
  -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' \
  -d '{{"sticky":true,"remark":"Weekly sync","source":"email","tags":[{{"id":"work","type":"group","label":"Work"}}]}}'</code></pre>
</div>
<div class="guide">
<h3>5. List contacts and add/contact-request a user</h3>
<pre><code>curl -X POST '{host}{api_prefix}/contacts/list' \
  -H 'Authorization: Bearer {user_token}' -H 'Content-Type: application/json' \
  -d '{{"offset":0,"limit":50,"keyword":"bob","source":"email"}}'

curl -X POST '{host}{api_prefix}/contacts/add/bob@example.com' \
  -H 'Authorization: Bearer {user_token}' -H 'Content-Type: application/json' \
  -d '{{"reason":"Product integration"}}'</code></pre>
</div>
<div class="guide">
<h3>6. Post a bot card to a group</h3>
<p>Register the bot in <code>BOT_WEBHOOKS</code>; interactive actions call back to the configured bot callback.</p>
<pre><code>curl -X POST '{host}{api_prefix}/bot/webhook/$BOT_TOKEN' \
  -H 'Content-Type: application/json' \
  -d '{{"msgtype":"text","text":{{"content":"Deployment completed"}}}}'</code></pre>
</div>
</section>"#,
        host = escape_html(host),
        token = escape_html(token),
        user_token = escape_html(user_token),
        openapi_prefix = escape_html(openapi_prefix),
        api_prefix = escape_html(api_prefix),
    )
}

fn docs_html(
    items: &[OpenApiDocItem],
    openapi_prefix: &str,
    api_prefix: &str,
) -> String {
    let mut groups: std::collections::BTreeMap<&str, Vec<&OpenApiDocItem>> =
        std::collections::BTreeMap::new();
    for item in items {
        groups.entry(item.group.as_str()).or_default().push(item);
    }

    let mut sections = String::with_capacity(32 * 1024);
    for (group, group_items) in groups {
        sections.push_str(&format!(
            r#"<section class="group" data-group="{group}"><h2>{group}</h2>"#
        ));
        for item in group_items {
            let auth = if item.auth_required {
                r#"<span class="badge auth">user auth</span>"#
            } else {
                ""
            };
            let params = params_table(&item.params);
            let request_fields = fields_table(
                &item
                    .request_details
                    .as_ref()
                    .map(|schema| schema.fields.as_slice())
                    .unwrap_or_default(),
            );
            let response_fields = fields_table(
                &item
                    .response_details
                    .as_ref()
                    .map(|schema| schema.fields.as_slice())
                    .unwrap_or_default(),
            );
            let request_example = item
                .request_details
                .as_ref()
                .map(|schema| details_block("Request example", &format!("<pre>{}</pre>", json_block(&schema.example)), false))
                .unwrap_or_default();
            let response_example = item
                .response_details
                .as_ref()
                .map(|schema| details_block("Response example", &format!("<pre>{}</pre>", json_block(&schema.example)), false))
                .unwrap_or_default();
            let search = escape_html(&format!(
                "{} {} {} {} {} {}",
                item.method,
                item.path,
                item.desc,
                group,
                item.request_details
                    .as_ref()
                    .map(|schema| schema
                        .fields
                        .iter()
                        .map(|field| field.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" "))
                    .unwrap_or_default(),
                item.response_details
                    .as_ref()
                    .map(|schema| schema
                        .fields
                        .iter()
                        .map(|field| field.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" "))
                    .unwrap_or_default(),
            ));
            sections.push_str(&format!(
                r#"<article class="endpoint" data-search="{search}" data-group="{group}">
  <div class="endpoint-head">
    <span class="method post">{method}</span>
    <code class="path">{path}</code>
    {auth}
  </div>
  <p class="desc">{desc}</p>
  <div class="schemas"><span>Request: <strong>{request}</strong></span><span>Response: <strong>{response}</strong></span></div>
  {params}
  <div class="schema-blocks">
    {request_details}
    {response_details}
  </div>
  <div class="examples">
    {request_example}
    {response_example}
  </div>
</article>"#,
                search = search,
                group = escape_html(&item.group),
                method = escape_html(&item.method),
                path = escape_html(&item.path),
                desc = escape_html(&item.desc),
                request = escape_html(&schema_label(item.request.as_ref())),
                response = escape_html(&schema_label(Some(&item.response))),
                params = params,
                request_details = details_block(
                    "Request fields",
                    &request_fields,
                    !item.params.is_empty(),
                ),
                response_details = details_block("Response fields", &response_fields, false),
                request_example = request_example,
                response_example = response_example,
            ));
        }
        sections.push_str("</section>");
    }

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>RestSend OpenAPI</title>
<style>
:root {{ color-scheme: light dark; font-family: Inter, ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
* {{ box-sizing: border-box; }}
body {{ margin:0; background:#f5f7f4; color:#17242a; }}
main {{ max-width:1120px; margin:0 auto; padding:28px 22px 50px; }}
header {{ display:flex; justify-content:space-between; align-items:flex-end; gap:16px; margin-bottom:18px; }}
h1 {{ font-size:28px; line-height:1.1; margin:0; letter-spacing:-.03em; }}
.subtitle {{ margin:5px 0 0; color:#657377; font-size:13px; }}
.notice {{ background:#fff; border:1px solid #dbe4e0; padding:8px 11px; border-radius:9px; font-size:12px; color:#51646a; }}
.controls {{ position:sticky; top:0; z-index:2; background:linear-gradient(#f5f7f4,#f5f7f4ee); padding:12px 0 10px; margin-bottom:6px; }}
input {{ width:min(430px,100%); height:38px; border:1px solid #ccd6d3; border-radius:10px; padding:0 12px; font-size:13px; background:#fff; color:#17242a; }}
.meta {{ display:flex; gap:8px; align-items:center; font-size:12px; color:#657377; margin-top:7px; flex-wrap:wrap; }}
.chip {{ background:#e7efe9; color:#245b4d; border-radius:999px; padding:4px 8px; font-weight:650; }}
.chip.json {{ background:#eef2fb; color:#35548f; }}
.group {{ margin:18px 0 24px; }}
.group h2 {{ font-size:15px; text-transform:uppercase; letter-spacing:.07em; color:#50646a; margin:0 0 9px; }}
.endpoint {{ background:#fff; border:1px solid #dfe7e4; border-left:3px solid #237a61; border-radius:10px; padding:12px 13px; margin:0 0 8px; box-shadow:0 1px 2px #17302908; }}
.endpoint-head {{ display:flex; align-items:center; gap:9px; flex-wrap:wrap; }}
.method {{ font-size:10px; font-weight:850; letter-spacing:.06em; padding:4px 6px; border-radius:5px; background:#e8f3ee; color:#237a61; }}
.path {{ font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; font-size:12px; color:#213239; overflow-wrap:anywhere; }}
.badge {{ font-size:9px; font-weight:800; padding:3px 5px; border-radius:4px; background:#fff3df; color:#8a5a15; text-transform:uppercase; }}
.desc {{ margin:7px 0; font-size:13px; color:#3d5058; }}
.schemas {{ display:flex; gap:14px; font-size:11px; color:#657377; flex-wrap:wrap; }}
.schemas strong {{ font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; color:#33635a; font-weight:650; }}
.schema-blocks,.examples {{ display:grid; grid-template-columns:1fr; gap:7px; margin-top:8px; }}
@media(min-width:820px) {{ .schema-blocks,.examples {{ grid-template-columns:1fr 1fr; }} }}
.details {{ border:1px solid #e2e9e6; background:#fbfdfc; border-radius:8px; overflow:hidden; }}
.details summary {{ cursor:pointer; padding:8px 10px; font-size:11px; font-weight:750; color:#33635a; user-select:none; }}
.details-body {{ padding:0 10px 10px; }}
table.fields {{ width:100%; border-collapse:collapse; font-size:11px; }}
table.fields th {{ text-align:left; color:#657377; font-weight:700; padding:6px 7px; border-bottom:1px solid #dfe7e4; }}
table.fields td {{ padding:6px 7px; vertical-align:top; border-bottom:1px solid #eef2f0; color:#3d5058; }}
table.fields code {{ color:#20544a; font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; }}
table.fields td:nth-child(2),table.fields td:nth-child(3) {{ white-space:nowrap; color:#657377; }}
pre {{ margin:0; padding:10px; background:#12211d; color:#d8e8e2; border-radius:7px; overflow:auto; font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; font-size:11px; line-height:1.45; }}
.guides {{ margin:16px 0 26px; }}
.guides h2 {{ font-size:18px; margin:0 0 8px; letter-spacing:-.02em; }}
.guide {{ background:#fff; border:1px solid #dfe7e4; border-radius:10px; padding:13px; margin-bottom:9px; }}
.guide h3 {{ margin:0 0 5px; font-size:14px; color:#17242a; }}
.guide p,.muted {{ margin:0 0 8px; font-size:12px; color:#657377; }}
.guide pre {{ background:#17242a; }}
.hidden {{ display:none !important; }}
.empty {{ display:none; padding:18px; text-align:center; color:#657377; background:#fff; border:1px dashed #ccd6d3; border-radius:10px; }}
@media (prefers-color-scheme: dark) {{
 body {{ background:#111a18; color:#e5eeeb; }}
 .notice,.endpoint {{ background:#172220; border-color:#2b3734; }}
 input {{ background:#1c2725; color:#e5eeeb; border-color:#3a4643; }}
 .subtitle,.meta,.desc,.schemas,.muted,.guide p {{ color:#9aa9a6; }}
 .details,.guide {{ background:#172220; border-color:#2b3734; }}
 table.fields th {{ color:#9aa9a6; border-color:#2b3734; }}
 table.fields td {{ color:#a9b7b4; border-color:#263331; }}
 table.fields code {{ color:#7dd0b5; }}
 .details summary {{ color:#7dd0b5; }}
 pre {{ background:#0d1715; color:#cfe3dd; }}
 .guide h3 {{ color:#e5eeeb; }}
 .chip {{ background:#1c332d; color:#7dd0b5; }}
 .chip.json {{ background:#202b41; color:#98b6e8; }}
 .method {{ background:#1d312a; color:#69c3a4; }}
 .path,.schemas strong {{ color:#d2e4df; }}
 .badge {{ background:#40341d; color:#e0b466; }}
 .empty {{ background:#172220; border-color:#3a4643; }}
}}
</style>
</head>
<body>
<main>
  <header>
    <div>
      <h1>RestSend OpenAPI</h1>
      <p class="subtitle">Server-to-server user, topic, conversation, contact and integration APIs</p>
    </div>
    <div class="notice">OpenAPI calls use a Bearer <code>OPENAPI_TOKEN</code>; user-scoped APIs use an issued user token.</div>
  </header>
  <div class="controls">
    <input id="search" type="search" placeholder="Filter by path, description, field or schema…" autocomplete="off" autofocus>
    <div class="meta">
      <span class="chip">{count} endpoints</span>
      <span class="chip json"><a href="./docs.json" style="color:inherit;text-decoration:none">docs.json</a></span>
      <span>Browser gets HTML · API clients get JSON</span>
    </div>
  </div>
  {guides}
  <div id="content">{sections}</div>
  <div id="empty" class="empty">No endpoints match this filter.</div>
</main>
<script>
(() => {{
  const input = document.getElementById('search');
  const cards = [...document.querySelectorAll('.endpoint')];
  const groups = [...document.querySelectorAll('.group')];
  const empty = document.getElementById('empty');
  const update = () => {{
    const query = input.value.trim().toLowerCase();
    for (const card of cards) {{
      card.classList.toggle('hidden', !card.dataset.search.toLowerCase().includes(query));
    }}
    for (const group of groups) {{
      group.classList.toggle('hidden', ![...group.querySelectorAll('.endpoint')].some(item => !item.classList.contains('hidden')));
    }}
    empty.style.display = cards.some(item => !item.classList.contains('hidden')) ? 'none' : 'block';
  }};
  input.addEventListener('input', update);
  update();
}})();
</script>
</body>
</html>"#,
        count = items.len(),
        sections = sections,
        guides = common_guides(openapi_prefix, api_prefix),
    )
}

/// Docs are authored with the default public prefixes so existing deployments
/// keep the same payload shape. Custom `OPENAPI_PREFIX` / `API_PREFIX` values
/// must still produce callable paths.
fn remap_documented_path(path: &str, openapi_prefix: &str, api_prefix: &str) -> String {
    if path == "/open" || path.starts_with("/open/") {
        return format!("{openapi_prefix}{}", &path["/open".len()..]);
    }
    if path == "/api" || path.starts_with("/api/") {
        return format!("{api_prefix}{}", &path["/api".len()..]);
    }
    path.to_string()
}

async fn fanout_topic_message(
    state: &AppState,
    topic_id: &str,
    resp: &OpenApiSendMessageResponse,
    message: &OpenApiChatMessageForm,
) {
    // Reuse the client-path fanout so OpenAPI sends maintain the exact same
    // conversation.last_message semantics (guarded advance, atomic unread,
    // well-formed chat event payloads). Chat event first, conversations after.
    crate::api::chat::broadcast_chat_message(state, &resp.sender_id, message, resp).await;
    crate::api::chat::update_topic_conversations(state, topic_id, resp, message).await;
}

async fn ensure_topic_exists_for_send(
    state: &AppState,
    topic_id: &str,
    form: &OpenApiSendTopicMessageForm,
) -> ApiResult<()> {
    if state.topic_service.get_by_id(topic_id).await.is_ok() {
        return Ok(());
    }
    crate::api::topic::validate_topic_icon(state, &form.icon)?;

    state
        .topic_service
        .create_topic(
            Some(topic_id.to_string()),
            OpenApiCreateTopicForm {
                sender_id: form.sender_id.clone(),
                members: form.members.clone(),
                name: form.name.clone(),
                icon: form.icon.clone(),
                multiple: Some(true),
                ..OpenApiCreateTopicForm::default()
            },
        )
        .await
        .map_err(map_domain_error)?;
    Ok(())
}

async fn ensure_topic_exists_for_converter_send(
    state: &AppState,
    topic_id: &str,
    form: &OpenApiSendTopicMessageWithFormatForm,
) -> ApiResult<()> {
    if state.topic_service.get_by_id(topic_id).await.is_ok() {
        return Ok(());
    }
    crate::api::topic::validate_topic_icon(state, &form.icon)?;

    state
        .topic_service
        .create_topic(
            Some(topic_id.to_string()),
            OpenApiCreateTopicForm {
                sender_id: form.sender_id.clone(),
                members: form.members.clone(),
                name: form.name.clone(),
                icon: form.icon.clone(),
                source: form.source.clone(),
                multiple: Some(true),
                ..OpenApiCreateTopicForm::default()
            },
        )
        .await
        .map_err(map_domain_error)?;
    Ok(())
}

async fn ensure_member_conversations(state: &AppState, topic: &crate::Topic) {
    let Ok(members) = state.topic_service.list_members(&topic.id).await else {
        return;
    };

    for user_id in members {
        let _ = state
            .conversation_service
            .create_or_update(crate::Conversation {
                owner_id: user_id,
                topic_id: topic.id.clone(),
                multiple: topic.multiple,
                attendee: topic.attendee_id.clone(),
                members: topic.members as i64,
                name: topic.name.clone(),
                icon: topic.icon.clone(),
                kind: topic.kind.clone(),
                source: topic.source.clone(),
                updated_at: now(),
                ..crate::Conversation::default()
            })
            .await;
    }
}

fn doc(
    group: &str,
    method: &str,
    path: &str,
    desc: &str,
    auth_required: bool,
    request: Option<OpenApiDocSchema>,
    response: OpenApiDocSchema,
) -> OpenApiDocItem {
    OpenApiDocItem {
        group: group.to_string(),
        method: method.to_string(),
        path: path.to_string(),
        desc: desc.to_string(),
        auth_required,
        request_details: request.as_ref().map(schema_doc),
        response_details: Some(schema_doc(&response)),
        request,
        response,
        params: path_params(path),
    }
}

fn field(
    name: &str,
    kind: &str,
    required: bool,
    desc: &str,
) -> OpenApiFieldDoc {
    OpenApiFieldDoc {
        name: name.to_string(),
        kind: kind.to_string(),
        required,
        desc: desc.to_string(),
    }
}

fn schema_doc(schema: &OpenApiDocSchema) -> OpenApiSchemaDoc {
    use OpenApiDocSchema::*;
    let fields = |values: Vec<OpenApiFieldDoc>| values;
    let object = |name: &str, values: Vec<OpenApiFieldDoc>, example: serde_json::Value| {
        OpenApiSchemaDoc {
            name: name.to_string(),
            fields: fields(values),
            example,
        }
    };

    match schema {
        Bool => object("bool", Vec::new(), serde_json::json!(true)),
        String => object(
            "string",
            Vec::new(),
            serde_json::json!("ok"),
        ),
        StringArray => object(
            "string[]",
            Vec::new(),
            serde_json::json!(["alice@example.com"]),
        ),
        DynamicJson => object(
            "object",
            vec![field(
                "*",
                "object",
                false,
                "Endpoint-specific JSON; see the common examples below",
            )],
            serde_json::json!({}),
        ),
        User => object(
            "User",
            vec![
                field("userId", "string", true, "RestSend user ID"),
                field("name", "string", false, "Display name"),
                field("avatar", "string", false, "Avatar URL or relative path"),
                field("locale", "string", false, "BCP 47 locale"),
                field("source", "string", false, "Creation/integration source"),
                field("isStaff", "bool", false, "Whether the account is staff"),
                field("enabled", "bool", false, "Whether the account can sign in"),
            ],
            serde_json::json!({
                "userId": "alice@example.com",
                "name": "Alice",
                "locale": "zh-CN",
                "source": "openapi",
                "isStaff": false,
                "enabled": true
            }),
        ),
        UserPublicProfile => object(
            "UserPublicProfile",
            vec![
                field("user", "User", true, "User object"),
                field("authToken", "string", true, "Bearer token for user APIs and WebSocket"),
            ],
            serde_json::json!({
                "user": {"userId": "alice@example.com", "name": "Alice", "enabled": true},
                "authToken": "..."
            }),
        ),
        OpenApiPagedUsers => object(
            "PagedUsers",
            vec![
                field("total", "integer", true, "Total matching users"),
                field("offset", "integer", true, "Offset for this page"),
                field("limit", "integer", true, "Page size"),
                field("items", "User[]", true, "Users in this page"),
            ],
            serde_json::json!({
                "total": 1,
                "offset": 0,
                "limit": 20,
                "items": [{"userId": "alice@example.com", "name": "Alice"}]
            }),
        ),
        OpenApiPagedTopics => object(
            "PagedTopics",
            vec![
                field("total", "integer", true, "Total matching topics"),
                field("offset", "integer", true, "Offset for this page"),
                field("limit", "integer", true, "Page size"),
                field("items", "Topic[]", true, "Topics in this page"),
            ],
            serde_json::json!({
                "total": 1,
                "offset": 0,
                "limit": 20,
                "items": [{"id": "topic_1", "name": "Release", "multiple": true}]
            }),
        ),
        Topic => object(
            "Topic",
            vec![
                field("id", "string", true, "Topic ID"),
                field("name", "string", false, "Topic name"),
                field("ownerId", "string", false, "Owner user ID"),
                field("members", "integer", false, "Member count"),
                field("lastSeq", "integer", false, "Latest message sequence"),
                field("multiple", "bool", false, "True for group topics"),
                field("source", "string", false, "Creation/integration source"),
                field("enabled", "bool", false, "Whether the topic is active"),
            ],
            serde_json::json!({
                "id": "topic_1",
                "name": "Release",
                "ownerId": "alice@example.com",
                "members": 3,
                "lastSeq": 12,
                "multiple": true,
                "source": "openapi",
                "enabled": true
            }),
        ),
        TopicMember => object(
            "TopicMember",
            vec![
                field("topicId", "string", true, "Topic ID"),
                field("userId", "string", true, "Member user ID"),
                field("name", "string", false, "Member display name"),
                field("source", "string", false, "How the member joined"),
                field("joinedAt", "string", false, "RFC 3339 join time"),
                field("extra", "object", false, "String-to-string member metadata"),
            ],
            serde_json::json!({
                "topicId": "topic_1",
                "userId": "alice@example.com",
                "name": "Alice",
                "source": "openapi",
                "joinedAt": "2026-01-01T00:00:00Z"
            }),
        ),
        ListUserResult => object(
            "ListUserResult",
            vec![
                field("hasMore", "bool", true, "Whether another page exists"),
                field("updatedAt", "string", true, "Cursor for additional pages"),
                field("items", "User[]", true, "Topic members as user objects"),
            ],
            serde_json::json!({
                "hasMore": false,
                "updatedAt": "2026-01-01T00:00:00Z",
                "items": [{"userId": "alice@example.com", "name": "Alice"}]
            }),
        ),
        Conversation => object(
            "Conversation",
            vec![
                field("ownerId", "string", true, "Conversation owner"),
                field("topicId", "string", true, "Topic ID"),
                field("kind", "string", false, "dm / group / helpdesk / etc."),
                field("sticky", "bool", false, "Pinned in the owner's list"),
                field("mute", "bool", false, "Muted"),
                field("remark", "string", false, "Owner-local remark"),
                field("source", "string", false, "Origin/integration source"),
                field("unread", "integer", false, "Unread count"),
                field("lastMessage", "Content", false, "Latest readable message snapshot"),
            ],
            serde_json::json!({
                "ownerId": "alice@example.com",
                "topicId": "topic_1",
                "kind": "group",
                "sticky": true,
                "mute": false,
                "source": "openapi",
                "unread": 2
            }),
        ),
        UserOnlineResult => object(
            "UserOnlineResult",
            vec![
                field("online", "bool", true, "Whether any device is connected"),
                field("devices", "string[]", true, "Connected device IDs"),
            ],
            serde_json::json!({"online": true, "devices": ["desktop-1"]}),
        ),
        OpenApiSendMessageResponse => object(
            "SendMessageResponse",
            vec![
                field("senderId", "string", true, "Sender user ID"),
                field("topicId", "string", true, "Topic used for delivery"),
                field("chatId", "string", true, "Persisted message ID"),
                field("code", "integer", true, "0 on success"),
                field("message", "string", false, "Error message when code is non-zero"),
                field("seq", "integer", true, "Message sequence"),
            ],
            serde_json::json!({
                "senderId": "alice@example.com",
                "topicId": "topic_1",
                "chatId": "chat_1",
                "code": 0,
                "message": "",
                "seq": 13
            }),
        ),
        OpenApiSendMessageResponseArray => object(
            "SendMessageResponse[]",
            Vec::new(),
            serde_json::json!([{
                "senderId": "alice@example.com",
                "topicId": "alice:bob",
                "chatId": "chat_1",
                "code": 0,
                "seq": 13
            }]),
        ),
        ChatLogSyncResult => object(
            "ChatLogSyncResult",
            vec![
                field("topicId", "string", true, "Topic ID"),
                field("hasMore", "bool", true, "Whether older/newer logs remain"),
                field("lastSeq", "integer", true, "Latest sequence returned"),
                field("items", "ChatLog[]", true, "Message logs"),
            ],
            serde_json::json!({
                "topicId": "topic_1",
                "hasMore": false,
                "lastSeq": 13,
                "items": [{"id": "chat_1", "seq": 13, "senderId": "alice@example.com"}]
            }),
        ),
        OpenApiImportTopicMessageResponse => object(
            "ImportTopicMessageResponse",
            vec![field("chatIds", "string[]", true, "Persisted message IDs")],
            serde_json::json!({"chatIds": ["imported-1", "imported-2"]}),
        ),
        Relation => object(
            "Relation",
            vec![
                field("ownerId", "string", true, "Relation owner"),
                field("targetId", "string", true, "Other user"),
                field("isContact", "bool", false, "Contact relationship"),
                field("isStar", "bool", false, "Starred"),
                field("isBlocked", "bool", false, "Blocked"),
                field("remark", "string", false, "Owner-local remark"),
                field("source", "string", false, "Relationship source"),
            ],
            serde_json::json!({
                "ownerId": "alice@example.com",
                "targetId": "bob@example.com",
                "isContact": true,
                "isStar": false,
                "isBlocked": false,
                "source": "openapi"
            }),
        ),
        Contact => object(
            "Contact",
            vec![
                field("ownerId", "string", true, "Contact list owner"),
                field("userId", "string", true, "Contact user ID"),
                field("name", "string", false, "Contact display name"),
                field("remark", "string", false, "Owner-local remark"),
                field("isContact", "bool", false, "Contact relationship"),
                field("isStar", "bool", false, "Starred"),
                field("isBlocked", "bool", false, "Blocked"),
                field("source", "string", false, "Contact source"),
                field("updatedAt", "string", false, "Last update time"),
            ],
            serde_json::json!({
                "ownerId": "alice@example.com",
                "userId": "bob@example.com",
                "name": "Bob",
                "remark": "Support lead",
                "isContact": true,
                "source": "openapi"
            }),
        ),
        ListContactsResult => object(
            "ListContactsResult",
            vec![
                field("total", "integer", true, "Total contacts"),
                field("offset", "integer", true, "Next offset"),
                field("limit", "integer", true, "Requested page size"),
                field("hasMore", "bool", true, "Whether another page exists"),
                field("items", "Contact[]", true, "Contacts"),
            ],
            serde_json::json!({
                "total": 1,
                "offset": 50,
                "limit": 50,
                "hasMore": false,
                "items": [{"userId": "bob@example.com", "name": "Bob", "isContact": true}]
            }),
        ),
        ContactSettings => object(
            "ContactSettings",
            vec![
                field("allowAddContact", "bool", true, "Whether others may add this user"),
                field("requireContactApproval", "bool", true, "Whether adds require approval"),
            ],
            serde_json::json!({"allowAddContact": true, "requireContactApproval": true}),
        ),
        ContactRequest => object(
            "ContactRequest",
            vec![
                field("id", "string", true, "Request ID"),
                field("fromUserId", "string", true, "Requester"),
                field("toUserId", "string", true, "Recipient"),
                field("reason", "string", false, "Request reason"),
                field("status", "string", true, "pending / accepted / rejected / cancelled"),
            ],
            serde_json::json!({
                "id": "request_1",
                "fromUserId": "alice@example.com",
                "toUserId": "bob@example.com",
                "reason": "Product integration",
                "status": "pending"
            }),
        ),
        ContactRequestsResult => object(
            "ContactRequestsResult",
            vec![
                field("incoming", "ContactRequest[]", true, "Requests received"),
                field("outgoing", "ContactRequest[]", true, "Requests sent"),
            ],
            serde_json::json!({"incoming": [], "outgoing": []}),
        ),
        ContactAddResult => object(
            "ContactAddResult",
            vec![
                field("status", "string", true, "contact or pending"),
                field("contact", "Contact", false, "Present after direct add"),
                field("request", "ContactRequest", false, "Present after pending request"),
            ],
            serde_json::json!({"status": "pending", "request": {"id": "request_1", "status": "pending"}}),
        ),
        OpenApiAuthForm => object(
            "AuthForm",
            vec![field(
                "createWhenNotExist",
                "bool",
                false,
                "Create the user before issuing a token (default false)",
            )],
            serde_json::json!({"createWhenNotExist": false}),
        ),
        OpenApiUserForm => object(
            "UserForm",
            vec![
                field("password", "string", false, "Set local password"),
                field("displayName", "string", false, "Display name"),
                field("avatar", "string", false, "Public avatar URL"),
                field("timezone", "string", false, "IANA timezone"),
                field("locale", "string", false, "BCP 47 locale"),
                field("gender", "string", false, "Gender label"),
                field("city", "string", false, "City"),
                field("region", "string", false, "Region"),
                field("country", "string", false, "Country"),
                field("source", "string", false, "Creation/integration source"),
                field("publicKey", "string", false, "E2E public key material"),
            ],
            serde_json::json!({
                "displayName": "Alice",
                "password": "replace-with-strong-password",
                "locale": "zh-CN",
                "source": "openapi"
            }),
        ),
        OpenApiListPageForm => object(
            "ListPageForm",
            vec![
                field("offset", "integer", false, "Page offset (default 0)"),
                field("limit", "integer", false, "Page size; server clamps to API limits"),
                field("keyword", "string", false, "Search keyword"),
            ],
            serde_json::json!({"offset": 0, "limit": 20, "keyword": ""}),
        ),
        OpenApiPushForm => object(
            "PushForm",
            vec![
                field("type", "string", false, "Payload type"),
                field("chatId", "string", false, "Client message ID"),
                field("message", "string", false, "Plain text convenience payload"),
                field("payload", "object", false, "Raw WebSocket payload; overrides message"),
            ],
            serde_json::json!({"type": "chat", "chatId": "external-1", "message": "hello"}),
        ),
        OpenApiRelationEditForm => object(
            "RelationEditForm",
            vec![
                field("isContact", "bool", false, "Set contact relationship"),
                field("isStar", "bool", false, "Alias: favorite"),
                field("isBlocked", "bool", false, "Set block relationship"),
                field("remark", "string", false, "Owner-local remark"),
                field("source", "string", false, "Relationship source"),
            ],
            serde_json::json!({"isContact": true, "isStar": true, "source": "openapi"}),
        ),
        OpenApiUserListForm => object(
            "UserListForm",
            vec![
                field("userIds", "string[]", true, "Affected user IDs"),
                field("source", "string", false, "Integration source"),
                field("message", "string", false, "Optional operation message"),
            ],
            serde_json::json!({"userIds": ["bob@example.com"], "source": "openapi"}),
        ),
        EnabledForm => object(
            "EnabledForm",
            vec![field("enabled", "bool", true, "Enable or disable the object")],
            serde_json::json!({"enabled": false}),
        ),
        StaffForm => object(
            "StaffForm",
            vec![field("isStaff", "bool", true, "Grant or revoke staff permission")],
            serde_json::json!({"isStaff": true}),
        ),
        OpenApiCreateTopicForm => object(
            "CreateTopicForm",
            vec![
                field("senderId", "string", false, "Owner; defaults to the caller"),
                field("members", "string[]", false, "Initial member user IDs"),
                field("name", "string", false, "Topic name"),
                field("icon", "string", false, "Topic icon URL"),
                field("multiple", "bool", false, "True creates a group; false creates a direct topic"),
                field("private", "bool", false, "Restrict discovery/joining"),
                field("knockNeedVerify", "bool", false, "Require admin approval for knocks"),
                field("ensureConversation", "bool", false, "Create member conversations immediately"),
                field("source", "string", false, "Creation/integration source"),
                field("admins", "string[]", false, "Admin user IDs"),
                field("webhooks", "string[]", false, "Topic webhook URLs"),
                field("extra", "object", false, "String-to-string topic metadata"),
            ],
            serde_json::json!({
                "senderId": "alice@example.com",
                "members": ["alice@example.com", "bob@example.com"],
                "name": "Release",
                "multiple": true,
                "ensureConversation": true,
                "source": "openapi"
            }),
        ),
        OpenApiUpdateTopicForm => object(
            "UpdateTopicForm",
            vec![
                field("name", "string", false, "New topic name"),
                field("icon", "string", false, "New topic icon URL"),
                field("kind", "string", false, "Topic kind"),
                field("source", "string", false, "Integration source"),
                field("admins", "string[]", false, "Replace admin list"),
                field("private", "bool", false, "Restrict discovery/joining"),
                field("knockNeedVerify", "bool", false, "Require approval for knocks"),
                field("notice", "object", false, "{text, publisher, updatedAt}"),
                field("extra", "object", false, "Replace string-to-string metadata"),
            ],
            serde_json::json!({"name": "Release v2", "private": true}),
        ),
        OpenApiUpdateTopicExtraForm => object(
            "UpdateTopicExtraForm",
            vec![
                field("source", "string", false, "Integration source"),
                field(
                    "actions",
                    "Action[]",
                    true,
                    "Actions: {action:\"set\"|\"upsert\"|\"add\"|\"remove\", key, value?}",
                ),
            ],
            serde_json::json!({"source": "openapi", "actions": [{"action": "set", "key": "team", "value": "core"}]}),
        ),
        OpenApiUpdateTopicMemberForm => object(
            "UpdateTopicMemberForm",
            vec![
                field("name", "string", false, "Member display name in this topic"),
                field("source", "string", false, "Membership source"),
                field("extra", "object", false, "String-to-string member metadata"),
            ],
            serde_json::json!({"name": "Alice (PM)", "source": "openapi"}),
        ),
        OpenApiSilentTopicMembersForm => object(
            "SilentTopicMembersForm",
            vec![
                field("userIds", "string[]", true, "Members to silence/unmute"),
                field("duration", "string", false, "Go-style duration, empty clears"),
                field("adminId", "string", false, "Acting admin"),
                field("source", "string", false, "Integration source"),
            ],
            serde_json::json!({"userIds": ["bob@example.com"], "duration": "30m"}),
        ),
        OpenApiSilentTopicForm => object(
            "SilentTopicForm",
            vec![
                field("duration", "string", false, "Go-style duration, empty clears"),
                field("adminId", "string", false, "Acting admin"),
                field("source", "string", false, "Integration source"),
            ],
            serde_json::json!({"duration": "1h"}),
        ),
        OpenApiUpdateConversationForm => object(
            "UpdateConversationForm",
            vec![
                field("sticky", "bool", false, "Pin/unpin"),
                field("mute", "bool", false, "Mute/unmute"),
                field("remark", "string", false, "Owner-local remark"),
                field("source", "string", false, "Origin/integration source"),
                field("tags", "Tag[]", false, "Replace tags: [{id,type,label}]"),
                field("extra", "object", false, "Merge string-to-string keys; {} clears all"),
            ],
            serde_json::json!({
                "sticky": true,
                "mute": false,
                "remark": "Weekly sync",
                "source": "email",
                "tags": [{"id": "work", "type": "group", "label": "Work"}]
            }),
        ),
        ChatLogSyncForm => object(
            "ChatLogSyncForm",
            vec![
                field("lastSeq", "integer", false, "Return logs after this sequence"),
                field("limit", "integer", false, "Maximum logs to return"),
                field("topicId", "string", false, "Optional; path topic wins"),
            ],
            serde_json::json!({"lastSeq": 10, "limit": 50}),
        ),
        OpenApiImportTopicMessageForm => object(
            "ImportTopicMessageForm",
            vec![field(
                "messages",
                "ImportChatLog[]",
                true,
                "Each: {chatId?, senderId, content, source?, seq?, createdAt?}",
            )],
            serde_json::json!({
                "messages": [{
                    "chatId": "imported-1",
                    "senderId": "alice@example.com",
                    "content": {"type": "text", "text": "Imported"},
                    "seq": 1,
                    "createdAt": "2026-01-01T00:00:00Z"
                }]
            }),
        ),
        OpenApiSendTopicMessageForm => object(
            "SendTopicMessageForm",
            vec![
                field("senderId", "string", true, "Sender user ID"),
                field("ensure", "bool", false, "Create the topic when absent"),
                field("members", "string[]", false, "Members used when creating"),
                field("name", "string", false, "Topic name when creating"),
                field("icon", "string", false, "Topic icon when creating"),
                field("message", "ChatMessageForm", true, "Flattened message fields"),
                field("message.type", "string", false, "chat / image / file / etc."),
                field("message.chatId", "string", false, "Client-generated message ID"),
                field("message.message", "string", false, "Text convenience body"),
                field("message.content", "Content", false, "Full structured content"),
            ],
            serde_json::json!({
                "senderId": "alice@example.com",
                "ensure": true,
                "members": ["alice@example.com", "bob@example.com"],
                "name": "Release",
                "type": "chat",
                "chatId": "external-1",
                "message": "Release is ready"
            }),
        ),
        OpenApiSendTopicMessageWithFormatForm => object(
            "SendTopicMessageWithFormatForm",
            vec![
                field("senderId", "string", true, "Sender user ID"),
                field("format", "path", true, "Converter, e.g. rongcloud"),
                field("ensure", "bool", false, "Create the topic when absent"),
                field("message", "object", true, "Platform-format message"),
            ],
            serde_json::json!({
                "senderId": "alice@example.com",
                "message": {"objectName": "RC:TxtMsg", "content": "{\"content\":\"hello\"}"}
            }),
        ),
        OpenApiSendChatMessageForm => object(
            "SendChatMessageForm",
            vec![
                field("userIds", "string[]", true, "Recipients; maximum 500"),
                field("type", "string", false, "chat / image / file / etc."),
                field("chatId", "string", false, "Client-generated message ID"),
                field("message", "string", false, "Text convenience body"),
                field("content", "Content", false, "Full structured content"),
                field("source", "string", false, "Integration source"),
                field("createdAt", "string", false, "RFC 3339 client timestamp"),
            ],
            serde_json::json!({
                "userIds": ["bob@example.com"],
                "type": "chat",
                "chatId": "external-1",
                "message": "hello"
            }),
        ),
        OpenApiSendChatMessageWithFormatForm => object(
            "SendChatMessageWithFormatForm",
            vec![
                field("userIds", "string[]", true, "Recipients; maximum 500"),
                field("format", "path", true, "Converter, e.g. rongcloud"),
                field("message", "object", true, "Platform-format message"),
            ],
            serde_json::json!({
                "userIds": ["bob@example.com"],
                "message": {"objectName": "RC:TxtMsg", "content": "{\"content\":\"hello\"}"}
            }),
        ),
        ContactListForm => object(
            "ContactListForm",
            vec![
                field("offset", "integer", false, "Page offset"),
                field("limit", "integer", false, "Page size (1..1000)"),
                field("keyword", "string", false, "Match name, remark, ID or source"),
                field("source", "string", false, "Exact source filter"),
            ],
            serde_json::json!({"offset": 0, "limit": 50, "keyword": "bob", "source": "openapi"}),
        ),
        ContactUpdateForm => object(
            "ContactUpdateForm",
            vec![
                field("isContact", "bool", false, "Add/remove contact relationship"),
                field("isStar", "bool", false, "Star/unstar"),
                field("isBlocked", "bool", false, "Block/unblock"),
                field("remark", "string", false, "Owner-local remark"),
                field("source", "string", false, "Contact source"),
            ],
            serde_json::json!({"isContact": true, "isStar": true, "remark": "Support lead", "source": "email"}),
        ),
        ContactAddForm => object(
            "ContactAddForm",
            vec![field("reason", "string", false, "Reason sent with a contact request")],
            serde_json::json!({"reason": "Product integration"}),
        ),
        ContactSettingsUpdateForm => object(
            "ContactSettingsUpdateForm",
            vec![
                field("allowAddContact", "bool", false, "Allow others to add this user"),
                field("requireContactApproval", "bool", false, "Require approval before becoming contacts"),
            ],
            serde_json::json!({"allowAddContact": true, "requireContactApproval": false}),
        ),
        ContactRequestRespondForm => object(
            "ContactRequestRespondForm",
            vec![field("accept", "bool", true, "true accepts, false rejects")],
            serde_json::json!({"accept": true}),
        ),
        AttachmentUploadForm => object(
            "AttachmentUploadForm (multipart/form-data)",
            vec![
                field("file", "binary", true, "File bytes; filename is sanitized"),
                field("topicId", "string", false, "Associate with a topic; caller must be a member"),
                field("private", "bool", false, "Require authenticated topic access"),
                field("tags", "string", false, "Attachment tags"),
                field("remark", "string", false, "Attachment remark"),
            ],
            serde_json::json!({
                "file": "<binary>",
                "topicId": "topic_1",
                "private": true,
                "tags": "release,spec",
                "remark": "Review checklist"
            }),
        ),
        AttachmentUploadResponse => object(
            "AttachmentUploadResponse",
            vec![
                field("path", "string", true, "Relative storage path"),
                field("fileName", "string", true, "Sanitized display filename"),
                field("thumbnail", "string", false, "Generated thumbnail path"),
                field("ext", "string", false, "Lowercase extension including dot"),
                field("size", "integer", true, "Stored byte size"),
                field("external", "bool", true, "Whether the URL points outside local storage"),
                field("publicUrl", "string", true, "URL used in message attachment"),
            ],
            serde_json::json!({
                "path": "attachments/abc/spec.pdf",
                "fileName": "spec.pdf",
                "thumbnail": "",
                "ext": ".pdf",
                "size": 1048576,
                "external": false,
                "publicUrl": "/api/attachment/attachments/abc/spec.pdf"
            }),
        ),
        BotActionForm => object(
            "BotActionForm",
            vec![
                field("topicId", "string", true, "Topic containing the bot card"),
                field("messageId", "string", true, "Bot card message ID"),
                field("actionId", "string", true, "Card action ID"),
                field("value", "string", false, "Optional action value override"),
            ],
            serde_json::json!({
                "topicId": "topic_1",
                "messageId": "bot-card-1",
                "actionId": "approve",
                "value": "approved"
            }),
        ),
        BotActionResponse => object(
            "BotActionResponse",
            vec![
                field("ok", "bool", true, "Whether the action was accepted"),
                field("actionId", "string", true, "Executed action ID"),
                field("url", "string", false, "Present for URL actions"),
            ],
            serde_json::json!({"ok": true, "actionId": "approve"}),
        ),
        BotWebhookResponse => object(
            "BotWebhookResponse",
            vec![
                field("ok", "bool", true, "WeCom/Feishu-compatible success flag"),
                field("errcode", "integer", true, "0 on success"),
                field("errmsg", "string", true, "ok or error"),
                field("code", "integer", true, "0 on success"),
                field("msg", "string", true, "ok or error"),
                field("botId", "string", true, "Bot registration ID"),
                field("topicId", "string", true, "Target group topic"),
                field("chatId", "string", true, "Persisted bot message ID"),
                field("messageId", "string", true, "Same as chatId"),
                field("seq", "integer", true, "Message sequence"),
            ],
            serde_json::json!({
                "ok": true,
                "errcode": 0,
                "errmsg": "ok",
                "code": 0,
                "msg": "ok",
                "botId": "deploy",
                "topicId": "topic_1",
                "chatId": "bot-message-1",
                "messageId": "bot-message-1",
                "seq": 14
            }),
        ),
        TelemetryReportResponse => object(
            "TelemetryReportResponse",
            vec![
                field("ok", "bool", true, "Whether the report was stored"),
                field("id", "string", true, "Stored report ID"),
                field("reportId", "string", true, "Client report ID or generated ID"),
                field("receivedAt", "string", true, "RFC 3339 receive time"),
            ],
            serde_json::json!({
                "ok": true,
                "id": "report-id",
                "reportId": "client-report-id",
                "receivedAt": "2026-01-01T00:00:00Z"
            }),
        ),
    }
}

fn path_params(path: &str) -> Vec<OpenApiParamDoc> {
    let descriptions: &[(&str, &str)] = &[
        ("userid", "RestSend user ID"),
        ("senderid", "Sender RestSend user ID"),
        ("targetid", "Target RestSend user ID"),
        ("topicid", "Topic ID"),
        ("requestid", "Contact request ID"),
        ("cid", "Connected device ID"),
        ("token", "Bot webhook token"),
        ("format", "Third-party message converter name"),
    ];

    path.split('/')
        .filter_map(|part| part.strip_prefix(':'))
        .map(|name| {
            let (kind, desc) = descriptions
                .iter()
                .find(|(candidate, _)| *candidate == name)
                .map(|(_, desc)| ("string", *desc))
                .unwrap_or(("string", "Path parameter"));
            OpenApiParamDoc {
                name: name.to_string(),
                location: "path".to_string(),
                required: true,
                kind: kind.to_string(),
                desc: desc.to_string(),
            }
        })
        .collect()
}

fn map_domain_error(err: DomainError) -> ApiError {
    match err {
        DomainError::NotFound => ApiError::NotFound,
        DomainError::Validation(msg) => ApiError::bad_request(msg),
        DomainError::Conflict => ApiError::bad_request("resource already exists"),
        DomainError::Forbidden => ApiError::Unauthorized,
        DomainError::Storage(msg) => ApiError::internal(msg),
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn convert_message(
    format: &str,
    message: serde_json::Value,
) -> ApiResult<Option<OpenApiChatMessageForm>> {
    if format.eq_ignore_ascii_case("rongcloud") {
        return decode_rongcloud_message(message).map(Some);
    }
    Ok(None)
}

fn decode_rongcloud_message(message: serde_json::Value) -> ApiResult<OpenApiChatMessageForm> {
    let object_name = message
        .get("objectName")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::bad_request("invalid rongcloud message, objectName is empty"))?;

    let content_str = message
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    let mut content = crate::Content::default();
    let req_type: String;

    match object_name {
        "RCD:GroupNoticeMessage" => {
            let msg: RongCloudGroupNoticeMessage = serde_json::from_str(content_str)
                .map_err(|e| ApiError::bad_request(e.to_string()))?;
            req_type = "chat".to_string();
            content.text = msg.notice;
            content.mentions = vec![msg.user_id];
            content.content_type = match msg.r#type {
                0 => "topic.silent.member",
                1 => "topic.notice",
                2 | 3 => "topic.silent",
                _ => "text",
            }
            .to_string();
            if msg.r#type == 2 {
                content.duration = "forever".to_string();
            }
        }
        "RC:GrpNtf" => {
            let msg: RongCloudGroupNotify = serde_json::from_str(content_str)
                .map_err(|e| ApiError::bad_request(e.to_string()))?;
            req_type = "chat".to_string();
            content.text = msg.message;
            content.mentions = vec![msg.operator_user_id];
            content.content_type = match msg.operation.as_str() {
                "Add" => "topic.join",
                "Create" => "topic.create",
                _ => "text",
            }
            .to_string();
        }
        "RC:TxtMsg" => {
            let msg: RongCloudTextMessage = serde_json::from_str(content_str)
                .map_err(|e| ApiError::bad_request(e.to_string()))?;
            req_type = "chat".to_string();
            content.content_type = "text".to_string();
            content.text = msg.content;
            if !msg.user.id.is_empty() {
                content.mentions = vec![msg.user.id];
            }
        }
        _ => {
            if let Some(v) = object_name.strip_prefix("RCD:") {
                req_type = "chat".to_string();
                content.content_type = v.to_ascii_lowercase();
            } else {
                req_type = "system".to_string();
                content.content_type = object_name.to_string();
            }
            content.text = content_str.to_string();
        }
    }

    Ok(OpenApiChatMessageForm {
        r#type: req_type,
        chat_id: format!("chat-{}", uuid::Uuid::new_v4().simple()),
        content: Some(content),
        source: "openapi-rongcloud".to_string(),
        ..OpenApiChatMessageForm::default()
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RongCloudGroupNoticeMessage {
    user_id: String,
    notice: String,
    #[serde(default)]
    r#type: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RongCloudGroupNotify {
    operator_user_id: String,
    operation: String,
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RongCloudTextMessage {
    content: String,
    #[serde(default)]
    user: RongCloudMsgUser,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RongCloudMsgUser {
    #[serde(default)]
    id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct _Unused;
