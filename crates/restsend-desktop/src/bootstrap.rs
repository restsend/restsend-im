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

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub const BOOTSTRAP_VERSION: u32 = 1;
pub const DEFAULT_ENDPOINT: &str = "https://chat.ruzhila.cn";
pub const DEFAULT_OEM_NAME: &str = "RestSend";
pub const DEFAULT_ENVIRONMENT: &str = "stable";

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
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
    }
}
