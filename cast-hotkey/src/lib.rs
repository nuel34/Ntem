//! Global hotkey and touchpad gesture listener.
//!
//! Strategy:
//! - Super+Space: detected via Linux evdev keyboard events at /dev/input.
//! - Three-finger tap: reserved for a later libinput implementation.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

const EV_KEY: u16 = 0x01;
const KEY_SPACE: u16 = 57;
const KEY_LEFT_META: u16 = 125;
const KEY_RIGHT_META: u16 = 126;

/// Events emitted by the hotkey listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Super+Space was pressed.
    SuperSpace,
    /// Three-finger touchpad tap detected.
    ThreeFingerTap,
}

/// Spawn the hotkey listener task and return a receiver for trigger events.
pub fn spawn_listener() -> mpsc::Receiver<HotkeyEvent> {
    let (tx, rx) = mpsc::channel(8);

    tokio::spawn(async move {
        let device_paths = discover_input_devices();
        if device_paths.is_empty() {
            tracing::warn!("No /dev/input event devices found; hotkey listener will remain idle");
            std::future::pending::<()>().await;
            return;
        }

        tracing::info!("Starting hotkey listener across {} input devices", device_paths.len());

        for path in device_paths {
            let sender = tx.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(err) = listen_for_hotkeys(&path, sender) {
                    tracing::debug!(path = %path.display(), error = %err, "Failed to read input device");
                }
            });
        }

        std::future::pending::<()>().await;
    });

    rx
}

fn discover_input_devices() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return Vec::new();
    };

    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with("event"))
                .unwrap_or(false)
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn listen_for_hotkeys(path: &Path, tx: mpsc::Sender<HotkeyEvent>) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut buffer = [0u8; 24];
    let mut meta_pressed = false;

    loop {
        file.read_exact(&mut buffer)?;
        let event_type = u16::from_ne_bytes(buffer[16..18].try_into().unwrap());
        let code = u16::from_ne_bytes(buffer[18..20].try_into().unwrap());
        let value = i32::from_ne_bytes(buffer[20..24].try_into().unwrap());

        if event_type != EV_KEY {
            continue;
        }

        if let Some(event) = detect_hotkey_event(&mut meta_pressed, code, value) {
            if tx.blocking_send(event).is_err() {
                return Ok(());
            }
        }
    }
}

fn detect_hotkey_event(meta_pressed: &mut bool, code: u16, value: i32) -> Option<HotkeyEvent> {
    match code {
        KEY_LEFT_META | KEY_RIGHT_META => {
            if value == 1 || value == 2 {
                *meta_pressed = true;
            } else if value == 0 {
                *meta_pressed = false;
            }
            None
        }
        KEY_SPACE if *meta_pressed && value == 1 => {
            *meta_pressed = false;
            Some(HotkeyEvent::SuperSpace)
        }
        KEY_SPACE if value == 0 => {
            *meta_pressed = false;
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{detect_hotkey_event, HotkeyEvent};

    #[test]
    fn detects_super_space_hotkey() {
        let mut meta_pressed = false;
        let event = detect_hotkey_event(&mut meta_pressed, 125, 1);
        assert_eq!(event, None);
        assert!(meta_pressed);

        let event = detect_hotkey_event(&mut meta_pressed, 57, 1);
        assert_eq!(event, Some(HotkeyEvent::SuperSpace));
    }

    #[test]
    fn resets_meta_state_after_space_release() {
        let mut meta_pressed = false;
        detect_hotkey_event(&mut meta_pressed, 125, 1);
        detect_hotkey_event(&mut meta_pressed, 57, 1);
        let event = detect_hotkey_event(&mut meta_pressed, 57, 0);
        assert_eq!(event, None);
        assert!(!meta_pressed);
    }
}
