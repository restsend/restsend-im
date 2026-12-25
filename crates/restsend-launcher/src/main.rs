mod app;
mod config;
mod ops;
mod platform;
mod theme;

fn main() -> Result<(), cpui::Error> {
    cpui::run(app::window_options(), app::LauncherApp::new())
}
