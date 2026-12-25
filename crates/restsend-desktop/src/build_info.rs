//! Compile-time version/build metadata shared by UI, updates and telemetry.

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn build_date() -> &'static str {
    env!("RESTSEND_DESKTOP_BUILD_DATE")
}

pub fn build_time() -> &'static str {
    env!("RESTSEND_DESKTOP_BUILD_TIME")
}

pub fn git_commit() -> &'static str {
    env!("RESTSEND_DESKTOP_GIT_COMMIT")
}

pub fn user_agent() -> String {
    format!("restsend-desktop/{} ({})", version(), build_date())
}

pub fn short_version(lang: crate::i18n::Lang) -> String {
    match lang {
        crate::i18n::Lang::Zh => {
            format!("v{} · 构建 {} · {}", version(), build_date(), git_commit())
        }
        crate::i18n::Lang::En => {
            format!("v{} · built {} · {}", version(), build_date(), git_commit())
        }
    }
}
