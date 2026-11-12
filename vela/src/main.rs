//! Vela — a Raycast-like launcher for Linux
//! Entry point: initialises logging, starts the hotkey listener, launches the iced app.

mod system_tray;

use tokio::runtime::Runtime;
use tokio::sync::{broadcast, watch};
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    tracing::info!("Starting Vela");

    let runtime = Runtime::new().expect("failed to create tokio runtime");
    let settings = match vela_hotkey::load_settings() {
        Ok(settings) => settings,
        Err(err) => {
            tracing::error!(error = %err, "Failed to load hotkey settings; using defaults");
            vela_hotkey::HotkeySettings::default()
        }
    };
    let (settings_tx, settings_rx) = watch::channel(settings.clone());

    runtime.block_on(async {
        let hotkey_events = vela_hotkey::spawn_listener(settings_rx);

        let (tray_events, _) = broadcast::channel(16);
        let tray_handle = match system_tray::VelaTray::start(tray_events.clone()).await {
            Ok(handle) => {
                tracing::info!("System tray indicator started");
                Some(handle)
            }
            Err(err) => {
                tracing::warn!(error = %err, "System tray unavailable; window close will exit Vela");
                None
            }
        };

        vela_ui::run(
            settings,
            settings_tx,
            hotkey_events,
            tray_events,
            tray_handle.is_some(),
        );
        drop(tray_handle);
    });
}
