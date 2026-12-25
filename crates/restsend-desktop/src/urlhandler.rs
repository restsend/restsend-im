//! Deep-link (`restsend-im://`) parsing, OS registration and argv extraction.
//!
//! Supported actions (scheme/action case-insensitive):
//! - `restsend-im://oauth/callback?code=..&state=..` (SSO redirect)
//! - `restsend-im://send?to=<user-or-chat>&text=<message>[&account=<id>]`
//! - `restsend-im://chat?to=<user-or-chat>` (select/open a conversation)
//! - `restsend-im://compose?to=<user-or-chat>&text=<draft>` (select + prefill)
//! - `restsend-im://settings?tab=general|chat|files|accounts|contacts|tags|about`
//! - `restsend-im://search?q=<query>`
//! - `restsend-im://login`
//!
//! `send` only sends plain text to an existing chat or direct-chat target; it
//! never attaches local files or performs destructive operations. Unknown
//! actions are rejected. Schemes and `deny_actions` come from bootstrap.

use std::collections::BTreeMap;
use std::ffi::OsString;
#[cfg(all(unix, not(target_os = "macos")))]
use std::path::PathBuf;
use std::process::Command;

use crate::bootstrap;

pub const MAX_URL_TEXT_CHARS: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlAction {
    OAuthCallback {
        url: String,
    },
    Send {
        account: Option<String>,
        target: Option<String>,
        topic: Option<String>,
        text: String,
    },
    Chat {
        account: Option<String>,
        target: Option<String>,
        topic: Option<String>,
    },
    Compose {
        account: Option<String>,
        target: Option<String>,
        topic: Option<String>,
        text: String,
    },
    Settings {
        tab: Option<String>,
    },
    Search {
        query: String,
    },
    Login,
}

impl UrlAction {
    pub fn name(&self) -> &'static str {
        match self {
            UrlAction::OAuthCallback { .. } => "oauth_callback",
            UrlAction::Send { .. } => "send",
            UrlAction::Chat { .. } => "chat",
            UrlAction::Compose { .. } => "compose",
            UrlAction::Settings { .. } => "settings",
            UrlAction::Search { .. } => "search",
            UrlAction::Login => "login",
        }
    }
}

fn split_scheme(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.trim().split_once(':')?;
    let scheme = scheme.trim();
    let plausible = !scheme.is_empty()
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    plausible.then_some((scheme, rest))
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query(query: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(key).trim().to_ascii_lowercase();
        if !key.is_empty() {
            out.insert(key, percent_decode(value));
        }
    }
    out
}

fn param(params: &BTreeMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| params.get(*key))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_action_params(
    action: &str,
    params: &BTreeMap<String, String>,
) -> Result<UrlAction, String> {
    let account = param(params, &["account", "account_id", "accountid", "profile"]);
    let topic = param(params, &["topic", "topic_id", "topicid"]);
    let target = param(
        params,
        &[
            "to", "target", "user", "user_id", "userid", "peer", "chat", "chat_id", "chatid", "id",
        ],
    );
    let text = param(params, &["text", "message", "msg", "body", "content"]).unwrap_or_default();
    match action {
        "send" | "message" => {
            if !text.is_empty() && text.chars().count() > MAX_URL_TEXT_CHARS {
                return Err("message text is too long".into());
            }
            Ok(UrlAction::Send {
                account,
                target,
                topic,
                text,
            })
        }
        "chat" | "open" | "select" => Ok(UrlAction::Chat {
            account,
            target,
            topic,
        }),
        "compose" | "new" | "draft" => {
            if text.chars().count() > MAX_URL_TEXT_CHARS {
                return Err("draft text is too long".into());
            }
            Ok(UrlAction::Compose {
                account,
                target,
                topic,
                text,
            })
        }
        "settings" | "preferences" => {
            let tab = param(params, &["tab", "section", "page"]).map(|v| v.to_ascii_lowercase());
            Ok(UrlAction::Settings { tab })
        }
        "search" => Ok(UrlAction::Search {
            query: param(params, &["q", "query", "keyword", "text"]).unwrap_or_default(),
        }),
        "login" | "signin" => Ok(UrlAction::Login),
        other => Err(format!("unsupported URL action: {other}")),
    }
}

/// Parse a deep link using an explicit scheme allowlist. Unknown scheme is
/// ignored (`Ok(None)`); malformed/unknown actions on an allowed scheme are
/// returned as an error for user feedback.
pub fn parse_with_schemes(url: &str, schemes: &[String]) -> Result<Option<UrlAction>, String> {
    let Some((scheme, rest)) = split_scheme(url) else {
        return Ok(None);
    };
    if !schemes.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        return Ok(None);
    }
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let without_fragment = rest.split('#').next().unwrap_or(rest);
    let (path, query) = match without_fragment.split_once('?') {
        Some((path, query)) => (path, query),
        None => (without_fragment, ""),
    };
    let action = path.trim_matches('/').trim().to_ascii_lowercase();
    if action.is_empty() {
        return Ok(None);
    }
    if action == "oauth/callback" || action == "sso/callback" || action == "oauth" {
        return Ok(Some(UrlAction::OAuthCallback {
            url: url.trim().to_string(),
        }));
    }
    let params = parse_query(query);
    parse_action_params(&action, &params).map(Some)
}

