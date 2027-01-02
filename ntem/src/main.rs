//! Ntem's Rust host: Linux integration, search, and commands for the TypeScript UI.

mod bluetooth;
mod clipboard_events;
mod clipboard_history;
mod desktop;
mod instance;
mod job_root;
mod kde;
mod keymap;
mod launch;
mod media;
mod package_job;
mod paste;
mod script_runs;
mod secret_clipboard;
mod wifi;
mod windows;
mod settings;
mod shortcuts;
mod system_tray;

use arboard::{Clipboard, ImageData};
use clipboard_events::ClipboardEvents;
use clipboard_history::{ClipboardContent, ClipboardEntry, ClipboardHistoryStore};
use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use script_runs::Runs;
use settings::{AppSettings, SettingsStore};
use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};
use shortcuts::Shortcuts;
use tauri::{Emitter, Manager, State, WindowEvent};
use tracing_subscriber::EnvFilter;
use ntem_core::{
    app_index::{desktop_files, index_applications},
    calculator, command_palette,
    command_palette::builtin_commands,
    currencies, desktop_exec, exchange_rates,
    extension_list::{self, ListedExtension},
    extensions::{self, ExtensionAction},
    file_search::{self, index_files, ContentMatches, FileEntry},
    new_version,
    packages::{self, Catalogue},
    updates::Updates,
    rank::Ranker,
    scripts::{self, Mode, Script},
    snippets::{Snippet, SnippetStore},
    terminal, units,
    usage::UsageStore,
    web_search,
    PackageTask, ResultItem, ResultKind,
};

/// Long enough for a small program that asks a website.
const EXTENSION_TIMEOUT: Duration = Duration::from_secs(3);
/// Extensions wait for a pause in typing, so they don't start for every letter.
const TYPING_PAUSE: Duration = Duration::from_millis(120);
const PLAYER_TIME: Duration = Duration::from_millis(150);
/// How long the list of files may be out of date before it is read again.
const FILES_MAX_AGE: Duration = Duration::from_secs(120);
const CLIPBOARD_SETTLE: Duration = Duration::from_millis(60);
const CLIPBOARD_REPEAT: Duration = Duration::from_secs(1);
const CLIPBOARD_RETRY: Duration = Duration::from_secs(5);
const CONTENT_SEARCH_TIME: Duration = Duration::from_secs(3);

struct LauncherIndex {
    applications: RwLock<Vec<ResultItem>>,
    commands: Vec<ResultItem>,
    files: RwLock<Vec<FileEntry>>,
    files_read_at: Mutex<Option<Instant>>,
    /// Goes up with every file search, so that older ones stop reading.
    file_searches: AtomicUsize,
    extensions: RwLock<extensions::Loaded>,
    scripts: RwLock<scripts::Loaded>,
    /// The list as it was last shown, so that what was shown is what gets installed.
    /// Kept locked while installing, so that two at once can't get in each other's way.
    extension_list: Mutex<Vec<ListedExtension>>,
    latest_query: Mutex<String>,
    /// Read when it is first needed.
    packages: Mutex<Option<Arc<Catalogue>>>,
    updates: Mutex<Option<Updates>>,
    refreshing: AtomicBool,
}

/// Looks for new and removed apps and files in the background, so they show up
/// without restarting Ntem.
fn refresh_index(app: &tauri::AppHandle) {
    let app = app.clone();
    if app
        .state::<LauncherIndex>()
        .refreshing
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    std::thread::spawn(move || {
        let index = app.state::<LauncherIndex>();
        let applications = index_applications();
        match index.applications.write() {
            Ok(mut current) => *current = applications,
            Err(_) => tracing::error!("Application index lock was poisoned"),
        }
        if let Ok(folder) = extensions_folder(&app) {
            read_extensions(&index, &folder);
        }
        if let Ok(folder) = scripts_folder(&app) {
            read_scripts(&index, &folder);
        }
        let settings = app.state::<SettingsStore>().get();
        if let Ok(settings) = &settings {
            script_runs::refresh_lines(&app, &settings.hidden);
        }
        refresh_files(&index, settings.is_ok_and(|settings| settings.search_files));
        index.refreshing.store(false, Ordering::Release);
    });
}

fn read_extensions(index: &LauncherIndex, folder: &Path) {
    let loaded = extensions::load(folder);
    for (id, reason) in &loaded.problems {
        tracing::warn!(id, reason, "Extension not loaded");
    }
    if let Ok(mut current) = index.extensions.write() {
        *current = loaded;
    }
}

fn read_scripts(index: &LauncherIndex, folder: &Path) {
    let loaded = scripts::load(folder);
    for (name, reason) in &loaded.problems {
        tracing::warn!(name, reason, "Script not loaded");
    }
    if let Ok(mut current) = index.scripts.write() {
        *current = loaded;
    }
}

fn refresh_files(index: &LauncherIndex, enabled: bool) {
    let Ok(mut read_at) = index.files_read_at.lock() else {
        return;
    };
    let files = match (enabled, home_dir()) {
        (true, Some(home)) => {
            if read_at.is_some_and(|at| at.elapsed() < FILES_MAX_AGE) {
                return;
            }
            let files = index_files(&home);
            *read_at = Some(Instant::now());
            files
        }
        _ => {
            *read_at = None;
            Vec::new()
        }
    };
    tracing::info!(count = files.len(), "Indexed files");
    if let Ok(mut current) = index.files.write() {
        *current = files;
    }
}

fn extensions_folder(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("extensions"))
        .map_err(|error| error.to_string())
}

fn scripts_folder(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("scripts"))
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn open_scripts_folder(app: tauri::AppHandle) -> Result<(), String> {
    let folder = scripts_folder(&app)?;
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not create {}: {error}", folder.display()))?;
    open_with_desktop(folder)
}

/// The scripts as they are to be listed, with what the inline ones said last.
fn script_results(index: &LauncherIndex, runs: &Runs) -> Result<Vec<(Script, ResultItem)>, String> {
    let loaded = index
        .scripts
        .read()
        .map_err(|_| "Script lock was poisoned".to_string())?;
    Ok(loaded
        .scripts
        .iter()
        .map(|script| (script.clone(), script.result(runs.line(&script.id).as_deref())))
        .collect())
}

#[tauri::command]
fn list_extensions(index: State<'_, LauncherIndex>) -> Result<extensions::Loaded, String> {
    index
        .extensions
        .read()
        .map(|loaded| loaded.clone())
        .map_err(|_| "Extension lock was poisoned".to_string())
}

#[tauri::command(async)]
fn open_extensions_folder(app: tauri::AppHandle) -> Result<(), String> {
    let folder = extensions_folder(&app)?;
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not create {}: {error}", folder.display()))?;
    open_with_desktop(folder)
}

/// Asks for the list of extensions that can be installed.
#[tauri::command(async)]
fn fetch_extension_list(index: State<'_, LauncherIndex>) -> Result<Vec<ListedExtension>, String> {
    let list = extension_list::fetch()?;
    *lock_extension_list(&index)? = list.clone();
    Ok(list)
}

fn lock_extension_list(
    index: &LauncherIndex,
) -> Result<std::sync::MutexGuard<'_, Vec<ListedExtension>>, String> {
    index
        .extension_list
        .lock()
        .map_err(|_| "Extension list lock was poisoned".to_string())
}

