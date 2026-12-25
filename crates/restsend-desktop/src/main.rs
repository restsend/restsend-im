mod app;
mod audio;
mod backend;
mod bootstrap;
mod build_info;
mod i18n;
mod model;
mod oauth;
mod platform;
mod preview;
mod telemetry;
mod theme;
mod update;
mod urlhandler;

fn main() -> Result<(), cpui::Error> {
    let schemes = bootstrap::load().url_schemes();
    if !schemes.is_empty() {
        if let Err(error) = urlhandler::register_all(&schemes) {
            eprintln!("restsend-desktop: URL scheme registration skipped: {error}");
        }
    }
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let initial_urls = urlhandler::urls_from_args(args.iter().cloned(), &schemes);
    let instance =
        match cpui_desktop::SingleInstance::acquire_with("cn.ruzhila.restsend.desktop", args) {
            Ok(cpui_desktop::Acquired::Held(instance)) => Some(instance),
            Ok(cpui_desktop::Acquired::Forwarded) => return Ok(()),
            Err(error) => {
                eprintln!("restsend-desktop: single-instance check unavailable: {error}");
                None
            }
        };
    cpui::run(
        app::main_window_options(),
        app::DesktopApp::new(instance, initial_urls),
    )
}
