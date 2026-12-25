//! Local data locations and local settings persistence.
//!
//! Production packaging should move the token fields to the OS keychain. For
//! this first runnable slice they live in a user-private `session.json`
//! (0600 on Unix), next to per-account core databases.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SavedAccount {
    pub endpoint: String,
    pub user_id: String,
    pub token: String,
    pub name: String,
    pub avatar: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingsFile {
    pub lang: String,
    pub theme: String,
    #[serde(default)]
    pub search_shortcut: String,
    #[serde(default)]
    pub select_shortcut: String,
    #[serde(default)]
    pub chat_background: String,
    #[serde(default)]
    pub list_width: f32,
    #[serde(default)]
    pub list_collapsed: bool,
    #[serde(default)]
    pub download_dir: String,
    #[serde(default = "default_true")]
    pub notify_sound: bool,
    #[serde(default = "default_sound_kind")]
    pub notify_sound_kind: String,
    #[serde(default)]
    pub notify_sound_path: String,
    #[serde(default = "default_true")]
    pub telemetry_enabled: bool,
    #[serde(default = "default_true")]
    pub update_auto_check: bool,
    pub active_account: Option<String>,
    pub accounts: Vec<SavedAccount>,
}

impl Default for SettingsFile {
    fn default() -> Self {
        Self {
            lang: "zh-CN".into(),
            theme: "light".into(),
            search_shortcut: String::new(),
            select_shortcut: String::new(),
            chat_background: String::new(),
            list_width: 318.0,
            list_collapsed: false,
            download_dir: String::new(),
            notify_sound: true,
            notify_sound_kind: "chime".into(),
            notify_sound_path: String::new(),
            telemetry_enabled: true,
            update_auto_check: true,
            active_account: None,
            accounts: Vec::new(),
        }
    }
}

/// Deterministic short hash for directory names. Not a security boundary.
pub fn stable_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("RESTDESK_DATA_DIR") {
        return PathBuf::from(custom);
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("restsend-desktop");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/restsend-desktop");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("restsend-desktop");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/restsend-desktop");
    }
    PathBuf::from(".restsend-desktop")
}

pub fn account_dir(account_id: &str) -> PathBuf {
    data_dir().join("accounts").join(stable_hash(account_id))
}

pub fn session_path() -> PathBuf {
    data_dir().join("session.json")
}

pub fn config_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("RESTSEND_DESKTOP_CONFIG_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("restsend-desktop");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/restsend-desktop");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("restsend-desktop");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/restsend-desktop");
    }
    data_dir()
}

fn default_true() -> bool {
    true
}

fn default_sound_kind() -> String {
    "chime".into()
}

pub fn default_download_dir() -> PathBuf {
    data_dir().join("downloads")
}

/// Resolve the user-configured download directory (supports `~`).
pub fn resolve_download_dir(configured: &str) -> PathBuf {
    let raw = configured.trim();
    if raw.is_empty() {
        return default_download_dir();
    }
    if raw == "~" {
        return std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_download_dir());
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

pub fn sanitize_download_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("file").trim();
    let cleaned: String = base
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '/' && *ch != '\\')
        .take(180)
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".into()
    } else {
        cleaned
    }
}

/// Copy a downloaded attachment into the configured save directory, avoiding
/// overwrites by appending ` (1)`, ` (2)`, ...
pub fn export_to_directory(dir: &Path, source: &Path, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let source = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let clean = sanitize_download_name(name);
    let target = dir.join(&clean);
    if let (Ok(a), Ok(b)) = (
        std::fs::canonicalize(&target),
        std::fs::canonicalize(&source),
    ) {
        if a == b {
            return Ok(target);
        }
    }
    let mut candidate = target.clone();
    if candidate.exists() {
        let path = Path::new(&clean);
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        for n in 1..=9999 {
            let next = dir.join(format!("{stem} ({n}){ext}"));
            if !next.exists() {
                candidate = next;
                break;
            }
        }
    }
    std::fs::copy(&source, &candidate).map_err(|e| e.to_string())?;
    Ok(candidate)
}

pub fn load_settings() -> SettingsFile {
    std::fs::read_to_string(session_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &SettingsFile) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let path = session_path();
    let temp = dir.join("session.json.tmp");
    let text = serde_json::to_string_pretty(settings)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&temp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(temp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_hash_is_deterministic_and_differs() {
        assert_eq!(stable_hash("a|b"), stable_hash("a|b"));
        assert_ne!(stable_hash("a|b"), stable_hash("a|c"));
        assert_eq!(stable_hash("x").len(), 16);
    }

    #[test]
    fn settings_round_trip_through_json() {
        let settings = SettingsFile {
            lang: "en-US".into(),
            theme: "dark".into(),
            search_shortcut: "mod+f".into(),
            select_shortcut: "mod-shift-m".into(),
            chat_background: "/tmp/bg.png".into(),
            list_width: 342.0,
            list_collapsed: true,
            download_dir: "/tmp/restsend-files".into(),
            notify_sound: false,
            notify_sound_kind: "soft".into(),
            notify_sound_path: "/tmp/custom.wav".into(),
            telemetry_enabled: false,
            update_auto_check: false,
            active_account: Some("http://localhost|ada".into()),
            accounts: vec![SavedAccount {
                endpoint: "http://localhost".into(),
                user_id: "ada".into(),
                token: "secret".into(),
                name: "Ada".into(),
                avatar: String::new(),
            }],
        };
        let text = serde_json::to_string(&settings).unwrap();
        let decoded: SettingsFile = serde_json::from_str(&text).unwrap();
        assert_eq!(
            decoded.active_account.as_deref(),
            Some("http://localhost|ada")
        );
        assert_eq!(decoded.accounts.len(), 1);
        assert_eq!(decoded.accounts[0].name, "Ada");
        assert_eq!(decoded.list_width, 342.0);
        assert!(decoded.list_collapsed);
        assert_eq!(decoded.download_dir, "/tmp/restsend-files");
        assert!(!decoded.notify_sound);
        assert_eq!(decoded.notify_sound_kind, "soft");
        assert!(!decoded.telemetry_enabled);
        assert!(!decoded.update_auto_check);
    }

    #[test]
    fn export_file_avoids_overwrite_and_sanitizes_name() {
        let root = std::env::temp_dir().join(format!("rsdesk-export-{}", now_millis_test()));
        let src_dir = root.join("cache");
        let dst = root.join("downloads");
        std::fs::create_dir_all(&src_dir).unwrap();
        let src = src_dir.join("blob.bin");
        std::fs::write(&src, b"hello").unwrap();
        let first = export_to_directory(&dst, &src, "../../report.txt").unwrap();
        assert_eq!(
            first.file_name().and_then(|s| s.to_str()),
            Some("report.txt")
        );
        let second = export_to_directory(&dst, &src, "report.txt").unwrap();
        assert_eq!(
            second.file_name().and_then(|s| s.to_str()),
            Some("report (1).txt")
        );
        assert_eq!(std::fs::read(&first).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(root);
    }

    fn now_millis_test() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    }
}