/// Installs or updates an extension from the list that was last shown.
#[tauri::command(async)]
fn install_extension(
    id: String,
    app: tauri::AppHandle,
    index: State<'_, LauncherIndex>,
) -> Result<(), String> {
    let folder = extensions_folder(&app)?;
    let list = lock_extension_list(&index)?;
    let extension = list
        .iter()
        .find(|extension| extension.id == id)
        .ok_or("That extension is no longer in the list")?;
    extension_list::install(&folder, extension)?;
    read_extensions(&index, &folder);
    Ok(())
}

#[tauri::command(async)]
fn remove_extension(
    id: String,
    app: tauri::AppHandle,
    index: State<'_, LauncherIndex>,
) -> Result<(), String> {
    let folder = extensions_folder(&app)?;
    let _list = lock_extension_list(&index)?;
    extension_list::remove(&folder, &id)?;
    read_extensions(&index, &folder);
    Ok(())
}

#[tauri::command(async)]
fn open_extension_code(id: String) -> Result<(), String> {
    open_with_desktop(extension_list::code_page(&id)?)
}

/// The version that is out, if it is newer than this one.
#[tauri::command(async)]
fn newer_version(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?
        .join("new-version.json");
    Ok(new_version::newer_than(env!("CARGO_PKG_VERSION"), &cache))
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command(async)]
fn open_project_page(page: String) -> Result<(), String> {
    open_with_desktop(match page.as_str() {
        "code" => "https://github.com/nuel34/Ntem",
        "changes" => "https://github.com/nuel34/Ntem/releases",
        "problems" => "https://github.com/nuel34/Ntem/issues",
        _ => return Err("There is no such page".to_string()),
    })
}

#[tauri::command(async)]
fn open_download_page() -> Result<(), String> {
    open_with_desktop(new_version::PAGE)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

struct HotkeyStatusHandle(Arc<RwLock<ntem_hotkey::HotkeyListenerStatus>>);

#[tauri::command]
fn get_hotkey_status(status: State<'_, HotkeyStatusHandle>) -> Result<String, String> {
    let guard = status
        .0
        .read()
        .map_err(|_| "Hotkey status lock was poisoned".to_string())?;
    let label = match *guard {
        ntem_hotkey::HotkeyListenerStatus::Initializing => "initializing",
        ntem_hotkey::HotkeyListenerStatus::PortalActive => "portal_active",
        ntem_hotkey::HotkeyListenerStatus::Active => "active",
        ntem_hotkey::HotkeyListenerStatus::PermissionDenied => "permission_denied",
        ntem_hotkey::HotkeyListenerStatus::NoDevices => "no_devices",
    };
    Ok(label.to_string())
}

#[tauri::command]
fn get_settings(store: State<'_, SettingsStore>) -> Result<AppSettings, String> {
    store.get()
}

#[tauri::command(async)]
fn save_settings(
    settings: AppSettings,
    app: tauri::AppHandle,
    store: State<'_, SettingsStore>,
    history: State<'_, ClipboardHistoryStore>,
    shortcuts: State<'_, Shortcuts>,
) -> Result<(), String> {
    let before = store.get()?;
    let search_files_changed = before.search_files != settings.search_files;
    settings.validate()?;
    // The desktop has the last word, so nothing is saved that it refuses.
    if before.shortcuts != settings.shortcuts && shortcuts::are_possible() {
        shortcuts.change(&settings.shortcuts)?;
    }
    store.save(settings.clone())?;
    if search_files_changed {
        refresh_index(&app);
    }
    history.list(&settings.clipboard_history).map(|_| ())
}

#[tauri::command]
fn clipboard_history_count(
    history: State<'_, ClipboardHistoryStore>,
    settings: State<'_, SettingsStore>,
) -> Result<usize, String> {
    Ok(history.list(&settings.get()?.clipboard_history)?.len())
}

#[tauri::command]
fn delete_clipboard_item(id: u64, history: State<'_, ClipboardHistoryStore>) -> Result<(), String> {
    history.remove(id)
}

/// Shows a file in the file manager with the file selected, or at least opens
/// the folder it is in.
#[tauri::command(async)]
fn show_in_folder(path: PathBuf) -> Result<(), String> {
    let address = format!("file://{}", web_search::encode_path(&path));
    let shown = ProcessCommand::new("gdbus")
        .args(["call", "--session", "--timeout", "5"])
        .args(["--dest", "org.freedesktop.FileManager1"])
        .args(["--object-path", "/org/freedesktop/FileManager1"])
        .args(["--method", "org.freedesktop.FileManager1.ShowItems"])
        .arg(format!("['{address}']"))
        .arg("")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    match path.parent() {
        Some(folder) if !shown => open_with_desktop(folder),
        _ => Ok(()),
    }
}

#[tauri::command]
fn clear_clipboard_history(history: State<'_, ClipboardHistoryStore>) -> Result<(), String> {
    history.clear()
}

#[tauri::command]
fn clear_recent_items(usage: State<'_, UsageStore>) -> Result<(), String> {
    usage.clear()
}

#[tauri::command]
fn list_snippets(snippets: State<'_, SnippetStore>) -> Result<Vec<Snippet>, String> {
    snippets.list()
}

#[tauri::command]
fn save_snippet(
    id: Option<u64>,
    title: String,
    keyword: String,
    content: String,
    snippets: State<'_, SnippetStore>,
) -> Result<Snippet, String> {
    snippets.upsert(id, title, keyword, content)
}

#[tauri::command]
fn delete_snippet(id: u64, snippets: State<'_, SnippetStore>) -> Result<(), String> {
    snippets.delete(id)
}

fn snippet_to_result(snippet: Snippet) -> ResultItem {
    ResultItem {
        title: snippet.title,
        subtitle: Some(format!(
            "{}  {}",
            snippet.keyword,
            preview_text(&snippet.content)
        )),
        kind: ResultKind::Snippet {
            id: snippet.id,
            keyword: snippet.keyword,
            content: snippet.content,
        },
    }
}

/// The ID of an app, a command or a script, which are what settings can be about.
fn id_of(item: &ResultItem) -> Option<&String> {
    match &item.kind {
        ResultKind::Application { id, .. }
        | ResultKind::Command { id }
        | ResultKind::Script { id, .. } => Some(id),
        _ => None,
    }
}

fn is_hidden(settings: &AppSettings, item: &ResultItem) -> bool {
    id_of(item).is_some_and(|id| settings.hidden.contains(id))
}

/// Every command, script and app, for the list in Settings.
#[tauri::command(async)]
fn list_items(
    index: State<'_, LauncherIndex>,
    runs: State<'_, Runs>,
) -> Result<Vec<ResultItem>, String> {
    let scripts = script_results(&index, &runs)?;
    let applications = index
        .applications
        .read()
        .map_err(|_| "Application index lock was poisoned".to_string())?;
    Ok(index
        .commands
        .iter()
        .chain(scripts.iter().map(|(_, item)| item))
        .chain(applications.iter())
        .cloned()
        .collect())
}

/// What the launcher shows before anything is typed: pinned apps, recently
/// used ones, scripts that show a line, then Ntem's own commands.
fn home_results(
    index: &LauncherIndex,
    runs: &Runs,
    usage: &UsageStore,
    settings: &AppSettings,
) -> Result<Vec<ResultItem>, String> {
    let applications = index
        .applications
        .read()
        .map_err(|_| "Application index lock was poisoned".to_string())?;
    let scripts = script_results(index, runs)?;
    let (inline, others): (Vec<_>, Vec<_>) =
        scripts.iter().partition(|(script, _)| script.mode == Mode::Inline);
    let pinned = &settings.pinned_apps;
    let is_shown = |item: &&ResultItem| !is_hidden(settings, item);
    let is_own = |item: &&ResultItem| {
        matches!(&item.kind, ResultKind::Command { id } if id.starts_with("ntem.") && id != "ntem.quit")
    };
    // Power commands are left out, so Enter on an empty search never reaches them.
    let pin_of = |item: &ResultItem| match &item.kind {
        ResultKind::Application { exec, .. } => pinned.iter().position(|pin| pin == exec),
        _ => None,
    };
    let mut pinned_apps: Vec<_> = applications
        .iter()
        .filter(is_shown)
        .filter_map(|item| Some((pin_of(item)?, item)))
        .collect();
    pinned_apps.sort_by_key(|(position, _)| *position);
    let mut recent: Vec<_> = applications
        .iter()
        .filter(is_shown)
        .filter(|item| pin_of(item).is_none())
        .chain(others.iter().map(|(_, item)| item).filter(is_shown))
        .map(|item| (usage.score(&item.kind), item))
        .filter(|(score, _)| *score > 0.0)
        .collect();
    recent.sort_by(|left, right| right.0.total_cmp(&left.0));
    Ok(pinned_apps
        .into_iter()
        .map(|(_, item)| item)
        .chain(recent.into_iter().take(5).map(|(_, item)| item))
        .chain(inline.iter().map(|(_, item)| item).filter(is_shown))
        .chain(index.commands.iter().filter(is_own).filter(is_shown))
        .cloned()
        .collect())
}

/// The rest of the query after one of `words`, such as "clipboard" or "file".
fn after_prefix<'a>(query: &'a str, words: &[&str]) -> Option<&'a str> {
    let (first, rest) = query.split_once(' ').unwrap_or((query, ""));
    words
        .iter()
        .any(|word| first.eq_ignore_ascii_case(word))
        .then(|| rest.trim())
}

