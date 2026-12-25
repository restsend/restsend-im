//! Process management, build/deploy helpers, backups and admin HTTP operations.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use chrono::{Local, Utc};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::LauncherConfig;
use crate::platform;

const OUTPUT_TAIL_CHARS: usize = 16_000;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PerfSnapshot {
    #[serde(default)]
    pub active_connections: u64,
    #[serde(default)]
    pub online_users: u64,
    #[serde(default)]
    pub total_users: u64,
    #[serde(default)]
    pub enabled_users: u64,
    #[serde(default)]
    pub total_topics: u64,
    #[serde(default)]
    pub total_messages: u64,
    #[serde(default)]
    pub auth_tokens: u64,
}

#[derive(Clone, Debug, Default)]
pub struct StatusSnapshot {
    pub checked_at: Option<String>,
    pub online: bool,
    pub latency_ms: u128,
    pub bootstrap_initialized: bool,
    pub superuser_count: u64,
    pub perf: Option<PerfSnapshot>,
    pub telemetry_total: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupManifest {
    pub version: u32,
    pub created_at: String,
    pub app_version: String,
    #[serde(default)]
    pub sqlite_file: Option<String>,
    #[serde(default)]
    pub include_uploads: bool,
    #[serde(default)]
    pub config: LauncherConfig,
    #[serde(default)]
    pub files: Vec<BackupFileEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupInfo {
    pub path: String,
    pub created_at: String,
    pub sqlite_included: bool,
    pub uploads_included: bool,
    pub files: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct RestoreOutcome {
    pub message: String,
    pub restored_config: Option<LauncherConfig>,
}

fn tail_chars(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut start = text.len().saturating_sub(max);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &text[start..])
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&next) = chars.peek() {
                    chars.next();
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else if ch != '\r' {
            out.push(ch);
        }
    }
    out
}

fn command_output(mut command: Command) -> Result<String, String> {
    platform::hide_window(&mut command);
    let output = command.output().map_err(|e| e.to_string())?;
    let stdout = strip_ansi(&String::from_utf8_lossy(&output.stdout));
    let stderr = strip_ansi(&String::from_utf8_lossy(&output.stderr));
    let combined = if stderr.trim().is_empty() {
        stdout
    } else if stdout.trim().is_empty() {
        stderr
    } else {
        format!("{stdout}\n{stderr}")
    };
    if output.status.success() {
        Ok(tail_chars(&combined, OUTPUT_TAIL_CHARS))
    } else {
        Err(format!(
            "command failed ({})：\n{}",
            output.status,
            tail_chars(&combined, OUTPUT_TAIL_CHARS)
        ))
    }
}

pub fn build_server(project_root: &Path) -> Result<String, String> {
    if !project_root.join("Cargo.toml").is_file() {
        return Err(format!(
            "Cargo workspace not found at {} (set Project root in Server Config)",
            project_root.display()
        ));
    }
    let mut command = Command::new("cargo");
    command
        .args([
            "build",
            "--release",
            "-p",
            "restsend-backend",
            "--bin",
            "restsend-backend",
        ])
        .current_dir(project_root)
        .env("CARGO_INCREMENTAL", "0");
    command_output(command)
}

pub fn spawn_server(config: &LauncherConfig) -> Result<(Child, PathBuf), String> {
    let binary = config.resolve_server_binary().ok_or_else(|| {
        format!(
            "server binary not found. Build it or set Server binary. Expected: {}",
            config.expected_server_binary().display()
        )
    })?;
    let working_dir = config.resolved_working_dir(&binary);
    let log_path = PathBuf::from(config.log_file.trim());
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(config.data_dir.trim()).map_err(|e| e.to_string())?;
    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| e.to_string())?;
    let stderr_file = log_file.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(&binary);
    command
        .current_dir(&working_dir)
        .envs(config.env_vars())
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(stderr_file));
    platform::hide_window(&mut command);
    let child = command
        .spawn()
        .map_err(|e| format!("failed to start {}: {e}", binary.display()))?;
    Ok((child, log_path))
}

