//! Finds a terminal emulator for apps that need one (`Terminal=true`).

use std::path::Path;

/// Known terminals and the argument that precedes the command to run.
const TERMINALS: &[(&str, Option<&str>)] = &[
    ("xdg-terminal-exec", None),
    ("x-terminal-emulator", Some("-e")),
    ("gnome-terminal", Some("--")),
    ("kgx", Some("--")),
    ("konsole", Some("-e")),
    ("foot", None),
    ("kitty", None),
    ("ghostty", Some("-e")),
    ("alacritty", Some("-e")),
    ("xterm", Some("-e")),
];

/// Wraps `command` so that it runs in the first terminal installed.
/// Returns `None` if there is no known terminal.
pub fn wrap_in_terminal(command: Vec<String>) -> Option<Vec<String>> {
    wrap_with(command, is_installed)
}

fn wrap_with(command: Vec<String>, installed: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let (terminal, separator) = TERMINALS.iter().find(|(name, _)| installed(name))?;
    let mut wrapped = vec![terminal.to_string()];
    wrapped.extend(separator.map(str::to_string));
    wrapped.extend(command);
    Some(wrapped)
}

pub fn is_installed(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| Path::is_file(&dir.join(program))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> Vec<String> {
        vec!["nvim".to_string(), "my notes".to_string()]
    }

    #[test]
    fn prefers_the_users_default_terminal() {
        let wrapped = wrap_with(command(), |_| true).unwrap();
        assert_eq!(wrapped, ["xdg-terminal-exec", "nvim", "my notes"]);
    }

    #[test]
    fn adds_the_argument_a_terminal_needs() {
        let wrapped = wrap_with(command(), |name| name == "gnome-terminal").unwrap();
        assert_eq!(wrapped, ["gnome-terminal", "--", "nvim", "my notes"]);
    }

    #[test]
    fn reports_when_no_terminal_is_installed() {
        assert!(wrap_with(command(), |_| false).is_none());
    }
}
