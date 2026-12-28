//! Vela's Rust host: Linux integration, search, and commands for the TypeScript UI.

mod clipboard_history;
mod instance;
mod settings;
mod system_tray;

use arboard::{Clipboard, ImageData};
use clipboard_history::{ClipboardContent, ClipboardEntry, ClipboardHistoryStore};
use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use settings::{AppSettings, SettingsStore};
use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
    process::{Child, Command as ProcessCommand, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, RwLock,
    },
};
use tauri::{Manager, State, WindowEvent};
use tracing_subscriber::EnvFilter;
use vela_core::{
    app_index::index_applications,
    calculator, command_palette,
    command_palette::builtin_commands,
    snippets::{Snippet, SnippetStore},
    terminal, ResultItem, ResultKind,
};

struct LauncherIndex {
    applications: RwLock<Vec<ResultItem>>,
    commands: Vec<ResultItem>,
    refreshing: AtomicBool,
}

/// Looks for installed and removed apps in the background, so they show up
/// without restarting Vela.
fn refresh_applications(app: &tauri::AppHandle) {
    let app = app.clone();
    if app
        .state::<LauncherIndex>()
        .refreshing
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    std::thread::spawn(move || {
        let applications = index_applications();
        let index = app.state::<LauncherIndex>();
        match index.applications.write() {
            Ok(mut current) => *current = applications,
            Err(_) => tracing::error!("Application index lock was poisoned"),
        }
        index.refreshing.store(false, Ordering::Release);
    });
}

struct HotkeyStatusHandle(Arc<RwLock<vela_hotkey::HotkeyListenerStatus>>);

#[tauri::command]
fn get_hotkey_status(status: State<'_, HotkeyStatusHandle>) -> Result<String, String> {
    let guard = status
        .0
        .read()
        .map_err(|_| "Hotkey status lock was poisoned".to_string())?;
    let label = match *guard {
        vela_hotkey::HotkeyListenerStatus::Initializing => "initializing",
        vela_hotkey::HotkeyListenerStatus::PortalActive => "portal_active",
        vela_hotkey::HotkeyListenerStatus::Active => "active",
        vela_hotkey::HotkeyListenerStatus::PermissionDenied => "permission_denied",
        vela_hotkey::HotkeyListenerStatus::NoDevices => "no_devices",
    };
    Ok(label.to_string())
}

#[tauri::command]
fn get_settings(store: State<'_, SettingsStore>) -> Result<AppSettings, String> {
    store.get()
}

#[tauri::command]
fn save_settings(
    settings: AppSettings,
    store: State<'_, SettingsStore>,
    history: State<'_, ClipboardHistoryStore>,
) -> Result<(), String> {
    store.save(settings.clone())?;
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
fn clear_clipboard_history(history: State<'_, ClipboardHistoryStore>) -> Result<(), String> {
    history.clear()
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
        title: format!("{} ({})", snippet.title, snippet.keyword),
        subtitle: Some(format!("{} — press Enter to copy snippet", preview_text(&snippet.content))),
        kind: ResultKind::Snippet {
            id: snippet.id,
            keyword: snippet.keyword,
            content: snippet.content,
        },
    }
}

#[tauri::command]
fn search_results(
    query: String,
    index: State<'_, LauncherIndex>,
    history: State<'_, ClipboardHistoryStore>,
    settings: State<'_, SettingsStore>,
    snippets: State<'_, SnippetStore>,
) -> Result<Vec<ResultItem>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }

    let trimmed_query = query.trim();
    let lowercase_query = trimmed_query.to_ascii_lowercase();
    if lowercase_query == "clipboard" || lowercase_query.starts_with("clipboard ") {
        let clipboard_filter = trimmed_query
            .get("clipboard".len()..)
            .unwrap_or_default()
            .trim();
        return search_clipboard(
            if clipboard_filter.eq_ignore_ascii_case("history") {
                ""
            } else {
                clipboard_filter
            },
            &history,
            &settings.get()?.clipboard_history,
        );
    }

    if lowercase_query == "snippet"
        || lowercase_query == "snippets"
        || lowercase_query.starts_with("snippet ")
        || lowercase_query.starts_with("snippets ")
    {
        let prefix_len = if lowercase_query.starts_with("snippets") {
            "snippets".len()
        } else {
            "snippet".len()
        };
        let snippet_filter = trimmed_query.get(prefix_len..).unwrap_or_default().trim();
        return Ok(snippets
            .search(snippet_filter)?
            .into_iter()
            .take(20)
            .map(snippet_to_result)
            .collect());
    }

    if let Some(action) = vela_core::system_control::parse_query(&query) {
        return Ok(vec![vela_core::system_control::result_item(action)]);
    }

    let matcher = SkimMatcherV2::default();
    let applications = index
        .applications
        .read()
        .map_err(|_| "Application index lock was poisoned".to_string())?;
    let mut results: Vec<(i64, &ResultItem)> = applications
        .iter()
        .chain(index.commands.iter())
        .filter_map(|item| {
            matcher
                .fuzzy_match(&item.title, &query)
                .map(|score| (score, item))
        })
        .collect();

    results.sort_by(|left, right| right.0.cmp(&left.0));
    let mut results = results
        .into_iter()
        .take(20)
        .map(|(_, item)| item.clone())
        .collect::<Vec<_>>();

    if let Ok(matching_snippets) = snippets.search(trimmed_query) {
        let trigger_matches = matching_snippets
            .into_iter()
            .filter(|snippet| {
                snippet
                    .keyword
                    .to_ascii_lowercase()
                    .starts_with(&lowercase_query)
            })
            .take(5)
            .map(snippet_to_result)
            .collect::<Vec<_>>();
        for (idx, item) in trigger_matches.into_iter().enumerate() {
            results.insert(idx, item);
        }
        results.truncate(20);
    }

    if query
        .chars()
        .any(|character| matches!(character, '+' | '-' | '*' | '/' | '%' | '('))
    {
        if let Ok(value) = calculator::evaluate(&query) {
            results.insert(
                0,
                ResultItem {
                    title: format!("= {}", calculator::format_result(value)),
                    subtitle: Some(query.trim().to_string()),
                    kind: ResultKind::Calculation {
                        expression: query.trim().to_string(),
                        value,
                    },
                },
            );
            results.truncate(20);
        }
    }

    Ok(results)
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
                    "{} file{} — press Enter to copy",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" }
                ),
                ClipboardContent::Image { .. } => "Image — press Enter to copy".to_string(),
                _ => format!("{content_type} — press Enter to copy"),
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