/// Files that match, or the ones used and changed lately for an empty query.
fn find_files(
    index: &LauncherIndex,
    usage: &UsageStore,
    query: &str,
    limit: usize,
) -> Result<Vec<ResultItem>, String> {
    let home = home_dir().unwrap_or_default();
    let used = usage.files();
    let files = index
        .files
        .read()
        .map_err(|_| "File index lock was poisoned".to_string())?;
    if !query.is_empty() {
        return Ok(file_search::search_files(&files, query, &home, limit, |path| {
            used.iter().any(|file| file == path)
        }));
    }
    let mut results: Vec<_> = used
        .iter()
        .take(limit / 2)
        .map(|path| file_search::result(path, path.is_dir(), &home))
        .collect();
    let shown = &used[..used.len().min(limit / 2)];
    results.extend(
        file_search::recent_files(&files, &home, limit)
            .into_iter()
            .filter(|item| {
                !matches!(&item.kind, ResultKind::File { path, .. } if shown.contains(path))
            })
            .take(limit - shown.len()),
    );
    Ok(results)
}

/// Offered where files would be, so that a missing file is not a mystery.
fn turn_on_file_search() -> ResultItem {
    ResultItem {
        title: "Turn on file search".to_string(),
        subtitle: Some("It is off, so files are not shown".to_string()),
        kind: ResultKind::Command {
            id: "ntem.files-on".to_string(),
        },
    }
}

#[tauri::command(async)]
fn search_files(
    query: String,
    index: State<'_, LauncherIndex>,
    settings: State<'_, SettingsStore>,
    usage: State<'_, UsageStore>,
) -> Result<Vec<ResultItem>, String> {
    index.file_searches.fetch_add(1, Ordering::AcqRel);
    if !settings.get()?.search_files {
        return Ok(vec![turn_on_file_search()]);
    }
    // Just turned on: wait for the list instead of showing nothing.
    if index.files.read().is_ok_and(|files| files.is_empty()) {
        refresh_files(&index, true);
    }
    find_files(&index, &usage, query.trim(), 30)
}

#[tauri::command(async)]
fn search_file_contents(
    query: String,
    index: State<'_, LauncherIndex>,
    settings: State<'_, SettingsStore>,
) -> Result<ContentMatches, String> {
    let search = index.file_searches.load(Ordering::Acquire);
    let files = match index.files.read() {
        Ok(files) if settings.get()?.search_files => file_search::readable_files(&files),
        _ => Vec::new(),
    };
    Ok(file_search::search_contents(
        &files,
        &query,
        &home_dir().unwrap_or_default(),
        30,
        CONTENT_SEARCH_TIME,
        || index.file_searches.load(Ordering::Acquire) != search,
    ))
}

fn catalogue(index: &LauncherIndex) -> Result<Arc<Catalogue>, String> {
    let mut kept = index
        .packages
        .lock()
        .map_err(|_| "Package lock was poisoned".to_string())?;
    if let Some(catalogue) = kept.as_ref().filter(|catalogue| catalogue.is_current()) {
        return Ok(Arc::clone(catalogue));
    }
    let catalogue = Arc::new(Catalogue::read()?);
    *kept = Some(Arc::clone(&catalogue));
    Ok(catalogue)
}

#[tauri::command]
fn can_manage_packages() -> bool {
    packages::supported()
}

#[tauri::command(async)]
fn search_packages(
    query: String,
    installed: bool,
    index: State<'_, LauncherIndex>,
) -> Result<Vec<ResultItem>, String> {
    let query = query.trim();
    let mut results = catalogue(&index)?.search(query, installed, 50);
    if !installed && query.chars().count() >= 2 && packages::aur_helper().is_some() {
        results.push(ResultItem {
            title: format!("Search the AUR for “{query}”"),
            subtitle: Some("Packages that anyone can add. Asks its website".to_string()),
            kind: ResultKind::Command { id: format!("ntem.aur:{query}") },
        });
    }
    Ok(results)
}

#[tauri::command(async)]
fn search_updates(
    query: String,
    index: State<'_, LauncherIndex>,
) -> Result<Vec<ResultItem>, String> {
    // Whoever asks meanwhile waits for the same answer.
    let mut kept = index
        .updates
        .lock()
        .map_err(|_| "Update lock was poisoned".to_string())?;
    if !kept.as_ref().is_some_and(Updates::is_current) {
        *kept = None;
        *kept = Some(Updates::read()?);
    }
    Ok(kept.as_ref().map_or(Vec::new(), |updates| updates.search(&query)))
}

