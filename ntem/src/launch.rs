//! Starts programs so that they do not belong to Ntem.
//!
//! systemd counts whatever a program starts as part of it. Apps opened from
//! Ntem would then close when Ntem's service stops, and one that runs out of
//! memory could take Ntem and all the others with it. So each gets a unit (a
//! "scope") of its own. Without systemd they start just the same.

use gio::{glib::Variant, prelude::*};
use std::{
    ffi::OsStr,
    io::Write,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Holds the program back until it has been moved, so that nothing it starts is
/// left behind. It also goes ahead if Ntem ends before saying so.
const WAIT_THEN_RUN: &str = r#"read -r _; exec "$@" </dev/null"#;
/// The same with what goes wrong among the rest of the output.
const WAIT_THEN_RUN_TOGETHER: &str = r#"read -r _; exec "$@" </dev/null 2>&1"#;
const MOVE_TIME: Duration = Duration::from_secs(1);

/// Starts `command`, whose arguments and folder are kept. `id` names the app,
/// as its desktop file does.
pub fn start(id: &str, command: &Command) -> Result<(), String> {
    let mut waiting = held_back(command, WAIT_THEN_RUN)?;
    let child = let_go(id, command, waiting.stdout(Stdio::null()).stderr(Stdio::null()))?;
    reap_when_done(child);
    Ok(())
}

/// The same for a program whose output is of interest. It looks for programs in
/// `path`, and is a process group of its own, to stop it with all it started.
/// `together` puts what it prints and what goes wrong in one output.
pub fn start_with_output(
    id: &str,
    command: &Command,
    path: &OsStr,
    together: bool,
) -> Result<Child, String> {
    let mut waiting = held_back(command, if together { WAIT_THEN_RUN_TOGETHER } else { WAIT_THEN_RUN })?;
    waiting
        .env("PATH", path)
        .process_group(0)
        .stdout(Stdio::piped())
        .stderr(if together { Stdio::null() } else { Stdio::piped() });
    let_go(id, command, &mut waiting)
}

fn held_back(command: &Command, how: &str) -> Result<Command, String> {
    let program = command.get_program();
    if !can_run(program.as_ref(), command.get_current_dir()) {
        return Err(format!("{} is not installed", program.to_string_lossy()));
    }
    let mut waiting = Command::new("/bin/sh");
    waiting
        .args(["-c", how, "ntem"])
        .arg(program)
        .args(command.get_args())
        .stdin(Stdio::piped());
    if let Some(folder) = command.get_current_dir() {
        waiting.current_dir(folder);
    }
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => waiting.env(name, value),
            None => waiting.env_remove(name),
        };
    }
    Ok(waiting)
}

fn let_go(id: &str, command: &Command, waiting: &mut Command) -> Result<Child, String> {
    let mut child = waiting.spawn().map_err(|error| {
        format!("Could not start {}: {error}", command.get_program().to_string_lossy())
    })?;
    if let Err(error) = move_to_own_scope(id, child.id()) {
        tracing::info!(%error, "This app will count as part of Ntem");
    }
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(b"\n");
    }
    Ok(child)
}

/// Waits for a program in the background. Without this, every closed app stays
/// in the process list as a zombie until Ntem exits.
pub fn reap_when_done(mut child: Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

fn can_run(program: &Path, folder: Option<&Path>) -> bool {
    let runs = |path: &Path| {
        path.metadata()
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    };
    if program.components().count() > 1 {
        return runs(&folder.unwrap_or(Path::new("")).join(program));
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| runs(&dir.join(program))))
}

/// `app-<launcher>-<app>-<number>.scope`, the form desktops use to tell which
/// app a process belongs to.
fn scope_name(id: &str, pid: u32) -> String {
    let mut name = String::new();
    for (at, byte) in id.bytes().enumerate() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' => name.push(byte.into()),
            b'.' if at > 0 => name.push('.'),
            _ => name.push_str(&format!("\\x{byte:02x}")),
        }
    }
    name.truncate(180);
    format!("app-ntem-{name}-{pid}.scope")
}

pub fn move_to_own_scope(id: &str, pid: u32) -> Result<(), String> {
    let name = scope_name(id, pid);
    let properties: Vec<(&str, Variant)> = vec![
        ("Description", format!("{id}, opened from Ntem").to_variant()),
        ("PIDs", vec![pid].to_variant()),
        ("CollectMode", "inactive-or-failed".to_variant()),
    ];
    let others: Vec<(String, Vec<(String, Variant)>)> = Vec::new();
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|error| error.to_string())?;
    bus.call_sync(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "StartTransientUnit",
        Some(&(name.as_str(), "fail", properties, others).to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        MOVE_TIME.as_millis() as i32,
        gio::Cancellable::NONE,
    )
    .map_err(|error| error.to_string())?;
    // The answer says that systemd will do it, not that it is done.
    let started = Instant::now();
    while started.elapsed() < MOVE_TIME {
        let group = std::fs::read_to_string(format!("/proc/{pid}/cgroup"));
        if group.is_ok_and(|group| group.trim_end().ends_with(&name)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err("systemd took too long".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_unit_after_the_app() {
        assert_eq!(scope_name("org.gnome.Papers", 7), "app-ntem-org.gnome.Papers-7.scope");
        assert_eq!(scope_name("google-chrome", 7), r"app-ntem-google\x2dchrome-7.scope");
        assert_eq!(scope_name("a/../b c", 7), r"app-ntem-a\x2f..\x2fb\x20c-7.scope");
    }

    #[test]
    fn runs_the_program_with_its_arguments_in_its_folder() {
        let folder = std::env::temp_dir().join(format!("ntem-launch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut command = Command::new("sh");
        command
            .args(["-c", r#"cat > input; printf '%s|' "$@" > part; mv part done"#, "x", "a  b", "$HOME;", ""])
            .current_dir(&folder);
        start("ntem-test", &command).unwrap();
        let written = folder.join("done");
        let started = Instant::now();
        while !written.exists() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read_to_string(written).unwrap(), "a  b|$HOME;||");
        assert_eq!(std::fs::read_to_string(folder.join("input")).unwrap(), "");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_when_a_program_is_missing() {
        let error = start("x", &Command::new("ntem-no-such-program")).unwrap_err();
        assert_eq!(error, "ntem-no-such-program is not installed");
        assert!(start("x", &Command::new("/etc/passwd")).is_err());
    }
}