/// Parse a deep link using the active bootstrap config.
pub fn parse(url: &str) -> Result<Option<UrlAction>, String> {
    let boot = bootstrap::load();
    let schemes = boot.url_schemes();
    if schemes.is_empty() {
        return Ok(None);
    }
    let action = parse_with_schemes(url, &schemes)?;
    if let Some(action) = &action {
        if !boot.url_action_allowed(action.name()) {
            return Err(format!("URL action '{}' is disabled", action.name()));
        }
    }
    Ok(action)
}

fn matches_scheme(url: &str, schemes: &[String]) -> bool {
    split_scheme(url)
        .map(|(scheme, _)| schemes.iter().any(|s| s.eq_ignore_ascii_case(scheme)))
        .unwrap_or(false)
}

/// Extract URL-scheme launch arguments (`--url <url>`, `--url=<url>`, or a
/// positional `restsend-im://...`). Used for both cold launch and forwarded
/// activations from the single-instance channel.
pub fn urls_from_args<I, S>(args: I, schemes: &[String]) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        if arg == "--url" {
            if let Some(next) = args.get(i + 1) {
                let value = next.to_string_lossy().trim().to_string();
                if !value.is_empty() && !value.starts_with("--") {
                    out.push(value);
                    i += 2;
                    continue;
                }
            }
        } else if let Some(rest) = arg.strip_prefix("--url=") {
            let value = rest.trim();
            if !value.is_empty() {
                out.push(value.to_string());
            }
        } else if matches_scheme(&arg, schemes) {
            out.push(arg.trim().to_string());
        }
        i += 1;
    }
    out
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn desktop_exec_quote(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn linux_desktop_entry(schemes: &[String], exe: &str) -> String {
    let mime = schemes
        .iter()
        .map(|s| format!("x-scheme-handler/{}", s.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join(";");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=RestSend Desktop\n\
         Comment=RestSend Desktop URL handler\n\
         Exec={} %u\n\
         MimeType={mime};\n\
         NoDisplay=true\n\
         Terminal=false\n\
         StartupNotify=false\n",
        desktop_exec_quote(exe)
    )
}

fn unique_schemes(schemes: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for scheme in schemes {
        let scheme = scheme.trim().trim_end_matches(':').to_ascii_lowercase();
        if !scheme.is_empty() && !out.contains(&scheme) {
            out.push(scheme);
        }
    }
    out
}

/// Register all configured schemes with the operating system (best effort).
pub fn register_all(schemes: &[String]) -> Result<(), String> {
    let schemes = unique_schemes(schemes);
    if schemes.is_empty() {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        register_macos(&schemes)?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        register_linux(&schemes)?;
    }
    #[cfg(windows)]
    {
        register_windows(&schemes)?;
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn register_linux(schemes: &[String]) -> Result<(), String> {
    const DESKTOP_NAME: &str = "restsend-desktop-url.desktop";
    let exe = std::env::current_exe()
        .ok()
        .or_else(|| std::env::args_os().next().map(PathBuf::from))
        .ok_or_else(|| "cannot determine executable path".to_string())?;
    let exe = exe.to_string_lossy();
    let desktop_dir = match std::env::var("XDG_DATA_HOME") {
        Ok(value) if !value.trim().is_empty() => PathBuf::from(value).join("applications"),
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".local/share/applications")
        }
    };
    std::fs::create_dir_all(&desktop_dir).map_err(|e| e.to_string())?;
    let desktop_path = desktop_dir.join(DESKTOP_NAME);
    std::fs::write(&desktop_path, linux_desktop_entry(schemes, &exe)).map_err(|e| e.to_string())?;
    for scheme in schemes {
        let _ = Command::new("xdg-mime")
            .args([
                "default",
                DESKTOP_NAME,
                &format!("x-scheme-handler/{scheme}"),
            ])
            .status();
    }
    let _ = Command::new("update-desktop-database")
        .arg(&desktop_dir)
        .status();
    Ok(())
}

#[cfg(target_os = "macos")]
fn register_macos(schemes: &[String]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    const APP_NAME: &str = "RestSend Desktop.app";
    const BUNDLE_ID: &str = "cn.ruzhila.restsend.desktop";
    let app = crate::platform::data_dir().join(APP_NAME);
    let contents = app.join("Contents");
    let macos_dir = contents.join("MacOS");
    std::fs::create_dir_all(&macos_dir).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let launcher = macos_dir.join("restsend-desktop");
    let script = format!("#!/bin/bash\nexec \"{}\" \"$@\"\n", exe.display());
    std::fs::write(&launcher, script).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755));
    let mut scheme_xml = String::new();
    for scheme in schemes {
        scheme_xml.push_str(&format!("          <string>{scheme}</string>\n"));
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>restsend-desktop</string>
  <key>CFBundleIdentifier</key>
  <string>{BUNDLE_ID}</string>
  <key>CFBundleName</key>
  <string>RestSend Desktop</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>{version}</string>
  <key>CFBundleVersion</key>
  <string>{version}</string>
  <key>LSMultipleInstancesProhibited</key>
  <true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>RestSend IM URL</string>
      <key>CFBundleURLSchemes</key>
      <array>
{scheme_xml}      </array>
    </dict>
  </array>
</dict>
</plist>
"#,
        version = crate::build_info::version()
    );
    std::fs::write(contents.join("Info.plist"), plist).map_err(|e| e.to_string())?;
    let lsregister = std::path::Path::new(
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
    );
    if lsregister.exists() {
        let _ = Command::new(lsregister)
            .args(["-f", "-R"])
            .arg(&app)
            .status();
    }
    Ok(())
}

