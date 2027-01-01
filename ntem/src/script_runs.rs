//! Runs script commands and passes on what they say.

use crate::{launch, package_job::notify, LauncherIndex};
use ntem_core::{
    scripts::{first_line, last_line, Loaded, Mode, Script},
    terminal,
    usage::UsageStore,
};
use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus},
    sync::{
        mpsc::{channel, Receiver},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};

/// The newest part of a longer output is kept.
const MAX_OUTPUT: usize = 256 * 1024;
/// How often a screen that shows all output is brought up to date.
const SHOW_EVERY: Duration = Duration::from_millis(100);
/// What is left to read once a script has ended. An app that it opened may keep
/// the output to itself for hours, so this is not waited for.
const LAST_WORDS: Duration = Duration::from_millis(300);
/// Inline scripts run unasked, so only some of them do, and not for long.
const INLINE_TIME: Duration = Duration::from_secs(10);
const MAX_INLINE: usize = 10;
/// Counts as an app of its own, so what it opens stays when Ntem ends.
const SCOPE: &str = "ntem-script";

/// Commands of Macs that scripts use a lot. They come last, after any program
/// of the same name.
const STAND_INS: [(&str, &str); 3] = [
    (
        "open",
        "#!/bin/sh\ncase $1 in -*) echo \"open $1 works on Macs only\" >&2; exit 1 ;; esac\nexec xdg-open \"$1\" > /dev/null 2>&1\n",
    ),
    (
        "pbcopy",
        "#!/bin/sh\nif [ -n \"$WAYLAND_DISPLAY\" ] && command -v wl-copy > /dev/null; then exec wl-copy > /dev/null 2>&1; fi\nexec xclip -selection clipboard > /dev/null\n",
    ),
    (
        "pbpaste",
        "#!/bin/sh\nif [ -n \"$WAYLAND_DISPLAY\" ] && command -v wl-paste > /dev/null; then exec wl-paste --no-newline; fi\nexec xclip -selection clipboard -o\n",
    ),
];

/// Runs the script in a terminal and leaves that open to read it.
const IN_TERMINAL: &str = r#"PATH=$1; cd "$2" || exit; shift 2; "$@"; printf '\nPress Enter to close this. '; read -r _"#;

#[derive(Default)]
pub struct Runs {
    /// The ones whose output is on the screen, by the number the screen gave them.
    shown: Mutex<HashMap<u32, Child>>,
    /// When each inline script ran last, and what it said.
    lines: Mutex<HashMap<String, (Instant, Option<String>)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Runs {
    /// What an inline script said last.
    pub fn line(&self, id: &str) -> Option<String> {
        lock(&self.lines).get(id).and_then(|(_, line)| line.clone())
    }
}

/// What a script printed so far, read as it comes.
struct Output {
    /// The text, and how much there was in all.
    text: Arc<Mutex<(Vec<u8>, usize)>>,
    closed: Receiver<()>,
}

impl Output {
    fn of(mut pipe: impl Read + Send + 'static) -> Self {
        let text = Arc::new(Mutex::new((Vec::new(), 0)));
        let (open, closed) = channel();
        let kept = Arc::clone(&text);
        std::thread::spawn(move || {
            let _open = open;
            let mut part = [0; 8192];
            while let Ok(size @ 1..) = pipe.read(&mut part) {
                let mut kept = lock(&kept);
                kept.0.extend_from_slice(&part[..size]);
                kept.1 += size;
                if kept.0.len() > 2 * MAX_OUTPUT {
                    let extra = kept.0.len() - MAX_OUTPUT;
                    kept.0.drain(..extra);
                }
            }
        });
        Self { text, closed }
    }

    fn so_far(&self) -> (String, usize) {
        let text = lock(&self.text);
        (String::from_utf8_lossy(&text.0).into_owned(), text.1)
    }

