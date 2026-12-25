//! Launcher-managed RestSend Server configuration.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform;

pub const APP_NAME: &str = "RestSend Launcher";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LauncherConfig {
    /// RestSend repository root (used for cargo build and source runs).
    pub project_root: String,
    /// Explicit server executable path. Empty = auto-detect.
    pub server_binary: String,
    /// Explicit working directory for the server process. Empty = auto-detect.
    pub working_dir: String,
    /// Data directory for database/logs/backups/env.
    pub data_dir: String,
    /// Managed .env export path.
    pub env_file: String,
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub log_file: String,
    pub api_prefix: String,
    pub openapi_prefix: String,
    pub openapi_token: String,
    pub bootstrap_token: String,
    pub jwt_secret: String,
    pub jwt_userid_field: String,
    pub presence_backend: String,
    pub max_upload_bytes: String,
    pub cookie_secure: bool,
    pub trust_proxy_headers: bool,
    pub outbound_allow_private: bool,
    pub outbound_allowed_hosts: String,
    pub cors_allowed_origins: String,
    pub webhook_targets: String,
    pub bot_webhooks: String,
    pub backup_dir: String,
    pub admin_user: String,
    pub admin_display_name: String,
    pub include_uploads_in_backup: bool,
    pub build_before_deploy: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        let project_root = platform::default_project_root()
            .to_string_lossy()
            .to_string();
        let data_root = platform::data_dir().join("server");
        let data_dir = data_root.to_string_lossy().to_string();
        let default_db = format!(
            "sqlite://{}?mode=rwc",
            data_root.join("restsend-server.db").to_string_lossy()
        );
        let log_file = data_root
            .join("logs")
            .join("restsend-backend.log")
            .to_string_lossy()
            .to_string();
        let env_file = data_root.join("server.env").to_string_lossy().to_string();
        let backup_dir = data_root.join("backups").to_string_lossy().to_string();
        Self {
            project_root,
            server_binary: String::new(),
            working_dir: String::new(),
            data_dir,
            env_file,
            host: "127.0.0.1".into(),
            port: 8080,
            database_url: default_db,
            log_file,
            api_prefix: "/api".into(),
            openapi_prefix: "/open".into(),
            openapi_token: format!("rs_openapi_{}", short_token()),
            bootstrap_token: format!("rs_bootstrap_{}", short_token()),
            jwt_secret: String::new(),
            jwt_userid_field: "uid".into(),
            presence_backend: "memory".into(),
            max_upload_bytes: (10 * 1024 * 1024).to_string(),
            cookie_secure: false,
            trust_proxy_headers: false,
            outbound_allow_private: false,
            outbound_allowed_hosts: String::new(),
            cors_allowed_origins: String::new(),
            webhook_targets: String::new(),
            bot_webhooks: String::new(),
            backup_dir,
            admin_user: "admin".into(),
            admin_display_name: "Administrator".into(),
            include_uploads_in_backup: true,
            build_before_deploy: false,
        }
    }
}

fn short_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..20].to_string()
}

pub fn generate_token(prefix: &str) -> String {
    format!("{prefix}_{}", short_token())
}

