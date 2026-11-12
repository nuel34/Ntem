//! Global keyboard shortcut and optional touchpad gesture listener.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch};

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const SYN_DROPPED: u16 = 0x03;
const BTN_TOUCH: u16 = 0x14a;
const BTN_TOOL_TRIPLETAP: u16 = 0x14e;
const TAP_MAX_DURATION: Duration = Duration::from_millis(350);

/// User-configurable global launcher triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
    /// A modifier chord such as `Super+Space` or `Ctrl+Alt+K`.
    pub shortcut: String,
    /// Whether a three-finger touchpad tap can trigger the launcher.
    pub touchpad_gesture_enabled: bool,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            shortcut: "Super+Space".to_string(),
            touchpad_gesture_enabled: false,
        }
    }
}

/// Events emitted by the global trigger listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// The configured keyboard shortcut was pressed.
    ShortcutPressed,
    /// An enabled three-finger touchpad tap was detected.
    ThreeFingerTap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Control,
    Alt,
    Shift,
    Super,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub key_code: u16,
    pub modifiers: Vec<Modifier>,
}

/// Parse a shortcut like `Ctrl+Alt+K` into Linux evdev key codes.
pub fn parse_shortcut(input: &str) -> Result<Shortcut, String> {
    let parts: Vec<_> = input.split('+').map(str::trim).collect();
    if parts.len() < 2 || parts.iter().any(|part| part.is_empty()) {
        return Err("Add at least one modifier and a key, e.g. Ctrl+Alt+K".to_string());
    }

    let mut modifiers = Vec::new();
    for part in &parts[..parts.len() - 1] {
        let modifier = match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Modifier::Control,
            "alt" => Modifier::Alt,
            "shift" => Modifier::Shift,
            "super" | "meta" | "win" => Modifier::Super,
            _ => return Err(format!("Unsupported modifier: {part}")),
        };
        if modifiers.contains(&modifier) {
            return Err(format!("Duplicate modifier: {part}"));
        }
        modifiers.push(modifier);
    }

    let key_code = key_code(parts[parts.len() - 1])
        .ok_or_else(|| format!("Unsupported shortcut key: {}", parts[parts.len() - 1]))?;

    Ok(Shortcut {
        key_code,
        modifiers,
    })
}

/// Load saved settings, returning defaults if no configuration exists yet.
pub fn load_settings() -> io::Result<HotkeySettings> {
    let path = settings_path()?;
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(HotkeySettings::default());
        }
        Err(err) => return Err(err),
    };

    let settings: HotkeySettings = serde_json::from_str(&contents)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    parse_shortcut(&settings.shortcut)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(settings)
}

/// Persist settings to the user's XDG configuration directory.
pub fn save_settings(settings: &HotkeySettings) -> io::Result<()> {
    parse_shortcut(&settings.shortcut)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    let path = settings_path_for_write()?;
    let contents = serde_json::to_vec_pretty(settings)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    fs::write(path, contents)
}

/// Spawn the global listener using a live settings channel.
pub fn spawn_listener(
    settings_rx: watch::Receiver<HotkeySettings>,
) -> broadcast::Sender<HotkeyEvent> {
    let (tx, _) = broadcast::channel(16);
    let listener_tx = tx.clone();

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
            let sender = listener_tx.clone();
            let device_settings = settings_rx.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(err) = listen_for_hotkeys(&path, sender, device_settings) {
                    tracing::debug!(path = %path.display(), error = %err, "Failed to read input device");
                }
            });
        }

        std::future::pending::<()>().await;
    });

    tx
}

fn settings_path() -> io::Result<PathBuf> {
    let directories = xdg::BaseDirectories::with_prefix("cast")
        .map_err(|err| io::Error::new(io::ErrorKind::Other, err.to_string()))?;
    Ok(directories.get_config_home().join("settings.json"))
}