    /// All of it, once the script has ended.
    fn finish(&self) -> String {
        let _ = self.closed.recv_timeout(LAST_WORDS);
        self.so_far().0
    }
}

/// Ends a script and everything it started that is still with it.
fn stop(child: &Child) {
    // A group of its own, so this can't reach Ntem.
    let group = -(child.id() as i32);
    unsafe { libc::kill(group, libc::SIGTERM) };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        unsafe { libc::kill(group, libc::SIGKILL) };
    });
}

struct Finished {
    status: ExitStatus,
    said: String,
    complained: String,
}

impl Finished {
    /// The line to show: the last one, or what went wrong.
    fn line(&self) -> Result<Option<String>, String> {
        if self.status.success() {
            return Ok(last_line(&self.said));
        }
        Err(last_line(&self.complained)
            .or_else(|| last_line(&self.said))
            .unwrap_or_else(|| "It stopped with an error, without saying why".to_string()))
    }
}

fn finish(mut child: Child, limit: Option<Duration>) -> Result<Finished, String> {
    let said = Output::of(child.stdout.take().expect("stdout is piped"));
    let complained = Output::of(child.stderr.take().expect("stderr is piped"));
    let started = Instant::now();
    let status = loop {
        let ended = match limit {
            None => child.wait().map(Some),
            Some(_) => child.try_wait(),
        };
        if let Some(status) = ended.map_err(|error| error.to_string())? {
            break status;
        }
        if limit.is_some_and(|limit| started.elapsed() > limit) {
            stop(&child);
            launch::reap_when_done(child);
            return Err("It took too long".to_string());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Finished { status, said: said.finish(), complained: complained.finish() })
}

fn write_stand_ins(folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    for (name, text) in STAND_INS {
        let path = folder.join(name);
        if fs::read(&path).is_ok_and(|there| there == text.as_bytes()) {
            continue;
        }
        // Put there in one go, as another script may be using it.
        let part = folder.join(format!(".{name}-{}", std::process::id()));
        fs::write(&part, text)?;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755))?;
        fs::rename(part, path)?;
    }
    Ok(())
}

fn stand_ins(app: &AppHandle) -> PathBuf {
    let folder = app.path().app_cache_dir().unwrap_or_default().join("bin");
    if let Err(error) = write_stand_ins(&folder) {
        tracing::warn!(%error, "Scripts can't use open and pbcopy");
    }
    folder
}

/// Where scripts look for programs.
fn search_path(stand_ins: &Path) -> OsString {
    let usual = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    let mut folders: Vec<_> = std::env::split_paths(&usual).collect();
    let own = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin"));
    for more in own.into_iter().chain([PathBuf::from("/usr/local/bin"), stand_ins.to_path_buf()]) {
        if !folders.contains(&more) {
            folders.push(more);
        }
    }
    std::env::join_paths(folders).unwrap_or(usual)
}

fn start(app: &AppHandle, command: &Command, together: bool) -> Result<Child, String> {
    launch::start_with_output(SCOPE, command, &search_path(&stand_ins(app)), together)
}

fn find(index: &LauncherIndex, id: &str) -> Result<Script, String> {
    index
        .scripts
        .read()
        .map_err(|_| "Script lock was poisoned".to_string())?
        .scripts
        .iter()
        .find(|script| script.id == id)
        .cloned()
        .ok_or_else(|| "That script is no longer there".to_string())
}

fn count(app: &AppHandle, script: &Script) {
    if let Err(error) = app.state::<UsageStore>().record(&script.result(None).kind) {
        tracing::warn!(%error, "This script will not count as recently used");
    }
}

/// Runs a script without a window, and tells in a notification what it said.
pub fn run_in_background(app: &AppHandle, script: &Script, values: &[String]) -> Result<(), String> {
    count(app, script);
    if script.mode == Mode::Terminal {
        return run_in_terminal(app, script, values);
    }
    let child = start(app, &script.command(values)?, false)?;
    let title = script.title.clone();
    std::thread::spawn(move || match finish(child, None).and_then(|done| done.line()) {
        Ok(Some(line)) => notify(&title, &line),
        Ok(None) => {}
        Err(error) => notify(&format!("“{title}” did not work"), &error),
    });
    Ok(())
}