impl LauncherConfig {
    pub fn load() -> Self {
        let path = platform::launcher_config_path();
        let mut cfg = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<LauncherConfig>(&text).ok())
            .unwrap_or_default();
        cfg.normalize();
        cfg
    }

    pub fn normalize(&mut self) {
        if self.host.trim().is_empty() {
            self.host = "127.0.0.1".into();
        }
        if self.port == 0 {
            self.port = 8080;
        }
        if self.api_prefix.trim().is_empty() {
            self.api_prefix = "/api".into();
        }
        if self.openapi_prefix.trim().is_empty() {
            self.openapi_prefix = "/open".into();
        }
        if self.presence_backend.trim().is_empty() {
            self.presence_backend = "memory".into();
        }
        if self.jwt_userid_field.trim().is_empty() {
            self.jwt_userid_field = "uid".into();
        }
        if self.data_dir.trim().is_empty() {
            self.data_dir = platform::data_dir()
                .join("server")
                .to_string_lossy()
                .to_string();
        }
        if self.database_url.trim().is_empty() {
            self.database_url = format!(
                "sqlite://{}?mode=rwc",
                Path::new(&self.data_dir)
                    .join("restsend-server.db")
                    .to_string_lossy()
            );
        }
        if self.log_file.trim().is_empty() {
            self.log_file = Path::new(&self.data_dir)
                .join("logs")
                .join("restsend-backend.log")
                .to_string_lossy()
                .to_string();
        }
        if self.env_file.trim().is_empty() {
            self.env_file = Path::new(&self.data_dir)
                .join("server.env")
                .to_string_lossy()
                .to_string();
        }
        if self.backup_dir.trim().is_empty() {
            self.backup_dir = Path::new(&self.data_dir)
                .join("backups")
                .to_string_lossy()
                .to_string();
        }
        if self.admin_user.trim().is_empty() {
            self.admin_user = "admin".into();
        }
        if self.openapi_token.trim().is_empty() {
            self.openapi_token = generate_token("rs_openapi");
        }
        if self.bootstrap_token.trim().is_empty() {
            self.bootstrap_token = generate_token("rs_bootstrap");
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        platform::write_private(&platform::launcher_config_path(), text.as_bytes())
    }

    pub fn base_url(&self) -> String {
        let host = match self.host.trim() {
            "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1",
            other => other,
        };
        format!("http://{}:{}", host, self.port)
    }

    pub fn admin_url(&self) -> String {
        format!("{}/admin", self.base_url())
    }

    pub fn api_base(&self) -> String {
        format!(
            "{}/{}",
            self.base_url().trim_end_matches('/'),
            self.api_prefix.trim_matches('/')
        )
    }

    pub fn working_directory(&self) -> PathBuf {
        let configured = self.working_dir.trim();
        if !configured.is_empty() {
            return PathBuf::from(configured);
        }
        let root = PathBuf::from(self.project_root.trim());
        let backend = root.join("crates").join("restsend-backend");
        if backend.join("static").is_dir() {
            return backend;
        }
        if root.join("static").is_dir() {
            return root;
        }
        root
    }

    pub fn resolved_working_dir(&self, binary: &Path) -> PathBuf {
        if !self.working_dir.trim().is_empty() {
            return PathBuf::from(self.working_dir.trim());
        }
        if let Some(parent) = binary.parent() {
            if parent.join("static").is_dir() {
                return parent.to_path_buf();
            }
        }
        self.working_directory()
    }

    pub fn expected_server_binary(&self) -> PathBuf {
        let configured = self.server_binary.trim();
        if !configured.is_empty() {
            return PathBuf::from(configured);
        }
        let root = PathBuf::from(self.project_root.trim());
        root.join("target")
            .join("release")
            .join(platform::server_exe_name())
    }

    pub fn resolve_server_binary(&self) -> Option<PathBuf> {
        let configured = self.server_binary.trim();
        if !configured.is_empty() {
            let path = PathBuf::from(configured);
            return path.is_file().then_some(path);
        }
        if let Ok(env_path) = std::env::var("RESTSEND_SERVER_BIN") {
            let path = PathBuf::from(env_path.trim());
            if path.is_file() {
                return Some(path);
            }
        }
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(platform::server_exe_name()));
            }
        }
        let root = PathBuf::from(self.project_root.trim());
        candidates.push(
            root.join("target")
                .join("release")
                .join(platform::server_exe_name()),
        );
        candidates.push(
            root.join("target")
                .join("debug")
                .join(platform::server_exe_name()),
        );
        candidates.into_iter().find(|path| path.is_file())
    }

    /// Environment passed to the RestSend backend process.
    pub fn env_vars(&self) -> Vec<(String, String)> {
        let mut vars = vec![
            ("ADDR".to_string(), format!("{}:{}", self.host.trim(), self.port)),
            ("ENDPOINT".to_string(), format!("{}:{}", self.host.trim(), self.port)),
            ("DATABASE_URL".to_string(), self.database_url.trim().to_string()),
            ("LOG_FILE".to_string(), self.log_file.trim().to_string()),
            ("API_PREFIX".to_string(), self.api_prefix.trim().to_string()),
            ("OPENAPI_PREFIX".to_string(), self.openapi_prefix.trim().to_string()),
            ("RUN_MIGRATIONS".to_string(), "true".to_string()),
            ("PRESENCE_BACKEND".to_string(), self.presence_backend.trim().to_string()),
            ("JWT_USERID_FIELD".to_string(), self.jwt_userid_field.trim().to_string()),
            ("MAX_UPLOAD_BYTES".to_string(), self.max_upload_bytes.trim().to_string()),
            ("COOKIE_SECURE".to_string(), self.cookie_secure.to_string()),
            ("TRUST_PROXY_HEADERS".to_string(), self.trust_proxy_headers.to_string()),
            ("OUTBOUND_ALLOW_PRIVATE".to_string(), self.outbound_allow_private.to_string()),
            ("OUTBOUND_ALLOWED_HOSTS".to_string(), self.outbound_allowed_hosts.trim().to_string()),
            ("CORS_ALLOWED_ORIGINS".to_string(), self.cors_allowed_origins.trim().to_string()),
            ("WEBHOOKS".to_string(), self.webhook_targets.trim().replace("\r\n", "\n")),
            ("BOT_WEBHOOKS".to_string(), self.bot_webhooks.trim().to_string()),
        ];
        for (key, value) in [
            ("OPENAPI_TOKEN", &self.openapi_token),
            ("BOOTSTRAP_TOKEN", &self.bootstrap_token),
            ("JWT_SECRET", &self.jwt_secret),
        ] {
            if !value.trim().is_empty() {
                vars.push((key.to_string(), value.trim().to_string()));
            }
        }
        vars
    }

    pub fn migration_env_vars(&self) -> Vec<(String, String)> {
        let mut vars = self.env_vars();
        vars.push(("MIGRATE_ONLY".to_string(), "true".to_string()));
        vars.push(("RUN_MIGRATIONS".to_string(), "true".to_string()));
        vars
    }

    pub fn write_env_file(&self) -> Result<String, String> {
        let path = PathBuf::from(self.env_file.trim());
        let mut text = String::from("# Generated by RestSend Launcher. Secrets are local to this machine.\n");
        for (key, value) in self.env_vars() {
            if value.contains('\n') || value.contains('\r') {
                text.push_str(&format!("{key}=\"{}\"\n", value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")));
            } else if value.contains(' ') || value.contains('#') || value.contains('"') {
                text.push_str(&format!("{key}=\"{}\"\n", value.replace('\\', "\\\\").replace('"', "\\\"")));
            } else {
                text.push_str(&format!("{key}={value}\n"));
            }
        }
        platform::write_private(&path, text.as_bytes())?;
        Ok(path.to_string_lossy().to_string())
    }

    /// Extract a filesystem path from `sqlite://...` URLs.
    pub fn sqlite_path(&self) -> Option<PathBuf> {
        let raw = self.database_url.trim();
        if raw.is_empty() || raw.contains(":memory:") {
            return None;
        }
        let rest = raw.strip_prefix("sqlite://")?;
        let path_part = rest.split('?').next().unwrap_or(rest);
        if path_part.is_empty() || path_part == ":memory:" {
            return None;
        }
        Some(PathBuf::from(path_part))
    }

    pub fn admin_user_or_default(&self) -> &str {
        let user = self.admin_user.trim();
        if user.is_empty() {
            "admin"
        } else {
            user
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_self_consistent() {
        let cfg = LauncherConfig::default();
        assert_eq!(cfg.port, 8080);
        assert_eq!(cfg.base_url(), "http://127.0.0.1:8080");
        assert_eq!(cfg.admin_url(), "http://127.0.0.1:8080/admin");
        assert!(cfg.database_url.starts_with("sqlite://"));
        assert!(cfg.sqlite_path().is_some());
        assert!(!cfg.openapi_token.is_empty());
        assert!(!cfg.bootstrap_token.is_empty());
        let vars = cfg.env_vars();
        assert!(vars.iter().any(|(k, v)| k == "ADDR" && v == "127.0.0.1:8080"));
        assert!(vars.iter().any(|(k, _)| k == "OPENAPI_TOKEN"));
        assert!(cfg.migration_env_vars().iter().any(|(k, v)| k == "MIGRATE_ONLY" && v == "true"));
    }

    #[test]
    fn wildcard_host_normalizes_admin_url() {
        let mut cfg = LauncherConfig::default();
        cfg.host = "0.0.0.0".into();
        cfg.port = 19090;
        assert_eq!(cfg.base_url(), "http://127.0.0.1:19090");
        cfg.database_url = "mysql://user:pass@localhost/db".into();
        assert!(cfg.sqlite_path().is_none());
        cfg.database_url = "sqlite:///tmp/restsend.db?mode=rwc".into();
        assert_eq!(cfg.sqlite_path().unwrap(), PathBuf::from("/tmp/restsend.db"));
    }

    #[test]
    fn env_file_writer_outputs_all_values() {
        let dir = std::env::temp_dir().join(format!(
            "rslauncher-env-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.env_file = dir.join("server.env").to_string_lossy().to_string();
        cfg.openapi_token = "tok-1".into();
        cfg.bot_webhooks = "{\"bots\":[]}".into();
        let path = cfg.write_env_file().unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains("OPENAPI_TOKEN=tok-1"));
        assert!(text.contains("BOT_WEBHOOKS=\"{\\\"bots\\\":[]}\""));
        assert!(text.contains("RUN_MIGRATIONS=true"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
