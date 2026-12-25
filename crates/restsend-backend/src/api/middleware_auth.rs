use axum::extract::State;
use axum::http::{header, Request};
use axum::middleware::Next;
use axum::response::Response;

use crate::api::access_log::AccessLogUserId;
use crate::api::auth_ctx::{constant_time_eq, is_super_token, AuthToken, AuthUserId};
use crate::api::error::ApiError;
use crate::app::AppState;
use crate::services::parse_bearer_token;

pub async fn openapi_auth(
    State(state): State<AppState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let expected = state.config.openapi_token.as_deref();

    let header_token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_bearer_token)
        .map(str::to_string);

    let Some(expected) = expected else {
        // Keeping the Go-compatible "no token configured" mode, but only
        // super tokens are recognized as privileged. A normal user token is
        // not promoted to OpenAPI access.
        if let Some(token) = header_token {
            if is_super_token(&token) {
                req.extensions_mut().insert(AuthToken(token.clone()));
                set_log_user(&mut req, "openapi-super-token");
            } else if let Some(user_id) = staff_user_for_token(&state, &token).await {
                req.extensions_mut().insert(AuthToken(token));
                req.extensions_mut().insert(AuthUserId(user_id.clone()));
                set_log_user(&mut req, &user_id);
            }
        }
        return Ok(next.run(req).await);
    };

    let Some(token) = header_token else {
        tracing::warn!("openapi auth rejected: missing authorization header");
        return Err(ApiError::Unauthorized);
    };

    if constant_time_eq(token.as_bytes(), expected.as_bytes()) || is_super_token(&token) {
        req.extensions_mut().insert(AuthToken(token));
        set_log_user(&mut req, "openapi-super-token");
        return Ok(next.run(req).await);
    }

    // Staff accounts may use the admin console with their normal session token.
    // Non-staff user tokens remain rejected on the OpenAPI surface: these routes
    // can act as arbitrary users and are meant for trusted integrations.
    if let Some(user_id) = staff_user_for_token(&state, &token).await {
        req.extensions_mut().insert(AuthToken(token));
        req.extensions_mut().insert(AuthUserId(user_id.clone()));
        set_log_user(&mut req, &user_id);
        return Ok(next.run(req).await);
    }

    tracing::warn!("openapi auth rejected: invalid token");
    Err(ApiError::InvalidToken)
}

async fn staff_user_for_token(state: &AppState, token: &str) -> Option<String> {
    let user_id = state.auth_service.validate(token).await.ok().flatten()?;
    let user = state.user_service.get_by_user_id(&user_id).await.ok()?;
    user.is_staff.then_some(user_id)
}

fn set_log_user(req: &mut Request<axum::body::Body>, user_id: &str) {
    if let Some(slot) = req.extensions().get::<AccessLogUserId>() {
        if let Ok(mut guard) = slot.0.lock() {
            *guard = Some(user_id.to_string());
        }
    }
}

/// Admin APIs accept either the OpenAPI super token or a regular user token
/// whose account is a staff account. Handlers still call `ensure_admin`.
pub async fn admin_auth(
    State(state): State<AppState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_bearer_token)
        .map(str::to_string)
        .or_else(|| {
            req.headers()
                .get(header::COOKIE)
                .and_then(|v| v.to_str().ok())
                .and_then(|cookies| {
                    cookies.split(';').find_map(|pair| {
                        let pair = pair.trim();
                        pair.strip_prefix("token=").map(str::to_string)
                    })
                })
        })
        .ok_or(ApiError::Unauthorized)?;

    if is_super_token(&token)
        || state
            .config
            .openapi_token
            .as_ref()
            .is_some_and(|v| constant_time_eq(v.as_bytes(), token.as_bytes()))
    {
        req.extensions_mut().insert(AuthToken(token));
        set_log_user(&mut req, "openapi-super-token");
        return Ok(next.run(req).await);
    }

    let user_id = state
        .auth_service
        .validate(&token)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or(ApiError::InvalidToken)?;
    let user = state
        .user_service
        .get_by_user_id(&user_id)
        .await
        .map_err(|_| ApiError::Unauthorized)?;
    if !user.is_staff {
        return Err(ApiError::Unauthorized);
    }
    req.extensions_mut().insert(AuthToken(token));
    req.extensions_mut().insert(AuthUserId(user_id.clone()));
    set_log_user(&mut req, &user_id);
    Ok(next.run(req).await)
}

pub async fn user_auth(
    State(state): State<AppState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_bearer_token)
        .map(str::to_string)
        .or_else(|| {
            req.headers()
                .get(header::COOKIE)
                .and_then(|v| v.to_str().ok())
                .and_then(|cookies| {
                    cookies.split(';').find_map(|pair| {
                        let pair = pair.trim();
                        pair.strip_prefix("token=").map(str::to_string)
                    })
                })
        })
        .or_else(|| {
            // Browser WebSocket clients cannot set Authorization headers, so
            // `/connect` may receive `?token=`. Do not accept query-string
            // tokens on ordinary HTTP API routes: URLs leak via history,
            // logs, referrers and caches.
            if req.uri().path().ends_with("/connect") {
                req.uri().query().and_then(|q| {
                    q.split('&')
                        .find_map(|pair| pair.strip_prefix("token=").map(str::to_string))
                })
            } else {
                None
            }
        })
        .ok_or_else(|| {
            tracing::warn!("user auth rejected: missing authorization header or token cookie");
            ApiError::Unauthorized
        })?;
    let valid = state
        .auth_service
        .validate(&token)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let user_id = match valid {
        Some(user_id) => user_id,
        None => {
            // JWT fallback: when JWT_SECRET is configured, tokens issued by
            // an external HS256 issuer are accepted (Go JWTUserAuth).
            if let Some(secret) = state.config.jwt_secret.as_deref() {
                if let Some(claims) = crate::infra::jwt::verify_hs256(&token, secret) {
                    if let Some(uid) = claims.get(&state.config.jwt_user_id_field).and_then(|v| {
                        v.as_str()
                            .map(str::to_string)
                            .or_else(|| v.as_i64().map(|n| n.to_string()))
                    }) {
                        if !uid.is_empty() {
                            // External JWT identity must still map to an
                            // enabled local account (disabled/deleted users
                            // must not keep API access).
                            if let Ok(user) = state.user_service.get_by_user_id(&uid).await {
                                req.extensions_mut().insert(AuthToken(token));
                                req.extensions_mut().insert(AuthUserId(user.user_id));
                                set_log_user(&mut req, &uid);
                                return Ok(next.run(req).await);
                            }
                        }
                    }
                }
            }
            tracing::warn!("user auth rejected: invalid token");
            return Err(ApiError::InvalidToken);
        }
    };
    let user_for_log = user_id.clone();

    req.extensions_mut().insert(AuthToken(token));
    req.extensions_mut().insert(AuthUserId(user_id));
    set_log_user(&mut req, &user_for_log);
    Ok(next.run(req).await)
}
