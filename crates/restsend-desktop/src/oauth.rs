//! Standard OAuth 2.0 Authorization Code + PKCE login for RestSend Desktop.
//!
//! The desktop opens the configured `authorize_url` in the system browser,
//! receives the redirect via the custom URL scheme (`restsend-im://oauth/callback`
//! by default), validates the one-time `state`, and exchanges the code at
//! `token_url`. The resulting access token is then validated by the RestSend
//! server through the normal `/auth/login` token endpoint.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::bootstrap::{Bootstrap, OAuthConfig};
use crate::build_info;

const PENDING_TTL_SECS: i64 = 600;
const REQUEST_TIMEOUT_SECS: u64 = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingOAuth {
    pub state: String,
    pub verifier: String,
    pub endpoint: String,
    pub redirect_uri: String,
    pub client_id: String,
    pub token_url: String,
    #[serde(default)]
    pub userinfo_url: Option<String>,
    #[serde(default = "default_true")]
    pub use_pkce: bool,
    pub created_at: i64,
    #[serde(default)]
    pub token_params: BTreeMap<String, String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct StartedLogin {
    pub authorize_url: String,
    pub pending: PendingOAuth,
}

#[derive(Debug, Clone)]
pub struct CallbackGrant {
    pub code: String,
    pub pending: PendingOAuth,
}

#[derive(Debug, Clone)]
pub struct ExchangeRequest {
    pub endpoint: String,
    pub token_url: String,
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
    pub client_id: String,
    pub use_pkce: bool,
    pub token_params: BTreeMap<String, String>,
    pub userinfo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenIdentity {
    pub access_token: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default, alias = "preferred_username", alias = "username")]
    username: Option<String>,
    #[serde(default, alias = "display_name")]
    name: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

pub fn pending_path() -> PathBuf {
    crate::platform::data_dir()
        .join("oauth")
        .join("pending.json")
}

fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

fn is_loopback(url: &reqwest::Url) -> bool {
    matches!(
        url.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("localhost") | Some("127.0.0.1") | Some("::1")
    )
}

fn validate_http_url(raw: &str, label: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| format!("invalid {label} URL"))?;
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_loopback(&url) => Ok(url),
        "http" => Err(format!("{label} URL must use https")),
        _ => Err(format!("{label} URL must use http(s)")),
    }
}

fn resolve_url(endpoint: &str, raw: &str, label: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(format!("{label} URL is not configured"));
    }
    let expanded = if let Some(rest) = raw.strip_prefix("{endpoint}") {
        format!("{}{}", endpoint.trim().trim_end_matches('/'), rest)
    } else if raw.starts_with("https://") || raw.starts_with("http://") {
        raw.to_string()
    } else if raw.starts_with('/') {
        format!("{}{}", endpoint.trim().trim_end_matches('/'), raw)
    } else {
        format!("{}/{}", endpoint.trim().trim_end_matches('/'), raw)
    };
    let url = validate_http_url(&expanded, label)?;
    Ok(url.to_string())
}

/// RFC 7636 S256 code challenge: base64url(SHA256(verifier)).
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn new_state() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn new_verifier() -> String {
    // 64 unreserved characters (two random UUIDs without hyphens).
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn query_pair(params: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some(existing) = params.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        existing.1 = value.to_string();
    } else {
        params.push((key.to_string(), value.to_string()));
    }
}

