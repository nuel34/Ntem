//! XDG Desktop Portal GlobalShortcuts integration via `gdbus`.
//!
//! Uses `org.freedesktop.portal.GlobalShortcuts` when available on the user's
//! D-Bus session so global hotkeys work on Wayland/desktop environments without
//! requiring direct `/dev/input` read permissions.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;

use crate::{HotkeyBinding, HotkeyEvent};

const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const SHORTCUT_ID: &str = "vela-launch";

/// Formats a `HotkeyBinding` into an XDG GlobalShortcuts `preferred_trigger` string
/// (e.g. `LOGO+space`, `CTRL+ALT+a`).
pub fn format_portal_trigger(binding: &HotkeyBinding) -> Option<String> {
    let mut parts = Vec::with_capacity(binding.modifier_codes.len() + 1);
    for group in &binding.modifier_codes {
        let modifier = if group.contains(&125) || group.contains(&126) {
            "LOGO"
        } else if group.contains(&29) || group.contains(&97) {
            "CTRL"
        } else if group.contains(&56) || group.contains(&100) {
            "ALT"
        } else if group.contains(&42) || group.contains(&54) {
            "SHIFT"
        } else {
            return None;
        };
        parts.push(modifier.to_string());
    }

    let key = evdev_code_to_xkb_name(binding.key_code)?;
    parts.push(key.to_string());
    Some(parts.join("+"))
}

fn evdev_code_to_xkb_name(code: u16) -> Option<&'static str> {
    match code {
        57 => Some("space"),
        28 => Some("Return"),
        1 => Some("Escape"),
        15 => Some("Tab"),
        14 => Some("BackSpace"),
        111 => Some("Delete"),
        103 => Some("Up"),
        108 => Some("Down"),
        105 => Some("Left"),
        106 => Some("Right"),
        30 => Some("a"),
        48 => Some("b"),
        46 => Some("c"),
        32 => Some("d"),
        18 => Some("e"),
        33 => Some("f"),
        34 => Some("g"),
        35 => Some("h"),
        23 => Some("i"),
        36 => Some("j"),
        37 => Some("k"),
        38 => Some("l"),
        50 => Some("m"),
        49 => Some("n"),
        24 => Some("o"),
        25 => Some("p"),
        16 => Some("q"),
        19 => Some("r"),
        31 => Some("s"),
        20 => Some("t"),
        22 => Some("u"),
        47 => Some("v"),
        17 => Some("w"),
        45 => Some("x"),
        21 => Some("y"),
        44 => Some("z"),
        11 => Some("0"),
        2 => Some("1"),
        3 => Some("2"),
        4 => Some("3"),
        5 => Some("4"),
        6 => Some("5"),
        7 => Some("6"),
        8 => Some("7"),
        9 => Some("8"),
        10 => Some("9"),
        59 => Some("F1"),
        60 => Some("F2"),
        61 => Some("F3"),
        62 => Some("F4"),
        63 => Some("F5"),
        64 => Some("F6"),
        65 => Some("F7"),
        66 => Some("F8"),
        67 => Some("F9"),
        68 => Some("F10"),
        87 => Some("F11"),
        88 => Some("F12"),
        _ => None,
    }
}

/// Checks whether `org.freedesktop.portal.GlobalShortcuts` is available on the session D-Bus.
pub fn is_portal_available() -> bool {
    let Ok(output) = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            PORTAL_DEST,
            "--object-path",
            PORTAL_PATH,
            "--method",
            "org.freedesktop.DBus.Properties.Get",
            PORTAL_IFACE,
            "version",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };

    output.status.success()
}