#[tauri::command(async)]
fn search_aur(query: String, index: State<'_, LauncherIndex>) -> Result<Vec<ResultItem>, String> {
    catalogue(&index)?.search_aur(&query, 50)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PackagePlan {
    #[serde(flatten)]
    plan: packages::Plan,
    needs_terminal: bool,
}

/// What to show before a change to the software.
#[tauri::command(async)]
fn plan_package(
    task: PackageTask,
    name: String,
    index: State<'_, LauncherIndex>,
) -> Result<PackagePlan, String> {
    let updating = matches!(task, PackageTask::Update | PackageTask::UpdateSome);
    let known = updating
        .then(|| index.updates.lock().ok()?.as_ref()?.known_download(task, &name))
        .flatten();
    Ok(PackagePlan {
        plan: packages::plan(task, &name, known)?,
        needs_terminal: packages::needs_terminal(task, &name)?,
    })
}

/// Shows where a package of the AUR comes from, with what others say about it.
#[tauri::command(async)]
fn open_aur_page(name: String) -> Result<(), String> {
    open_with_desktop(packages::aur_page(&name)?)
}

/// Returns whether it opened a terminal, which then asks for the password.
#[tauri::command(async)]
fn change_package(app: tauri::AppHandle, task: PackageTask, name: String) -> Result<bool, String> {
    if !packages::needs_terminal(task, &name)? && package_job::start(app, task, name.clone())? {
        return Ok(false);
    }
    let command = packages::in_terminal(&packages::command_line(task, &name)?)?;
    let mut window = ProcessCommand::new(&command[0]);
    launch::start("ntem-packages", window.args(&command[1..]))?;
    Ok(true)
}

/// The package that an app came with, to remove it.
#[tauri::command(async)]
fn package_of_app(id: String) -> Result<String, String> {
    desktop_files(&id)
        .iter()
        .find_map(|file| packages::owner_of(file))
        .ok_or_else(|| "This app did not come from the package manager".to_string())
}

#[tauri::command(async)]
fn search_emoji(query: String, usage: State<'_, UsageStore>) -> Vec<ResultItem> {
    ntem_core::emoji::search(&query, &usage.emoji(), 60)
}

#[tauri::command(async)]
fn search_about(query: String) -> Vec<ResultItem> {
    ntem_core::about::search(&query)
}

#[tauri::command(async)]
fn search_windows(
    query: String,
    index: State<'_, LauncherIndex>,
) -> Result<Vec<ResultItem>, String> {
    let applications = index
        .applications
        .read()
        .map_err(|_| "Application index lock was poisoned".to_string())?;
    // Windows name their app by its title, its command or its icon. Several apps
    // may share an icon, so that counts least.
    let app_of = |class: &str| {
        let matches = applications.iter().filter_map(|item| match &item.kind {
            ResultKind::Application { exec, icon, .. } => {
                let program = exec.split_whitespace().next().unwrap_or_default();
                let program = program.rsplit('/').next().unwrap_or_default();
                let place = [&item.title, program, icon.as_deref().unwrap_or_default()]
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(class))?;
                Some((place, item, icon))
            }
            _ => None,
        });
        matches
            .min_by_key(|(place, ..)| *place)
            .map(|(_, item, icon)| (item.title.clone(), icon.clone()))
    };
    let query = query.trim();
    let ranker = Ranker::new(query);
    let mut found: Vec<_> = windows::list()?
        .into_iter()
        .filter_map(|window| {
            let (app, icon) = app_of(&window.app)
                .unwrap_or_else(|| (window.app.clone(), Some(window.app.clone())));
            let title = if window.title.is_empty() { app.clone() } else { window.title };
            let score = if query.is_empty() {
                None
            } else {
                Some(ranker.score(&title, &[app.clone(), window.app], 0.0)?)
            };
            let item = ResultItem {
                title,
                subtitle: Some(app),
                kind: ResultKind::Window { id: window.id, icon },
            };
            Some((score, item))
        })
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    Ok(found.into_iter().map(|(_, item)| item).collect())
}

/// Keeps the items whose title matches, in the order they came.
fn matching(items: Vec<ResultItem>, query: &str) -> Vec<ResultItem> {
    let query = query.trim();
    let ranker = Ranker::new(query);
    items
        .into_iter()
        .filter(|item| query.is_empty() || ranker.score(&item.title, &[], 0.0).is_some())
        .collect()
}

#[tauri::command(async)]
fn search_music(query: String) -> Result<Vec<ResultItem>, String> {
    Ok(matching(media::list()?, &query))
}

/// `what` is `toggle`, `next`, `previous` or `show`.
#[tauri::command(async)]
fn control_player(player: String, what: String) -> Result<(), String> {
    media::control(Some(&player), &what)
}

#[tauri::command(async)]
fn search_wifi(query: String) -> Result<Vec<ResultItem>, String> {
    Ok(matching(wifi::list()?, &query))
}

#[tauri::command(async)]
fn search_bluetooth(query: String) -> Result<Vec<ResultItem>, String> {
    Ok(matching(bluetooth::list()?, &query))
}

#[tauri::command(async)]
fn rescan_wifi() -> Result<(), String> {
    wifi::rescan()
}

#[tauri::command(async)]
fn connect_wifi(name: String, id: Option<String>, password: Option<String>) -> Result<(), String> {
    wifi::connect(&name, id.as_deref(), password.as_deref())
}

#[tauri::command(async)]
fn disconnect_wifi(id: String) -> Result<(), String> {
    wifi::disconnect(&id)
}

#[tauri::command(async)]
fn forget_wifi(id: String) -> Result<(), String> {
    wifi::forget(&id)
}

#[tauri::command(async)]
fn connect_bluetooth(path: String, connect: bool) -> Result<(), String> {
    bluetooth::connect(&path, connect)
}

#[tauri::command(async)]
fn turn_radio(device: String, on: bool) -> Result<(), String> {
    match device.as_str() {
        "wifi" => wifi::turn(on),
        "bluetooth" => bluetooth::turn(on),
        _ => Err("There is no such device".to_string()),
    }
}