fn build_authorize_url(
    base: &str,
    cfg: &OAuthConfig,
    redirect_uri: &str,
    state: &str,
    verifier: Option<&str>,
) -> Result<String, String> {
    let mut url = validate_http_url(base, "authorization")?;
    // Existing deployment query parameters first; standard fields win on collision.
    let mut existing: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut params = cfg.authorization_params.clone();
    params.insert("response_type".into(), "code".into());
    params.insert("client_id".into(), cfg.client_id.trim().to_string());
    params.insert("redirect_uri".into(), redirect_uri.to_string());
    params.insert("state".into(), state.to_string());
    if !cfg.scopes.is_empty() {
        params.insert("scope".into(), cfg.scopes.join(" "));
    }
    if let Some(verifier) = verifier {
        params.insert("code_challenge".into(), pkce_challenge(verifier));
        params.insert("code_challenge_method".into(), "S256".into());
    }
    // Client identity helps portal/broker deployments; explicit params win.
    params
        .entry("client_name".into())
        .or_insert_with(|| crate::bootstrap::load().oem_name().to_string());
    params
        .entry("client_version".into())
        .or_insert_with(|| build_info::version().to_string());
    params
        .entry("client_platform".into())
        .or_insert_with(|| format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH));

    let mut merged: Vec<(String, String)> = Vec::new();
    for (k, v) in existing.drain(..) {
        query_pair(&mut merged, &k, &v);
    }
    let mut params: Vec<(String, String)> = params.into_iter().collect();
    params.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in params {
        query_pair(&mut merged, &k, &v);
    }
    url.query_pairs_mut()
        .clear()
        .extend_pairs(merged.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    Ok(url.to_string())
}

/// Resolve the effective OAuth config for an endpoint and create a pending
/// login flow (not yet persisted).
pub fn begin_login(boot: &Bootstrap, endpoint: &str) -> Result<StartedLogin, String> {
    let endpoint = endpoint.trim().trim_end_matches('/');
    if endpoint.is_empty() {
        return Err("server URL is required".into());
    }
    let cfg = boot
        .oauth_config()
        .ok_or_else(|| "SSO is not configured for this deployment".to_string())?;
    let authorize_template = cfg
        .authorize_url
        .as_deref()
        .ok_or_else(|| "OAuth authorize_url is not configured".to_string())?;
    let token_template = cfg
        .token_url
        .as_deref()
        .ok_or_else(|| "OAuth token_url is not configured".to_string())?;
    let authorize_url = resolve_url(endpoint, authorize_template, "authorization")?;
    let token_url = resolve_url(endpoint, token_template, "token")?;
    let userinfo_url = match cfg
        .userinfo_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(resolve_url(endpoint, raw, "userinfo")?),
        None => None,
    };
    let redirect_uri = cfg
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| boot.default_redirect_uri());
    let state = new_state();
    let verifier = new_verifier();
    let final_authorize = build_authorize_url(
        &authorize_url,
        &cfg,
        &redirect_uri,
        &state,
        cfg.use_pkce.then_some(verifier.as_str()),
    )?;
    let pending = PendingOAuth {
        state,
        verifier,
        endpoint: endpoint.to_string(),
        redirect_uri,
        client_id: cfg.client_id.trim().to_string(),
        token_url,
        userinfo_url,
        use_pkce: cfg.use_pkce,
        created_at: now_unix(),
        token_params: cfg.token_params,
    };
    Ok(StartedLogin {
        authorize_url: final_authorize,
        pending,
    })
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temp, path).map_err(|e| e.to_string())
}

pub fn save_pending(pending: &PendingOAuth) -> Result<(), String> {
    save_pending_at(&pending_path(), pending)
}

fn save_pending_at(path: &Path, pending: &PendingOAuth) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    let bytes = serde_json::to_vec_pretty(pending).map_err(|e| e.to_string())?;
    write_private(path, &bytes)
}

fn load_pending_at(path: &Path) -> Option<PendingOAuth> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Validate a redirect URL against the persisted flow. A matching `state`
/// consumes the flow (one-time use); a mismatched `state` does not destroy a
/// valid pending login.
pub fn take_callback(url: &str) -> Result<CallbackGrant, String> {
    validate_callback_at(&pending_path(), url)
}

