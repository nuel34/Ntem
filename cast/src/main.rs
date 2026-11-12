//! Cast — a Raycast-like launcher for Linux
//! Entry point: initialises logging, starts the hotkey listener, launches the iced app.

use tokio::runtime::Runtime;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    tracing::info!("Starting Cast");

    let runtime = Runtime::new().expect("failed to create tokio runtime");
    let settings = match cast_hotkey::load_settings() {
        Ok(settings) => settings,
        Err(err) => {
            tracing::error!(error = %err, "Failed to load hotkey settings; using defaults");
            cast_hotkey::HotkeySettings::default()
        }
    };
    let (settings_tx, settings_rx) = watch::channel(settings.clone());

    runtime.block_on(async {
        let hotkey_events = cast_hotkey::spawn_listener(settings_rx);
        cast_ui::run(settings, settings_tx, hotkey_events);
    });
}
