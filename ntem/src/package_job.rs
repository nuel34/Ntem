//! Installs, removes and updates software out of sight.
//!
//! The work is done by a second `ntem`, with `--package-job`, which goes on when
//! the launcher is closed: stopping a package manager halfway can break things.
//! `pkexec` lets the desktop ask for the password in a window of its own, so Ntem
//! never sees it. What calls `sudo` by itself gets its answers from `job_root`.
//! The job runs in a terminal that nobody sees, as some package
//! managers want one.

use crate::{job_root, launch};
use gio::{glib::Variant, prelude::*};
use ntem_core::{packages, updates, PackageTask};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::{fd::FromRawFd, unix::process::CommandExt},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::Emitter;

pub const ARGUMENT: &str = "--package-job";

/// Stands for the lack of a window to ask in.
const NO_WINDOW: &str = "Nothing here can ask for your password";
/// Something silent for this long is waiting for an answer nobody can give.
const SILENCE: i32 = 30 * 60 * 1000;

static RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize)]
struct Request {
    task: PackageTask,
    name: String,
}

/// What the job tells the launcher, one on each line.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Report {
    Started,
    /// There is no window to ask in, as on some small desktops.
    NoWindow,
    Done,
    Failed(String),
}

#[derive(Clone, Serialize)]
struct Progress {
    message: String,
    running: bool,
    failed: bool,
}

/// Returns once permission has been given, and the window hears of the rest, or
/// `false` if there is no way to ask for it here.
pub fn start(app: tauri::AppHandle, task: PackageTask, name: String) -> Result<bool, String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("Ntem is still busy with other software. Wait until that is done".to_string());
    }
    let started = begin(app, task, name);
    if started != Ok(true) {
        RUNNING.store(false, Ordering::SeqCst);
    }
    started
}

fn begin(app: tauri::AppHandle, task: PackageTask, name: String) -> Result<bool, String> {
    // This also works when an update has replaced the file.
    let mut job = Command::new("/proc/self/exe")
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start: {error}"))?;
    if let Err(error) = launch::move_to_own_scope("ntem-packages", job.id()) {
        tracing::info!(%error, "Closing Ntem's service will also stop this job");
    }
    let (Some(mut input), Some(output)) = (job.stdin.take(), job.stdout.take()) else {
        return Err("Could not start".to_string());
    };
    let doing = words(task, &name).0;
    let request = serde_json::to_vec(&Request { task, name })
        .map_err(|_| "Could not start".to_string())?;
    input.write_all(&request).map_err(|error| format!("Could not start: {error}"))?;
    drop(input);

    let mut reports = BufReader::new(output)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<Report>(&line).ok());
    let first = reports.next();
    match first {
        // Some finish without a word.
        Some(Report::Started | Report::Done) => {}
        Some(Report::NoWindow) => {
            launch::reap_when_done(job);
            return Ok(false);
        }
        Some(Report::Failed(error)) => {
            launch::reap_when_done(job);
            return Err(error);
        }
        None => return Err("The job stopped by itself".to_string()),
    }
    let tell = move |message: String, running, failed| {
        let _ = app.emit("ntem://packages", Progress { message, running, failed });
    };
    tell(format!("{doing}…"), true, false);
    std::thread::spawn(move || {
        let last = if matches!(first, Some(Report::Done)) { first } else { reports.next() };
        let _ = job.wait();
        RUNNING.store(false, Ordering::SeqCst);
        match last {
            Some(Report::Done) => tell(String::new(), false, false),
            Some(Report::Failed(error)) => tell(error, false, true),
            _ => tell("The job stopped by itself".to_string(), false, true),
        }
    });
    Ok(true)
}

/// What is going on, and what to say when it went well.
fn words(task: PackageTask, name: &str) -> (String, String) {
    // "service signal" is known as Signal.
    let short = name.rsplit(' ').next().unwrap_or(name);
    match task {
        PackageTask::Update => {
            ("Updating everything".to_string(), "Everything is up to date".to_string())
        }
        PackageTask::UpdateSome => {
            let what = match name.split(' ').count() {
                _ if name.split(' ').any(|word| word == updates::SYSTEM) => "The system".to_string(),
                1 => name.trim_start_matches(updates::OF_SYSTEM).to_string(),
                count => format!("{count} packages"),
            };
            let verb = if what.ends_with("packages") { "were" } else { "was" };
            let doing = format!("Updating {}", what.replace("The", "the"));
            (doing, format!("{what} {verb} updated"))
        }
        PackageTask::Remove => (format!("Removing {short}"), format!("{short} was removed")),
        _ => (format!("Installing {short}"), format!("{short} was installed")),
    }
}

