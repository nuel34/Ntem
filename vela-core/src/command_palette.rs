//! Built-in commands available from the command palette.

use crate::{ResultItem, ResultKind};

/// Returns the list of built-in system commands.
pub fn builtin_commands() -> Vec<ResultItem> {
    vec![
        ResultItem {
            title: "Sleep".to_string(),
            subtitle: Some("Put the system to sleep".to_string()),
            kind: ResultKind::Command { id: "system.sleep".to_string() },
        },
        ResultItem {
            title: "Reboot".to_string(),
            subtitle: Some("Restart the computer".to_string()),
            kind: ResultKind::Command { id: "system.reboot".to_string() },
        },
        ResultItem {
            title: "Shutdown".to_string(),
            subtitle: Some("Power off the computer".to_string()),
            kind: ResultKind::Command { id: "system.shutdown".to_string() },
        },
        ResultItem {
            title: "Lock Screen".to_string(),
            subtitle: Some("Lock the current session".to_string()),
            kind: ResultKind::Command { id: "system.lock".to_string() },
        },
    ]
}

/// Execute a built-in command by its id.
pub fn run_command(id: &str) {
    match id {
        "system.sleep" => { let _ = std::process::Command::new("systemctl").arg("suspend").spawn(); }
        "system.reboot" => { let _ = std::process::Command::new("systemctl").arg("reboot").spawn(); }
        "system.shutdown" => { let _ = std::process::Command::new("systemctl").arg("poweroff").spawn(); }
        "system.lock" => {
            let _ = std::process::Command::new("loginctl")
                .arg("lock-session")
                .spawn()
                .or_else(|_| std::process::Command::new("gnome-screensaver-command").arg("--lock").spawn());
        }
        _ => tracing::warn!("Unknown command: {}", id),
    }
}
