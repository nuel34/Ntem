//! Cast — a Raycast-like launcher for Linux
//! Entry point: initialises logging, starts the hotkey listener, launches the iced app.

use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    tracing::info!("Starting Cast");

    cast_ui::run();
}
