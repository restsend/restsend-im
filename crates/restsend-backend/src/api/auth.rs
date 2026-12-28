use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::extract::State;
use axum::http::{header, HeaderValue};
use axum::response::IntoResponse;
use axum::Json;
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use std::time::Instant;

use crate::api::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::entity::user;
use crate::infra::event::{BackendEvent, UserGuestCreateEvent};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRegisterForm {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub remember: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthLoginForm {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    #[serde(default, alias = "token")]
    pub auth_token: String,
    #[serde(default)]
    pub remember: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestLoginForm {
    #[serde(default)]
    pub guest_id: String,
    #[serde(default)]
    pub remember: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthLoginResponse {
    pub email: String,
    pub display_name: String,
    pub token: String,
    pub profile: AuthUserProfile,
    pub is_staff: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUserProfile {
    pub avatar: String,
    pub gender: String,
    pub city: String,
    pub region: String,
    pub country: String,
    pub private_extra: Option<std::collections::HashMap<String, String>>,
}

pub async fn register(
    State(state): State<AppState>,
    Json(form): Json<AuthRegisterForm>,
) -> ApiResult<axum::response::Response> {
    let st = Instant::now();
    validate_credentials(&form.email, &form.password)?;

    let created = state
        .user_service
        .register(
            &form.email,
            crate::OpenApiUserForm {
                display_name: form.email.clone(),
                ..crate::OpenApiUserForm::default()
            },
        )
        .await
        .map_err(map_user_error)?;

    let existing = user::Entity::find_by_id(form.email.clone())
        .one(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::internal("registered user missing"))?;
    let mut active = existing.into_active_model();
    active.password = Set(hash_password(&form.password));
    let saved = active
        .update(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;

    let token = state
        .auth_service
        .issue_token(&created.user_id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(
        user_id = %created.user_id,
        remember = form.remember,
        elapsed_ms = st.elapsed().as_millis() as u64,
        "auth register succeeded"
    );
    let resp = to_auth_login_response(saved.into(), token.clone());
    Ok(cookie_response(resp, &token, state.config.cookie_secure))
}

pub async fn login(
    State(state): State<AppState>,
    Json(form): Json<AuthLoginForm>,
) -> ApiResult<axum::response::Response> {
    let st = Instant::now();
    if !form.auth_token.is_empty() {
        let user_id = resolve_login_token_user(&state, &form.auth_token)
            .await?
            .ok_or_else(|| {
                tracing::warn!(
                    login_type = "token",
                    elapsed_ms = st.elapsed().as_millis() as u64,
                    "auth login rejected: invalid token"
                );
                ApiError::InvalidToken
            })?;
        let user = state
            .user_service
            .get_by_user_id(&user_id)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        tracing::info!(
            user_id = %user_id,
            login_type = "token",
            remember = form.remember,
            elapsed_ms = st.elapsed().as_millis() as u64,
            "auth login succeeded"
        );
        let resp = to_auth_login_response(user, form.auth_token.clone());
        return Ok(cookie_response(
            resp,
            &form.auth_token,
            state.config.cookie_secure,
        ));
    }

    validate_credentials(&form.email, &form.password)?;

    let model = user::Entity::find_by_id(form.email.clone())
        .one(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| {
            tracing::warn!(
                email = %form.email,
                login_type = "password",
                elapsed_ms = st.elapsed().as_millis() as u64,
                "auth login rejected: user not found"
            );
            ApiError::InvalidToken
        })?;
    if !verify_password(&model.password, &form.password) {
        tracing::warn!(
            email = %form.email,
            login_type = "password",
            elapsed_ms = st.elapsed().as_millis() as u64,
            "auth login rejected: invalid password"
        );
        return Err(ApiError::InvalidToken);
    }

    let user: crate::User = model.into();
    let token = state
        .auth_service
        .issue_token(&user.user_id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(
        user_id = %user.user_id,
        login_type = "password",
        remember = form.remember,
        elapsed_ms = st.elapsed().as_millis() as u64,
        "auth login succeeded"
    );
    let resp = to_auth_login_response(user, token.clone());
    Ok(cookie_response(resp, &token, state.config.cookie_secure))
}

/// Resolve a bearer credential supplied to `/auth/login`: either a native
/// RestSend auth token or an externally issued HS256 JWT (when `JWT_SECRET`
/// is configured, matching the regular `user_auth` middleware). This is what
/// lets standard OAuth/OIDC SSO return a JWT access token directly.
async fn resolve_login_token_user(state: &AppState, token: &str) -> ApiResult<Option<String>> {
    if let Some(user_id) = state
        .auth_service
        .validate(token)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        return Ok(Some(user_id));
    }
    if let Some(secret) = state.config.jwt_secret.as_deref() {
        if let Some(claims) = crate::infra::jwt::verify_hs256(token, secret) {
            if let Some(uid) = claims.get(&state.config.jwt_user_id_field).and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            }) {
                if !uid.is_empty() {
                    return Ok(Some(uid));
                }
            }
        }
    }
    Ok(None)
}

pub async fn logout(
    State(state): State<AppState>,
    auth: crate::api::auth_ctx::AuthCtx,
) -> ApiResult<axum::response::Response> {
    let st = Instant::now();
    let _ = state
        .auth_service
        .revoke_token(&auth.token)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(
        user_id = %auth.user_id,
        elapsed_ms = st.elapsed().as_millis() as u64,
        "auth logout succeeded"
    );
    let secure_flag = if state.config.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    let clear_cookie = format!("token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure_flag}");
    let mut resp = axum::response::Json(true).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&clear_cookie).unwrap(),
    );
    Ok(resp)
}

pub(crate) fn validate_guest_id(guest_id: &str) -> Result<(), ApiError> {
    if guest_id.trim().is_empty() {
        return Err(ApiError::bad_request("guestId is required"));
    }
    if guest_id.len() > 128 || guest_id.chars().any(char::is_control) {
        return Err(ApiError::bad_request("invalid guestId"));
    }
    Ok(())
}

/// A guest login may only reuse an existing *guest* account. Never issue a
/// token for a normal/staff account from an unauthenticated guest endpoint.
pub(crate) async fn load_guest_user(
    state: &AppState,
    guest_id: &str,
) -> ApiResult<Option<crate::User>> {
    validate_guest_id(guest_id)?;
    match state.user_service.get_any_by_user_id(guest_id).await {
        Ok(user) => {
            if user.is_staff || user.source != "guest" {
                tracing::warn!(
                    guest_id = %guest_id,
                    "guest login rejected: target is not a guest account"
                );
                return Err(ApiError::Forbidden);
            }
            Ok(Some(user))
        }
        Err(crate::services::DomainError::NotFound) => Ok(None),
        Err(err) => Err(ApiError::internal(err.to_string())),
    }
}

pub async fn guest_login(
    State(state): State<AppState>,
    crate::api::access_log::ClientIp(client_ip): crate::api::access_log::ClientIp,
    Json(form): Json<GuestLoginForm>,
) -> ApiResult<Json<AuthLoginResponse>> {
    let st = Instant::now();
    validate_guest_id(&form.guest_id)?;
    // ALLOW_GUEST_LOGIN runtime switch (Go Config table parity): empty or
    // truthy enables guest login; an explicit "0"/"false" disables it.
    match state
        .config_service
        .get(crate::services::config::ALLOW_GUEST_LOGIN)
        .await
    {
        Ok(raw) => {
            let disabled = matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            );
            if disabled {
                return Err(ApiError::Forbidden);
            }
        }
        Err(err) => return Err(ApiError::internal(err.to_string())),
    }
    if state.config.guest_ip_limit > 0
        && !state
            .http_limiter
            .allow(&format!("guest:{client_ip}"), state.config.guest_ip_limit)
    {
        return Err(ApiError::too_many_requests());
    }

    let existing = load_guest_user(&state, &form.guest_id).await?;
    let mut created_guest = false;
    let user = match existing {
        Some(user) => user,
        None => {
            created_guest = true;
            state
                .user_service
                .register(
                    &form.guest_id,
                    crate::OpenApiUserForm {
                        display_name: form.guest_id.clone(),
                        source: "guest".to_string(),
                        ..crate::OpenApiUserForm::default()
                    },
                )
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?
        }
    };

    if created_guest {
        state
            .event_bus
            .publish(BackendEvent::UserGuestCreate(UserGuestCreateEvent {
                user_id: user.user_id.clone(),
            }));
    }

    let token = state
        .auth_service
        .issue_token(&user.user_id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tracing::info!(
        user_id = %user.user_id,
        remember = form.remember,
        elapsed_ms = st.elapsed().as_millis() as u64,
        "auth guest login succeeded"
    );
    Ok(Json(to_auth_login_response(user, token)))
}

fn cookie_response(data: AuthLoginResponse, token: &str, secure: bool) -> axum::response::Response {
    let secure_flag = if secure { "; Secure" } else { "" };
    let cookie = format!(
        "token={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        token,
        30 * 24 * 3600,
        secure_flag
    );
    let mut resp = axum::response::Json(data).into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    resp
}

fn to_auth_login_response(user: crate::User, token: String) -> AuthLoginResponse {
    let crate::User {
        user_id,
        name,
        avatar,
        gender,
        city,
        country,
        is_staff,
        ..
    } = user;
    let display_name = if name.is_empty() {
        user_id.clone()
    } else {
        name
    };
    let profile_avatar = if avatar.is_empty() {
        format!("/avatar/{user_id}")
    } else {
        avatar
    };
    AuthLoginResponse {
        email: user_id,
        display_name,
        token,
        profile: AuthUserProfile {
            avatar: profile_avatar,
            gender,
            city,
            region: String::new(),
            country,
            private_extra: None,
        },
        is_staff,
    }
}

pub(crate) fn hash_password(password: &str) -> String {
    if password.is_empty() {
        return String::new();
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2 hash")
        .to_string()
}

pub(crate) fn verify_password(password_hash: &str, password: &str) -> bool {
    if password_hash.is_empty() {
        return password.is_empty();
    }
    if password_hash.starts_with("$argon2") {
        let Ok(parsed) = PasswordHash::new(password_hash) else {
            return false;
        };
        return Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
    }
    // Legacy unsalted/sha256+salt hashes are still verifiable so existing
    // accounts keep working; they are upgraded on the next password change.
    let Some(expected_hex) = password_hash.strip_prefix("sha256$") else {
        return false;
    };
    let salt = std::env::var("PASSWORD_SALT").unwrap_or_default();
    let expected = sha256_hex(&(salt + password));
    subtle_constant_time_eq(expected_hex.as_bytes(), expected.as_bytes())
}

/// Legacy hash format retained only for migration/backward compatibility.
#[allow(dead_code)]
pub(crate) fn hash_password_with_salt(password: &str, salt: &str) -> String {
    if password.is_empty() {
        return String::new();
    }
    let digest = sha256_hex(&(salt.to_string() + password));
    format!("sha256${digest}")
}

fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn subtle_constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn validate_credentials(email: &str, password: &str) -> Result<(), ApiError> {
    if email.trim().is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }
    if email.len() > 191 || email.chars().any(char::is_control) {
        return Err(ApiError::bad_request("invalid email"));
    }
    if password.is_empty() {
        return Err(ApiError::bad_request("empty password"));
    }
    if password.len() > 512 {
        return Err(ApiError::bad_request("password too long"));
    }
    Ok(())
}

fn map_user_error(err: crate::services::DomainError) -> ApiError {
    match err {
        crate::services::DomainError::Conflict => ApiError::bad_request("user already exists"),
        crate::services::DomainError::Validation(msg) => ApiError::bad_request(msg),
        _ => ApiError::internal(err.to_string()),
    }
}
