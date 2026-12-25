//! Generic group bot/agent webhook framework.
//!
//! Similar in spirit to Feishu/WeCom group bots: an operator registers a bot
//! token mapped to a group topic (runtime config key `BOT_WEBHOOKS` or env),
//! then external systems POST text, markdown or interactive cards to
//! `POST /api/bot/webhook/{token}`. Card actions (approval / automation
//! operations) are handled by authenticated users through `POST /api/bot/action`
//! and optionally forwarded to the bot's `callback_url`.

use std::collections::HashSet;

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::auth_ctx::AuthCtx;
use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::entity::chat_log as chat_log_entity;
use crate::infra::event::{BackendEvent, ChatEvent};
use crate::openapi::OpenApiChatMessageForm;
use crate::services::config::BOT_WEBHOOKS;
use crate::{Content, Extra};

const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_MARKDOWN_BYTES: usize = 64 * 1024;
const MAX_TITLE_CHARS: usize = 256;
const MAX_ACTIONS: usize = 8;
const MAX_FIELDS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BotRegistration {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, alias = "topic_id")]
    topic_id: String,
    #[serde(
        default,
        alias = "webhook_token",
        alias = "webhookToken",
        alias = "key"
    )]
    token: String,
    #[serde(default)]
    avatar: String,
    #[serde(default, alias = "callback_url")]
    callback_url: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct BotEntry {
    pub id: String,
    pub name: String,
    pub sender_id: String,
    pub topic_id: String,
    pub token: String,
    pub avatar: String,
    pub callback_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BotCardField {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BotCardAction {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub style: String,
    #[serde(default, alias = "type")]
    pub action_type: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub confirm: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BotCard {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default, alias = "content")]
    pub markdown: String,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub fields: Vec<BotCardField>,
    #[serde(default)]
    pub actions: Vec<BotCardAction>,
    #[serde(default)]
    pub footer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedMessage {
    Text(String),
    Markdown(String),
    Card(BotCard),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotActionForm {
    #[serde(default, alias = "topic_id")]
    pub topic_id: String,
    #[serde(default, alias = "message_id")]
    pub message_id: String,
    #[serde(default, alias = "action_id")]
    pub action_id: String,
    #[serde(default)]
    pub value: Option<String>,
}

fn enabled(reg: &BotRegistration) -> bool {
    reg.enabled.unwrap_or(true)
}

fn normalize_bots(regs: Vec<BotRegistration>) -> Vec<BotEntry> {
    let mut out = Vec::new();
    let mut seen_tokens = HashSet::new();
    let mut seen_ids = HashSet::new();
    for (index, reg) in regs.into_iter().enumerate() {
        if !enabled(&reg) {
            continue;
        }
        let token = reg.token.trim().to_string();
        let topic_id = reg.topic_id.trim().to_string();
        if token.is_empty() || topic_id.is_empty() || !seen_tokens.insert(token.clone()) {
            continue;
        }
        let mut id = reg.id.trim().to_string();
        if id.is_empty() {
            let slug: String = reg
                .name
                .trim()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let slug = slug.trim_matches('-');
            id = if slug.is_empty() {
                format!("bot-{}", index + 1)
            } else {
                slug.to_string()
            };
        }
        if !seen_ids.insert(id.clone()) {
            let base = id.clone();
            let mut n = 2;
            while !seen_ids.insert(format!("{base}-{n}")) {
                n += 1;
            }
            id = format!("{base}-{n}");
        }
        let name = {
            let trimmed = reg.name.trim();
            if trimmed.is_empty() {
                id.clone()
            } else {
                trimmed.to_string()
            }
        };
        let sender_id = if id.starts_with("bot:") {
            id.clone()
        } else {
            format!("bot:{id}")
        };
        out.push(BotEntry {
            id,
            name,
            sender_id,
            topic_id,
            token,
            avatar: reg.avatar.trim().to_string(),
            callback_url: reg
                .callback_url
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
        });
    }
    out
}

/// Parse `BOT_WEBHOOKS`: accepts an array of registrations, `{ "bots": [...] }`
/// or a map `{ "<token>": { ... } }`.
pub fn parse_bots(raw: &str) -> Vec<BotEntry> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    if let Some(items) = value.get("bots").and_then(|v| v.as_array()) {
        let regs: Vec<BotRegistration> = items
            .iter()
            .filter_map(|item| serde_json::from_value(item.clone()).ok())
            .collect();
        return normalize_bots(regs);
    }
    if let Some(items) = value.as_array() {
        let regs: Vec<BotRegistration> = items
            .iter()
            .filter_map(|item| serde_json::from_value(item.clone()).ok())
            .collect();
        return normalize_bots(regs);
    }
    if let Some(map) = value.as_object() {
        let mut regs = Vec::new();
        for (token, item) in map {
            if let Some(mut reg) = serde_json::from_value::<BotRegistration>(item.clone()).ok() {
                if reg.token.trim().is_empty() {
                    reg.token = token.clone();
                }
                regs.push(reg);
            }
        }
        return normalize_bots(regs);
    }
    Vec::new()
}

async fn load_bots(state: &AppState) -> Vec<BotEntry> {
    let raw = state
        .config_service
        .get(BOT_WEBHOOKS)
        .await
        .unwrap_or_default();
    let raw = if raw.trim().is_empty() {
        std::env::var("BOT_WEBHOOKS").unwrap_or_default()
    } else {
        raw
    };
    parse_bots(&raw)
}

fn string_field(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn field_or_content(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(v) = value.get(*key) else {
            continue;
        };
        if let Some(s) = string_field(v) {
            return Some(s);
        }
        if let Some(obj) = v.as_object() {
            for inner in ["content", "text", "markdown", "value", "message"] {
                if let Some(s) = obj.get(inner).and_then(string_field) {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn valid_http_url(raw: &str) -> bool {
    reqwest::Url::parse(raw)
        .map(|url| matches!(url.scheme(), "https" | "http") && url.host_str().is_some())
        .unwrap_or(false)
}

fn parse_card(value: &Value) -> Result<BotCard, String> {
    let source = value
        .get("card")
        .or_else(|| value.get("template_card"))
        .or_else(|| {
            value
                .get("content")
                .filter(|v| v.is_object() && v.get("title").is_some())
        })
        .unwrap_or(value);
    let raw: BotCard =
        serde_json::from_value(source.clone()).map_err(|e| format!("invalid card JSON: {e}"))?;
    let title = raw
        .title
        .trim()
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect::<String>();
    let markdown = raw.markdown.trim().to_string();
    if title.is_empty() && markdown.is_empty() {
        return Err("card must include a title or markdown".into());
    }
    if markdown.len() > MAX_MARKDOWN_BYTES {
        return Err("card markdown is too long".into());
    }
    let template = match raw.template.trim().to_ascii_lowercase().as_str() {
        "blue" | "info" => "blue",
        "green" | "success" => "green",
        "orange" | "warning" => "orange",
        "red" | "danger" | "error" => "red",
        "turquoise" | "teal" => "teal",
        _ => "neutral",
    }
    .to_string();
    let mut fields = Vec::new();
    for field in raw.fields.into_iter().take(MAX_FIELDS) {
        let label = field.label.trim().to_string();
        let value = field.value.trim().to_string();
        if label.is_empty() && value.is_empty() {
            continue;
        }
        fields.push(BotCardField { label, value });
    }
    let mut actions = Vec::new();
    let mut seen_ids = HashSet::new();
    for (index, mut action) in raw.actions.into_iter().take(MAX_ACTIONS).enumerate() {
        let mut id = action.id.trim().to_string();
        if id.is_empty() {
            id = format!("action-{}", index + 1);
        }
        id = id.chars().take(64).collect();
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate action id: {id}"));
        }
        let label = action.label.trim().to_string();
        if label.is_empty() {
            return Err(format!("action '{id}' is missing a label"));
        }
        let url = action.url.trim().to_string();
        if !url.is_empty() && !valid_http_url(&url) {
            return Err(format!("action '{id}' has an invalid URL"));
        }
        let mut action_type = action.action_type.trim().to_ascii_lowercase();
        if action_type.is_empty() {
            action_type = if url.is_empty() {
                "callback".into()
            } else {
                "url".into()
            };
        }
        let style = match action.style.trim().to_ascii_lowercase().as_str() {
            "primary" | "blue" => "primary",
            "danger" | "red" => "danger",
            "success" | "green" => "success",
            "warning" | "orange" => "warning",
            _ => "default",
        }
        .to_string();
        action.id = id;
        action.label = label.chars().take(80).collect();
        action.style = style;
        action.action_type = action_type;
        action.url = url;
        action.confirm = action
            .confirm
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|v| v.chars().take(500).collect());
        actions.push(action);
    }
    Ok(BotCard {
        title,
        subtitle: raw.subtitle.trim().chars().take(512).collect(),
        markdown,
        template,
        fields,
        actions,
        footer: raw.footer.trim().chars().take(512).collect(),
    })
}

fn parse_payload(payload: &Value) -> Result<ParsedMessage, String> {
    if !payload.is_object() {
        return Err("webhook body must be a JSON object".into());
    }
    let msg_type = ["msgtype", "msg_type", "type"]
        .iter()
        .find_map(|key| payload.get(*key).and_then(string_field))
        .unwrap_or_default()
        .to_ascii_lowercase();
    match msg_type.as_str() {
        "text" | "chat" | "plain" => {
            let text = field_or_content(payload, &["text", "content", "message"])
                .ok_or_else(|| "text message requires text/content".to_string())?;
            if text.len() > MAX_TEXT_BYTES {
                return Err("message text is too long".into());
            }
            Ok(ParsedMessage::Text(text))
        }
        "markdown" | "md" | "post" => {
            let text = field_or_content(payload, &["markdown", "content", "text", "message"])
                .ok_or_else(|| "markdown message requires markdown/content".to_string())?;
            if text.len() > MAX_MARKDOWN_BYTES {
                return Err("markdown message is too long".into());
            }
            Ok(ParsedMessage::Markdown(text))
        }
        "interactive" | "card" | "template_card" | "templatecard" | "agent_card" | "agentcard"
        | "agent" | "approval" | "action_card" => {
            let card = parse_card(payload)?;
            Ok(ParsedMessage::Card(card))
        }
        "" => {
            if payload.get("card").is_some() || payload.get("template_card").is_some() {
                return Ok(ParsedMessage::Card(parse_card(payload)?));
            }
            if let Some(text) = payload
                .get("markdown")
                .and_then(|v| string_field(v).or_else(|| field_or_content(payload, &["markdown"])))
            {
                if text.len() > MAX_MARKDOWN_BYTES {
                    return Err("markdown message is too long".into());
                }
                return Ok(ParsedMessage::Markdown(text));
            }
            if payload.get("title").is_some()
                || payload.get("actions").is_some()
                || payload.get("fields").is_some()
            {
                return Ok(ParsedMessage::Card(parse_card(payload)?));
            }
            if let Some(text) = field_or_content(payload, &["text", "content", "message"]) {
                if text.len() > MAX_TEXT_BYTES {
                    return Err("message text is too long".into());
                }
                return Ok(ParsedMessage::Text(text));
            }
            Err("unsupported webhook message payload".into())
        }
        other => Err(format!("unsupported message type: {other}")),
    }
}

fn bot_extra(bot: &BotEntry) -> Extra {
    let mut extra = Extra::new();
    extra.insert("rs.bot.id".into(), bot.id.clone());
    extra.insert("rs.bot.name".into(), bot.name.clone());
    if !bot.avatar.is_empty() {
        extra.insert("rs.bot.avatar".into(), bot.avatar.clone());
    }
    extra
}

fn build_content(bot: &BotEntry, parsed: ParsedMessage) -> Result<(Content, String), String> {
    match parsed {
        ParsedMessage::Text(text) => {
            let mut extra = bot_extra(bot);
            extra.insert("rs.bot.format".into(), "text".into());
            Ok((
                Content {
                    content_type: "text".into(),
                    text: text.clone(),
                    extra: Some(extra),
                    ..Content::default()
                },
                text,
            ))
        }
        ParsedMessage::Markdown(markdown) => {
            let mut extra = bot_extra(bot);
            extra.insert("rs.bot.format".into(), "markdown".into());
            let summary = markdown
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>();
            Ok((
                Content {
                    content_type: "markdown".into(),
                    text: markdown,
                    extra: Some(extra),
                    ..Content::default()
                },
                summary,
            ))
        }
        ParsedMessage::Card(card) => {
            let mut extra = bot_extra(bot);
            extra.insert("rs.bot.format".into(), "card".into());
            extra.insert(
                "rs.bot.card".into(),
                serde_json::to_string(&card).map_err(|e| e.to_string())?,
            );
            let summary = if card.title.is_empty() {
                card.markdown
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("Bot card")
                    .chars()
                    .take(160)
                    .collect()
            } else {
                card.title.clone()
            };
            Ok((
                Content {
                    content_type: "bot.card".into(),
                    text: summary.clone(),
                    extra: Some(extra),
                    ..Content::default()
                },
                summary,
            ))
        }
    }
}

fn map_domain_error(err: crate::services::DomainError) -> ApiError {
    match err {
        crate::services::DomainError::NotFound => ApiError::NotFound,
        crate::services::DomainError::Validation(msg) => ApiError::bad_request(msg),
        crate::services::DomainError::Conflict => ApiError::bad_request("resource already exists"),
        crate::services::DomainError::Forbidden => ApiError::Unauthorized,
        crate::services::DomainError::Storage(msg) => ApiError::internal(msg),
    }
}

async fn send_bot_message(
    state: &AppState,
    bot: &BotEntry,
    topic_id: &str,
    content: Content,
) -> ApiResult<crate::OpenApiSendMessageResponse> {
    let now = Utc::now().to_rfc3339();
    let summary = if content.text.is_empty() {
        "Bot message".to_string()
    } else {
        content.text.clone()
    };
    let form = OpenApiChatMessageForm {
        r#type: "chat".into(),
        topic_id: topic_id.to_string(),
        content: Some(content.clone()),
        message: summary,
        source: "bot".into(),
        created_at: Some(now.clone()),
        ..OpenApiChatMessageForm::default()
    };
    let resp = state
        .chat_service
        .send_to_topic(topic_id, &bot.sender_id, &form)
        .await
        .map_err(map_domain_error)?;
    crate::api::chat::broadcast_chat_message(state, &bot.sender_id, &form, &resp).await;
    crate::api::chat::update_topic_conversations(state, topic_id, &resp, &form).await;
    state.event_bus.publish(BackendEvent::Chat(ChatEvent {
        topic_id: topic_id.to_string(),
        sender_id: bot.sender_id.clone(),
        chat_id: resp.chat_id.clone(),
        seq: resp.seq,
        created_at: now,
        content: Some(content),
    }));
    Ok(resp)
}

/// Public group bot webhook: `POST /api/bot/webhook/{token}`.
///
/// Accepts WeCom/Feishu-style text/markdown payloads as well as generic
/// `card` / `agent_card` interactive action cards.
pub async fn incoming_webhook(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(payload): Json<Value>,
) -> ApiResult<Json<Value>> {
    let bots = load_bots(&state).await;
    let Some(bot) = bots.into_iter().find(|bot| bot.token == token) else {
        return Err(ApiError::Unauthorized);
    };
    let topic = state
        .topic_service
        .get_any_by_id(&bot.topic_id)
        .await
        .map_err(map_domain_error)?;
    if !topic.multiple {
        return Err(ApiError::bad_request(
            "bot webhook target must be a group topic",
        ));
    }
    if !topic.enabled {
        return Err(ApiError::Forbidden);
    }
    let parsed = parse_payload(&payload).map_err(ApiError::bad_request)?;
    let (content, _summary) = build_content(&bot, parsed).map_err(ApiError::bad_request)?;
    let resp = send_bot_message(&state, &bot, &bot.topic_id, content).await?;
    Ok(Json(json!({
        "ok": true,
        "errcode": 0,
        "errmsg": "ok",
        "code": 0,
        "msg": "ok",
        "botId": bot.id,
        "topicId": bot.topic_id,
        "chatId": resp.chat_id,
        "messageId": resp.chat_id,
        "seq": resp.seq,
    })))
}

/// Authenticated user action on a bot card (approval / automation operation).
pub async fn handle_action(
    State(state): State<AppState>,
    auth: AuthCtx,
    Json(form): Json<BotActionForm>,
) -> ApiResult<Json<Value>> {
    let topic_id = form.topic_id.trim();
    let message_id = form.message_id.trim();
    let action_id = form.action_id.trim();
    if topic_id.is_empty() || message_id.is_empty() || action_id.is_empty() {
        return Err(ApiError::bad_request(
            "topicId, messageId and actionId are required",
        ));
    }
    let topic = state
        .topic_service
        .get_any_by_id(topic_id)
        .await
        .map_err(map_domain_error)?;
    if topic.multiple {
        let members = state
            .topic_service
            .list_members(topic_id)
            .await
            .unwrap_or_default();
        if !members.iter().any(|member| member == auth.user_id())
            && topic.owner_id != auth.user_id()
        {
            return Err(ApiError::Forbidden);
        }
    } else if !topic_id.split(':').any(|part| part == auth.user_id()) {
        return Err(ApiError::Forbidden);
    }

    let row = chat_log_entity::Entity::find()
        .filter(chat_log_entity::Column::TopicId.eq(topic_id.to_string()))
        .filter(chat_log_entity::Column::Id.eq(message_id.to_string()))
        .one(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or(ApiError::NotFound)?;
    let mut content: Content =
        serde_json::from_str(&row.content_json).map_err(|_| ApiError::NotFound)?;
    if content.content_type != "bot.card" {
        return Err(ApiError::bad_request(
            "message is not an interactive bot card",
        ));
    }
    let extra = content.extra.clone().unwrap_or_default();
    if extra
        .get("rs.bot.action_result")
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Err(ApiError::bad_request("action has already been handled"));
    }
    let card: BotCard = extra
        .get("rs.bot.card")
        .and_then(|raw| serde_json::from_str(raw).ok())
        .ok_or_else(|| ApiError::bad_request("bot card metadata is missing"))?;
    let bot_id = extra
        .get("rs.bot.id")
        .map(String::as_str)
        .unwrap_or_default();
    let bots = load_bots(&state).await;
    let Some(bot) = bots.into_iter().find(|bot| bot.id == bot_id) else {
        return Err(ApiError::bad_request(
            "bot registration is no longer active",
        ));
    };
    let Some(action) = card.actions.iter().find(|action| action.id == action_id) else {
        return Err(ApiError::bad_request("unknown card action"));
    };
    if action.action_type == "url" && !action.url.is_empty() {
        return Ok(Json(json!({
            "ok": true,
            "actionId": action.id,
            "url": action.url,
        })));
    }
    let actor_id = auth.user_id().to_string();
    let actor_name = state
        .user_service
        .get_any_by_user_id(&actor_id)
        .await
        .ok()
        .map(|user| {
            if user.name.trim().is_empty() {
                user.user_id
            } else {
                user.name
            }
        })
        .unwrap_or_else(|| actor_id.clone());
    let value = form
        .value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&action.value)
        .to_string();
    let now = Utc::now().to_rfc3339();
    let result = json!({
        "actionId": action.id,
        "label": action.label,
        "value": value,
        "status": action.action_type,
        "userId": actor_id,
        "userName": actor_name,
        "at": now,
    });
    let mut updated_extra = extra;
    updated_extra.insert(
        "rs.bot.action_result".into(),
        serde_json::to_string(&result).map_err(|e| ApiError::internal(e.to_string()))?,
    );
    content.extra = Some(updated_extra);
    let mut active = row.into_active_model();
    active.content_json =
        Set(serde_json::to_string(&content).map_err(|e| ApiError::internal(e.to_string()))?);
    active
        .update(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;

    if let Some(callback_url) = bot.callback_url.clone() {
        let callback_payload = json!({
            "event": "bot.action",
            "botId": bot.id,
            "topicId": topic_id,
            "messageId": message_id,
            "actionId": action.id,
            "label": action.label,
            "value": value,
            "actionType": action.action_type,
            "user": {"id": actor_id, "name": actor_name},
            "ts": now,
        });
        let callback_state = state.clone();
        tokio::spawn(async move {
            if let Err(error) = callback_state
                .webhook_sender
                .send_json_trusted(&callback_url, &callback_payload)
                .await
            {
                tracing::warn!(%error, "bot action callback failed");
            }
        });
    }

    // Post a visible confirmation into the group so all members see the result.
    let title = if card.title.is_empty() {
        bot.name.clone()
    } else {
        card.title.clone()
    };
    let confirmation = format!(
        "**{}**\n\n{} — **{}**",
        title,
        action.label,
        if actor_name.trim().is_empty() {
            actor_id.as_str()
        } else {
            actor_name.as_str()
        }
    );
    let mut confirm_extra = bot_extra(&bot);
    confirm_extra.insert("rs.bot.format".into(), "markdown".into());
    confirm_extra.insert(
        "rs.bot.action_ref".into(),
        serde_json::to_string(&json!({
            "messageId": message_id,
            "actionId": action.id,
            "label": action.label,
            "userId": actor_id,
            "userName": actor_name,
            "at": now,
        }))
        .unwrap_or_default(),
    );
    let confirm_content = Content {
        content_type: "markdown".into(),
        text: confirmation,
        extra: Some(confirm_extra),
        ..Content::default()
    };
    let _ = send_bot_message(&state, &bot, topic_id, confirm_content).await;

    Ok(Json(json!({
        "ok": true,
        "actionId": action.id,
        "label": action.label,
        "value": result["value"],
        "messageId": message_id,
        "actor": actor_id,
        "actorName": actor_name,
        "ts": now,
    })))
}

/// Resolve stored bot card metadata for a chat log (helper used by tests or
/// future clients). Kept private-friendly: returns `None` for non-card rows.
pub fn parse_stored_card(content: &Content) -> Option<BotCard> {
    let extra = content.extra.as_ref()?;
    serde_json::from_str(extra.get("rs.bot.card")?).ok()
}

/// Produce a compact summary of configured bots without exposing tokens.
pub fn bot_summaries(bots: &[BotEntry]) -> Vec<Value> {
    bots.iter()
        .map(|bot| {
            json!({
                "id": bot.id,
                "name": bot.name,
                "topicId": bot.topic_id,
                "avatar": bot.avatar,
                "callbackConfigured": bot.callback_url.is_some(),
            })
        })
        .collect()
}

/// Expose registered bots (admin/diagnostics helpers can call this).
pub async fn list_registered_bots(state: &AppState) -> Vec<BotEntry> {
    load_bots(state).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bot_registrations_array_and_map() {
        let array = parse_bots(
            r#"[
              {"id":"deploy","name":"Deploy Bot","token":"t1","topic_id":"group:ops"},
              {"id":"noc","name":"NOC","token":"t2","topicId":"group:noc","enabled":false},
              {"id":"ci","name":"CI","token":"t3","topicId":"group:ci","callback_url":"https://bot.example/cb"}
            ]"#,
        );
        assert_eq!(array.len(), 2);
        assert_eq!(array[0].sender_id, "bot:deploy");
        assert_eq!(array[0].topic_id, "group:ops");
        assert_eq!(array[1].id, "ci");
        assert_eq!(
            array[1].callback_url.as_deref(),
            Some("https://bot.example/cb")
        );

        let map = parse_bots(r#"{"secret-key":{"name":"Ops","topicId":"group:ops"}}"#);
        assert_eq!(map.len(), 1);
        assert_eq!(map[0].token, "secret-key");
        assert_eq!(map[0].id, "ops");
        assert_eq!(map[0].sender_id, "bot:ops");
    }

    #[test]
    fn parses_wecom_text_markdown_and_feishu_text() {
        let text = parse_payload(&json!({"msgtype":"text","text":{"content":"hello"}})).unwrap();
        assert_eq!(text, ParsedMessage::Text("hello".into()));
        let markdown = parse_payload(&json!({
            "msgtype":"markdown",
            "markdown":{"content":"**Deploy** ready\n- item"}
        }))
        .unwrap();
        assert_eq!(
            markdown,
            ParsedMessage::Markdown("**Deploy** ready\n- item".into())
        );
        let feishu = parse_payload(&json!({
            "msg_type":"text",
            "content":{"text":"from feishu"}
        }))
        .unwrap();
        assert_eq!(feishu, ParsedMessage::Text("from feishu".into()));
    }

    #[test]
    fn parses_agent_card_payload_and_validates_actions() {
        let parsed = parse_payload(&json!({
            "msgtype": "agent_card",
            "card": {
                "title": "Deploy request",
                "subtitle": "production / api",
                "markdown": "**Service:** api\n\nRequested by CI",
                "template": "orange",
                "fields": [{"label":"Environment","value":"production"}],
                "actions": [
                    {"id":"approve","label":"Approve","style":"primary","type":"approval","value":"approved"},
                    {"id":"reject","label":"Reject","style":"danger","type":"approval","value":"rejected"},
                    {"id":"logs","label":"View logs","type":"url","url":"https://logs.example/run/1"}
                ],
                "footer": "Automation · deploy-bot"
            }
        }))
        .unwrap();
        let ParsedMessage::Card(card) = parsed else {
            panic!("expected card");
        };
        assert_eq!(card.title, "Deploy request");
        assert_eq!(card.template, "orange");
        assert_eq!(card.actions.len(), 3);
        assert_eq!(card.actions[0].action_type, "approval");
        assert_eq!(card.actions[2].url, "https://logs.example/run/1");

        let bad = parse_payload(&json!({
            "msgtype":"card",
            "card":{"title":"x","actions":[{"label":"Bad","url":"javascript:alert(1)"}]}
        }));
        assert!(bad.is_err());
        let no_actions = parse_payload(&json!({
            "msgtype":"card",
            "card":{"title":"x","actions":[{"id":"a","label":"A","type":"approval"}]}
        }))
        .unwrap();
        let ParsedMessage::Card(card) = no_actions else {
            panic!("expected card");
        };
        assert_eq!(card.actions[0].id, "a");
    }

    #[test]
    fn builds_stored_content_with_bot_identity_and_card_metadata() {
        let bot = BotEntry {
            id: "deploy".into(),
            name: "Deploy Bot".into(),
            sender_id: "bot:deploy".into(),
            topic_id: "group:ops".into(),
            token: "t".into(),
            avatar: "🤖".into(),
            callback_url: None,
        };
        let card = parse_payload(&json!({
            "msgtype":"card",
            "card":{"title":"Approve release","markdown":"**v1.2.3**","actions":[{"id":"ok","label":"Approve"}]}
        }))
        .unwrap();
        let (content, summary) = build_content(&bot, card).unwrap();
        assert_eq!(content.content_type, "bot.card");
        assert_eq!(summary, "Approve release");
        let extra = content.extra.as_ref().unwrap();
        assert_eq!(extra.get("rs.bot.id").map(String::as_str), Some("deploy"));
        assert_eq!(
            extra.get("rs.bot.name").map(String::as_str),
            Some("Deploy Bot")
        );
        let parsed = parse_stored_card(&content).unwrap();
        assert_eq!(parsed.title, "Approve release");
        assert_eq!(parsed.actions[0].id, "ok");
    }
}
