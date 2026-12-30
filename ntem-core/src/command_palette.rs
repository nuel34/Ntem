//! Built-in commands available from the command palette.

use crate::{ResultItem, ResultKind};
use std::process::{Child, Command};

/// Returns the built-in commands. The interface carries out the `ntem.` ones.
pub fn builtin_commands() -> Vec<ResultItem> {
    [
        ("ntem.files", "Find files", "By name or by what is inside"),
        ("ntem.packages", "Install packages", "Find apps and other software to add"),
        ("ntem.uninstall", "Uninstall packages", "Remove apps and other software"),
        ("ntem.updates", "Update packages", "See what has a newer version"),
        ("ntem.windows", "Switch windows", "Go to a window that is open"),
        ("ntem.emoji", "Emoji", "Find one by name"),
        ("ntem.wifi", "Wi-Fi", "Join or leave a network"),
        ("ntem.bluetooth", "Bluetooth", "Connect or disconnect a device"),
        ("ntem.clipboard", "Clipboard history", "Find something you copied"),
        ("ntem.snippets", "Snippets", "Use saved text"),
        ("ntem.about", "About this system", "Computer, processor, memory, storage and versions"),
        ("ntem.settings", "Ntem settings", "Shortcut, theme, clipboard and snippets"),
        ("ntem.quit", "Quit Ntem", "Clipboard history and the shortcut stop too"),
        ("system.lock", "Lock screen", "Lock this session"),
        ("system.sleep", "Sleep", "Suspend the computer"),
        ("system.reboot", "Restart", "Reboot the computer"),
        ("system.shutdown", "Shut down", "Power off the computer"),
    ]
    .into_iter()
    .map(|(id, title, subtitle)| ResultItem {
        title: title.to_string(),
        subtitle: Some(subtitle.to_string()),
        kind: ResultKind::Command { id: id.to_string() },
    })
    .collect()
}

/// Other words that find a command, such as the names it had before.
pub fn command_keywords(id: &str) -> &'static [&'static str] {
    match id {
        "ntem.settings" => &["preferences", "options"],
        "ntem.quit" => &["exit", "close"],
        "ntem.about" => &["about system", "computer", "hardware", "specs", "info", "version", "storage"],
        "ntem.files" => &["file", "documents", "folders"],
        "ntem.packages" => &["apps", "software", "store", "add"],
        "ntem.uninstall" => &["apps", "software", "remove", "delete"],
        "ntem.updates" => &["apps", "software", "upgrade", "newer"],
        "ntem.windows" => &["open windows"],
        "ntem.emoji" => &["emojis", "smiley"],
        "ntem.wifi" => &["wifi", "network", "internet", "wlan"],
        "ntem.bluetooth" => &["bt", "headset", "headphones"],
        "ntem.clipboard" => &["paste", "copied"],
        "system.sleep" => &["suspend"],
        "system.reboot" => &["reboot"],
        "system.shutdown" => &["shutdown", "power off"],
        _ => &[],
    }
}

/// Starts a built-in system command by its id.
pub fn run_command(id: &str) -> Result<Child, String> {
    let (program, argument) = match id {
        "system.sleep" => ("systemctl", "suspend"),
        "system.reboot" => ("systemctl", "reboot"),
        "system.shutdown" => ("systemctl", "poweroff"),
        "system.lock" => ("loginctl", "lock-session"),
        _ => return Err(format!("Unknown command: {id}")),
    };
    Command::new(program)
        .arg(argument)
        .spawn()
        .map_err(|error| format!("Could not run {program}: {error}"))
}
