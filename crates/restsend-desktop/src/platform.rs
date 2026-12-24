//! Local data locations and local settings persistence.
//!
//! Production packaging should move the token fields to the OS keychain. For
//! this first runnable slice they live in a user-private `session.json`
//! (0600 on Unix), next to per-account core databases.

use std::path::PathBuf;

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
    }
}
