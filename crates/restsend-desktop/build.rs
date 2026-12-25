//! Build metadata, OEM bootstrap embedding and optional embedded OEM icon.

use chrono::{Local, TimeZone};
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(embedded_oem_icon)");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-env-changed=RESTSEND_DESKTOP_GIT_COMMIT");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads");

    let (date, time) = if let Ok(epoch) = std::env::var("SOURCE_DATE_EPOCH") {
        epoch
            .parse::<i64>()
            .ok()
            .and_then(|secs| Local.timestamp_opt(secs, 0).single())
            .map(format_local)
            .unwrap_or_else(now_local)
    } else {
        now_local()
    };
    println!("cargo:rustc-env=RESTSEND_DESKTOP_BUILD_DATE={date}");
    println!("cargo:rustc-env=RESTSEND_DESKTOP_BUILD_TIME={time}");

    let commit = std::env::var("RESTSEND_DESKTOP_GIT_COMMIT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let out = Command::new("git")
                .args(["rev-parse", "--short=12", "HEAD"])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!value.is_empty()).then_some(value)
        })
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=RESTSEND_DESKTOP_GIT_COMMIT={commit}");

    embed_bootstrap();
}

fn embed_bootstrap() {
    println!("cargo:rerun-if-env-changed=RESTSEND_DESKTOP_BOOTSTRAP_PROFILE");
    println!("cargo:rerun-if-env-changed=RESTSEND_DESKTOP_BOOTSTRAP_FILE");
    println!("cargo:rerun-if-env-changed=RESTSEND_BOOTSTRAP_PROFILE");
    println!("cargo:rerun-if-env-changed=RESTSEND_BOOTSTRAP_FILE");

    let explicit = std::env::var("RESTSEND_DESKTOP_BOOTSTRAP_FILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("RESTSEND_BOOTSTRAP_FILE")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    let profile = std::env::var("RESTSEND_DESKTOP_BOOTSTRAP_PROFILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("RESTSEND_BOOTSTRAP_PROFILE")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "default".to_string());
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR set by cargo");
    let target = format!("{out_dir}/embedded.bootstrap.json");

    if profile == "none" && explicit.is_none() {
        std::fs::write(&target, "").expect("write embedded bootstrap placeholder");
        println!("cargo:rustc-env=RESTSEND_DESKTOP_EMBEDDED_BOOTSTRAP={target}");
        println!("cargo:rustc-env=RESTSEND_DESKTOP_EMBEDDED_PROFILE=none");
        return;
    }

    let (body, profile_name, source_dir) = if let Some(file) = explicit {
        let body = std::fs::read_to_string(&file).unwrap_or_else(|e| {
            panic!("RESTSEND_DESKTOP_BOOTSTRAP_FILE={file}: cannot read ({e})")
        });
        println!("cargo:rerun-if-changed={file}");
        let stem = std::path::Path::new(&file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom")
            .to_string();
        let dir = std::path::Path::new(&file)
            .parent()
            .map(|p| p.to_path_buf());
        (body, stem, dir)
    } else {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
        let src = format!("{manifest}/bootstrap/{profile}.bootstrap.json");
        let body = std::fs::read_to_string(&src).unwrap_or_else(|e| {
            let available = std::fs::read_dir(format!("{manifest}/bootstrap"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".bootstrap.json"))
                .map(|n| n.trim_end_matches(".bootstrap.json").to_string())
                .collect::<Vec<_>>()
                .join(", ");
            panic!(
                "RESTSEND_DESKTOP_BOOTSTRAP_PROFILE={profile}: cannot read {src} ({e}); available profiles: {available} (or `none`)"
            )
        });
        println!("cargo:rerun-if-changed={src}");
        let dir = Some(std::path::PathBuf::from(&manifest).join("bootstrap"));
        (body, profile, dir)
    };
    std::fs::write(&target, body).expect("write embedded bootstrap");
    println!("cargo:rustc-env=RESTSEND_DESKTOP_EMBEDDED_BOOTSTRAP={target}");
    println!("cargo:rustc-env=RESTSEND_DESKTOP_EMBEDDED_PROFILE={profile_name}");

    if let Some(dir) = source_dir {
        let icon = dir.join(format!("{profile_name}.icon.png"));
        if icon.is_file() {
            let icon_out = format!("{out_dir}/embedded.icon.png");
            std::fs::copy(&icon, &icon_out).expect("copy embedded OEM icon");
            println!("cargo:rerun-if-changed={}", icon.display());
            println!("cargo:rustc-env=RESTSEND_DESKTOP_EMBEDDED_ICON={icon_out}");
            println!("cargo:rustc-cfg=embedded_oem_icon");
        }
    }
}

fn format_local(dt: chrono::DateTime<Local>) -> (String, String) {
    (
        dt.format("%Y-%m-%d").to_string(),
        dt.format("%Y-%m-%d %H:%M:%S").to_string(),
    )
}

fn now_local() -> (String, String) {
    format_local(Local::now())
}
