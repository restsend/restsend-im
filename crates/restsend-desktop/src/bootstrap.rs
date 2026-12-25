//! OEM bootstrap configuration (desktop chat client).
//!
//! Lookup order (first hit wins):
//! 1. `RESTSEND_DESKTOP_BOOTSTRAP_FILE` / `RESTSEND_DESKTOP_CONFIG` / `RESTSEND_BOOTSTRAP_FILE`
//! 2. `desktop.bootstrap.json` next to the executable
//! 3. `$CONFIG_DIR/restsend-desktop/desktop.bootstrap.json`
//! 4. build-time embedded profile (`RESTSEND_DESKTOP_BOOTSTRAP_PROFILE`,
//!    file `bootstrap/{profile}.bootstrap.json`, see build.rs)
//! 5. safe defaults
//!
//! Unknown fields are ignored. Missing/broken config never blocks startup.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub const BOOTSTRAP_VERSION: u32 = 1;
pub const DEFAULT_ENDPOINT: &str = "https://chat.ruzhila.cn";
pub const DEFAULT_OEM_NAME: &str = "RestSend";
pub const DEFAULT_ENVIRONMENT: &str = "stable";
pub const DEFAULT_URL_SCHEME: &str = "restsend-im";
pub const DEFAULT_OAUTH_CLIENT_ID: &str = "restsend-desktop";

fn default_url_scheme_list() -> Vec<String> {
    vec![DEFAULT_URL_SCHEME.to_string()]
}

fn default_oauth_client_id() -> String {
    DEFAULT_OAUTH_CLIENT_ID.to_string()
}

fn default_oauth_scopes() -> Vec<String> {
    vec!["openid".into(), "profile".into(), "email".into()]
}

fn default_pkce() -> bool {
    true
}

/// URL handler/deep-link policy (`url_handler` in bootstrap).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UrlHandlerConfig {
    /// Schemes registered with the OS and accepted by the in-app dispatcher.
    /// Defaults to `restsend-im`; an explicit empty list disables deep links.
    #[serde(default = "default_url_scheme_list")]
    pub schemes: Vec<String>,
    /// Action names that are silently ignored (for example `send`).
    pub deny_actions: Vec<String>,
}

impl Default for UrlHandlerConfig {
    fn default() -> Self {
        Self {
            schemes: default_url_scheme_list(),
            deny_actions: Vec::new(),
        }
    }
}

/// Generic OAuth 2.0 authorization-code client configuration.
///
/// Relative URLs (`/oauth/authorize`) are resolved against the RestSend
/// endpoint entered on the sign-in screen. `{endpoint}` is also expanded.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct OAuthConfig {
    /// Defaults to true when authorize/token URLs are configured.
    pub enabled: Option<bool>,
    #[serde(alias = "authorize_endpoint", alias = "auth_url", alias = "login_url")]
    pub authorize_url: Option<String>,
    #[serde(alias = "token_endpoint", alias = "token_endpoint_url")]
    pub token_url: Option<String>,
    pub userinfo_url: Option<String>,
    #[serde(default = "default_oauth_client_id")]
    pub client_id: String,
    #[serde(default = "default_oauth_scopes")]
    pub scopes: Vec<String>,
    /// Defaults to `{first url_handler scheme}://oauth/callback`.
    pub redirect_uri: Option<String>,
    #[serde(default = "default_pkce")]
    pub use_pkce: bool,
    /// Extra query parameters appended to the authorization URL.
    pub authorization_params: BTreeMap<String, String>,
    /// Extra form fields sent to the token endpoint.
    pub token_params: BTreeMap<String, String>,
}

impl OAuthConfig {
    pub fn has_endpoints(&self) -> bool {
        self.authorize_url
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
            && self
                .token_url
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
    }
}