fn parse_desktop_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
        } else if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '\'' => in_single = true,
                '"' => in_double = true,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        args.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(ch),
            }
        }
    }
    if !current.is_empty() {
        args.push(current);
    }

    args.into_iter()
        .filter(|arg| {
            !matches!(
                arg.as_str(),
                "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%c" | "%k"
            )
        })
        .map(|arg| arg.replace("%%", "%"))
        .collect()
}

/// Waits for a launched program in the background. Without this, every closed
/// app stays in the process list as a zombie until Vela exits.
fn reap_when_done(mut child: Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[tauri::command]
async fn launch_result(
    item: ResultItem,
    history: State<'_, ClipboardHistoryStore>,
) -> Result<(), String> {
    match item.kind {
        ResultKind::Application { exec, terminal, .. } => {
            let mut args = parse_desktop_exec(&exec);
            if terminal && !args.is_empty() {
                args = terminal::wrap_in_terminal(args).ok_or_else(|| {
                    "Could not launch application: no terminal emulator found".to_string()
                })?;
            }
            let Some((program, rest)) = args.split_first() else {
                return Err("Could not launch application: empty Exec command".to_string());
            };
            ProcessCommand::new(program)
                .args(rest)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(reap_when_done)
                .map_err(|error| format!("Could not launch application: {error}"))
        }
        ResultKind::File { path } => ProcessCommand::new("xdg-open")
            .arg(path)
            .spawn()
            .map(reap_when_done)
            .map_err(|error| format!("Could not open file: {error}")),
        ResultKind::Command { id } => {
            command_palette::run_command(&id);
            Ok(())
        }
        ResultKind::Calculation { .. } => Ok(()),
        ResultKind::SystemControl { action } => vela_core::system_control::apply(action)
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
                let mut clipboard = Clipboard::new()
                    .map_err(|error| format!("Could not access system clipboard: {error}"))?;
                match entry.content {
                    ClipboardContent::Text { text } => clipboard.set_text(text),
                    ClipboardContent::Html { html, text } => clipboard.set().html(html, text),
                    ClipboardContent::Files { paths } => clipboard.set().file_list(&paths),
                    ClipboardContent::Image { .. } => {
                        let (width, height, bytes) = image_data
                            .ok_or_else(|| "Clipboard image data is unavailable".to_string())?;
                        clipboard.set_image(ImageData {
                            width,
                            height,
                            bytes: Cow::Owned(bytes),
                        })
                    }
                }
                .map_err(|error| format!("Could not copy clipboard item: {error}"))
            })
            .await
            .map_err(|error| format!("Clipboard task failed: {error}"))?
        }
        ResultKind::Snippet { content, .. } => {
            tauri::async_runtime::spawn_blocking(move || {
                let mut clipboard = Clipboard::new()
                    .map_err(|error| format!("Could not access system clipboard: {error}"))?;
                clipboard
                    .set_text(content)
                    .map_err(|error| format!("Could not copy snippet: {error}"))
            })
            .await
            .map_err(|error| format!("Clipboard task failed: {error}"))?
        }
    }
}

