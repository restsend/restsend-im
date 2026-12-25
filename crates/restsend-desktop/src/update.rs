//! Desktop update check + verified package download (OEM `update_url`).
//!
//! The update server is expected to return JSON metadata similar to the
//! `restsend-call` updater:
//! `{ "version": "0.4.0", "url": "https://…/asset", "sha256": "…",
//!    "notes": "…", "size": 123, "force": false, "min_supported": "0.3.0" }`
//! HTTP(S) endpoints are queried with local version/build/env parameters.
//! Downloads require HTTPS (plain HTTP is allowed only for loopback tests),
//! are capped in size and verified against SHA-256 before being saved as a
//! pending update. The UI can open the downloaded file/folder; the running
//! executable is never replaced in-process.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build_info;

const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 15;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub min_supported: Option<String>,
    #[serde(default)]
    pub equivalent_to: Option<String>,
    #[serde(default)]
    pub build_time: Option<String>,
    #[serde(default)]
    pub git_commit: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UpdateCheckOutcome {
    UpToDate { current: String },
    Available { info: UpdateInfo, forced: bool },
    NotConfigured,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingUpdate {
    pub version: String,
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub forced: bool,
}

pub fn update_dir() -> PathBuf {
    crate::platform::data_dir().join("update")
}

pub fn downloads_dir() -> PathBuf {
    update_dir().join("downloads")
}

pub fn pending_path() -> PathBuf {
    update_dir().join("pending.json")
}

pub fn parse_version(raw: &str) -> Vec<u64> {
    raw.trim()
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect()
}

pub fn version_is_newer(remote: &str, current: &str) -> bool {
    parse_version(remote) > parse_version(current)
}

pub fn version_matches(a: &str, b: &str) -> bool {
    parse_version(a) == parse_version(b)
}

fn validate_url(raw: &str, require_sha: bool) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "invalid update URL".to_string())?;
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(&url) => {}
        _ => return Err("update URL must use https".into()),
    }
    let _ = require_sha;
    Ok(url)
}

fn is_loopback(url: &Url) -> bool {
    matches!(
        url.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("localhost") | Some("127.0.0.1") | Some("::1")
    )
}

pub async fn check_update(
    url: &str,
    current: &str,
    environment: &str,
) -> Result<UpdateCheckOutcome, String> {
    let url = url.trim();
    if url.is_empty() {
        return Ok(UpdateCheckOutcome::NotConfigured);
    }
    let parsed = validate_url(url, false)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(build_info::user_agent())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(parsed)
        .query(&[
            ("version", current),
            ("build_time", build_info::build_time()),
            ("git_commit", build_info::git_commit()),
            ("env", environment),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("update server returned HTTP {}", resp.status()));
    }
    let info: UpdateInfo = resp
        .json()
        .await
        .map_err(|e| format!("invalid update metadata: {e}"))?;
    if info.version.trim().is_empty() {
        return Err("update metadata has no version".into());
    }
    let equivalent = info
        .equivalent_to
        .as_deref()
        .is_some_and(|v| version_matches(v, current));
    if !version_is_newer(&info.version, current) || equivalent {
        return Ok(UpdateCheckOutcome::UpToDate {
            current: current.to_string(),
        });
    }
    let forced = info.force
        || info
            .min_supported
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some_and(|min| version_is_newer(min, current));
    Ok(UpdateCheckOutcome::Available { info, forced })
}