/// Broker-style SSO shorthand compatible with `restsend-call`:
/// `{"sso_flow":{"mode":"broker","base_url":"https://sso.example.com/sso"}}`
/// maps to `{base}/authorize` (PKCE S256) and `{base}/token`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SsoFlowConfig {
    pub mode: Option<String>,
    pub base_url: Option<String>,
    pub client_id: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub redirect_uri: Option<String>,
    #[serde(default)]
    pub authorization_params: BTreeMap<String, String>,
    #[serde(default)]
    pub token_params: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Bootstrap {
    pub version: u32,
    /// OEM display brand used in title / tray / welcome / about.
    pub oem_name: Option<String>,
    /// Optional OEM PNG icon path (absolute, relative to bootstrap file, exe or cwd).
    pub oem_icon: Option<String>,
    /// Default RestSend server URL shown on the sign-in screen.
    #[serde(alias = "base_url", alias = "endpoint")]
    pub default_endpoint: Option<String>,
    /// Update metadata JSON endpoint (`{version,url,sha256,...}`).
    pub update_url: Option<String>,
    /// Whether to check the update endpoint once at startup.
    pub update_check_on_startup: Option<bool>,
    /// Optional telemetry collector endpoint (gzip `/report` style).
    pub telemetry_url: Option<String>,
    /// Deployment opt-out for telemetry (defaults to true when URL is set).
    pub telemetry_enabled: Option<bool>,
    /// Update/telemetry channel (`stable`, `testing`, ...).
    #[serde(alias = "env")]
    pub environment: Option<String>,
    /// Optional support/help URL shown in the About tab.
    pub help_url: Option<String>,
    /// Optional welcome tagline override.
    pub welcome_tagline: Option<String>,
    /// Optional about/product footer override.
    pub product_note: Option<String>,
    /// Standard OAuth 2.0 authorization-code SSO configuration.
    #[serde(alias = "sso")]
    pub oauth: OAuthConfig,
    /// Optional broker-style SSO shorthand (`mode: broker`, `base_url`).
    pub sso_flow: Option<SsoFlowConfig>,
    /// Automatically start the SSO browser flow on a fresh signed-out launch.
    pub sso_login: Option<bool>,
    /// Deep-link / custom URL scheme configuration (default `restsend-im://`).
    pub url_handler: UrlHandlerConfig,
    #[serde(skip)]
    pub source: String,
    #[serde(skip)]
    pub source_dir: Option<PathBuf>,
}

impl Default for Bootstrap {
    fn default() -> Self {
        Self {
            version: BOOTSTRAP_VERSION,
            oem_name: None,
            oem_icon: None,
            default_endpoint: None,
            update_url: None,
            update_check_on_startup: None,
            telemetry_url: None,
            telemetry_enabled: None,
            environment: None,
            help_url: None,
            welcome_tagline: None,
            product_note: None,
            oauth: OAuthConfig::default(),
            sso_flow: None,
            sso_login: None,
            url_handler: UrlHandlerConfig::default(),
            source: "defaults".into(),
            source_dir: None,
        }
    }
}