/// Attempts to create a portal session, bind the configured shortcut, and stream
/// `Activated` signals onto `tx`. Returns `Ok(())` if the monitor exits cleanly, or
/// `Err` if the portal could not be initialized.
pub fn run_portal_listener(
    tx: mpsc::Sender<HotkeyEvent>,
    binding: Arc<RwLock<HotkeyBinding>>,
) -> Result<(), String> {
    if !is_portal_available() {
        return Err("XDG GlobalShortcuts portal is unavailable".to_string());
    }

    let pid = std::process::id();
    let session_token = format!("vela_session_{pid}");
    let request_token = format!("vela_req_{pid}");

    let create_output = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            PORTAL_DEST,
            "--object-path",
            PORTAL_PATH,
            "--method",
            &format!("{PORTAL_IFACE}.CreateSession"),
            &format!(
                "{{'handle_token': <'{request_token}'>, 'session_handle_token': <'{session_token}'>}}"
            ),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("Failed to invoke gdbus CreateSession: {err}"))?;

    if !create_output.status.success() {
        let stderr = String::from_utf8_lossy(&create_output.stderr);
        return Err(format!("GlobalShortcuts CreateSession failed: {stderr}"));
    }

    let request_path = parse_object_path(&String::from_utf8_lossy(&create_output.stdout))
        .ok_or_else(|| "Could not parse portal request path".to_string())?;
    let session_handle = derive_session_handle(&request_path, &session_token)
        .ok_or_else(|| "Could not derive portal session handle".to_string())?;

    let trigger = {
        let guard = binding
            .read()
            .map_err(|_| "Hotkey settings lock was poisoned".to_string())?;
        format_portal_trigger(&guard).unwrap_or_else(|| "LOGO+space".to_string())
    };

    let bind_arg = format!(
        "[('{SHORTCUT_ID}', {{'description': <'Toggle Vela launcher'>, 'preferred_trigger': <'{trigger}'>}})]"
    );
    let bind_output = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            PORTAL_DEST,
            "--object-path",
            PORTAL_PATH,
            "--method",
            &format!("{PORTAL_IFACE}.BindShortcuts"),
            &session_handle,
            &bind_arg,
            "",
            "{}",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("Failed to invoke gdbus BindShortcuts: {err}"))?;

    if !bind_output.status.success() {
        let stderr = String::from_utf8_lossy(&bind_output.stderr);
        return Err(format!("GlobalShortcuts BindShortcuts failed: {stderr}"));
    }

    let mut monitor = Command::new("gdbus")
        .args([
            "monitor",
            "--session",
            "--dest",
            PORTAL_DEST,
            "--object-path",
            PORTAL_PATH,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("Failed to start gdbus monitor: {err}"))?;

    let stdout = monitor
        .stdout
        .take()
        .ok_or_else(|| "Missing stdout from gdbus monitor".to_string())?;
    let reader = BufReader::new(stdout);

    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        if is_shortcut_activated_line(&line, SHORTCUT_ID)
            && tx.blocking_send(HotkeyEvent::Launch).is_err()
        {
            break;
        }
    }

    let _ = monitor.kill();
    let _ = monitor.wait();
    Ok(())
}

fn parse_object_path(output: &str) -> Option<String> {
    let start = output.find("'/org/freedesktop/portal/")?;
    let rest = &output[start + 1..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn derive_session_handle(request_path: &str, session_token: &str) -> Option<String> {
    // Request path format: /org/freedesktop/portal/desktop/request/<sender>/<token>
    let marker = "/request/";
    let idx = request_path.find(marker)?;
    let after = &request_path[idx + marker.len()..];
    let sender = after.split('/').next()?;
    if sender.is_empty() {
        return None;
    }
    Some(format!(
        "/org/freedesktop/portal/desktop/session/{sender}/{session_token}"
    ))
}

fn is_shortcut_activated_line(line: &str, shortcut_id: &str) -> bool {
    line.contains("GlobalShortcuts.Activated") && line.contains(shortcut_id)
}

#[cfg(test)]
mod tests {
    use super::{
        derive_session_handle, format_portal_trigger, is_shortcut_activated_line,
        parse_object_path, SHORTCUT_ID,
    };
    use crate::{default_binding, HotkeyBinding};

    #[test]
    fn formats_default_and_multi_modifier_triggers() {
        assert_eq!(
            format_portal_trigger(&default_binding()).as_deref(),
            Some("LOGO+space")
        );
        let binding = HotkeyBinding {
            modifier_codes: vec![vec![29, 97], vec![56, 100]],
            key_code: 30,
        };
        assert_eq!(format_portal_trigger(&binding).as_deref(), Some("CTRL+ALT+a"));
    }

    #[test]
    fn parses_request_path_and_derives_session_handle() {
        let stdout = "(objectpath '/org/freedesktop/portal/desktop/request/1_42/vela_req_100',)\n";
        let req = parse_object_path(stdout).unwrap();
        assert_eq!(req, "/org/freedesktop/portal/desktop/request/1_42/vela_req_100");
        let session = derive_session_handle(&req, "vela_session_100").unwrap();
        assert_eq!(
            session,
            "/org/freedesktop/portal/desktop/session/1_42/vela_session_100"
        );
    }

    #[test]
    fn detects_activated_signal_for_vela_shortcut() {
        let line = "/org/freedesktop/portal/desktop: org.freedesktop.portal.GlobalShortcuts.Activated (objectpath '/org/freedesktop/portal/desktop/session/1_42/vela_session_100', 'vela-launch', uint64 1234, @a{sv} {})";
        assert!(is_shortcut_activated_line(line, SHORTCUT_ID));
        assert!(!is_shortcut_activated_line(
            "GlobalShortcuts.Deactivated ('vela-launch')",
            SHORTCUT_ID
        ));
    }
}