#[tauri::command(async)]
fn search_results(
    query: String,
    app: tauri::AppHandle,
    index: State<'_, LauncherIndex>,
    history: State<'_, ClipboardHistoryStore>,
    settings: State<'_, SettingsStore>,
    snippets: State<'_, SnippetStore>,
    usage: State<'_, UsageStore>,
    runs: State<'_, Runs>,
) -> Result<Vec<ResultItem>, String> {
    let query = query.trim();
    let settings = settings.get()?;
    if query.is_empty() {
        return home_results(&index, &runs, &usage, &settings);
    }
    if let Ok(mut latest) = index.latest_query.lock() {
        *latest = query.to_string();
    }

    if let Some(filter) = after_prefix(query, &["clipboard"]) {
        let filter = if filter.eq_ignore_ascii_case("history") {
            ""
        } else {
            filter
        };
        return search_clipboard(filter, &history, &settings.clipboard_history);
    }
    if let Some(filter) = after_prefix(query, &["snippet", "snippets"]) {
        return Ok(snippets
            .search(filter)?
            .into_iter()
            .take(20)
            .map(snippet_to_result)
            .collect());
    }
    if let Some(action) = ntem_core::system_control::parse_query(query) {
        return Ok(vec![ntem_core::system_control::result_item(action)]);
    }
    let extensions = index
        .extensions
        .read()
        .map(|loaded| loaded.extensions.clone())
        .map_err(|_| "Extension lock was poisoned".to_string())?;
    for extension in &extensions {
        if settings.extensions_off.contains(&extension.id) {
            continue;
        }
        if let Some(rest) = after_prefix(query, &[&extension.keyword]) {
            std::thread::sleep(TYPING_PAUSE);
            if index.latest_query.lock().is_ok_and(|latest| *latest != query) {
                return Ok(Vec::new());
            }
            return extension.search(rest, EXTENSION_TIMEOUT);
        }
    }
    for shortcut in &settings.web_shortcuts {
        if let Some(rest) =
            after_prefix(query, &[&shortcut.keyword]).filter(|rest| !rest.is_empty())
        {
            return Ok(vec![web_search::result(shortcut, rest)]);
        }
    }

    let mut results = Vec::new();
    if let Some(request) = units::parse(query) {
        let plain = |value: f64| calculator::with_commas(&calculator::format_result(value));
        let answer = match (request.convert(), request.units(), request.money()) {
            (Some((value, _)), Some([from, to]), _) => Some(ResultItem {
                title: format!("{} {}", plain(value), to.0),
                subtitle: None,
                kind: ResultKind::Calculation {
                    expression: format!("{} {}", plain(request.amount()), from.0),
                    value,
                    names: [from.1, to.1],
                },
            }),
            (_, _, Some((amount, from, to))) => {
                std::thread::sleep(TYPING_PAUSE);
                if index.latest_query.lock().is_ok_and(|latest| *latest != query) {
                    return Ok(Vec::new());
                }
                let cache = app
                    .path()
                    .app_cache_dir()
                    .map_err(|error| error.to_string())?
                    .join("exchange-rates.json");
                exchange_rates::convert(&cache, amount, from, to)?.map(|(value, days)| {
                    let age = match days {
                        0 => String::new(),
                        1 => ", 1 day old".to_string(),
                        _ => format!(", {days} days old"),
                    };
                    // Small amounts need more than two places to say anything.
                    let money = |value: f64| match value.abs() < 1.0 {
                        true => plain(value),
                        false => calculator::with_commas(&format!("{value:.2}")),
                    };
                    ResultItem {
                        title: format!("{} {to}", money(value)),
                        subtitle: Some(format!("{}{age}", exchange_rates::SOURCE)),
                        kind: ResultKind::Calculation {
                            expression: format!("{} {from}", money(amount)),
                            value,
                            names: [from, to].map(|code| currencies::name(code).to_string()),
                        },
                    }
                })
            }
            _ => None,
        };
        results.extend(answer);
    }
    if query.contains(['+', '-', '*', '/', '%', '(']) {
        if let Ok(value) = calculator::evaluate(query) {
            results.push(ResultItem {
                title: calculator::with_commas(&calculator::format_result(value)),
                subtitle: None,
                kind: ResultKind::Calculation {
                    expression: calculator::neat(query),
                    value,
                    names: ["Question", "Answer"].map(str::to_string),
                },
            });
        }
    }

    let lowercase_query = query.to_lowercase();
    results.extend(
        snippets
            .search(query)?
            .into_iter()
            .filter(|snippet| snippet.keyword.to_lowercase().starts_with(&lowercase_query))
            .take(5)
            .map(snippet_to_result),
    );

    let ranker = Ranker::new(query);
    let applications = index
        .applications
        .read()
        .map_err(|_| "Application index lock was poisoned".to_string())?;
    let scripts = script_results(&index, &runs)?;
    let script_keywords = |id: &str| {
        let script = scripts.iter().find(|(script, _)| script.id == id);
        script.map_or(&[][..], |(script, _)| script.keywords.as_slice())
    };
    let mut matches: Vec<_> = applications
        .iter()
        .chain(index.commands.iter())
        .chain(scripts.iter().map(|(_, item)| item))
        .filter(|item| !is_hidden(&settings, item))
        .filter_map(|item| {
            let used = usage.score(&item.kind);
            let score = match &item.kind {
                ResultKind::Application { keywords, .. } => {
                    ranker.score(&item.title, keywords, used)
                }
                ResultKind::Command { id } => {
                    let keywords: Vec<_> = command_palette::command_keywords(id)
                        .iter()
                        .map(|word| word.to_string())
                        .collect();
                    ranker.score(&item.title, &keywords, used)
                }
                ResultKind::Script { id, .. } => {
                    ranker.score(&item.title, script_keywords(id), used)
                }
                _ => None,
            };
            let alias = id_of(item)
                .and_then(|id| settings.aliases.get(id))
                .and_then(|alias| ranker.alias_score(alias));
            Some((score.max(alias)?, item))
        })
        .collect();
    let keyword_items: Vec<_> = extensions
        .iter()
        .filter(|extension| !settings.extensions_off.contains(&extension.id))
        .map(|extension| (&extension.name, &extension.keyword, &extension.description))
        .map(|(name, keyword, about)| keyword_item(name.clone(), keyword, about.clone()))
        .chain(settings.web_shortcuts.iter().map(|shortcut| {
            let example = format!("Type {} and what to look for", shortcut.keyword);
            keyword_item(format!("Search {}", shortcut.name), &shortcut.keyword, example)
        }))
        .collect();
    matches.extend(keyword_items.iter().filter_map(|(item, keywords)| {
        Some((ranker.score(&item.title, keywords, 0.0)?, item))
    }));
    matches.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    results.extend(matches.into_iter().take(12).map(|(_, item)| item.clone()));
    say_what_plays(&mut results);

    if results.is_empty() {
        results.extend(
            settings
                .web_shortcuts
                .first()
                .map(|shortcut| web_search::result(shortcut, query)),
        );
        if packages::supported() {
            results.push(ResultItem {
                title: format!("Find “{query}” to install"),
                subtitle: None,
                kind: ResultKind::Command {
                    id: format!("ntem.packages:{query}"),
                },
            });
        }
    }
    if query.chars().count() >= 2 {
        results.push(ResultItem {
            title: format!("Search files for “{query}”"),
            subtitle: Some("Names and what is inside".to_string()),
            kind: ResultKind::Command {
                id: format!("ntem.files:{query}"),
            },
        });
    }
    Ok(results)
}

/// Names the song that the music commands are about. The players are asked only
/// if such a command was found, and one that hangs does not hold up the search.
fn say_what_plays(results: &mut [ResultItem]) {
    let is_about_music =
        |item: &&mut ResultItem| matches!(&item.kind, ResultKind::Command { id } if id.starts_with("media."));
    let mut commands = results.iter_mut().filter(is_about_music).peekable();
    if commands.peek().is_none() {
        return;
    }
    let (answer, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || answer.send(media::now_playing()));
    if let Ok(Some(playing)) = answered.recv_timeout(PLAYER_TIME) {
        commands.for_each(|item| item.subtitle = Some(playing.clone()));
    }
}

/// A result that puts `keyword` in the search box, ready for the rest.
fn keyword_item(title: String, keyword: &str, subtitle: String) -> (ResultItem, Vec<String>) {
    let item = ResultItem {
        title,
        subtitle: Some(subtitle),
        kind: ResultKind::Command {
            id: format!("type:{keyword} "),
        },
    };
    (item, vec![keyword.to_string()])
}

fn search_clipboard(
    query: &str,
    history: &ClipboardHistoryStore,
    settings: &settings::ClipboardHistorySettings,
) -> Result<Vec<ResultItem>, String> {
    let entries = history.list(settings)?;
    let matcher = SkimMatcherV2::default();
    let mut matching_entries = entries
        .into_iter()
        .filter_map(|entry| {
            let searchable_text = clipboard_search_text(&entry.content);
            let score = if query.is_empty() {
                0
            } else {
                matcher.fuzzy_match(&searchable_text, query)?
            };
            Some((score, entry))
        })
        .collect::<Vec<_>>();
    matching_entries.sort_by(|(left_score, left), (right_score, right)| {
        right_score
            .cmp(left_score)
            .then_with(|| right.copied_at.cmp(&left.copied_at))
    });

    Ok(matching_entries
        .into_iter()
        .take(20)
        .map(|(_, entry): (i64, ClipboardEntry)| {
            let (title, content_type) = match &entry.content {
                ClipboardContent::Text { text } => (preview_text(text), "Text".to_string()),
                ClipboardContent::Html { text, .. } => (
                    text.as_deref()
                        .map(preview_text)
                        .unwrap_or_else(|| "Rich text".to_string()),
                    "Rich text".to_string(),
                ),
                ClipboardContent::Files { paths } => {
                    let first_name = paths
                        .first()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "File".to_string());
                    let title = if paths.len() > 1 {
                        format!("{first_name} + {} files", paths.len() - 1)
                    } else {
                        first_name
                    };
                    (title, "Files".to_string())
                }
                ClipboardContent::Image { width, height, .. } => {
                    (format!("Image ({width} × {height})"), "Image".to_string())
                }
            };
            let subtitle = match &entry.content {
                ClipboardContent::Files { paths } => format!(
                    "{} file{}",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" }
                ),
                ClipboardContent::Image { .. } => "Image".to_string(),
                _ => content_type,
            };
            ResultItem {
                title,
                subtitle: Some(subtitle),
                kind: ResultKind::ClipboardHistory { id: entry.id },
            }
        })
        .collect())
}

