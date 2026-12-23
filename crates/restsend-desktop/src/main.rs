mod app;
mod audio;
mod backend;
mod i18n;
mod model;
mod platform;
mod theme;

use cpui::Options;

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("RestSend Desktop")
        .size(1400, 900)
        .min_size(1100, 680);
    cpui::run(options, app::DesktopApp::new())
}
