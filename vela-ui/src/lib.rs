//! vela-ui: iced UI for the Vela launcher.

pub mod launcher_window;
pub mod theme;

use tokio::sync::{broadcast, watch};
use vela_hotkey::{HotkeyEvent, HotkeySettings};

#[derive(Debug, Clone)]
pub enum TrayAction {
    Show,
    Quit,
}

/// Launch the iced application.
pub fn run(
    settings: HotkeySettings,
    settings_tx: watch::Sender<HotkeySettings>,
    hotkey_events: broadcast::Sender<HotkeyEvent>,
    tray_events: broadcast::Sender<TrayAction>,
    tray_available: bool,
) {
    launcher_window::run(
        settings,
        settings_tx,
        hotkey_events,
        tray_events,
        tray_available,
    )
    .expect("failed to run Vela UI");
}