fn settings_path_for_write() -> io::Result<PathBuf> {
    let directories = xdg::BaseDirectories::with_prefix("cast")
        .map_err(|err| io::Error::new(io::ErrorKind::Other, err.to_string()))?;
    directories.place_config_file("settings.json")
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
    tx: broadcast::Sender<HotkeyEvent>,
    mut settings_rx: watch::Receiver<HotkeySettings>,
) -> io::Result<()> {
    let mut file = File::open(path)?;
    let timeval_size = size_of::<libc::timeval>();
    let mut buffer = vec![0u8; timeval_size + 8];
    let mut pressed_keys = HashSet::new();
    let mut touchpad_tap = TouchpadTapDetector::default();
    let mut settings = settings_rx.borrow().clone();
    let mut shortcut = parse_shortcut(&settings.shortcut).ok();

    loop {
        file.read_exact(&mut buffer)?;

        match settings_rx.has_changed() {
            Ok(true) => {
                settings = settings_rx.borrow_and_update().clone();
                shortcut = match parse_shortcut(&settings.shortcut) {
                    Ok(shortcut) => Some(shortcut),
                    Err(err) => {
                        tracing::error!(error = %err, "Ignoring invalid global shortcut configuration");
                        None
                    }
                };
            }
            Ok(false) => {}
            Err(err) => {
                tracing::debug!(error = %err, "Hotkey settings channel closed");
            }
        }

        let offset = timeval_size;
        let event_type = u16::from_ne_bytes(buffer[offset..offset + 2].try_into().unwrap());
        let code = u16::from_ne_bytes(buffer[offset + 2..offset + 4].try_into().unwrap());
        let value = i32::from_ne_bytes(buffer[offset + 4..offset + 8].try_into().unwrap());

        if event_type == EV_SYN && code == SYN_DROPPED {
            pressed_keys.clear();
            touchpad_tap.reset();
            continue;
        }

        if let Some(event) = process_input_event(
            event_type,
            code,
            value,
            shortcut.as_ref(),
            &mut pressed_keys,
            &mut touchpad_tap,
            settings.touchpad_gesture_enabled,
            Instant::now(),
        ) {
            if let Err(err) = tx.send(event) {
                tracing::debug!(error = %err, "No active subscribers for hotkey event");
            }
        }
    }
}

fn process_input_event(
    event_type: u16,
    code: u16,
    value: i32,
    shortcut: Option<&Shortcut>,
    pressed_keys: &mut HashSet<u16>,
    touchpad_tap: &mut TouchpadTapDetector,
    touchpad_gesture_enabled: bool,
    now: Instant,
) -> Option<HotkeyEvent> {
    if event_type != EV_KEY {
        return None;
    }

    if code == BTN_TOOL_TRIPLETAP || code == BTN_TOUCH {
        return touchpad_tap
            .handle(code, value, touchpad_gesture_enabled, now)
            .then_some(HotkeyEvent::ThreeFingerTap);
    }

    detect_shortcut_event(pressed_keys, shortcut, code, value)
        .then_some(HotkeyEvent::ShortcutPressed)
}

fn detect_shortcut_event(
    pressed_keys: &mut HashSet<u16>,
    shortcut: Option<&Shortcut>,
    code: u16,
    value: i32,
) -> bool {
    match value {
        0 => {
            pressed_keys.remove(&code);
            false
        }
        1 => {
            pressed_keys.insert(code);
            shortcut
                .filter(|shortcut| shortcut.key_code == code)
                .map(|shortcut| shortcut_matches(shortcut, pressed_keys))
                .unwrap_or(false)
        }
        _ => false,
    }
}

fn shortcut_matches(shortcut: &Shortcut, pressed_keys: &HashSet<u16>) -> bool {
    if !pressed_keys.contains(&shortcut.key_code) {
        return false;
    }

    shortcut.modifiers.iter().all(|modifier| match modifier {
        Modifier::Control => pressed_keys.contains(&29) || pressed_keys.contains(&97),
        Modifier::Alt => pressed_keys.contains(&56) || pressed_keys.contains(&100),
        Modifier::Shift => pressed_keys.contains(&42) || pressed_keys.contains(&54),
        Modifier::Super => pressed_keys.contains(&125) || pressed_keys.contains(&126),
    })
}

#[derive(Default)]
struct TouchpadTapDetector {
    three_finger_started: Option<Instant>,
}

impl TouchpadTapDetector {
    fn handle(&mut self, code: u16, value: i32, enabled: bool, now: Instant) -> bool {
        if !enabled {
            self.reset();
            return false;
        }

        match (code, value) {
            (BTN_TOOL_TRIPLETAP, 1) => {
                self.three_finger_started = Some(now);
                false
            }
            (BTN_TOOL_TRIPLETAP, 0) => {
                self.three_finger_started = None;
                false
            }
            (BTN_TOUCH, 0) => {
                let is_tap = self
                    .three_finger_started
                    .map(|started| now.duration_since(started) <= TAP_MAX_DURATION)
                    .unwrap_or(false);
                if is_tap {
                    self.reset();
                }
                is_tap
            }
            _ => false,
        }
    }

    fn reset(&mut self) {
        self.three_finger_started = None;
    }
}

