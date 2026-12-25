//! Durable diagnostic telemetry inspired by `restsend-call`.
//!
//! Events are written to a local outbox first (JSON, `0600` on Unix), then a
//! background worker compresses them with gzip and posts them to the OEM
//! `telemetry_url` with retry/backoff. Permanent 4xx rejections are dropped;
//! network failures stay on disk for the next launch. No message bodies,
//! passwords or tokens are ever included.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bootstrap;
use crate::build_info;

const MAX_PENDING: usize = 200;
const MAX_DETAIL_BYTES: usize = 16 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 10;

#[derive(Clone, Debug)]
pub struct Config {
    pub enabled: bool,
    pub url: String,
    pub environment: String,
    pub oem: String,
    pub data_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            environment: bootstrap::DEFAULT_ENVIRONMENT.into(),
            oem: bootstrap::DEFAULT_OEM_NAME.into(),
            data_dir: crate::platform::data_dir(),
        }
    }
}

impl Config {
    pub fn from_current(settings_enabled: bool) -> Self {
        let boot = bootstrap::load();
        Self {
            enabled: settings_enabled && boot.telemetry_enabled(),
            url: boot.telemetry_url().to_string(),
            environment: boot.environment().to_string(),
            oem: boot.oem_name().to_string(),
            data_dir: crate::platform::data_dir(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    id: String,
    event: String,
    ts: i64,
    #[serde(default)]
    attempts: u32,
    #[serde(default)]
    next_attempt: i64,
    body: String,
}

static CONFIG: OnceLock<RwLock<Config>> = OnceLock::new();
static WORKER_STARTED: OnceLock<()> = OnceLock::new();
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

fn config_lock() -> &'static RwLock<Config> {
    CONFIG.get_or_init(|| RwLock::new(Config::default()))
}

pub fn configure(config: Config) {
    if let Ok(mut guard) = config_lock().write() {
        *guard = config;
    }
    start_worker();
}

pub fn update_enabled(enabled: bool) {
    if let Ok(mut guard) = config_lock().write() {
        guard.enabled = enabled && bootstrap::load().telemetry_enabled();
    }
    start_worker();
}

pub fn is_enabled() -> bool {
    let cfg = config_lock().read().ok();
    cfg.is_some_and(|c| c.enabled && !c.url.trim().is_empty())
}

fn start_worker() {
    if WORKER_STARTED.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("restsend-telemetry".into())
        .spawn(|| {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
                    .user_agent(build_info::user_agent())
                    .build();
                loop {
                    if let Ok(client) = &client {
                        drain(client).await;
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            });
        });
}

/// Enqueue a diagnostic event without blocking the caller.
pub fn record(event: &str, detail: Value) {
    let cfg = match config_lock().read() {
        Ok(c) => c.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    if !cfg.enabled || cfg.url.trim().is_empty() {
        return;
    }
    if let Err(error) = enqueue(&cfg, event, detail) {
        eprintln!("restsend-desktop: telemetry enqueue failed ({event}): {error}");
    }
}

pub fn pending_count() -> usize {
    let cfg = match config_lock().read() {
        Ok(c) => c.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    pending_files(&cfg.data_dir).len()
}

fn pending_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("telemetry").join("pending")
}

fn pending_files(data_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(pending_dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
}

fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

fn truncate_value(mut value: Value) -> Value {
    fn walk(v: &mut Value, budget: &mut usize) {
        match v {
            Value::String(s) => {
                if s.len() > *budget {
                    let mut end = (*budget).min(s.len());
                    while end > 0 && !s.is_char_boundary(end) {
                        end -= 1;
                    }
                    s.truncate(end);
                }
                *budget = budget.saturating_sub(s.len());
            }
            Value::Array(items) => {
                for item in items.iter_mut().take(50) {
                    walk(item, budget);
                }
            }
            Value::Object(map) => {
                for (k, v) in map.iter_mut().take(50) {
                    if k.len() > 128 {
                        *budget = budget.saturating_sub(k.len());
                    }
                    walk(v, budget);
                }
            }
            _ => {}
        }
    }
    let mut budget = MAX_DETAIL_BYTES;
    walk(&mut value, &mut budget);
    value
}

fn enqueue(cfg: &Config, event: &str, detail: Value) -> Result<PathBuf, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = pending_dir(&cfg.data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(
            &cfg.data_dir.join("telemetry"),
            fs::Permissions::from_mode(0o700),
        );
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let id = format!("{now_ms:013x}-{:x}-{seq:x}", std::process::id());
    let ts = now_unix();
    let detail = truncate_value(detail);
    let context = serde_json::json!({
        "app": "restsend-desktop",
        "version": build_info::version(),
        "build_date": build_info::build_date(),
        "build_time": build_info::build_time(),
        "git_commit": build_info::git_commit(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "environment": cfg.environment,
        "oem": cfg.oem,
    });
    let body = serde_json::to_string_pretty(&serde_json::json!({
        "context": context,
        "event": event,
        "ts": ts,
        "detail": detail,
    }))
    .map_err(|e| e.to_string())?;
    let pending = Pending {
        id: id.clone(),
        event: event.to_string(),
        ts,
        attempts: 0,
        next_attempt: 0,
        body,
    };
    let mut existing = pending_files(&cfg.data_dir);
    while existing.len() >= MAX_PENDING {
        if let Some(oldest) = existing.first().cloned() {
            let _ = fs::remove_file(oldest);
            existing.remove(0);
        } else {
            break;
        }
    }
    let path = dir.join(format!("{id}.json"));
    write_pending(&path, &pending)?;
    Ok(path)
}

fn write_pending(path: &Path, pending: &Pending) -> Result<(), String> {
    let bytes = serde_json::to_vec(pending).map_err(|e| e.to_string())?;
    let temp = path.with_extension("tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temp, path).map_err(|e| e.to_string())?;
    Ok(())
}

async fn drain(client: &reqwest::Client) {
    let cfg = match config_lock().read() {
        Ok(c) => c.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    if !cfg.enabled || cfg.url.trim().is_empty() {
        return;
    }
    let now = now_unix();
    for path in pending_files(&cfg.data_dir).into_iter().take(20) {
        let raw = match fs::read(&path) {
            Ok(raw) => raw,
            Err(_) => continue,
        };
        let mut pending: Pending = match serde_json::from_slice(&raw) {
            Ok(p) => p,
            Err(_) => {
                let _ = fs::remove_file(&path);
                continue;
            }
        };
        if pending.next_attempt > now {
            continue;
        }
        match deliver(client, &cfg, &pending).await {
            Ok(()) => {
                let _ = fs::remove_file(&path);
            }
            Err((error, permanent)) => {
                if permanent {
                    let _ = fs::remove_file(&path);
                    eprintln!("restsend-desktop: telemetry event {} dropped after permanent rejection: {error}", pending.event);
                } else {
                    pending.attempts = pending.attempts.saturating_add(1);
                    let delay = 2_i64.saturating_pow(pending.attempts.min(8)).min(300);
                    pending.next_attempt = now_unix().saturating_add(delay);
                    if let Err(save_error) = write_pending(&path, &pending) {
                        eprintln!(
                            "restsend-desktop: telemetry retry scheduling failed: {save_error}"
                        );
                    }
                    eprintln!(
                        "restsend-desktop: telemetry event {} delivery failed; will retry: {error}",
                        pending.event
                    );
                }
            }
        }
    }
}

async fn deliver(
    client: &reqwest::Client,
    cfg: &Config,
    pending: &Pending,
) -> Result<(), (String, bool)> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(pending.body.as_bytes())
        .map_err(|e| (e.to_string(), false))?;
    let gz = encoder.finish().map_err(|e| (e.to_string(), false))?;
    let now = now_unix();
    let req = client
        .post(cfg.url.trim())
        .header("Content-Type", "application/gzip")
        .header("X-Restsend-Log-Kind", "task")
        .header("X-Restsend-Log-Event", ascii_header(&pending.event, 64))
        .header(
            "X-Restsend-Version",
            ascii_header(build_info::version(), 32),
        )
        .header(
            "X-Restsend-Build",
            ascii_header(build_info::build_date(), 32),
        )
        .header(
            "X-Restsend-Build-Time",
            ascii_header(build_info::build_time(), 40),
        )
        .header(
            "X-Restsend-Git-Commit",
            ascii_header(build_info::git_commit(), 64),
        )
        .header("X-Restsend-Os", ascii_header(std::env::consts::OS, 32))
        .header("X-Restsend-Arch", ascii_header(std::env::consts::ARCH, 32))
        .header("X-Restsend-Env", ascii_header(&cfg.environment, 32))
        .header("X-Restsend-Oem", ascii_header(&cfg.oem, 64))
        .header("X-Restsend-Report-Id", ascii_header(&pending.id, 64))
        .query(&[
            ("kind", "task"),
            ("event", pending.event.as_str()),
            ("version", build_info::version()),
            ("build", build_info::build_date()),
            ("build_time", build_info::build_time()),
            ("git_commit", build_info::git_commit()),
            ("os", std::env::consts::OS),
            ("arch", std::env::consts::ARCH),
            ("env", cfg.environment.as_str()),
            ("oem", cfg.oem.as_str()),
            ("ts", &now.to_string()),
            ("report_id", pending.id.as_str()),
        ])
        .body(gz);
    let resp = req.send().await.map_err(|e| (e.to_string(), false))?;
    let status = resp.status();
    if status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        if let Ok(json) = serde_json::from_str::<Value>(&body) {
            if json.get("ok").is_some_and(|v| v == &Value::Bool(false)) {
                return Err(("telemetry collector rejected report".into(), true));
            }
        }
        return Ok(());
    }
    let permanent = matches!(
        status.as_u16(),
        400 | 401 | 403 | 404 | 405 | 410 | 413 | 415 | 422
    );
    Err((format!("HTTP {status}"), permanent))
}

fn ascii_header(value: &str, max: usize) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .take(max)
        .collect()
}

/// Record uncaught panics as durable events for next-launch delivery.
pub fn install_panic_hook() {
    if PANIC_HOOK_INSTALLED.set(()).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        record(
            "panic",
            serde_json::json!({"message": payload, "location": location}),
        );
        previous(info);
    }));
}

/// Send a small manual test event (from Settings → About).
pub fn record_manual_test() -> bool {
    if !is_enabled() {
        return false;
    }
    record("manual_test", serde_json::json!({"source": "settings"}));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_roundtrip_payload() {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"telemetry test").unwrap();
        let gz = enc.finish().unwrap();
        let mut dec = flate2::read::GzDecoder::new(&gz[..]);
        let mut out = String::new();
        std::io::Read::read_to_string(&mut dec, &mut out).unwrap();
        assert_eq!(out, "telemetry test");
    }

    #[test]
    fn ascii_headers_are_safe() {
        assert_eq!(ascii_header("中文\nvalue", 12), "???value");
        assert_eq!(ascii_header("stable", 32), "stable");
    }

    #[test]
    fn outbox_limits_and_drops_oldest() {
        let dir = std::env::temp_dir().join(format!("rsdesk-tel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg = Config {
            enabled: true,
            url: "http://127.0.0.1:1/report".into(),
            environment: "test".into(),
            oem: "RestSend".into(),
            data_dir: dir.clone(),
        };
        for i in 0..(MAX_PENDING + 2) {
            let _ = enqueue(&cfg, "test_event", serde_json::json!({"i": i}));
        }
        assert_eq!(pending_files(&cfg.data_dir).len(), MAX_PENDING);
        let _ = fs::remove_dir_all(dir);
    }
}