fn validate_callback_at(path: &Path, url: &str) -> Result<CallbackGrant, String> {
    let pending = load_pending_at(path).ok_or_else(|| "no pending SSO login".to_string())?;
    let age = now_unix().saturating_sub(pending.created_at);
    if age < -60 || age > PENDING_TTL_SECS {
        let _ = fs::remove_file(path);
        return Err("SSO login request expired".into());
    }
    let parsed =
        reqwest::Url::parse(url.trim()).map_err(|_| "invalid SSO callback URL".to_string())?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    let mut error_description = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            "error_description" => error_description = Some(v.into_owned()),
            _ => {}
        }
    }
    let state = state.ok_or_else(|| "SSO callback is missing state".to_string())?;
    if state != pending.state {
        return Err("SSO callback state mismatch".into());
    }
    // Consume after state validation so retries/replays cannot reuse the flow.
    let _ = fs::remove_file(path);
    if let Some(error) = error {
        let detail = error_description
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(error);
        return Err(format!("SSO provider rejected login: {detail}"));
    }
    let code = code
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| "SSO callback is missing code".to_string())?;
    Ok(CallbackGrant { code, pending })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn form_body(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn decode_jwt_claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| URL_SAFE.decode(payload))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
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

fn extract_identity(response: TokenResponse, userinfo: Option<Value>) -> TokenIdentity {
    let access_token = [response.access_token, response.token, response.id_token]
        .into_iter()
        .map(|s| s.trim().to_string())
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let claims = decode_jwt_claims(&access_token);
    let info_value = userinfo.unwrap_or(Value::Null);
    let email = response
        .email
        .filter(|s| !s.trim().is_empty())
        .or_else(|| response.username.filter(|s| !s.trim().is_empty()))
        .or_else(|| response.user_id.filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            first_string(
                &info_value,
                &["email", "preferred_username", "user_id", "uid", "sub"],
            )
        })
        .or_else(|| {
            claims.as_ref().and_then(|c| {
                first_string(c, &["email", "preferred_username", "user_id", "uid", "sub"])
            })
        })
        .unwrap_or_default();
    let display_name = response
        .name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| first_string(&info_value, &["name", "display_name", "preferred_username"]))
        .or_else(|| {
            claims
                .as_ref()
                .and_then(|c| first_string(c, &["name", "display_name", "preferred_username"]))
        });
    TokenIdentity {
        access_token,
        email,
        display_name,
    }
}