pub fn stop_server(child: &mut Child) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = {
            let mut kill = Command::new("taskkill");
            kill.args(["/PID", &child.id().to_string(), "/T", "/F"]);
            platform::hide_window(&mut kill);
            kill.output()
        };
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

pub fn run_migration(config: &LauncherConfig) -> Result<String, String> {
    let binary = config.resolve_server_binary().ok_or_else(|| {
        format!(
            "server binary not found: {}",
            config.expected_server_binary().display()
        )
    })?;
    let working_dir = config.resolved_working_dir(&binary);
    let mut command = Command::new(binary);
    command
        .current_dir(working_dir)
        .envs(config.migration_env_vars());
    command_output(command)
}

pub fn tail_file(path: &Path, max_bytes: u64) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes);
    let _ = file.seek(SeekFrom::Start(start));
    let mut buf = Vec::new();
    let _ = file.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    if start > 0 {
        if let Some(pos) = text.find('\n') {
            return text[pos + 1..].to_string();
        }
    }
    text.to_string()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn copy_file_with_entry(
    source: &Path,
    target: &Path,
    rel: &str,
    entries: &mut Vec<BackupFileEntry>,
) -> Result<u64, String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::copy(source, target).map_err(|e| e.to_string())?;
    let size = fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    let sha256 = sha256_file(target)?;
    entries.push(BackupFileEntry {
        path: rel.to_string(),
        size,
        sha256,
    });
    Ok(size)
}

fn copy_dir_recursive(
    source: &Path,
    target: &Path,
    rel_prefix: &str,
    entries: &mut Vec<BackupFileEntry>,
) -> Result<u64, String> {
    let mut total = 0u64;
    let mut stack = vec![(source.to_path_buf(), target.to_path_buf(), rel_prefix.to_string())];
    while let Some((src_dir, dst_dir, rel)) = stack.pop() {
        fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(&src_dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().to_string();
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if file_type.is_dir() {
                stack.push((path, dst_dir.join(&name), child_rel));
            } else if file_type.is_file() {
                total += copy_file_with_entry(&path, &dst_dir.join(&name), &child_rel, entries)?;
            }
        }
    }
    Ok(total)
}

pub fn attachments_dir() -> PathBuf {
    std::env::temp_dir().join("restsend-backend-uploads")
}

pub fn create_backup(config: &LauncherConfig) -> Result<BackupInfo, String> {
    let backup_root = PathBuf::from(config.backup_dir.trim());
    fs::create_dir_all(&backup_root).map_err(|e| e.to_string())?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut dir = backup_root.join(format!("restsend-backup-{stamp}"));
    let mut suffix = 1;
    while dir.exists() {
        dir = backup_root.join(format!("restsend-backup-{stamp}-{suffix}"));
        suffix += 1;
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut total_bytes = 0u64;

    let config_json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    let config_dest = dir.join("launcher.json");
    fs::write(&config_dest, &config_json).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&config_dest, fs::Permissions::from_mode(0o600));
    }
    entries.push(BackupFileEntry {
        path: "launcher.json".into(),
        size: config_json.len() as u64,
        sha256: sha256_file(&config_dest).unwrap_or_default(),
    });
    total_bytes += config_json.len() as u64;

    let mut sqlite_file = None;
    if let Some(db_path) = config.sqlite_path() {
        if db_path.is_file() {
            let name = db_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("restsend-server.db")
                .to_string();
            let rel = format!("database/{name}");
            total_bytes +=
                copy_file_with_entry(&db_path, &dir.join(&rel), &rel, &mut entries)?;
            sqlite_file = Some(rel);
        }
    }

    let uploads_src = attachments_dir();
    let mut uploads_included = false;
    if config.include_uploads_in_backup && uploads_src.is_dir() {
        let rel = "attachments";
        let bytes = copy_dir_recursive(
            &uploads_src,
            &dir.join(rel),
            rel,
            &mut entries,
        )?;
        total_bytes += bytes;
        uploads_included = true;
    }

    let manifest = BackupManifest {
        version: 1,
        created_at: Utc::now().to_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        sqlite_file,
        include_uploads: config.include_uploads_in_backup,
        config: config.clone(),
        files: entries.clone(),
    };
    let manifest_text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    let manifest_path = dir.join("manifest.json");
    fs::write(&manifest_path, manifest_text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(&manifest_path, fs::Permissions::from_mode(0o600));
        if let Some(rel) = &manifest.sqlite_file {
            let _ = fs::set_permissions(dir.join(rel), fs::Permissions::from_mode(0o600));
        }
    }
    Ok(BackupInfo {
        path: dir.to_string_lossy().to_string(),
        created_at: manifest.created_at,
        sqlite_included: manifest.sqlite_file.is_some(),
        uploads_included,
        files: entries.len() + 1,
        total_bytes,
    })
}

