mod app;
mod audio;
mod backend;
mod i18n;
mod model;
mod platform;
mod theme;

fn main() -> Result<(), cpui::Error> {
    cpui::run(app::main_window_options(), app::DesktopApp::new())
}