/// Exchange an authorization code at the token endpoint. Standard
/// `application/x-www-form-urlencoded` request, supports PKCE, optional
/// userinfo lookup, and extracts identity hints from the JSON response or JWT
/// claims (server-side validation still happens on `/auth/login`).
pub async fn exchange_code(request: &ExchangeRequest) -> Result<TokenIdentity, String> {
    let token_url = validate_http_url(&request.token_url, "token")?;
    let mut params: Vec<(String, String)> = request
        .token_params
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    query_pair(&mut params, "grant_type", "authorization_code");
    query_pair(&mut params, "code", &request.code);
    query_pair(&mut params, "redirect_uri", &request.redirect_uri);
    query_pair(&mut params, "client_id", &request.client_id);
    if request.use_pkce {
        query_pair(&mut params, "code_verifier", &request.verifier);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(build_info::user_agent())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(token_url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .header(reqwest::header::ACCEPT, "application/json")
        .body(form_body(&params))
        .send()
        .await
        .map_err(|e| format!("token request failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let parsed: Result<TokenResponse, _> = serde_json::from_str(&body);
    let response = match parsed {
        Ok(response) => response,
        Err(_) if !status.is_success() => {
            return Err(format!("token endpoint returned HTTP {status}"));
        }
        Err(error) => return Err(format!("invalid token response: {error}")),
    };
    if let Some(error) = response.error.as_deref().filter(|s| !s.trim().is_empty()) {
        let detail = response
            .error_description
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(error);
        return Err(format!("token request rejected: {detail}"));
    }
    if !status.is_success() {
        return Err(format!("token endpoint returned HTTP {status}"));
    }
    let mut identity = extract_identity(response, None);
    if identity.access_token.is_empty() {
        return Err("token response has no access_token".into());
    }
    // Optional OIDC userinfo enrichment when the token endpoint did not return
    // an identity hint.
    if identity.email.is_empty() || identity.display_name.is_none() {
        if let Some(raw) = request
            .userinfo_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Ok(info_url) = validate_http_url(raw, "userinfo") {
                if let Ok(resp) = client
                    .get(info_url)
                    .header(
                        reqwest::header::AUTHORIZATION,
                        format!("Bearer {}", identity.access_token),
                    )
                    .header(reqwest::header::ACCEPT, "application/json")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(value) = resp.json::<Value>().await {
                            identity = extract_identity(
                                TokenResponse {
                                    access_token: identity.access_token.clone(),
                                    email: (!identity.email.is_empty())
                                        .then(|| identity.email.clone()),
                                    name: identity.display_name.clone(),
                                    ..TokenResponse::default()
                                },
                                Some(value),
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(identity)
}

impl PendingOAuth {
    pub fn into_exchange(self, code: String) -> ExchangeRequest {
        ExchangeRequest {
            endpoint: self.endpoint,
            token_url: self.token_url,
            code,
            verifier: self.verifier,
            redirect_uri: self.redirect_uri,
            client_id: self.client_id,
            use_pkce: self.use_pkce,
            token_params: self.token_params,
            userinfo_url: self.userinfo_url,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn authorize_url_contains_standard_oauth_and_pkce_params() {
        let boot: Bootstrap = serde_json::from_str(
            r#"{
              "version":1,
              "url_handler":{"schemes":["restsend-im"]},
              "oauth":{
                "authorize_url":"https://sso.example.com/oauth/authorize",
                "token_url":"https://sso.example.com/oauth/token",
                "client_id":"restsend-desktop",
                "scopes":["openid","profile"],
                "authorization_params":{"prompt":"login","response_type":"token"}
              }
            }"#,
        )
        .unwrap();
        let started = begin_login(&boot, "https://chat.example.com").unwrap();
        let url = reqwest::Url::parse(&started.authorize_url).unwrap();
        assert_eq!(url.scheme(), "https");
        let pairs: BTreeMap<String, String> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("restsend-desktop")
        );
        assert_eq!(
            pairs.get("scope").map(String::as_str),
            Some("openid profile")
        );
        assert_eq!(pairs.get("prompt").map(String::as_str), Some("login"));
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("restsend-im://oauth/callback")
        );
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            pairs.get("code_challenge").map(String::as_str),
            Some(pkce_challenge(&started.pending.verifier).as_str())
        );
        assert_eq!(
            pairs.get("state").map(String::as_str),
            Some(started.pending.state.as_str())
        );
    }

    #[test]
    fn relative_oauth_urls_resolve_against_endpoint_and_reject_insecure_remote() {
        let boot: Bootstrap = serde_json::from_str(
            r#"{"version":1,"oauth":{"authorize_url":"/oauth/authorize","token_url":"/oauth/token"}}"#,
        )
        .unwrap();
        let started = begin_login(&boot, "https://chat.example.com/api/").unwrap();
        assert!(started
            .authorize_url
            .starts_with("https://chat.example.com/api/oauth/authorize?"));
        assert_eq!(
            started.pending.token_url,
            "https://chat.example.com/api/oauth/token"
        );

        let insecure: Bootstrap = serde_json::from_str(
            r#"{"version":1,"oauth":{"authorize_url":"http://sso.example.com/authorize","token_url":"http://sso.example.com/token"}}"#,
        )
        .unwrap();
        let err = begin_login(&insecure, "https://chat.example.com").unwrap_err();
        assert!(err.contains("https"), "{err}");
        // Loopback http is allowed for local development and tests.
        let local: Bootstrap = serde_json::from_str(
            r#"{"version":1,"oauth":{"authorize_url":"http://127.0.0.1:9000/authorize","token_url":"http://127.0.0.1:9000/token"}}"#,
        )
        .unwrap();
        assert!(begin_login(&local, "http://127.0.0.1:8080").is_ok());
    }

    #[test]
    fn callback_state_is_one_time_and_mismatch_does_not_consume() {
        let dir = std::env::temp_dir().join(format!(
            "rsdesk-oauth-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let path = dir.join("pending.json");
        let pending = PendingOAuth {
            state: "good-state".into(),
            verifier: "verifier".into(),
            endpoint: "https://chat.example.com".into(),
            redirect_uri: "restsend-im://oauth/callback".into(),
            client_id: "desktop".into(),
            token_url: "https://sso.example.com/token".into(),
            userinfo_url: None,
            use_pkce: true,
            created_at: now_unix(),
            token_params: BTreeMap::new(),
        };
        save_pending_at(&path, &pending).unwrap();
        // Simulate take_callback against the explicit path via the same logic.
        let ok = validate_callback_at(
            &path,
            "restsend-im://oauth/callback?code=abc&state=good-state",
        )
        .unwrap();
        assert_eq!(ok.code, "abc");
        assert!(!path.exists());
        let replay = validate_callback_at(
            &path,
            "restsend-im://oauth/callback?code=abc&state=good-state",
        )
        .unwrap_err();
        assert!(replay.contains("no pending"));

        save_pending_at(&path, &pending).unwrap();
        let mismatch = validate_callback_at(
            &path,
            "restsend-im://oauth/callback?code=abc&state=bad-state",
        )
        .unwrap_err();
        assert!(mismatch.contains("state"));
        assert!(path.exists(), "mismatched callback must not consume flow");
        let wrong_state = validate_callback_at(
            &path,
            "restsend-im://oauth/callback?code=abc&state=good-state",
        )
        .unwrap();
        assert_eq!(wrong_state.code, "abc");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn token_exchange_sends_pkce_and_parses_identity() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(String::new()));
        let captured_clone = captured.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            *captured_clone.lock().unwrap() = req;
            let body = r#"{"access_token":"opaque-token","token_type":"Bearer","email":"alice@example.com","name":"Alice"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let request = ExchangeRequest {
            endpoint: "https://chat.example.com".into(),
            token_url: format!("http://{addr}/token"),
            code: "auth-code".into(),
            verifier: "my-verifier".into(),
            redirect_uri: "restsend-im://oauth/callback".into(),
            client_id: "restsend-desktop".into(),
            use_pkce: true,
            token_params: BTreeMap::from([("audience".into(), "chat".into())]),
            userinfo_url: None,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let identity = rt.block_on(exchange_code(&request)).unwrap();
        server.join().unwrap();
        assert_eq!(identity.access_token, "opaque-token");
        assert_eq!(identity.email, "alice@example.com");
        assert_eq!(identity.display_name.as_deref(), Some("Alice"));
        let raw = captured.lock().unwrap().clone();
        assert!(raw.starts_with("POST /token HTTP/1.1"));
        assert!(raw
            .to_ascii_lowercase()
            .contains("application/x-www-form-urlencoded"));
        assert!(raw.contains("grant_type=authorization_code"));
        assert!(raw.contains("code=auth-code"));
        assert!(raw.contains("code_verifier=my-verifier"));
        assert!(raw.contains("audience=chat"));
        assert!(raw.contains("client_id=restsend-desktop"));
    }

    #[test]
    fn extracts_identity_from_jwt_claims_without_verifying() {
        let payload = URL_SAFE_NO_PAD.encode(br#"{"uid":"bob","name":"Bob"}"#);
        let token = format!("e30.{payload}.sig");
        let identity = extract_identity(
            TokenResponse {
                access_token: token.clone(),
                ..TokenResponse::default()
            },
            None,
        );
        assert_eq!(identity.access_token, token);
        assert_eq!(identity.email, "bob");
        assert_eq!(identity.display_name.as_deref(), Some("Bob"));
    }
}
