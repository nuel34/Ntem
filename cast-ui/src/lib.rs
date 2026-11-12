//! cast-ui: iced UI for the Cast launcher.

pub mod launcher_window;
pub mod theme;

use cast_hotkey::{HotkeyEvent, HotkeySettings};
use tokio::sync::{broadcast, watch};

/// Launch the iced application.
pub fn run(
    settings: HotkeySettings,
    settings_tx: watch::Sender<HotkeySettings>,
    hotkey_events: broadcast::Sender<HotkeyEvent>,
) {
    launcher_window::run(settings, settings_tx, hotkey_events).expect("failed to run Cast UI");
}