impl Bootstrap {
    pub fn oem_name(&self) -> &str {
        self.oem_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_OEM_NAME)
    }

    pub fn brand_title(&self) -> String {
        let name = self.oem_name();
        if name.eq_ignore_ascii_case("restsend") {
            "RestSend Desktop".into()
        } else {
            format!("{name} Desktop")
        }
    }

    pub fn default_endpoint(&self) -> &str {
        self.default_endpoint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_ENDPOINT)
    }

    pub fn update_url(&self) -> &str {
        self.update_url.as_deref().map(str::trim).unwrap_or("")
    }

    pub fn update_check_on_startup(&self) -> bool {
        self.update_check_on_startup.unwrap_or(true)
    }

    pub fn telemetry_url(&self) -> &str {
        self.telemetry_url.as_deref().map(str::trim).unwrap_or("")
    }

    pub fn telemetry_enabled(&self) -> bool {
        self.telemetry_enabled.unwrap_or(true)
    }

    pub fn environment(&self) -> &str {
        self.environment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_ENVIRONMENT)
    }

    pub fn help_url(&self) -> Option<&str> {
        self.help_url
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
    }

    pub fn url_schemes(&self) -> Vec<String> {
        self.url_handler
            .schemes
            .iter()
            .map(|s| s.trim().trim_end_matches(':').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn primary_scheme(&self) -> String {
        self.url_schemes()
            .into_iter()
            .next()
            .unwrap_or_else(|| DEFAULT_URL_SCHEME.to_string())
    }

    pub fn default_redirect_uri(&self) -> String {
        format!("{}://oauth/callback", self.primary_scheme())
    }

    pub fn url_action_allowed(&self, action: &str) -> bool {
        !self
            .url_handler
            .deny_actions
            .iter()
            .any(|denied| denied.trim().eq_ignore_ascii_case(action.trim()))
    }

    pub fn sso_auto_login(&self) -> bool {
        self.sso_login.unwrap_or(false)
    }

    /// Effective OAuth config: explicit `oauth` first, then `sso_flow`
    /// `mode: broker` shorthand. `None` means SSO is not configured/disabled.
    pub fn oauth_config(&self) -> Option<OAuthConfig> {
        if self.oauth.enabled == Some(false) {
            return None;
        }
        if self.oauth.has_endpoints() {
            let mut cfg = self.oauth.clone();
            if cfg.client_id.trim().is_empty() {
                cfg.client_id = DEFAULT_OAUTH_CLIENT_ID.to_string();
            }
            if cfg.scopes.is_empty() {
                cfg.scopes = default_oauth_scopes();
            }
            if cfg
                .redirect_uri
                .as_deref()
                .is_none_or(|v| v.trim().is_empty())
            {
                cfg.redirect_uri = Some(self.default_redirect_uri());
            }
            return Some(cfg);
        }
        if self.oauth.enabled == Some(true) {
            return None;
        }
        let flow = self.sso_flow.as_ref()?;
        let mode = flow
            .mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("broker");
        if !mode.eq_ignore_ascii_case("broker") && !mode.eq_ignore_ascii_case("oauth") {
            return None;
        }
        let base = flow
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .trim_end_matches('/')
            .to_string();
        let mut cfg = OAuthConfig {
            enabled: Some(true),
            authorize_url: Some(format!("{base}/authorize")),
            token_url: Some(format!("{base}/token")),
            userinfo_url: None,
            client_id: flow
                .client_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_oauth_client_id),
            scopes: if flow.scopes.is_empty() {
                default_oauth_scopes()
            } else {
                flow.scopes.clone()
            },
            redirect_uri: Some(
                flow.redirect_uri
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| self.default_redirect_uri()),
            ),
            use_pkce: true,
            authorization_params: flow.authorization_params.clone(),
            token_params: flow.token_params.clone(),
        };
        cfg.enabled = Some(true);
        Some(cfg)
    }

    pub fn oem_icon_path(&self) -> Option<PathBuf> {
        let rel = self
            .oem_icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            return rel_path.is_file().then(|| rel_path.to_path_buf());
        }
        let mut candidates = Vec::new();
        if let Some(dir) = &self.source_dir {
            candidates.push(dir.join(rel_path));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(rel_path));
            }
        }
        candidates.push(rel_path.to_path_buf());
        candidates.into_iter().find(|p| p.is_file())
    }

    pub fn oem_icon_bytes(&self) -> Option<Vec<u8>> {
        #[cfg(embedded_oem_icon)]
        {
            if self.oem_icon.is_none() {
                return Some(include_bytes!(env!("RESTSEND_DESKTOP_EMBEDDED_ICON")).to_vec());
            }
        }
        self.oem_icon_path().and_then(|p| std::fs::read(p).ok())
    }
}

pub const EMBEDDED_PROFILE: &str = env!("RESTSEND_DESKTOP_EMBEDDED_PROFILE");
const EMBEDDED_JSON: &str = include_str!(env!("RESTSEND_DESKTOP_EMBEDDED_BOOTSTRAP"));

static LOADED: OnceLock<Bootstrap> = OnceLock::new();

pub fn load() -> &'static Bootstrap {
    LOADED.get_or_init(load_uncached)
}

pub fn load_uncached() -> Bootstrap {
    for (source, path) in candidate_paths() {
        if let Some(mut boot) = load_file(&path) {
            boot.source = source;
            boot.source_dir = path.parent().map(Path::to_path_buf);
            return boot;
        }
    }
    if let Some(mut boot) = embedded() {
        boot.source = if EMBEDDED_PROFILE == "default" {
            "embedded:default".into()
        } else {
            format!("embedded:{EMBEDDED_PROFILE}")
        };
        if let Ok(exe) = std::env::current_exe() {
            boot.source_dir = exe.parent().map(Path::to_path_buf);
        }
        return boot;
    }
    Bootstrap::default()
}

pub fn embedded() -> Option<Bootstrap> {
    let trimmed = EMBEDDED_JSON.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

pub fn load_file(path: &Path) -> Option<Bootstrap> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut boot: Bootstrap = serde_json::from_str(&text).ok()?;
    if boot.version == 0 {
        boot.version = BOOTSTRAP_VERSION;
    }
    Some(boot)
}

fn candidate_paths() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for key in [
        "RESTSEND_DESKTOP_BOOTSTRAP_FILE",
        "RESTSEND_DESKTOP_CONFIG",
        "RESTSEND_BOOTSTRAP_FILE",
    ] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                out.push((format!("env:{key}"), PathBuf::from(value)));
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push((
                "exe:desktop.bootstrap.json".into(),
                dir.join("desktop.bootstrap.json"),
            ));
        }
    }
    out.push((
        "config:desktop.bootstrap.json".into(),
        crate::platform::config_dir().join("desktop.bootstrap.json"),
    ));
    out
}