fn clipboard_search_text(content: &ClipboardContent) -> String {
    match content {
        ClipboardContent::Text { text } => text.clone(),
        ClipboardContent::Html { html, text } => text.clone().unwrap_or_else(|| html.clone()),
        ClipboardContent::Files { paths } => paths
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" "),
        ClipboardContent::Image { width, height, .. } => format!("image {width} {height}"),
    }
}

fn preview_text(text: &str) -> String {
    let first_line = text.lines().next().unwrap_or_default();
    let preview = first_line.chars().take(96).collect::<String>();
    if first_line.chars().count() > 96 {
        format!("{preview}...")
    } else if preview.is_empty() {
        "Text".to_string()
    } else {
        preview
    }
}

#[tauri::command]
fn can_paste() -> bool {
    paste::is_possible()
}

async fn paste_copied(app: &tauri::AppHandle) -> Result<(), String> {
    // The keyboard goes back to the other window once Ntem is out of the way.
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|error| error.to_string())?;
    }
    let pasted = tauri::async_runtime::spawn_blocking(paste::into_active_window)
        .await
        .map_err(|error| format!("Paste task failed: {error}"))?;
    // It is copied all the same, and there is no longer a window to say this in.
    if let Err(error) = pasted {
        tracing::warn!(%error, "Copied without pasting");
    }
    Ok(())
}

/// Whether Ntem can set keyboard shortcuts on this desktop.
#[tauri::command]
fn can_set_shortcuts() -> bool {
    shortcuts::are_possible()
}

/// What to run for an item in the keyboard settings of other desktops.
#[tauri::command]
fn shortcut_command(item: &str) -> String {
    shortcuts::command(item)
}

/// Opens an app, a command or a script for its shortcut, or for `ntem --open`. An app
/// that is open already comes to the front instead.
fn open_by_id(app: &tauri::AppHandle, id: &str) {
    let index = app.state::<LauncherIndex>();
    if id.starts_with("script:") {
        // Ntem may have just started, and not have read them yet.
        if index.scripts.read().is_ok_and(|loaded| loaded.scripts.is_empty()) {
            if let Ok(folder) = scripts_folder(app) {
                read_scripts(&index, &folder);
            }
        }
        let script = index.scripts.read().ok().and_then(|loaded| {
            loaded.scripts.iter().find(|script| script.id == id).cloned()
        });
        if let Some(script) = script {
            return open_script(app, script);
        }
    }
    let is_it = |item: &&ResultItem| id_of(item).is_some_and(|other| other == id);
    let item = index.commands.iter().find(is_it).cloned().or_else(|| {
        let applications = index.applications.read().ok()?;
        let found = applications.iter().find(is_it).cloned();
        found
    });
    let Some(item) = item else {
        let id = id.to_string();
        std::thread::spawn(move || package_job::notify("Ntem can't open that", &format!("{id} is no longer there")));
        return;
    };
    // The window shows Ntem's own screens, and asks before a restart.
    let in_window = matches!(&item.kind, ResultKind::Command { id } if !["system.lock", "system.sleep"].contains(&id.as_str()) && !id.starts_with("media."));
    if in_window {
        return open_in_window(app, item);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if switch_to_app(&app, &item.kind).await {
            return;
        }
        let title = item.title.clone();
        let result = launch_result(app.clone(), item, None, None, app.state(), app.state(), app.state()).await;
        if let Err(error) = result {
            package_job::notify(&format!("“{title}” did not work"), &error);
        }
    });
}

fn open_in_window(app: &tauri::AppHandle, item: ResultItem) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        system_tray::show_window(&app);
        let _ = app.emit("ntem://open", item);
    });
}

/// The window is needed only to ask something first or to show what it says.
fn open_script(app: &tauri::AppHandle, script: Script) {
    if !script.runs_by_itself() || !matches!(script.mode, Mode::Silent | Mode::Terminal) {
        return open_in_window(app, script.result(None));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = script_runs::run_in_background(&app, &script, &[]) {
            package_job::notify(&format!("“{}” did not work", script.title), &error);
        }
    });
}

/// Whether the app had a window to switch to. Some desktops do not tell, and
/// then it is opened as usual.
async fn switch_to_app(app: &tauri::AppHandle, kind: &ResultKind) -> bool {
    let Some(window) = windows::list().ok().and_then(|open| windows::of_app(open, kind)) else {
        return false;
    };
    if let Err(error) = switch_to_window(app, &window.id).await {
        tracing::info!(%error, "Opening the app instead");
        return false;
    }
    if let Err(error) = app.state::<UsageStore>().record(kind) {
        tracing::warn!(%error, "This item will not count as recently used");
    }
    true
}

/// Ntem holds on to the keyboard while it shows, so it has to go first.
async fn switch_to_window(app: &tauri::AppHandle, id: &str) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(true) {
            window.hide().map_err(|error| error.to_string())?;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }
    windows::switch_to(id)
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
async fn launch_result(
    app: tauri::AppHandle,
    mut item: ResultItem,
    // Which of an app's other ways to open it, if not the usual one.
    action: Option<usize>,
    // Whether to paste what this copies.
    paste: Option<bool>,
    history: State<'_, ClipboardHistoryStore>,
    usage: State<'_, UsageStore>,
    index: State<'_, LauncherIndex>,
) -> Result<(), String> {
    let kind = item.kind.clone();
    if let (Some(action), ResultKind::Application { exec, actions, .. }) = (action, &mut item.kind)
    {
        let chosen = actions.get(action).ok_or("That is no longer there")?;
        *exec = chosen.exec.clone();
    }
    open_result(&app, item, history, index).await?;
    if let Err(error) = usage.record(&kind) {
        tracing::warn!(%error, "This item will not count as recently used");
    }
    if paste == Some(true) {
        paste_copied(&app).await?;
    }
    Ok(())
}

fn open_with_desktop(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    launch::start("xdg-open", ProcessCommand::new("xdg-open").arg(target))
}

/// Opens a web address or a full path, and nothing else.
fn open_address(target: &str) -> Result<(), String> {
    if web_search::is_web_address(target) || target.starts_with('/') {
        open_with_desktop(target)
    } else {
        Err(format!("Ntem can't open \"{target}\""))
    }
}

/// On X11 the copy is gone once the program that made it lets go of the
/// clipboard, so the last one is kept open.
fn copy(
    set: impl FnOnce(&mut Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), String> {
    static KEPT: Mutex<Option<Clipboard>> = Mutex::new(None);
    let copied = Clipboard::new().and_then(|mut clipboard| {
        set(&mut clipboard)?;
        if let Ok(mut kept) = KEPT.lock() {
            *kept = Some(clipboard);
        }
        Ok(())
    });
    copied.map_err(|error| format!("Could not copy: {error}"))
}

async fn copy_text(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        copy(|clipboard| clipboard.set_text(text))
    })
    .await
    .map_err(|error| format!("Clipboard task failed: {error}"))?
}

#[tauri::command]
async fn copy_to_clipboard(text: String) -> Result<(), String> {
    copy_text(text).await
}