/// What the second `ntem` does.
pub fn run() -> i32 {
    let mut request = Vec::new();
    let read = std::io::stdin().read_to_end(&mut request);
    let request = serde_json::from_slice::<Request>(&request);
    let (Ok(_), Ok(Request { task, name })) = (read, request) else {
        eprintln!("This is for Ntem itself");
        return 2;
    };
    // The launcher may be gone by the time there is something to say.
    let report = |report: &Report| {
        if let Ok(line) = serde_json::to_string(report) {
            let _ = writeln!(std::io::stdout(), "{line}");
        }
    };
    let mut started = false;
    let (doing, done) = words(task, &name);
    let result = packages::command_line(task, &name).and_then(|line| {
        let agreed = || {
            started = true;
            report(&Report::Started);
        };
        match packages::window_line(&line) {
            Some(line) => {
                give_reason(line.trim_start_matches(packages::ASK), &doing);
                let mut command = Command::new("sh");
                // pkexec refuses shells that the system does not list.
                command.args(["-c", &line]).env("SHELL", "/bin/sh");
                run_unseen(command, false, agreed)
            }
            None => run_with_rights(&line, &doing, agreed),
        }
    });
    match result {
        Err(error) if error == NO_WINDOW => {
            report(&Report::NoWindow);
            1
        }
        Ok(()) => {
            report(&Report::Done);
            let updated = matches!(task, PackageTask::Update | PackageTask::UpdateSome);
            let restart = updated && needs_restart();
            notify(&done, if restart { "Restart the computer to finish" } else { "" });
            0
        }
        Err(error) => {
            report(&Report::Failed(error.clone()));
            // Before that, the window still shows what is wrong.
            if started {
                notify(&format!("{doing} did not work"), &error);
            }
            1
        }
    }
}

/// Omarchy's window can say what a command is for.
fn give_reason(command: &str, doing: &str) {
    let reason = format!("Ntem asks for this: {doing}");
    let _ = Command::new("omarchy-shell")
        .args(["-q", "omarchy.polkit", "expect", command.trim(), &reason])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// For what calls `sudo` time and again: asks once, and then answers each call.
fn run_with_rights(line: &str, doing: &str, mut agreed: impl FnMut()) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("Could not start: {error}");
    let program = job_root::own_path().ok_or("Could not find Ntem")?;
    let (name, socket) = job_root::listen().map_err(failed)?;
    let mut asked = vec![job_root::ALLOW];
    if packages::needs_only_pacman(line) {
        asked.push(job_root::ONLY_PACMAN);
    }
    let reason = format!("{doing}. What this starts can change the system until it is done");
    give_reason(&format!("{} {}", program.display(), asked.join(" ")), &reason);
    let mut words = packages::ASK.split(' ');
    let mut rights = Command::new(words.next().unwrap_or_default())
        .args(words)
        .arg(program)
        .args(asked)
        .env("SHELL", "/bin/sh")
        .stdin(socket)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let mut answer = String::new();
    if let Some(output) = rights.stdout.take() {
        let _ = BufReader::new(output).read_line(&mut answer);
    }
    if answer.trim() != job_root::ALLOWED {
        let mut said = String::new();
        if let Some(mut errors) = rights.stderr.take() {
            let _ = errors.read_to_string(&mut said);
        }
        let _ = rights.wait();
        return Err(why_refused(&said));
    }
    agreed();
    let result = run_unseen(job_root::command(line, &name), true, || {});
    // It ends by itself, as the job is over.
    let _ = rights.wait();
    result
}

fn run_unseen(
    mut command: Command,
    mut started: bool,
    mut agreed: impl FnMut(),
) -> Result<(), String> {
    let (screen, inside) = open_terminal()?;
    command
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(inside.try_clone().map_err(|error| error.to_string())?)
        .stderr(inside);
    // SAFETY: both calls are allowed between fork and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(1, libc::TIOCSCTTY, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut job = command.spawn().map_err(|error| format!("Could not start: {error}"))?;
    // Else this process keeps the inside open, and never sees the end.
    drop(command);
    let mut said = Vec::new();
    let mut buffer = [0; 4096];
    let mut screen = screen;
    let mut silent = false;
    loop {
        if !wait_for_output(&screen) {
            silent = true;
            break;
        }
        // Reading fails when the last program has closed the terminal.
        let Ok(count @ 1..) = screen.read(&mut buffer) else { break };
        said.extend_from_slice(&buffer[..count]);
        // It is silent until permission has been given or refused.
        if !started && said.contains(&b'\n') && !is_refusal(&String::from_utf8_lossy(&said)) {
            started = true;
            agreed();
        }
        if said.len() > 64 * 1024 {
            said.drain(..said.len() - 32 * 1024);
        }
    }
    // Hangs up, which package managers take as a request to stop properly.
    drop(screen);
    let status = job.wait().map_err(|error| error.to_string())?;
    if silent {
        return Err("It was waiting for an answer, so Ntem stopped it".to_string());
    }
    if status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&said);
    Err(if !started && is_refusal(&said) {
        why_refused(&said)
    } else {
        what_went_wrong(&said)
    })
}