pub fn list_backups(backup_dir: &str) -> Vec<BackupInfo> {
    let root = PathBuf::from(backup_dir.trim());
    let Ok(read_dir) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join("manifest.json");
        let Ok(text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<BackupManifest>(&text) else {
            continue;
        };
        let files = manifest.files.len() + 1;
        let total_bytes = manifest
            .files
            .iter()
            .map(|f| f.size)
            .sum::<u64>()
            + fs::metadata(&manifest_path).map(|m| m.len()).unwrap_or(0);
        items.push(BackupInfo {
            path: path.to_string_lossy().to_string(),
            created_at: manifest.created_at.clone(),
            sqlite_included: manifest.sqlite_file.is_some(),
            uploads_included: manifest.include_uploads
                && path.join("attachments").is_dir(),
            files,
            total_bytes,
        });
    }
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    items
}

pub fn restore_backup(
    backup_path: &Path,
    config: &LauncherConfig,
    restore_config: bool,
) -> Result<RestoreOutcome, String> {
    let manifest_text = fs::read_to_string(backup_path.join("manifest.json"))
        .map_err(|e| format!("manifest.json not found in backup: {e}"))?;
    let manifest: BackupManifest =
        serde_json::from_str(&manifest_text).map_err(|e| format!("invalid manifest: {e}"))?;
    let mut messages = Vec::new();
    if let Some(rel) = manifest.sqlite_file.as_deref() {
        let src = backup_path.join(rel);
        if !src.is_file() {
            return Err(format!("backup database file missing: {}", src.display()));
        }
        let target = config
            .sqlite_path()
            .ok_or_else(|| "current config does not point to a SQLite database".to_string())?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if target.is_file() {
            let safety = target.with_extension(format!(
                "pre-restore-{}",
                Local::now().format("%Y%m%d-%H%M%S")
            ));
            fs::copy(&target, &safety).map_err(|e| e.to_string())?;
            messages.push(format!("current DB saved to {}", safety.display()));
        }
        fs::copy(&src, &target).map_err(|e| e.to_string())?;
        messages.push(format!("database restored to {}", target.display()));
    } else {
        messages.push("backup has no SQLite database file; DB unchanged".into());
    }

    let attachments_backup = backup_path.join("attachments");
    if attachments_backup.is_dir() {
        let target = attachments_dir();
        if target.exists() {
            let _ = fs::remove_dir_all(&target);
        }
        let mut ignored = Vec::new();
        copy_dir_recursive(&attachments_backup, &target, "", &mut ignored)?;
        messages.push(format!("attachments restored to {}", target.display()));
    }

    let restored_config = if restore_config {
        let mut cfg = manifest.config.clone();
        cfg.normalize();
        cfg.save()?;
        messages.push("launcher config restored from backup".into());
        Some(cfg)
    } else {
        None
    };
    Ok(RestoreOutcome {
        message: messages.join("\n"),
        restored_config,
    })
}