async fn open_result(
    app: &tauri::AppHandle,
    item: ResultItem,
    history: State<'_, ClipboardHistoryStore>,
    index: State<'_, LauncherIndex>,
) -> Result<(), String> {
    match item.kind {
        ResultKind::Application { exec, terminal, icon, id, .. } => {
            let mut args = desktop_exec::parse(&exec, &item.title, icon.as_deref());
            if terminal && !args.is_empty() {
                args = terminal::wrap_in_terminal(args).ok_or_else(|| {
                    "Could not launch application: no terminal emulator found".to_string()
                })?;
            }
            let Some((program, rest)) = args.split_first() else {
                return Err("Could not launch application: empty Exec command".to_string());
            };
            launch::start(&id, ProcessCommand::new(program).args(rest))
        }
        ResultKind::File { path, .. } => open_with_desktop(path),
        ResultKind::Wifi { .. } | ResultKind::Bluetooth { .. } | ResultKind::Switch { .. } => {
            Err("Connections have commands of their own".to_string())
        }
        ResultKind::Emoji { text } | ResultKind::Detail { text } => copy_text(text).await,
        ResultKind::Package { .. } => Err("Software changes have a way of their own".to_string()),
        ResultKind::Window { id, .. } => switch_to_window(app, &id).await,
        ResultKind::Web { url } => open_address(&url),
        ResultKind::Extension { id, action } => match action {
            ExtensionAction::Copy(text) => copy_text(text).await,
            ExtensionAction::Open(target) => open_address(&target),
            ExtensionAction::Run(arguments) => {
                let command = index
                    .extensions
                    .read()
                    .map_err(|_| "Extension lock was poisoned".to_string())?
                    .extensions
                    .iter()
                    .find(|extension| extension.id == id)
                    .ok_or_else(|| "That extension is no longer there".to_string())?
                    .run(&arguments);
                launch::start(&id, &command)
            }
        },
        ResultKind::Script { .. } | ResultKind::Player { .. } => {
            Err("Scripts and players have commands of their own".to_string())
        }
        ResultKind::Command { id } if id.starts_with("media.") => {
            tauri::async_runtime::spawn_blocking(move || media::control(None, &id["media.".len()..]))
                .await
                .map_err(|error| format!("Music task failed: {error}"))?
        }
        ResultKind::Command { id } => command_palette::run_command(&id).map(launch::reap_when_done),
        ResultKind::Calculation { value, .. } => {
            copy_text(calculator::format_result(value)).await
        }
        ResultKind::SystemControl { action } => ntem_core::system_control::apply(action)
            .await
            .map_err(|error| error.to_string()),
        ResultKind::ClipboardHistory { id, .. } => {
            let entry = history.get(id)?;
            let image_data = if matches!(&entry.content, ClipboardContent::Image { .. }) {
                Some(history.image_data(&entry)?)
            } else {
                None
            };
            tauri::async_runtime::spawn_blocking(move || {
                copy(|clipboard| match entry.content {
                    ClipboardContent::Text { text } => clipboard.set_text(text),
                    ClipboardContent::Html { html, text } => clipboard.set().html(html, text),
                    ClipboardContent::Files { paths } => clipboard.set().file_list(&paths),
                    ClipboardContent::Image { .. } => {
                        let (width, height, bytes) =
                            image_data.ok_or(arboard::Error::ContentNotAvailable)?;
                        clipboard.set_image(ImageData {
                            width,
                            height,
                            bytes: Cow::Owned(bytes),
                        })
                    }
                })
            })
            .await
            .map_err(|error| format!("Clipboard task failed: {error}"))?
        }
        ResultKind::Snippet { content, .. } => copy_text(content).await,
    }
}

fn start_clipboard_watcher(app_handle: tauri::AppHandle) -> Result<(), String> {
    std::thread::Builder::new()
        .name("ntem-clipboard-history".to_string())
        .spawn(move || loop {
            match ClipboardEvents::new() {
                Ok(events) => {
                    let error = record_new_copies(&app_handle, events);
                    tracing::warn!(%error, "Clipboard history stopped; trying again");
                }
                Err(error) => tracing::warn!(%error, "Clipboard unavailable; trying again"),
            }
            std::thread::sleep(CLIPBOARD_RETRY);
        })
        .map(|_| ())
        .map_err(|error| format!("Could not start clipboard history watcher: {error}"))
}

/// Saves every new copy while that is turned on. Returns why it had to stop.
fn record_new_copies(app: &tauri::AppHandle, mut events: ClipboardEvents) -> String {
    let mut last: Option<(ClipboardContent, Instant)> = None;
    loop {
        if let Err(error) = events.wait() {
            return error.to_string();
        }
        let preferences = match app.state::<SettingsStore>().get() {
            Ok(settings) => settings.clipboard_history,
            Err(error) => {
                tracing::error!(%error, "Could not read clipboard settings");
                continue;
            }
        };
        if !preferences.capture_enabled {
            continue;
        }
        // Some apps offer a copy in several steps.
        std::thread::sleep(CLIPBOARD_SETTLE);
        // Opened only for this, because an open one keeps a thread running.
        let mut clipboard = match Clipboard::new() {
            Ok(clipboard) => clipboard,
            Err(error) => {
                tracing::warn!(%error, "Could not open the clipboard");
                continue;
            }
        };
        let Some(payload) = read_clipboard(&mut clipboard) else {
            continue;
        };
        let is_repeat = last.as_ref().is_some_and(|(content, at)| {
            *content == payload.content && at.elapsed() < CLIPBOARD_REPEAT
        });
        last = Some((payload.content.clone(), Instant::now()));
        if is_repeat {
            continue;
        }
        let history = app.state::<ClipboardHistoryStore>();
        let result = match payload.content {
            ClipboardContent::Text { text } => history.record_text(text, &preferences),
            ClipboardContent::Html { html, text } => history.record_html(html, text, &preferences),
            ClipboardContent::Files { paths } => history.record_files(paths, &preferences),
            ClipboardContent::Image { width, height, .. } => match payload.image_bytes.as_deref() {
                Some(bytes) => history.record_image(width, height, bytes, &preferences),
                None => Err("Clipboard image data is unavailable".to_string()),
            },
        };
        if let Err(error) = result {
            tracing::error!(%error, "Could not save clipboard history item");
        }
    }
}

struct ClipboardPayload {
    content: ClipboardContent,
    image_bytes: Option<Vec<u8>>,
}

fn read_clipboard(clipboard: &mut Clipboard) -> Option<ClipboardPayload> {
    if secret_clipboard::is_secret() {
        return None;
    }
    if let Ok(paths) = clipboard.get().file_list() {
        if !paths.is_empty() {
            return Some(ClipboardPayload {
                content: ClipboardContent::Files { paths },
                image_bytes: None,
            });
        }
    }

    if let Ok(image) = clipboard.get().image() {
        let bytes = image.bytes.into_owned();
        let (width, height) = (image.width, image.height);
        let fingerprint = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            width.hash(&mut hasher);
            height.hash(&mut hasher);
            bytes.hash(&mut hasher);
            hasher.finish()
        };
        return Some(ClipboardPayload {
            content: ClipboardContent::Image {
                width,
                height,
                fingerprint,
            },
            image_bytes: Some(bytes),
        });
    }

    if let Ok(html) = clipboard.get().html() {
        if !html.trim().is_empty() {
            return Some(ClipboardPayload {
                content: ClipboardContent::Html {
                    html,
                    text: clipboard.get_text().ok(),
                },
                image_bytes: None,
            });
        }
    }

    match clipboard.get_text() {
        Ok(text) if !text.trim().is_empty() => Some(ClipboardPayload {
            content: ClipboardContent::Text { text },
            image_bytes: None,
        }),
        Ok(_) => None,
        Err(error) => {
            tracing::trace!(%error, "No supported content available from system clipboard");
            None
        }
    }
}

