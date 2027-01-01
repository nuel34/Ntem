//! Global hotkey listener.
//!
//! Configured global shortcuts are detected via Linux evdev keyboard events at /dev/input.

mod portal;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::mpsc;

const EV_KEY: u16 = 0x01;
const RESCAN_INTERVAL: Duration = Duration::from_secs(5);

/// Events emitted by the hotkey listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// The configured launcher shortcut was pressed.
    Launch,
}

/// Runtime status of the Linux hotkey listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyListenerStatus {
    Initializing,
    PortalActive,
    Active,
    PermissionDenied,
    NoDevices,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub modifier_codes: Vec<Vec<u16>>,
    pub key_code: u16,
}

#[derive(Default)]
struct SharedKeyState {
    by_device: HashMap<PathBuf, HashSet<u16>>,
}

impl SharedKeyState {
    fn handle_event(
        &mut self,
        device: &Path,
        binding: &HotkeyBinding,
        code: u16,
        value: i32,
    ) -> Option<HotkeyEvent> {
        match value {
            1 => {
                self.by_device
                    .entry(device.to_path_buf())
                    .or_default()
                    .insert(code);
                self.is_binding_satisfied(binding, code)
                    .then_some(HotkeyEvent::Launch)
            }
            0 => {
                if let Some(keys) = self.by_device.get_mut(device) {
                    keys.remove(&code);
                }
                None
            }
            _ => None,
        }
    }

    fn is_binding_satisfied(&self, binding: &HotkeyBinding, triggered_code: u16) -> bool {
        triggered_code == binding.key_code
            && binding.modifier_codes.iter().all(|group| {
                group.iter().any(|modifier| {
                    self.by_device
                        .values()
                        .any(|keys| keys.contains(modifier))
                })
            })
    }

    fn remove_device(&mut self, device: &Path) {
        self.by_device.remove(device);
    }
}

/// Spawn the hotkey listener task and return a receiver for trigger events.
pub fn spawn_listener(binding: Arc<RwLock<HotkeyBinding>>) -> mpsc::Receiver<HotkeyEvent> {
    let (rx, _status) = spawn_listener_with_status(binding);
    rx
}

/// Spawn the hotkey listener task and return both the event receiver and a live status handle.
pub fn spawn_listener_with_status(
    binding: Arc<RwLock<HotkeyBinding>>,
) -> (
    mpsc::Receiver<HotkeyEvent>,
    Arc<RwLock<HotkeyListenerStatus>>,
) {
    let (tx, rx) = mpsc::channel(8);
    let status = Arc::new(RwLock::new(HotkeyListenerStatus::Initializing));
    let status_handle = Arc::clone(&status);

    tokio::spawn(async move {
        let (portal_tx, portal_binding, portal_status) =
            (tx.clone(), Arc::clone(&binding), Arc::clone(&status));
        let portal_result = tokio::task::spawn_blocking(move || {
            portal::run_portal_listener(&portal_tx, &portal_binding, &|| {
                tracing::info!("The desktop listens for the shortcut");
                if let Ok(mut guard) = portal_status.write() {
                    *guard = HotkeyListenerStatus::PortalActive;
                }
            })
        })
        .await;
        match portal_result {
            Ok(Ok(())) => return,
            Ok(Err(error)) => tracing::info!(%error, "No shortcut from the desktop; reading keyboards instead"),
            Err(error) => tracing::warn!(%error, "The shortcut listener failed; reading keyboards instead"),
        }

        let key_state = Arc::new(Mutex::new(SharedKeyState::default()));
        let active_devices = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let mut warned_permission_denied = false;
        let mut warned_no_devices = false;

        loop {
            let device_paths = discover_input_devices();
            let mut saw_permission_denied = false;

            for path in device_paths {
                {
                    let mut active = match active_devices.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if !active.insert(path.clone()) {
                        continue;
                    }
                }

                let file = match File::open(&path) {
                    Ok(file) => file,
                    Err(err) => {
                        if let Ok(mut active) = active_devices.lock() {
                            active.remove(&path);
                        }
                        if err.kind() == io::ErrorKind::PermissionDenied {
                            saw_permission_denied = true;
                        } else {
                            tracing::debug!(
                                path = %path.display(),
                                error = %err,
                                "Failed to open input device"
                            );
                        }
                        continue;
                    }
                };

                let sender = tx.clone();
                let binding = Arc::clone(&binding);
                let key_state = Arc::clone(&key_state);
                let active_devices = Arc::clone(&active_devices);
                let device_path = path.clone();

                tokio::task::spawn_blocking(move || {
                    if let Err(err) =
                        listen_for_hotkeys(&device_path, file, sender, binding, &key_state)
                    {
                        tracing::debug!(
                            path = %device_path.display(),
                            error = %err,
                            "Input device listener stopped"
                        );
                    }
                    if let Ok(mut state) = key_state.lock() {
                        state.remove_device(&device_path);
                    }
                    if let Ok(mut active) = active_devices.lock() {
                        active.remove(&device_path);
                    }
                });
            }

            let active_count = active_devices.lock().map(|g| g.len()).unwrap_or(0);
            let next_status = if active_count > 0 {
                warned_permission_denied = false;
                warned_no_devices = false;
                HotkeyListenerStatus::Active
            } else if saw_permission_denied {
                if !warned_permission_denied {
                    tracing::warn!(
                        "Permission denied reading /dev/input/event* devices; global hotkeys will not work until your user has read access (e.g. member of the 'input' group or udev rule)"
                    );
                    warned_permission_denied = true;
                }
                HotkeyListenerStatus::PermissionDenied
            } else {
                if !warned_no_devices {
                    tracing::warn!("No readable /dev/input/event* devices found; hotkey listener is idle");
                    warned_no_devices = true;
                }
                HotkeyListenerStatus::NoDevices
            };

            if let Ok(mut guard) = status.write() {
                *guard = next_status;
            }

            tokio::time::sleep(RESCAN_INTERVAL).await;
        }
    });

    (rx, status_handle)
}

/// Call this after changing the binding, so that the desktop hears of it.
pub fn binding_changed() {
    portal::wake();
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
    mut file: File,
    tx: mpsc::Sender<HotkeyEvent>,
    binding: Arc<RwLock<HotkeyBinding>>,
    key_state: &Mutex<SharedKeyState>,
) -> io::Result<()> {
    let mut buffer = [0u8; 24];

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
            .map_err(|_| io::Error::other("hotkey settings lock was poisoned"))?
            .clone();

        let event = {
            let mut state = key_state
                .lock()
                .map_err(|_| io::Error::other("hotkey key state lock was poisoned"))?;
            state.handle_event(path, &current_binding, code, value)
        };

        if let Some(event) = event {
            if tx.blocking_send(event).is_err() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
fn detect_hotkey_event(
    pressed_keys: &mut HashSet<u16>,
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
    use super::{
        default_binding, detect_hotkey_event, HotkeyBinding, HotkeyEvent, SharedKeyState,
    };
    use std::collections::HashSet;
    use std::path::Path;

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

    #[test]
    fn detects_hotkey_across_separate_input_devices() {
        let binding = default_binding();
        let mut state = SharedKeyState::default();
        let dev_a = Path::new("/dev/input/event0");
        let dev_b = Path::new("/dev/input/event1");

        assert_eq!(state.handle_event(dev_a, &binding, 125, 1), None);
        assert_eq!(
            state.handle_event(dev_b, &binding, 57, 1),
            Some(HotkeyEvent::Launch)
        );
    }
}
