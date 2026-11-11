//! cast-ui: iced UI for the Cast launcher.

pub mod launcher_window;
pub mod theme;

use iced::{Application, Settings};
use launcher_window::LauncherApp;

/// Launch the iced application.
pub fn run() {
    LauncherApp::run(Settings {
        window: iced::window::Settings {
            size: iced::Size::new(680.0, 480.0),
            resizable: false,
            decorations: false,
            transparent: true,
            ..Default::default()
        },
        ..Default::default()
    })
    .expect("failed to run Cast UI");
}