fn open_terminal() -> Result<(File, File), String> {
    let (mut screen, mut inside) = (0, 0);
    let size = libc::winsize { ws_row: 40, ws_col: 200, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: the pointers are valid, and null stands for "nothing special".
    // The two files that come back belong to nobody else.
    unsafe {
        let name = std::ptr::null_mut();
        if libc::openpty(&mut screen, &mut inside, name, std::ptr::null(), &size) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        libc::fcntl(screen, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(inside, libc::F_SETFD, libc::FD_CLOEXEC);
        Ok((File::from_raw_fd(screen), File::from_raw_fd(inside)))
    }
}

fn wait_for_output(screen: &File) -> bool {
    use std::os::fd::AsRawFd;
    let mut wanted = libc::pollfd { fd: screen.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: `wanted` is one valid entry.
    unsafe { libc::poll(&mut wanted, 1, SILENCE) != 0 }
}

/// How `pkexec` begins when it does not run the command.
fn is_refusal(said: &str) -> bool {
    said.trim_start().starts_with("Error ")
}

fn why_refused(said: &str) -> String {
    let has = |text: &str| said.contains(text);
    if has("Request dismissed") {
        "You cancelled it, so nothing was changed".to_string()
    } else if has("Not authorized") {
        "Your system did not allow it, so nothing was changed".to_string()
    } else {
        // No agent, or no polkit at all.
        NO_WINDOW.to_string()
    }
}

/// The first line that names an error, or else the last one.
fn what_went_wrong(said: &str) -> String {
    let lines: Vec<String> = said
        .split(['\n', '\r'])
        .map(without_colours)
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let is_error = |line: &&String| {
        let line = line.to_lowercase();
        ["error:", "e: ", "failed", "==> error"].iter().any(|start| line.starts_with(start))
    };
    let missing = lines.iter().any(|line| line.contains("404"));
    let found = lines.iter().find(is_error).or(lines.last());
    let found = found.map_or("It stopped without saying why", String::as_str);
    let mut text: String = found.chars().take(200).collect();
    if missing {
        text.push_str(". Update everything first, then try again");
    }
    text
}

fn without_colours(line: &str) -> String {
    let mut clean = String::new();
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        if letter == '\u{1b}' {
            // "ESC [ numbers letter"
            if letters.next() == Some('[') {
                letters.by_ref().find(char::is_ascii_alphabetic);
            }
        } else if !letter.is_control() {
            clean.push(letter);
        }
    }
    clean
}

/// Debian and Omarchy leave a note. Arch removes what belongs to the old kernel.
fn needs_restart() -> bool {
    let home = std::env::var_os("HOME").unwrap_or_default();
    let note = std::path::Path::new(&home).join(".local/state/omarchy/reboot-required");
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let modules = std::path::Path::new("/usr/lib/modules");
    note.exists()
        || std::path::Path::new("/run/reboot-required").exists()
        || modules.is_dir() && !modules.join(kernel.trim()).exists()
}

pub fn notify(title: &str, text: &str) {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    // Notifications may contain markup, which this is not.
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let actions: Vec<String> = Vec::new();
    let hints: std::collections::HashMap<String, Variant> = std::collections::HashMap::new();
    let message = ("Ntem", 0u32, "ntem", title, text, actions, hints, -1i32).to_variant();
    let _ = bus.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&message),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_went_wrong() {
        let said = "resolving...\r\n\u{1b}[1;31merror: \u{1b}[0mtarget not found: x\r\nbye\r\n";
        assert_eq!(what_went_wrong(said), "error: target not found: x");
        assert_eq!(what_went_wrong("one\ntwo\n\n"), "two");
        assert_eq!(what_went_wrong(""), "It stopped without saying why");
        assert!(what_went_wrong("error: 404 not here").ends_with("Update everything first, then try again"));
    }

    #[test]
    fn tells_refusals_apart() {
        let refusal = |why: &str| {
            let said = format!("Error executing command as another user: {why}\r\n");
            assert!(is_refusal(&said));
            why_refused(&said)
        };
        assert!(refusal("Request dismissed").contains("cancelled"));
        assert!(refusal("Not authorized").contains("not allow"));
        assert_eq!(refusal("No authentication agent found."), NO_WINDOW);
        assert!(!is_refusal("error: target not found: x"));
        assert!(!is_refusal("Error: Unable to find a match: x"));
    }

    #[test]
    fn hears_when_the_command_runs() {
        let mut agreed = 0;
        let run = |line: &str, agreed: &mut dyn FnMut()| {
            let mut command = Command::new("sh");
            command.args(["-c", line]);
            run_unseen(command, false, agreed)
        };
        assert_eq!(run("echo working; echo 'error: x'; false", &mut || agreed += 1), Err("error: x".into()));
        assert_eq!(run("true", &mut || agreed += 10), Ok(()));
        let refused = "echo 'Error executing command as another user: Request dismissed'; exit 126";
        assert!(run(refused, &mut || agreed += 100).is_err());
        assert_eq!(agreed, 1);
    }

    #[test]
    fn names_the_job() {
        assert_eq!(words(PackageTask::InstallOmarchy, "service signal").0, "Installing signal");
        assert_eq!(words(PackageTask::UpdateSome, "foot").1, "foot was updated");
        assert_eq!(words(PackageTask::UpdateSome, "@foot").0, "Updating foot");
        assert_eq!(words(PackageTask::UpdateSome, "a b").1, "2 packages were updated");
        assert_eq!(words(PackageTask::UpdateSome, "@@system a").0, "Updating the system");
        assert_eq!(words(PackageTask::Remove, "foot").1, "foot was removed");
    }
}