fn run_in_terminal(app: &AppHandle, script: &Script, values: &[String]) -> Result<(), String> {
    let inner = script.command(values)?;
    let folder = inner.get_current_dir().unwrap_or(Path::new("/"));
    let text = |part: &std::ffi::OsStr| part.to_string_lossy().into_owned();
    let mut words: Vec<String> = ["sh", "-c", IN_TERMINAL, "ntem"].map(str::to_string).to_vec();
    words.extend([text(&search_path(&stand_ins(app))), text(folder.as_os_str()), text(inner.get_program())]);
    words.extend(inner.get_args().map(text));
    let words = terminal::wrap_in_terminal(words).ok_or("No terminal was found to run it in")?;
    launch::start(SCOPE, Command::new(&words[0]).args(&words[1..]).current_dir(folder))
}

#[tauri::command]
pub fn list_scripts(index: State<'_, LauncherIndex>) -> Result<Loaded, String> {
    index
        .scripts
        .read()
        .map(|loaded| loaded.clone())
        .map_err(|_| "Script lock was poisoned".to_string())
}

/// Runs a script. Gives the line to show for those that show one.
#[tauri::command(async)]
pub fn run_script(id: String, values: Vec<String>, app: AppHandle) -> Result<Option<String>, String> {
    let script = find(&app.state::<LauncherIndex>(), &id)?;
    if !matches!(script.mode, Mode::Compact | Mode::Inline) {
        return run_in_background(&app, &script, &values).map(|()| None);
    }
    let child = start(&app, &script.command(&values)?, false)?;
    count(&app, &script);
    let finished = finish(child, None)?;
    let line = finished.line();
    if script.mode == Mode::Inline {
        let first = first_line(&finished.said).filter(|_| finished.status.success());
        let said = first.or_else(|| line.clone().err());
        lock(&app.state::<Runs>().lines).insert(script.id.clone(), (Instant::now(), said));
    }
    // Ntem may have been closed meanwhile, and would say it to nobody.
    let visible = app.get_webview_window("main").is_some_and(|window| window.is_visible().unwrap_or(true));
    if !visible {
        match &line {
            Ok(line) => notify(&script.title, line.as_deref().unwrap_or("Done")),
            Err(error) => notify(&format!("“{}” did not work", script.title), error),
        }
    }
    line.map(|line| Some(line.unwrap_or_else(|| "Done".to_string())))
}

#[derive(Clone, serde::Serialize)]
struct Shown {
    run: u32,
    text: String,
    running: bool,
    failed: bool,
}

/// Runs a script whose output is shown as it comes, with `ntem://script`.
/// `run` is a number the screen chose, to tell one from the next.
#[tauri::command(async)]
pub fn show_script(id: String, values: Vec<String>, run: u32, app: AppHandle) -> Result<(), String> {
    let script = find(&app.state::<LauncherIndex>(), &id)?;
    let mut child = start(&app, &script.command(&values)?, true)?;
    count(&app, &script);
    let output = Output::of(child.stdout.take().expect("stdout is piped"));
    lock(&app.state::<Runs>().shown).insert(run, child);
    std::thread::spawn(move || {
        let show = |text: String, running: bool, failed: bool| {
            let _ = app.emit("ntem://script", Shown { run, text, running, failed });
        };
        let mut seen = 0;
        let status = loop {
            // Checked and taken out at once, so that nobody stops a program that
            // has got the same number since.
            {
                let runs = app.state::<Runs>();
                let mut shown = lock(&runs.shown);
                let ended = shown.get_mut(&run).map(|child| child.try_wait());
                match ended {
                    Some(Ok(None)) => {}
                    Some(Ok(Some(status))) => {
                        shown.remove(&run);
                        break Some(status);
                    }
                    _ => {
                        shown.remove(&run);
                        break None;
                    }
                }
            }
            let (text, size) = output.so_far();
            // A long text takes the window longer to show.
            let pause = SHOW_EVERY * (1 + text.len() / (64 * 1024)) as u32;
            if size != seen {
                seen = size;
                show(text, true, false);
            }
            std::thread::sleep(pause);
        };
        show(output.finish(), false, !status.is_some_and(|status| status.success()));
    });
    Ok(())
}