fn main() {
    // Within a job of its own, Ntem stands in for sudo.
    let mut arguments = std::env::args_os();
    let called = arguments.next().unwrap_or_default();
    if std::path::Path::new(&called).file_name() == Some("sudo".as_ref()) {
        std::process::exit(job_root::ask(arguments.collect()));
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let mut request = instance::Request::Show;
    let mut start_hidden = false;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--open" => match arguments.next().as_deref().and_then(shortcuts::decode) {
                Some(id) if !id.is_empty() => request = instance::Request::Open(id),
                _ => {
                    eprintln!("--open needs the ID of an app or a command");
                    std::process::exit(2);
                }
            },
            "--toggle" => request = instance::Request::Toggle,
            "--background" => start_hidden = true,
            package_job::ARGUMENT => std::process::exit(package_job::run()),
            job_root::ALLOW => {
                let only_pacman = arguments.next().as_deref() == Some(job_root::ONLY_PACMAN);
                std::process::exit(job_root::allow(only_pacman))
            }
            job_root::ASK => std::process::exit(job_root::ask(std::env::args_os().skip(2).collect())),
            _ => {
                eprintln!("Usage: ntem [--toggle | --open <id> | --background]");
                eprintln!("  --toggle      show or hide the launcher, starting Ntem if needed");
                eprintln!("  --open <id>   open an app or a command, such as ntem.files");
                eprintln!("  --background  start without showing the launcher");
                std::process::exit(if argument == "--help" { 0 } else { 2 });
            }
        }
    }
    let socket = instance::socket_path();
    if let Some(path) = &socket {
        if start_hidden {
            if std::os::unix::net::UnixStream::connect(path).is_ok() {
                return;
            }
        } else if instance::send(path, &request) {
            return;
        }
    }

    desktop::move_from_old_name();
    let applications = index_applications();
    let mut commands = builtin_commands();
    if !packages::supported() {
        commands.retain(|item| {
            !matches!(&item.kind, ResultKind::Command { id } if ["ntem.packages", "ntem.uninstall", "ntem.updates"].contains(&id.as_str()))
        });
    }
    // Whether the tray or a second `ntem` can show the window again.
    let can_come_back = Arc::new(AtomicBool::new(false));
    let found_way_back = Arc::clone(&can_come_back);
    tracing::info!(count = applications.len(), "Indexed applications");

    tauri::Builder::default()
        .manage(LauncherIndex {
            applications: RwLock::new(applications),
            commands,
            files: RwLock::default(),
            files_read_at: Mutex::default(),
            file_searches: AtomicUsize::new(0),
            extensions: RwLock::default(),
            scripts: RwLock::default(),
            extension_list: Mutex::default(),
            latest_query: Mutex::default(),
            packages: Mutex::default(),
            updates: Mutex::default(),
            refreshing: AtomicBool::new(false),
        })
        .manage(Runs::default())
        .setup(move |app| {
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let settings_store =
                SettingsStore::load(settings_path).map_err(std::io::Error::other)?;
            let hotkey_binding = settings_store.hotkey_binding();
            let settings = settings_store.get().map_err(std::io::Error::other)?;
            let (clipboard_settings, saved_shortcuts) =
                (settings.clipboard_history, settings.shortcuts);
            app.manage(settings_store);

            let history_path = app.path().app_data_dir()?.join("clipboard-history.json");
            let history =
                ClipboardHistoryStore::load(history_path).map_err(std::io::Error::other)?;
            history
                .list(&clipboard_settings)
                .map_err(std::io::Error::other)?;
            app.manage(history);
            start_clipboard_watcher(app.handle().clone()).map_err(std::io::Error::other)?;

            let snippets_path = app.path().app_data_dir()?.join("snippets.json");
            let snippet_store =
                SnippetStore::load(snippets_path).map_err(std::io::Error::other)?;
            app.manage(snippet_store);
            app.manage(UsageStore::load(
                app.path().app_data_dir()?.join("usage.json"),
            ));
            refresh_index(app.handle());

            match system_tray::setup(app) {
                Ok(()) => found_way_back.store(true, Ordering::Relaxed),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "System tray unavailable; use “Quit Ntem” in the launcher to end it"
                    );
                }
            }

            let app_handle = app.handle().clone();
            let (mut hotkey_events, hotkey_status) = tauri::async_runtime::block_on(async {
                ntem_hotkey::spawn_listener_with_status(hotkey_binding)
            });
            app.manage(HotkeyStatusHandle(hotkey_status));
            tauri::async_runtime::spawn(async move {
                while let Some(event) = hotkey_events.recv().await {
                    if matches!(event, ntem_hotkey::HotkeyEvent::Launch) {
                        system_tray::toggle_window(&app_handle);
                    }
                }
            });

            if let Some(path) = &socket {
                let app_handle = app.handle().clone();
                let result = instance::listen(path, move |request| {
                    let app = app_handle.clone();
                    let _ = app_handle.run_on_main_thread(move || match request {
                        instance::Request::Show => system_tray::show_window(&app),
                        instance::Request::Toggle => system_tray::toggle_window(&app),
                        instance::Request::Open(id) => open_by_id(&app, &id),
                    });
                });
                match result {
                    Ok(()) => found_way_back.store(true, Ordering::Relaxed),
                    Err(error) => {
                        tracing::warn!(%error, "`ntem --toggle` will not reach this copy of Ntem");
                    }
                }
            }

            let handle = app.handle().clone();
            let shortcuts = Shortcuts::new(move |id| open_by_id(&handle, id));
            shortcuts.start(&saved_shortcuts);
            app.manage(shortcuts);

            // The window is created hidden (tauri.conf.json) for `--background`.
            match &request {
                instance::Request::Open(id) => open_by_id(app.handle(), id),
                _ if !start_hidden => system_tray::show_window(app.handle()),
                _ => {}
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::Focused(true) = event {
                refresh_index(window.app_handle());
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Clipboard history and the shortcut go on. If nothing could
                // bring the window back, closing ends Ntem instead.
                if can_come_back.load(Ordering::Relaxed) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_hotkey_status,
            clipboard_history_count,
            clear_clipboard_history,
            delete_clipboard_item,
            show_in_folder,
            clear_recent_items,
            copy_to_clipboard,
            desktop::app_icon,
            desktop::desktop_palette,
            desktop::get_autostart,
            desktop::set_autostart,
            list_extensions,
            open_extensions_folder,
            script_runs::list_scripts,
            script_runs::run_script,
            script_runs::show_script,
            script_runs::stop_script,
            open_scripts_folder,
            fetch_extension_list,
            install_extension,
            remove_extension,
            open_extension_code,
            newer_version,
            open_download_page,
            list_items,
            version,
            open_project_page,
            list_snippets,
            save_snippet,
            delete_snippet,
            search_results,
            search_files,
            search_emoji,
            search_about,
            can_manage_packages,
            search_packages,
            search_aur,
            search_updates,
            package_of_app,
            plan_package,
            open_aur_page,
            change_package,
            search_windows,
            search_music,
            control_player,
            search_wifi,
            search_bluetooth,
            rescan_wifi,
            connect_wifi,
            disconnect_wifi,
            forget_wifi,
            connect_bluetooth,
            turn_radio,
            search_file_contents,
            launch_result,
            can_paste,
            can_set_shortcuts,
            shortcut_command,
            quit
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Ntem");
}
