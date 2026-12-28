//! Built-in telemetry collector and admin query/view API.
//!
//! `POST /api/telemetry/report` accepts gzip or plain JSON/text diagnostic
//! reports from RestSend Desktop (and compatible agents). Reports are stored in
//! `telemetry_reports`; admins can query and filter them by version, event,
//! environment, app, OS/arch and time range through `/admin/api/telemetry` and
//! `/admin/api/telemetry/versions`.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;
use chrono::Utc;
use flate2::read::GzDecoder;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, FromQueryResult, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::access_log::ClientIp;
use crate::api::auth_ctx::AuthCtx;
use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::entity::telemetry_report;

const MAX_WIRE_BYTES: usize = 512 * 1024;
const MAX_INFLATED_BYTES: usize = 512 * 1024;
const MAX_RAW_TEXT_CHARS: usize = 64 * 1024;
const MAX_DETAIL_BYTES: usize = 64 * 1024;
const MAX_LIST_LIMIT: u64 = 200;

#[derive(Debug, Deserialize, Default)]
pub struct TelemetryFilterQuery {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default, alias = "env")]
    pub environment: Option<String>,
    #[serde(default)]
    pub oem: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub limit: Option<u64>,
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn query_value(query: &HashMap<String, String>, key: &str) -> Option<String> {
    query
        .get(key)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn json_str(value: Option<&Value>, keys: &[&str]) -> Option<String> {
    let value = value?;
    for key in keys {
        if let Some(s) = value.get(*key).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn json_ts(value: Option<&Value>, fallback: Option<i64>) -> i64 {
    if let Some(value) = value {
        match value {
            Value::Number(n) => {
                if let Some(v) = n.as_i64() {
                    return v;
                }
                if let Some(v) = n.as_f64() {
                    return v.round() as i64;
                }
            }
            Value::String(s) => {
                let trimmed = s.trim();
                if let Ok(v) = trimmed.parse::<i64>() {
                    return v;
                }
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
                    return dt.timestamp();
                }
            }
            _ => {}
        }
    }
    fallback.unwrap_or_else(|| Utc::now().timestamp())
}

fn inflate_body(raw: &[u8], content_type: &str) -> Result<Vec<u8>, String> {
    if raw.len() > MAX_WIRE_BYTES {
        return Err("telemetry body is too large".into());
    }
    let is_gzip =
        content_type.to_ascii_lowercase().contains("gzip") || raw.starts_with(&[0x1f, 0x8b]);
    if !is_gzip {
        return Ok(raw.to_vec());
    }
    let decoder = GzDecoder::new(raw);
    let mut out = Vec::new();
    decoder
        .take((MAX_INFLATED_BYTES + 1) as u64)
        .read_to_end(&mut out)
        .map_err(|_| "invalid gzip telemetry body".to_string())?;
    if out.len() > MAX_INFLATED_BYTES {
        return Err("inflated telemetry body is too large".into());
    }
    Ok(out)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn filtered_query(
    filters: &TelemetryFilterQuery,
    include_version: bool,
) -> sea_orm::Select<telemetry_report::Entity> {
    let mut query = telemetry_report::Entity::find();
    let clean = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    if include_version {
        if let Some(version) = clean(&filters.version) {
            query = query.filter(telemetry_report::Column::Version.eq(version));
        }
    }
    if let Some(event) = clean(&filters.event) {
        query = query.filter(telemetry_report::Column::Event.eq(event));
    }
    if let Some(environment) = clean(&filters.environment) {
        query = query.filter(telemetry_report::Column::Environment.eq(environment));
    }
    if let Some(oem) = clean(&filters.oem) {
        query = query.filter(telemetry_report::Column::Oem.eq(oem));
    }
    if let Some(app) = clean(&filters.app) {
        query = query.filter(telemetry_report::Column::App.eq(app));
    }
    if let Some(os) = clean(&filters.os) {
        query = query.filter(telemetry_report::Column::Os.eq(os));
    }
    if let Some(arch) = clean(&filters.arch) {
        query = query.filter(telemetry_report::Column::Arch.eq(arch));
    }
    if let Some(keyword) = clean(&filters.keyword) {
        query = query.filter(
            sea_orm::Condition::any()
                .add(telemetry_report::Column::DetailJson.contains(keyword.clone()))
                .add(telemetry_report::Column::RawText.contains(keyword.clone()))
                .add(telemetry_report::Column::ReportId.contains(keyword.clone()))
                .add(telemetry_report::Column::Event.contains(keyword)),
        );
    }
    if let Some(from) = filters.from {
        query = query.filter(telemetry_report::Column::Ts.gte(from));
    }
    if let Some(to) = filters.to {
        query = query.filter(telemetry_report::Column::Ts.lte(to));
    }
    query
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryReportView {
    pub id: String,
    pub report_id: String,
    pub app: String,
    pub event: String,
    pub version: String,
    pub build_date: String,
    pub build_time: String,
    pub git_commit: String,
    pub os: String,
    pub arch: String,
    pub environment: String,
    pub oem: String,
    pub ts: i64,
    pub received_at: String,
    pub remote_ip: String,
    pub detail: Value,
    pub raw_text: String,
}

impl From<telemetry_report::Model> for TelemetryReportView {
    fn from(row: telemetry_report::Model) -> Self {
        let detail = serde_json::from_str(&row.detail_json).unwrap_or(Value::Null);
        Self {
            id: row.id,
            report_id: row.report_id,
            app: row.app,
            event: row.event,
            version: row.version,
            build_date: row.build_date,
            build_time: row.build_time,
            git_commit: row.git_commit,
            os: row.os,
            arch: row.arch,
            environment: row.environment,
            oem: row.oem,
            ts: row.ts,
            received_at: row.received_at,
            remote_ip: row.remote_ip,
            detail,
            raw_text: row.raw_text,
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryVersionSummary {
    pub version: String,
    pub count: u64,
    pub first_ts: i64,
    pub last_ts: i64,
}

#[derive(FromQueryResult)]
struct VersionRow {
    version: String,
    ts: i64,
}

async fn version_summaries(
    state: &AppState,
    filters: &TelemetryFilterQuery,
) -> ApiResult<Vec<TelemetryVersionSummary>> {
    let rows = filtered_query(filters, false)
        .select_only()
        .column(telemetry_report::Column::Version)
        .column(telemetry_report::Column::Ts)
        .into_model::<VersionRow>()
        .all(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut grouped: BTreeMap<String, TelemetryVersionSummary> = BTreeMap::new();
    for row in rows {
        let version = if row.version.trim().is_empty() {
            "unknown".to_string()
        } else {
            row.version
        };
        grouped
            .entry(version.clone())
            .and_modify(|entry| {
                entry.count += 1;
                entry.first_ts = entry.first_ts.min(row.ts);
                entry.last_ts = entry.last_ts.max(row.ts);
            })
            .or_insert(TelemetryVersionSummary {
                version,
                count: 1,
                first_ts: row.ts,
                last_ts: row.ts,
            });
    }
    let mut items: Vec<TelemetryVersionSummary> = grouped.into_values().collect();
    items.sort_by(|a, b| {
        b.last_ts
            .cmp(&a.last_ts)
            .then_with(|| a.version.cmp(&b.version))
    });
    Ok(items)
}

/// Public telemetry collector: `POST /api/telemetry/report`.
///
/// Accepts gzip (`Content-Type: application/gzip`) or plain JSON body in the
/// RestSend Desktop envelope:
/// `{context:{version,build_date,...}, event, ts, detail}`. Missing metadata
/// falls back to `X-Restsend-*` headers and query parameters. Non-JSON text
/// reports (for example legacy agent logs) are stored as raw text with event
/// metadata from headers/query.
pub async fn report(
    State(state): State<AppState>,
    ClientIp(client_ip): ClientIp,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    if !state
        .http_limiter
        .allow(&format!("telemetry:{client_ip}"), 100)
    {
        return Err(ApiError::too_many_requests());
    }
    let content_type = header(&headers, "content-type").unwrap_or_default();
    let inflated = inflate_body(&body, &content_type).map_err(ApiError::bad_request)?;
    if inflated.is_empty() {
        return Err(ApiError::bad_request("telemetry body is empty"));
    }
    let parsed_json: Option<Value> = serde_json::from_slice(&inflated).ok();
    let envelope = parsed_json.as_ref().filter(|value| value.is_object());
    let context = envelope.and_then(|v| v.get("context"));
    let event = envelope
        .and_then(|v| json_str(Some(v), &["event"]))
        .or_else(|| header(&headers, "x-restsend-log-event"))
        .or_else(|| query_value(&query, "event"))
        .unwrap_or_else(|| "unknown".to_string());
    let app = json_str(context, &["app"])
        .or_else(|| header(&headers, "x-restsend-app"))
        .or_else(|| query_value(&query, "app"))
        .unwrap_or_else(|| "restsend".to_string());
    let version = json_str(context, &["version"])
        .or_else(|| header(&headers, "x-restsend-version"))
        .or_else(|| query_value(&query, "version"))
        .unwrap_or_else(|| "unknown".to_string());
    let build_date = json_str(context, &["build_date", "buildDate"])
        .or_else(|| header(&headers, "x-restsend-build"))
        .or_else(|| query_value(&query, "build"))
        .unwrap_or_default();
    let build_time = json_str(context, &["build_time", "buildTime"])
        .or_else(|| header(&headers, "x-restsend-build-time"))
        .or_else(|| query_value(&query, "build_time"))
        .unwrap_or_default();
    let git_commit = json_str(context, &["git_commit", "gitCommit"])
        .or_else(|| header(&headers, "x-restsend-git-commit"))
        .or_else(|| query_value(&query, "git_commit"))
        .unwrap_or_default();
    let os = json_str(context, &["os"])
        .or_else(|| header(&headers, "x-restsend-os"))
        .or_else(|| query_value(&query, "os"))
        .unwrap_or_default();
    let arch = json_str(context, &["arch"])
        .or_else(|| header(&headers, "x-restsend-arch"))
        .or_else(|| query_value(&query, "arch"))
        .unwrap_or_default();
    let environment = json_str(context, &["environment", "env"])
        .or_else(|| header(&headers, "x-restsend-env"))
        .or_else(|| query_value(&query, "env"))
        .or_else(|| query_value(&query, "environment"))
        .unwrap_or_default();
    let oem = json_str(context, &["oem"])
        .or_else(|| header(&headers, "x-restsend-oem"))
        .or_else(|| query_value(&query, "oem"))
        .unwrap_or_default();
    let report_id = header(&headers, "x-restsend-report-id")
        .or_else(|| query_value(&query, "report_id"))
        .or_else(|| envelope.and_then(|v| json_str(Some(v), &["report_id", "reportId"])))
        .unwrap_or_default();
    let fallback_ts = query_value(&query, "ts").and_then(|v| v.parse::<i64>().ok());
    let ts = envelope
        .and_then(|v| v.get("ts"))
        .map(|value| json_ts(Some(value), fallback_ts))
        .unwrap_or_else(|| json_ts(None, fallback_ts));
    let detail_json = envelope
        .and_then(|v| v.get("detail"))
        .map(|detail| truncate_chars(&detail.to_string(), MAX_DETAIL_BYTES))
        .filter(|detail| !detail.is_empty())
        .unwrap_or_else(|| "{}".to_string());
    let raw_text = if envelope.is_some() {
        String::new()
    } else {
        truncate_chars(&String::from_utf8_lossy(&inflated), MAX_RAW_TEXT_CHARS)
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let received_at = Utc::now().to_rfc3339();
    let active = telemetry_report::ActiveModel {
        id: Set(id.clone()),
        report_id: Set(report_id.clone()),
        app: Set(app.clone()),
        event: Set(event.clone()),
        version: Set(version.clone()),
        build_date: Set(build_date),
        build_time: Set(build_time),
        git_commit: Set(git_commit),
        os: Set(os),
        arch: Set(arch),
        environment: Set(environment),
        oem: Set(oem),
        ts: Set(ts),
        received_at: Set(received_at.clone()),
        remote_ip: Set(client_ip),
        detail_json: Set(detail_json),
        raw_text: Set(raw_text),
    };
    active
        .insert(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(
        id = %id,
        app = %app,
        event = %event,
        version = %version,
        ts,
        "telemetry report stored"
    );
    Ok(Json(json!({
        "ok": true,
        "id": id,
        "reportId": if report_id.is_empty() { id } else { report_id },
        "receivedAt": received_at,
    })))
}

/// Admin list: `GET /admin/api/telemetry` with filters `version`, `event`,
/// `environment`/`env`, `oem`, `app`, `os`, `arch`, `keyword`, `from`, `to`,
/// `offset`, `limit`. Returns matching items plus per-version summaries.
pub async fn admin_list(
    State(state): State<AppState>,
    auth: AuthCtx,
    Query(filters): Query<TelemetryFilterQuery>,
) -> ApiResult<Json<Value>> {
    auth.ensure_staff()?;
    let offset = filters.offset.unwrap_or(0);
    let limit = filters.limit.unwrap_or(50).clamp(1, MAX_LIST_LIMIT);
    let query = filtered_query(&filters, true);
    let total = query
        .clone()
        .count(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let rows = query
        .order_by_desc(telemetry_report::Column::Ts)
        .order_by_desc(telemetry_report::Column::ReceivedAt)
        .offset(offset)
        .limit(limit)
        .all(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<TelemetryReportView> = rows.into_iter().map(TelemetryReportView::from).collect();
    let versions = version_summaries(&state, &filters).await?;
    Ok(Json(json!({
        "items": items,
        "total": total,
        "offset": offset,
        "limit": limit,
        "versions": versions,
    })))
}

/// Admin version summary: `GET /admin/api/telemetry/versions`.
pub async fn admin_versions(
    State(state): State<AppState>,
    auth: AuthCtx,
    Query(filters): Query<TelemetryFilterQuery>,
) -> ApiResult<Json<Value>> {
    auth.ensure_staff()?;
    let versions = version_summaries(&state, &filters).await?;
    let total: u64 = versions.iter().map(|v| v.count).sum();
    Ok(Json(json!({ "items": versions, "total": total })))
}

/// Admin clear: `DELETE /admin/api/telemetry` (optional `before` unix timestamp
/// via query; without it clears all telemetry reports).
pub async fn admin_clear(
    State(state): State<AppState>,
    auth: AuthCtx,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.ensure_staff()?;
    let result = if let Some(before) = query.get("before").and_then(|v| v.parse::<i64>().ok()) {
        telemetry_report::Entity::delete_many()
            .filter(telemetry_report::Column::Ts.lt(before))
            .exec(&state.db)
            .await
    } else {
        telemetry_report::Entity::delete_many()
            .exec(&state.db)
            .await
    }
    .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(admin = %auth.user_id, deleted = result.rows_affected, "telemetry reports cleared");
    Ok(Json(json!({ "ok": true, "deleted": result.rows_affected })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn inflates_gzip_and_rejects_bad_data() {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"{\"event\":\"test\"}").unwrap();
        let gz = encoder.finish().unwrap();
        assert_eq!(
            inflate_body(&gz, "application/gzip").unwrap(),
            b"{\"event\":\"test\"}"
        );
        assert!(inflate_body(&[1, 2, 3], "application/gzip").is_err());
        assert!(inflate_body(&[], "application/gzip").is_err());
    }

    #[test]
    fn truncates_utf8_safely() {
        let s = "你好世界";
        let out = truncate_chars(s, 7);
        assert!(std::str::from_utf8(out.as_bytes()).is_ok());
        assert_eq!(out, "你好");
    }
}
