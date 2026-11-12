//! Cast — a Raycast-like launcher for Linux
//! Entry point: initialises logging, starts the hotkey listener, launches the iced app.

use tokio::runtime::Runtime;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    tracing::info!("Starting Cast");

    let runtime = Runtime::new().expect("failed to create tokio runtime");
    let mut hotkey_rx = cast_hotkey::spawn_listener();

    runtime.block_on(async {
        tokio::spawn(async move {
            while let Some(event) = hotkey_rx.recv().await {
                tracing::info!("Hotkey trigger received: {:?}", event);
            }
        });

        cast_ui::run();
    });
}
