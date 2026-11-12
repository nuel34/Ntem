//! Cast — a Raycast-like launcher for Linux
//! Entry point: initialises logging, starts the hotkey listener, launches the iced app.

mod system_tray;

use tokio::runtime::Runtime;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    tracing::info!("Starting Cast");

    let runtime = Runtime::new().expect("failed to create tokio runtime");

    runtime.block_on(async {
        let mut hotkey_rx = cast_hotkey::spawn_listener();
        tokio::spawn(async move {
            while let Some(event) = hotkey_rx.recv().await {
                tracing::info!("Hotkey trigger received: {:?}", event);
            }
        });

        let (tray_events, _) = broadcast::channel(16);
        let tray_handle = match system_tray::CastTray::start(tray_events.clone()).await {
            Ok(handle) => {
                tracing::info!("System tray indicator started");
                Some(handle)
            }
            Err(err) => {
                tracing::warn!(error = %err, "System tray unavailable; window close will exit Cast");
                None
            }
        };

        cast_ui::run(tray_events, tray_handle.is_some());
        drop(tray_handle);
    });
}
