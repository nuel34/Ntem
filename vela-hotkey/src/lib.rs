//! Global hotkey and touchpad gesture listener.
//!
//! Strategy:
//! - Configured global shortcut: detected via Linux evdev keyboard events at /dev/input.
//! - Three-finger tap: reserved for a later libinput implementation.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;

const EV_KEY: u16 = 0x01;

/// Events emitted by the hotkey listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// The configured launcher shortcut was pressed.
    Launch,
    /// Three-finger touchpad tap detected.
    ThreeFingerTap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub modifier_codes: Vec<Vec<u16>>,
    pub key_code: u16,
}

/// Spawn the hotkey listener task and return a receiver for trigger events.
pub fn spawn_listener(binding: Arc<RwLock<HotkeyBinding>>) -> mpsc::Receiver<HotkeyEvent> {
    let (tx, rx) = mpsc::channel(8);

    tokio::spawn(async move {
        let device_paths = discover_input_devices();
        if device_paths.is_empty() {
            tracing::warn!("No /dev/input event devices found; hotkey listener will remain idle");
            std::future::pending::<()>().await;
            return;
        }

        tracing::info!(
            "Starting hotkey listener across {} input devices",
            device_paths.len()
        );

        for path in device_paths {
            let sender = tx.clone();
            let binding = Arc::clone(&binding);
            tokio::task::spawn_blocking(move || {
                if let Err(err) = listen_for_hotkeys(&path, sender, binding) {
                    tracing::debug!(path = %path.display(), error = %err, "Failed to read input device");
                }
            });
        }

        std::future::pending::<()>().await;
    });

    rx
}

pub fn default_binding() -> HotkeyBinding {
    HotkeyBinding {
        modifier_codes: vec![vec![125, 126]],
        key_code: 57,
    }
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

fn listen_for_hotkeys(
    path: &Path,
    tx: mpsc::Sender<HotkeyEvent>,
    binding: Arc<RwLock<HotkeyBinding>>,
) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut buffer = [0u8; 24];
    let mut pressed_keys = std::collections::HashSet::new();

    loop {
        file.read_exact(&mut buffer)?;
        let event_type = u16::from_ne_bytes(buffer[16..18].try_into().unwrap());
        let code = u16::from_ne_bytes(buffer[18..20].try_into().unwrap());
        let value = i32::from_ne_bytes(buffer[20..24].try_into().unwrap());

        if event_type != EV_KEY {
            continue;
        }

        let current_binding = binding
            .read()
            .map_err(|_| io::Error::other("hotkey settings lock was poisoned"))?;
        if let Some(event) = detect_hotkey_event(&mut pressed_keys, &current_binding, code, value) {
            if tx.blocking_send(event).is_err() {
                return Ok(());
            }
        }
    }
}

fn detect_hotkey_event(
    pressed_keys: &mut std::collections::HashSet<u16>,
    binding: &HotkeyBinding,
    code: u16,
    value: i32,
) -> Option<HotkeyEvent> {
    match value {
        1 => {
            pressed_keys.insert(code);
            (code == binding.key_code
                && binding
                    .modifier_codes
                    .iter()
                    .all(|group| group.iter().any(|modifier| pressed_keys.contains(modifier))))
            .then_some(HotkeyEvent::Launch)
        }
        0 => {
            pressed_keys.remove(&code);
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{default_binding, detect_hotkey_event, HotkeyBinding, HotkeyEvent};
    use std::collections::HashSet;

    #[test]
    fn detects_the_configured_hotkey_with_either_modifier_key() {
        let binding = default_binding();
        let mut pressed_keys = HashSet::new();
        let event = detect_hotkey_event(&mut pressed_keys, &binding, 126, 1);
        assert_eq!(event, None);

        let event = detect_hotkey_event(&mut pressed_keys, &binding, 57, 1);
        assert_eq!(event, Some(HotkeyEvent::Launch));
    }

    #[test]
    fn supports_multiple_configured_modifiers() {
        let binding = HotkeyBinding {
            modifier_codes: vec![vec![29, 97], vec![56, 100]],
            key_code: 57,
        };
        let mut pressed_keys = HashSet::new();

        assert_eq!(
            detect_hotkey_event(&mut pressed_keys, &binding, 29, 1),
            None
        );
        assert_eq!(
            detect_hotkey_event(&mut pressed_keys, &binding, 100, 1),
            None
        );
        assert_eq!(
            detect_hotkey_event(&mut pressed_keys, &binding, 57, 1),
            Some(HotkeyEvent::Launch)
        );
    }

    #[test]
    fn resets_meta_state_after_space_release() {
        let binding = default_binding();
        let mut pressed_keys = HashSet::new();
        detect_hotkey_event(&mut pressed_keys, &binding, 125, 1);
        detect_hotkey_event(&mut pressed_keys, &binding, 57, 1);
        let event = detect_hotkey_event(&mut pressed_keys, &binding, 57, 0);
        assert_eq!(event, None);
        assert!(!pressed_keys.contains(&57));
    }
}