fn key_code(key: &str) -> Option<u16> {
    let normalized = key.to_ascii_uppercase();
    if normalized.len() == 1 {
        let byte = normalized.as_bytes()[0];
        if byte.is_ascii_alphabetic() {
            return match byte {
                b'A' => Some(30),
                b'B' => Some(48),
                b'C' => Some(46),
                b'D' => Some(32),
                b'E' => Some(18),
                b'F' => Some(33),
                b'G' => Some(34),
                b'H' => Some(35),
                b'I' => Some(23),
                b'J' => Some(36),
                b'K' => Some(37),
                b'L' => Some(38),
                b'M' => Some(50),
                b'N' => Some(49),
                b'O' => Some(24),
                b'P' => Some(25),
                b'Q' => Some(16),
                b'R' => Some(19),
                b'S' => Some(31),
                b'T' => Some(20),
                b'U' => Some(22),
                b'V' => Some(47),
                b'W' => Some(17),
                b'X' => Some(45),
                b'Y' => Some(21),
                b'Z' => Some(44),
                _ => None,
            };
        }
        if byte.is_ascii_digit() {
            return match byte {
                b'0' => Some(11),
                b'1' => Some(2),
                b'2' => Some(3),
                b'3' => Some(4),
                b'4' => Some(5),
                b'5' => Some(6),
                b'6' => Some(7),
                b'7' => Some(8),
                b'8' => Some(9),
                b'9' => Some(10),
                _ => None,
            };
        }
    }

    match normalized.as_str() {
        "SPACE" | "SPACEBAR" => Some(57),
        "ENTER" | "RETURN" => Some(28),
        "TAB" => Some(15),
        "ESC" | "ESCAPE" => Some(1),
        "BACKSPACE" => Some(14),
        "DELETE" => Some(111),
        "INSERT" => Some(110),
        "HOME" => Some(102),
        "END" => Some(107),
        "PAGEUP" => Some(104),
        "PAGEDOWN" => Some(109),
        "UP" => Some(103),
        "DOWN" => Some(108),
        "LEFT" => Some(105),
        "RIGHT" => Some(106),
        "F1" => Some(59),
        "F2" => Some(60),
        "F3" => Some(61),
        "F4" => Some(62),
        "F5" => Some(63),
        "F6" => Some(64),
        "F7" => Some(65),
        "F8" => Some(66),
        "F9" => Some(67),
        "F10" => Some(68),
        "F11" => Some(87),
        "F12" => Some(88),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        detect_shortcut_event, parse_shortcut, process_input_event, HotkeyEvent,
        TouchpadTapDetector, BTN_TOOL_TRIPLETAP, BTN_TOUCH, EV_KEY,
    };
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    #[test]
    fn parses_custom_shortcuts_and_matches_modifier_combinations() {
        let shortcut = parse_shortcut("Ctrl+Alt+K").unwrap();
        let mut pressed = HashSet::new();
        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 29, 1));
        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 56, 1));
        assert!(detect_shortcut_event(&mut pressed, Some(&shortcut), 37, 1));
        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 37, 2));
    }

    #[test]
    fn shortcut_requires_the_primary_key_to_be_pressed_after_its_modifiers() {
        let shortcut = parse_shortcut("Ctrl+K").unwrap();
        let mut pressed = HashSet::new();

        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 37, 1));
        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 29, 1));
        assert!(!detect_shortcut_event(&mut pressed, Some(&shortcut), 37, 0));
        assert!(detect_shortcut_event(&mut pressed, Some(&shortcut), 37, 1));
    }

    #[test]
    fn rejects_shortcuts_without_modifiers_or_with_unknown_keys() {
        assert!(parse_shortcut("K").is_err());
        assert!(parse_shortcut("Ctrl+NotAKey").is_err());
        assert!(parse_shortcut("Ctrl+Ctrl+K").is_err());
    }

    #[test]
    fn touchpad_gesture_is_disabled_by_default() {
        assert!(!super::HotkeySettings::default().touchpad_gesture_enabled);
    }

    #[test]
    fn three_finger_tap_only_triggers_when_enabled_and_quick() {
        let mut detector = TouchpadTapDetector::default();
        let now = Instant::now();
        let mut pressed = HashSet::new();
        let shortcut = parse_shortcut("Super+Space").unwrap();

        assert_eq!(
            process_input_event(
                EV_KEY,
                BTN_TOOL_TRIPLETAP,
                1,
                Some(&shortcut),
                &mut pressed,
                &mut detector,
                false,
                now,
            ),
            None
        );

        process_input_event(
            EV_KEY,
            BTN_TOOL_TRIPLETAP,
            1,
            Some(&shortcut),
            &mut pressed,
            &mut detector,
            true,
            now,
        );
        assert_eq!(
            process_input_event(
                EV_KEY,
                BTN_TOUCH,
                0,
                Some(&shortcut),
                &mut pressed,
                &mut detector,
                true,
                now + Duration::from_millis(100),
            ),
            Some(HotkeyEvent::ThreeFingerTap)
        );

        process_input_event(
            EV_KEY,
            BTN_TOOL_TRIPLETAP,
            1,
            Some(&shortcut),
            &mut pressed,
            &mut detector,
            true,
            now,
        );
        assert_eq!(
            process_input_event(
                EV_KEY,
                BTN_TOUCH,
                0,
                Some(&shortcut),
                &mut pressed,
                &mut detector,
                true,
                now + Duration::from_millis(500),
            ),
            None
        );
    }
}