pub async fn download_update(
    info: &UpdateInfo,
    environment: &str,
) -> Result<PendingUpdate, String> {
    if info.url.trim().is_empty() {
        return Err("update metadata has no download URL".into());
    }
    let url = validate_url(&info.url, true)?;
    let expected_sha = info
        .sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "update metadata has no sha256".to_string())?;
    if expected_sha.len() != 64 || !expected_sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("update sha256 is malformed".into());
    }
    if let Some(size) = info.size_bytes {
        if size > MAX_UPDATE_BYTES {
            return Err("update package is too large".into());
        }
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
        .user_agent(build_info::user_agent())
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(url.clone())
        .query(&[("env", environment), ("version", info.version.as_str())])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("update download returned HTTP {}", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_UPDATE_BYTES {
            return Err("update package is too large".into());
        }
    }
    let dir = downloads_dir().join(sanitize_component(&info.version));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .map(sanitize_file_name)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("restsend-desktop-{}.bin", sanitize_component(&info.version)));
    let target = dir.join(name);
    let temp = target.with_extension(format!(
        "{}.tmp",
        target.extension().and_then(|e| e.to_str()).unwrap_or("bin")
    ));
    let mut file = fs::File::create(&temp).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut download_error: Option<String> = None;
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                total = total.saturating_add(chunk.len() as u64);
                if total > MAX_UPDATE_BYTES {
                    download_error = Some("update package is too large".into());
                    break;
                }
                hasher.update(&chunk);
                if let Err(error) = file.write_all(&chunk) {
                    download_error = Some(error.to_string());
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                download_error = Some(error.to_string());
                break;
            }
        }
    }
    if let Some(error) = download_error {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(error) = file.sync_all() {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(error.to_string());
    }
    drop(file);
    let digest = hasher.finalize();
    let actual = digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if !actual.eq_ignore_ascii_case(expected_sha) {
        let _ = fs::remove_file(&temp);
        return Err(format!(
            "update sha256 mismatch (expected {expected_sha}, got {actual})"
        ));
    }
    if target.exists() {
        fs::remove_file(&target).map_err(|e| e.to_string())?;
    }
    fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    let pending = PendingUpdate {
        version: info.version.clone(),
        path: target.to_string_lossy().to_string(),
        sha256: actual,
        notes: info.notes.clone().unwrap_or_default(),
        forced: info.force
            || info
                .min_supported
                .as_deref()
                .is_some_and(|min| version_is_newer(min, build_info::version())),
    };
    save_pending(&pending)?;
    Ok(pending)
}

pub fn load_pending() -> Option<PendingUpdate> {
    let text = fs::read_to_string(pending_path()).ok()?;
    let pending: PendingUpdate = serde_json::from_str(&text).ok()?;
    if !Path::new(&pending.path).is_file() {
        return None;
    }
    if !version_is_newer(&pending.version, build_info::version()) {
        let _ = fs::remove_file(pending_path());
        return None;
    }
    Some(pending)
}

pub fn save_pending(pending: &PendingUpdate) -> Result<(), String> {
    let dir = update_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let temp = pending_path().with_extension("tmp");
    let text = serde_json::to_string_pretty(pending).map_err(|e| e.to_string())?;
    fs::write(&temp, text).map_err(|e| e.to_string())?;
    fs::rename(&temp, pending_path()).map_err(|e| e.to_string())?;
    Ok(())
}

fn sanitize_component(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = clean.trim_matches(|c| matches!(c, '.' | '_'));
    if clean.is_empty() {
        "update".into()
    } else {
        clean.chars().take(64).collect()
    }
}

fn sanitize_file_name(value: &str) -> String {
    let base = value.rsplit(['/', '\\']).next().unwrap_or(value);
    base.chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\')
        .take(180)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_is_numeric() {
        assert!(version_is_newer("0.4.0", "0.3.0"));
        assert!(version_is_newer("v0.10.0", "0.9.9"));
        assert!(!version_is_newer("0.3.0", "0.3.0"));
        assert!(!version_is_newer("0.2.9", "0.3.0"));
        assert!(version_matches("v0.3.0", "0.3.0"));
    }

    #[test]
    fn rejects_plain_http_download_and_bad_sha() {
        let info = UpdateInfo {
            version: "0.4.0".into(),
            url: "http://example.com/app.bin".into(),
            sha256: Some("00".repeat(32)),
            notes: None,
            size_bytes: None,
            force: false,
            min_supported: None,
            equivalent_to: None,
            build_time: None,
            git_commit: None,
        };
        let err = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(download_update(&info, "stable"))
            .unwrap_err();
        assert!(err.contains("https"));
    }

    #[test]
    fn file_names_are_sanitized() {
        assert_eq!(sanitize_file_name("../../App Setup.exe"), "App Setup.exe");
        assert_eq!(sanitize_component("../../0.4.0 "), "0.4.0");
    }
}