#[tauri::command]
pub fn stop_script(run: u32, runs: State<'_, Runs>) {
    if let Some(child) = lock(&runs.shown).get(&run) {
        stop(child);
    }
}

/// Runs the inline scripts whose line has become old, and tells the window.
pub fn refresh_lines(app: &AppHandle, hidden: &[String]) {
    let index = app.state::<LauncherIndex>();
    let Ok(loaded) = index.scripts.read().map(|loaded| loaded.scripts.clone()) else {
        return;
    };
    let runs = app.state::<Runs>();
    let mut due = Vec::new();
    {
        let mut lines = lock(&runs.lines);
        lines.retain(|id, _| loaded.iter().any(|script| script.id == *id));
        let inline = loaded
            .into_iter()
            .filter(|script| script.mode == Mode::Inline && !hidden.contains(&script.id));
        for script in inline.take(MAX_INLINE) {
            let before = lines.get(&script.id);
            if before.is_some_and(|(at, _)| at.elapsed() < script.refresh) {
                continue;
            }
            let line = before.and_then(|(_, line)| line.clone());
            lines.insert(script.id.clone(), (Instant::now(), line));
            due.push(script);
        }
    }
    for script in due {
        let app = app.clone();
        std::thread::spawn(move || {
            let finished = script
                .command(&[])
                .and_then(|command| start(&app, &command, false))
                .and_then(|child| finish(child, Some(INLINE_TIME)));
            let line = match finished {
                Ok(done) if done.status.success() => first_line(&done.said),
                Ok(done) => done.line().err(),
                Err(error) => Some(error),
            };
            let changed = lock(&app.state::<Runs>().lines)
                .insert(script.id, (Instant::now(), line.clone()))
                .is_none_or(|(_, before)| before != line);
            if changed {
                let _ = app.emit("ntem://refresh", ());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, limit: Option<Duration>) -> Result<Finished, String> {
        let mut command = Command::new("sh");
        command.args(["-c", text]).current_dir("/");
        let path = std::env::var_os("PATH").unwrap();
        finish(launch::start_with_output(SCOPE, &command, &path, false)?, limit)
    }

    #[test]
    fn gives_the_last_line_or_what_went_wrong() {
        let done = run("echo one; echo two; echo noise >&2", None).unwrap();
        assert_eq!(done.line(), Ok(Some("two".to_string())));
        assert_eq!(run("true", None).unwrap().line(), Ok(None));
        let failed = run("echo one; echo no such city >&2; exit 3", None).unwrap();
        assert_eq!(failed.line(), Err("no such city".to_string()));
        assert!(run("exit 1", None).unwrap().line().unwrap_err().contains("without saying why"));
    }

    #[test]
    fn does_not_wait_for_what_a_script_opened() {
        let started = Instant::now();
        let done = run("sleep 20 & echo opened", None).unwrap();
        assert_eq!(done.line(), Ok(Some("opened".to_string())));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn stops_one_that_takes_too_long() {
        let error = run("sleep 20", Some(Duration::from_millis(200))).err();
        assert_eq!(error.as_deref(), Some("It took too long"));
    }

    #[test]
    fn keeps_the_newest_part_of_a_long_output() {
        let done = run("yes 1234567 | head -c 2000000; echo the end", None).unwrap();
        assert!(done.said.len() <= 2 * MAX_OUTPUT);
        assert!(done.said.ends_with("the end\n"));
    }

    #[test]
    fn stand_ins_come_after_real_programs() {
        let folder = std::env::temp_dir().join(format!("ntem-stand-ins-{}", std::process::id()));
        write_stand_ins(&folder).unwrap();
        write_stand_ins(&folder).unwrap();
        let path = search_path(&folder);
        assert_eq!(std::env::split_paths(&path).last().unwrap(), folder);
        let refused = Command::new(folder.join("open")).args(["-a", "Safari"]).output().unwrap();
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("Macs only"));
        fs::remove_dir_all(folder).unwrap();
    }
}
