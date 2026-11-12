//! vela-ui: iced UI for the Vela launcher.

pub mod launcher_window;
pub mod theme;

#[derive(Debug, Clone)]
pub enum TrayAction {
    Show,
    Quit,
}

/// Launch the iced application.
pub fn run(tray_events: tokio::sync::broadcast::Sender<TrayAction>, tray_available: bool) {
    launcher_window::run(tray_events, tray_available).expect("failed to run Vela UI");
}