#[cfg(windows)]
fn register_windows(schemes: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    for scheme in schemes {
        let base = format!(r"HKCU\Software\Classes\{scheme}");
        silent_reg(&[
            "add",
            &base,
            "/ve",
            "/d",
            &format!("URL:{scheme} Protocol"),
            "/f",
        ])?;
        silent_reg(&["add", &base, "/v", "URL Protocol", "/d", "", "/f"])?;
        silent_reg(&[
            "add",
            &format!(r"{base}\shell\open\command"),
            "/ve",
            "/d",
            &cmd,
            "/f",
        ])?;
    }
    Ok(())
}

#[cfg(windows)]
fn silent_reg(args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("reg add failed: {args:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schemes() -> Vec<String> {
        vec!["restsend-im".into(), "custom".into()]
    }

    #[test]
    fn parses_send_message_with_target_and_account() {
        let action = parse_with_schemes(
            "RESTSEND-IM://send?to=alice%40example.com&text=Hello%20World%2B1&account=bob",
            &schemes(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            action,
            UrlAction::Send {
                account: Some("bob".into()),
                target: Some("alice@example.com".into()),
                topic: None,
                text: "Hello World+1".into(),
            }
        );
    }

    #[test]
    fn parses_chat_compose_settings_search_login_and_callback() {
        assert_eq!(
            parse_with_schemes("restsend-im:chat?to=alice", &schemes())
                .unwrap()
                .unwrap(),
            UrlAction::Chat {
                account: None,
                target: Some("alice".into()),
                topic: None,
            }
        );
        assert_eq!(
            parse_with_schemes(
                "restsend-im://compose?topic_id=t1&message=draft",
                &schemes()
            )
            .unwrap()
            .unwrap(),
            UrlAction::Compose {
                account: None,
                target: None,
                topic: Some("t1".into()),
                text: "draft".into(),
            }
        );
        assert_eq!(
            parse_with_schemes("restsend-im://settings?tab=Files", &schemes())
                .unwrap()
                .unwrap(),
            UrlAction::Settings {
                tab: Some("files".into())
            }
        );
        assert_eq!(
            parse_with_schemes("restsend-im://search?q=hello+world", &schemes())
                .unwrap()
                .unwrap(),
            UrlAction::Search {
                query: "hello world".into()
            }
        );
        assert_eq!(
            parse_with_schemes("restsend-im://login", &schemes())
                .unwrap()
                .unwrap(),
            UrlAction::Login
        );
        let cb = parse_with_schemes(
            "restsend-im://oauth/callback?code=abc&state=xyz",
            &schemes(),
        )
        .unwrap()
        .unwrap();
        assert!(matches!(cb, UrlAction::OAuthCallback { .. }));
    }

    #[test]
    fn rejects_foreign_schemes_unknown_actions_and_long_text() {
        assert!(
            parse_with_schemes("https://example.com/send?to=a", &schemes())
                .unwrap()
                .is_none()
        );
        assert!(parse_with_schemes("other://send?to=a", &schemes())
            .unwrap()
            .is_none());
        assert!(parse_with_schemes("restsend-im://delete?to=a", &schemes()).is_err());
        let long = "x".repeat(MAX_URL_TEXT_CHARS + 1);
        assert!(
            parse_with_schemes(&format!("restsend-im://send?to=a&text={long}"), &schemes())
                .is_err()
        );
        // Empty list disables all deep links.
        assert!(parse_with_schemes("restsend-im://login", &[])
            .unwrap()
            .is_none());
    }

    #[test]
    fn extracts_urls_from_launch_args() {
        let urls = urls_from_args(
            [
                "--flag",
                "--url",
                "custom://chat?to=x",
                "--url=restsend-im://search?q=abc",
                "restsend-im://send?to=a&text=hi",
                "https://example.com",
            ],
            &schemes(),
        );
        assert_eq!(
            urls,
            vec![
                "custom://chat?to=x".to_string(),
                "restsend-im://search?q=abc".to_string(),
                "restsend-im://send?to=a&text=hi".to_string(),
            ]
        );
    }

    #[test]
    fn desktop_entry_contains_schemes_and_quoted_exec() {
        let entry = linux_desktop_entry(&schemes(), "/opt/Rest Send/restsend-desktop");
        assert!(entry.contains("MimeType=x-scheme-handler/restsend-im;x-scheme-handler/custom;"));
        assert!(entry.contains("Exec=\"/opt/Rest Send/restsend-desktop\" %u"));
    }
}
