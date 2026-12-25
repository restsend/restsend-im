mod app;
mod audio;
mod backend;
mod bootstrap;
mod build_info;
mod i18n;
mod model;
mod platform;
mod telemetry;
mod theme;
mod update;

fn main() -> Result<(), cpui::Error> {
    cpui::run(app::main_window_options(), app::DesktopApp::new())
}
