//! Cross-platform paths and small process/OS helpers for the launcher.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn launcher_config_path() -> PathBuf {
    if let Ok(custom) = std::env::var("RESTSEND_LAUNCHER_CONFIG") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    if let Ok(dir) = std::env::var("RESTSEND_LAUNCHER_CONFIG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir).join("launcher.json");
        }
    }
    config_dir().join("launcher.json")
}

pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("restsend-launcher");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/restsend-launcher");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("restsend-launcher");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/restsend-launcher");
    }
    PathBuf::from(".restsend-launcher")
}

pub fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("RESTSEND_LAUNCHER_DATA_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("restsend-launcher");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/restsend-launcher");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("restsend-launcher");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/restsend-launcher");
    }
    PathBuf::from(".restsend-launcher")
}

pub fn default_project_root() -> PathBuf {
    if let Ok(custom) = std::env::var("RESTSEND_LAUNCHER_PROJECT_ROOT") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for candidate in [
        cwd.clone(),
        cwd.parent().map(Path::to_path_buf).unwrap_or_default(),
    ] {
        if candidate
            .join("crates/restsend-backend/Cargo.toml")
            .is_file()
            && candidate.join("Cargo.toml").is_file()
        {
            return candidate;
        }
    }
    if cwd.join("Cargo.toml").is_file() && cwd.join("src").join("main.rs").is_file() {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.to_path_buf();
        }
    }
    cwd
}

pub fn server_exe_name() -> &'static str {
    if cfg!(windows) {
        "restsend-backend.exe"
    } else {
        "restsend-backend"
    }
}

#[cfg(test)]
pub fn launcher_exe_name() -> &'static str {
    if cfg!(windows) {
        "restsend-launcher.exe"
    } else {
        "restsend-launcher"
    }
}

/// Hide console windows for spawned helper processes on Windows.
pub fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

pub fn open_external(target: &str) -> Result<(), String> {
    if target.trim().is_empty() || target.len() > 4096 || target.chars().any(|ch| ch.is_control()) {
        return Err("invalid target".into());
    }
    // Use explorer.exe instead of `cmd /C start` so shell metacharacters in
    // URLs/paths (for example `&` in query strings) cannot execute commands.
    let mut command = if cfg!(target_os = "windows") {
        let mut c = Command::new("explorer.exe");
        c.arg(target);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(target);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    };
    hide_window(&mut command);
    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write;
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&temp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_names_match_platform() {
        if cfg!(windows) {
            assert_eq!(server_exe_name(), "restsend-backend.exe");
            assert_eq!(launcher_exe_name(), "restsend-launcher.exe");
        } else {
            assert_eq!(server_exe_name(), "restsend-backend");
            assert_eq!(launcher_exe_name(), "restsend-launcher");
        }
    }
}