fn http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(2))
        .user_agent(format!("restsend-launcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

fn response_error(resp: reqwest::blocking::Response) -> String {
    let status = resp.status();
    let body = resp.text().unwrap_or_default();
    let message = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"));
    message
}

fn url_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn fetch_bootstrap(base_url: &str) -> Result<(bool, u64), String> {
    let client = http_client()?;
    let resp = client
        .get(format!("{base_url}/admin/api/bootstrap"))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let value: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    Ok((
        value
            .get("initialized")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        value
            .get("superuserCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
    ))
}

pub fn fetch_perf(base_url: &str, token: &str) -> Result<PerfSnapshot, String> {
    let client = http_client()?;
    let resp = client
        .get(format!("{base_url}/admin/api/perf"))
        .bearer_auth(token)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let value: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    Ok(PerfSnapshot {
        active_connections: value
            .get("activeConnections")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        online_users: value
            .get("onlineUsers")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        total_users: value
            .get("totalUsers")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        enabled_users: value
            .get("enabledUsers")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        total_topics: value
            .get("totalTopics")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        total_messages: value
            .get("totalMessages")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        auth_tokens: value
            .get("authTokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
    })
}

pub fn fetch_telemetry_total(base_url: &str, token: &str) -> Result<u64, String> {
    let client = http_client()?;
    let resp = client
        .get(format!("{base_url}/admin/api/telemetry?limit=1"))
        .bearer_auth(token)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let value: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    Ok(value.get("total").and_then(|v| v.as_u64()).unwrap_or(0))
}

pub fn probe_status(base_url: &str, token: Option<&str>) -> StatusSnapshot {
    let mut snapshot = StatusSnapshot {
        checked_at: Some(Local::now().format("%H:%M:%S").to_string()),
        ..StatusSnapshot::default()
    };
    let client = match http_client() {
        Ok(client) => client,
        Err(error) => {
            snapshot.error = Some(error);
            return snapshot;
        }
    };
    let started = Instant::now();
    match client.get(format!("{base_url}/api/health")).send() {
        Ok(resp) if resp.status().is_success() => {
            snapshot.online = true;
            snapshot.latency_ms = started.elapsed().as_millis();
        }
        Ok(resp) => {
            snapshot.error = Some(format!("health HTTP {}", resp.status()));
            return snapshot;
        }
        Err(error) => {
            snapshot.error = Some(error.to_string());
            return snapshot;
        }
    }
    if let Ok((initialized, superuser_count)) = fetch_bootstrap(base_url) {
        snapshot.bootstrap_initialized = initialized;
        snapshot.superuser_count = superuser_count;
    }
    if let Some(token) = token.filter(|t| !t.trim().is_empty()) {
        if let Ok(perf) = fetch_perf(base_url, token) {
            snapshot.perf = Some(perf);
        }
        if let Ok(total) = fetch_telemetry_total(base_url, token) {
            snapshot.telemetry_total = Some(total);
        }
    }
    snapshot
}

pub fn admin_login(base_url: &str, user: &str, password: &str) -> Result<String, String> {
    let client = http_client()?;
    let resp = client
        .post(format!("{base_url}/auth/login"))
        .json(&serde_json::json!({
            "email": user.trim(),
            "password": password,
            "remember": true
        }))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let value: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    let token = value
        .get("token")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "login response has no token".to_string())?;
    // Verify the account has administrator access.
    fetch_perf(base_url, &token).map_err(|_| "logged in, but this account is not an administrator".to_string())?;
    Ok(token)
}

pub fn bootstrap_admin(
    base_url: &str,
    bootstrap_token: &str,
    user: &str,
    display_name: &str,
    password: &str,
) -> Result<String, String> {
    let client = http_client()?;
    let mut request = client
        .post(format!("{base_url}/admin/api/bootstrap"))
        .json(&serde_json::json!({
            "userId": user.trim(),
            "displayName": if display_name.trim().is_empty() { user.trim() } else { display_name.trim() },
            "password": password
        }));
    if !bootstrap_token.trim().is_empty() {
        request = request.header("X-Bootstrap-Token", bootstrap_token.trim());
    }
    let resp = request.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let value: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    value
        .get("token")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "bootstrap response has no token".to_string())
}

pub fn update_admin_account(
    base_url: &str,
    token: &str,
    user_id: &str,
    display_name: &str,
    new_password: &str,
) -> Result<String, String> {
    let client = http_client()?;
    let mut body = serde_json::Map::new();
    if !display_name.trim().is_empty() {
        body.insert(
            "displayName".into(),
            serde_json::Value::String(display_name.trim().to_string()),
        );
    }
    if !new_password.is_empty() {
        body.insert(
            "password".into(),
            serde_json::Value::String(new_password.to_string()),
        );
    }
    if body.is_empty() {
        return Err("nothing to update".into());
    }
    let resp = client
        .post(format!(
            "{base_url}/open/user/update/{}",
            url_segment(user_id.trim())
        ))
        .bearer_auth(token)
        .json(&serde_json::Value::Object(body))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    Ok("administrator account updated".into())
}

pub fn create_admin_account(
    base_url: &str,
    token: &str,
    new_user: &str,
    display_name: &str,
    password: &str,
) -> Result<String, String> {
    if new_user.trim().is_empty() || password.is_empty() {
        return Err("new admin user id and password are required".into());
    }
    let client = http_client()?;
    let resp = client
        .post(format!(
            "{base_url}/open/user/register/{}",
            url_segment(new_user.trim())
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({
            "displayName": if display_name.trim().is_empty() { new_user.trim() } else { display_name.trim() },
            "password": password
        }))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    let resp = client
        .post(format!(
            "{base_url}/open/user/staff/{}",
            url_segment(new_user.trim())
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({"isStaff": true}))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(response_error(resp));
    }
    Ok(format!("administrator '{}' created", new_user.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rslauncher-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn backup_and_restore_sqlite_database() {
        let root = temp_dir("backup");
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        let db = data.join("restsend.db");
        fs::write(&db, b"original database").unwrap();
        let backup_dir = root.join("backups");
        let mut config = LauncherConfig::default();
        config.data_dir = data.to_string_lossy().to_string();
        config.database_url = format!("sqlite://{}?mode=rwc", db.display());
        config.backup_dir = backup_dir.to_string_lossy().to_string();
        config.log_file = data.join("server.log").to_string_lossy().to_string();
        config.env_file = data.join("server.env").to_string_lossy().to_string();
        config.include_uploads_in_backup = false;

        let info = create_backup(&config).unwrap();
        assert!(info.sqlite_included);
        let manifest = fs::read_to_string(Path::new(&info.path).join("manifest.json")).unwrap();
        assert!(manifest.contains("restsend.db"));
        let backups = list_backups(&config.backup_dir);
        assert_eq!(backups.len(), 1);

        fs::write(&db, b"changed database").unwrap();
        let outcome = restore_backup(Path::new(&info.path), &config, false).unwrap();
        assert!(outcome.message.contains("database restored"));
        assert_eq!(fs::read(&db).unwrap(), b"original database");
        let safety = fs::read_dir(&data)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("pre-restore"));
        assert!(safety, "restore should keep a pre-restore copy");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn backup_restores_config_when_requested() {
        let root = temp_dir("restorecfg");
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        let mut config = LauncherConfig::default();
        config.data_dir = data.to_string_lossy().to_string();
        config.database_url = format!("sqlite://{}?mode=rwc", data.join("db.sqlite").display());
        fs::write(data.join("db.sqlite"), b"db").unwrap();
        config.backup_dir = root.join("backups").to_string_lossy().to_string();
        config.log_file = data.join("log").to_string_lossy().to_string();
        config.env_file = data.join("env").to_string_lossy().to_string();
        config.include_uploads_in_backup = false;
        config.admin_user = "backup-admin".into();
        let info = create_backup(&config).unwrap();
        config.admin_user = "changed-admin".into();
        let outcome = restore_backup(Path::new(&info.path), &config, true).unwrap();
        let restored = outcome.restored_config.expect("config restored");
        assert_eq!(restored.admin_user, "backup-admin");
        let _ = fs::remove_dir_all(root);
    }
}
