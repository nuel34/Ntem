//! Global hotkey and touchpad gesture listener.
//!
//! Strategy:
//! - Super+Space: detected via /dev/input evdev events (works on both X11 & Wayland).
//! - Three-finger tap: detected via libinput event stream.
//!
//! For now this crate provides a stub that sends a trigger event over a tokio channel.
//! Full evdev/libinput wiring is done in a later phase.

use tokio::sync::mpsc;

/// Events emitted by the hotkey listener.
#[derive(Debug, Clone)]
pub enum HotkeyEvent {
    /// Super+Space was pressed.
    SuperSpace,
    /// Three-finger touchpad tap detected.
    ThreeFingerTap,
}

/// Spawn the hotkey listener task and return a receiver for trigger events.
/// Currently a stub — sends nothing. Real implementation wires evdev/libinput.
pub fn spawn_listener() -> mpsc::Receiver<HotkeyEvent> {
    let (tx, rx) = mpsc::channel(8);
    tokio::spawn(async move {
        // TODO: wire evdev for Super+Space and libinput for three-finger tap.
        tracing::info!("Hotkey listener started (stub — no events yet)");
        let _ = tx; // keep sender alive
        std::future::pending::<()>().await;
    });
    rx
}