fn start_clipboard_watcher(app_handle: tauri::AppHandle) -> Result<(), String> {
    std::thread::Builder::new()
        .name("vela-clipboard-history".to_string())
        .spawn(move || {
            let mut clipboard = None;
            let mut previous_content = None;
            let mut initialization_warning_logged = false;
            let mut was_enabled = false;

            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let capture_enabled = match app_handle.state::<SettingsStore>().get() {
                    Ok(settings) => settings.clipboard_history.capture_enabled,
                    Err(error) => {
                        tracing::error!(%error, "Could not read clipboard settings");
                        continue;
                    }
                };
                if !capture_enabled {
                    previous_content = None;
                    was_enabled = false;
                    continue;
                }

                if clipboard.is_none() {
                    match Clipboard::new() {
                        Ok(context) => {
                            clipboard = Some(context);
                            initialization_warning_logged = false;
                        }
                        Err(error) => {
                            if !initialization_warning_logged {
                                tracing::warn!(%error, "Clipboard unavailable; retrying");
                                initialization_warning_logged = true;
                            }
                            std::thread::sleep(std::time::Duration::from_secs(2));
                            continue;
                        }
                    }
                }

                let Some(context) = clipboard.as_mut() else {
                    continue;
                };
                if !was_enabled {
                    previous_content = read_clipboard(context).map(|payload| payload.content);
                    was_enabled = true;
                    continue;
                }
                if let Some(payload) = read_clipboard(context) {
                    if previous_content.as_ref() != Some(&payload.content) {
                        previous_content = Some(payload.content.clone());
                        let preferences = match app_handle.state::<SettingsStore>().get() {
                            Ok(settings) => settings.clipboard_history,
                            Err(error) => {
                                tracing::error!(%error, "Could not read clipboard settings");
                                continue;
                            }
                        };
                        let history = app_handle.state::<ClipboardHistoryStore>();
                        let result = match payload.content {
                            ClipboardContent::Text { text } => {
                                history.record_text(text, &preferences)
                            }
                            ClipboardContent::Html { html, text } => {
                                history.record_html(html, text, &preferences)
                            }
                            ClipboardContent::Files { paths } => {
                                history.record_files(paths, &preferences)
                            }
                            ClipboardContent::Image { width, height, .. } => {
                                match payload.image_bytes.as_deref() {
                                    Some(bytes) => {
                                        history.record_image(width, height, bytes, &preferences)
                                    }
                                    None => Err("Clipboard image data is unavailable".to_string()),
                                }
                            }
                        };
                        if let Err(error) = result {
                            tracing::error!(%error, "Could not save clipboard history item");
                        }
                    }
                }
            }
        })
        .map(|_| ())
        .map_err(|error| format!("Could not start clipboard history watcher: {error}"))
}

struct ClipboardPayload {
    content: ClipboardContent,
    image_bytes: Option<Vec<u8>>,
}

fn read_clipboard(clipboard: &mut Clipboard) -> Option<ClipboardPayload> {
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
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let mut request = instance::Request::Show;
    let mut start_hidden = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--toggle" => request = instance::Request::Toggle,
            "--background" => start_hidden = true,
            _ => {
                eprintln!("Usage: vela [--toggle | --background]");
                eprintln!("  --toggle      show or hide the launcher, starting Vela if needed");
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
        } else if instance::send(path, request) {
            return;
        }
    }

    let applications = index_applications();
    let commands = builtin_commands();
    let tray_available = Arc::new(AtomicBool::new(false));
    let setup_tray_available = Arc::clone(&tray_available);
    let close_tray_available = Arc::clone(&tray_available);
    tracing::info!(count = applications.len(), "Indexed applications");

    tauri::Builder::default()
        .manage(LauncherIndex {
            applications: RwLock::new(applications),
            commands,
            refreshing: AtomicBool::new(false),
        })
        .setup(move |app| {
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let settings_store =
                SettingsStore::load(settings_path).map_err(std::io::Error::other)?;
            let hotkey_binding = settings_store.hotkey_binding();
            let clipboard_settings = settings_store
                .get()
                .map_err(std::io::Error::other)?
                .clipboard_history;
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

            match system_tray::setup(app) {
                Ok(()) => setup_tray_available.store(true, Ordering::Relaxed),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "System tray unavailable; closing the launcher will exit Vela"
                    );
                }
            }

            let app_handle = app.handle().clone();
            let (mut hotkey_events, hotkey_status) = tauri::async_runtime::block_on(async {
                vela_hotkey::spawn_listener_with_status(hotkey_binding)
            });
            app.manage(HotkeyStatusHandle(hotkey_status));
            tauri::async_runtime::spawn(async move {
                while let Some(event) = hotkey_events.recv().await {
                    if matches!(event, vela_hotkey::HotkeyEvent::Launch) {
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
                    });
                });
                if let Err(error) = result {
                    tracing::warn!(%error, "`vela --toggle` will not reach this copy of Vela");
                }
            }

            // The window is created hidden (tauri.conf.json) for `--background`.
            if !start_hidden {
                system_tray::show_window(app.handle());
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::Focused(true) = event {
                refresh_applications(window.app_handle());
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if std::env::var_os("WAYLAND_DISPLAY").is_none()
                    && close_tray_available.load(Ordering::Relaxed)
                {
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
            list_snippets,
            save_snippet,
            delete_snippet,
            search_results,
            launch_result
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Vela");
}