/// Testable variant with explicit paths.
#[cfg(test)]
pub fn load_from_paths(paths: &[(String, PathBuf)]) -> Bootstrap {
    for (source, path) in paths {
        if let Some(mut boot) = load_file(path) {
            boot.source = source.clone();
            boot.source_dir = path.parent().map(Path::to_path_buf);
            return boot;
        }
    }
    embedded().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bootstrap_is_safe() {
        let boot = Bootstrap::default();
        assert_eq!(boot.version, 1);
        assert_eq!(boot.oem_name(), "RestSend");
        assert_eq!(boot.brand_title(), "RestSend Desktop");
        assert_eq!(boot.default_endpoint(), DEFAULT_ENDPOINT);
        assert_eq!(boot.update_url(), "");
        assert_eq!(boot.telemetry_url(), "");
        assert_eq!(boot.environment(), "stable");
        assert!(boot.telemetry_enabled());
    }

    #[test]
    fn parses_oem_bootstrap_and_aliases() {
        let dir = std::env::temp_dir().join(format!("rsdesk-boot-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("desktop.bootstrap.json");
        std::fs::write(
            &path,
            r#"{"version":1,"oem_name":"Acme","base_url":"https://chat.acme.test","update_url":"https://u.example/latest.json","telemetry_url":"https://t.example/report","environment":"testing","help_url":"https://help.acme.test"}"#,
        )
        .unwrap();
        let boot = load_from_paths(&[("test".into(), path.clone())]);
        assert_eq!(boot.oem_name(), "Acme");
        assert_eq!(boot.brand_title(), "Acme Desktop");
        assert_eq!(boot.default_endpoint(), "https://chat.acme.test");
        assert_eq!(boot.update_url(), "https://u.example/latest.json");
        assert_eq!(boot.telemetry_url(), "https://t.example/report");
        assert_eq!(boot.environment(), "testing");
        assert_eq!(boot.help_url(), Some("https://help.acme.test"));
        assert_eq!(boot.url_schemes(), vec!["restsend-im".to_string()]);
        assert!(boot.oauth_config().is_none());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn parses_standard_oauth_and_url_handler_bootstrap() {
        let boot: Bootstrap = serde_json::from_str(
            r#"{
                "version": 1,
                "url_handler": {"schemes": ["RestSend-IM", "custom"], "deny_actions": ["send"]},
                "oauth": {
                    "authorize_url": "/oauth/authorize",
                    "token_url": "/oauth/token",
                    "client_id": "my-client",
                    "scopes": ["openid", "chat"],
                    "redirect_uri": "restsend-im://oauth/callback",
                    "authorization_params": {"prompt": "login"},
                    "token_params": {"audience": "restsend"}
                },
                "sso_login": true
            }"#,
        )
        .unwrap();
        assert_eq!(boot.url_schemes(), vec!["restsend-im", "custom"]);
        assert!(!boot.url_action_allowed("send"));
        assert!(boot.url_action_allowed("chat"));
        assert!(boot.sso_auto_login());
        let oauth = boot.oauth_config().expect("oauth configured");
        assert_eq!(oauth.client_id, "my-client");
        assert_eq!(oauth.scopes, vec!["openid", "chat"]);
        assert_eq!(
            oauth.redirect_uri.as_deref(),
            Some("restsend-im://oauth/callback")
        );
        assert_eq!(
            oauth.authorization_params.get("prompt").map(String::as_str),
            Some("login")
        );
    }

    #[test]
    fn sso_flow_broker_derives_oauth_config_and_empty_schemes_disable() {
        let boot: Bootstrap = serde_json::from_str(
            r#"{
                "version": 1,
                "url_handler": {"schemes": []},
                "sso_flow": {"mode": "broker", "base_url": "https://sso.example.com/sso/"}
            }"#,
        )
        .unwrap();
        assert!(boot.url_schemes().is_empty());
        let oauth = boot.oauth_config().expect("broker oauth");
        assert_eq!(
            oauth.authorize_url.as_deref(),
            Some("https://sso.example.com/sso/authorize")
        );
        assert_eq!(
            oauth.token_url.as_deref(),
            Some("https://sso.example.com/sso/token")
        );
        assert_eq!(oauth.client_id, DEFAULT_OAUTH_CLIENT_ID);
        assert_eq!(
            oauth.redirect_uri.as_deref(),
            Some("restsend-im://oauth/callback")
        );
        let disabled: Bootstrap =
            serde_json::from_str(r#"{"version":1,"oauth":{"enabled":false}}"#).unwrap();
        assert!(disabled.oauth_config().is_none());
    }
}
