//! Vela's Rust host: Linux integration, search, and commands for the TypeScript UI.

mod settings;
mod system_tray;

use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use settings::{AppSettings, SettingsStore};
use std::{
    process::Command as ProcessCommand,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{Manager, State, WindowEvent};
use tracing_subscriber::EnvFilter;
use vela_core::{
    app_index::index_applications, calculator, command_palette, command_palette::builtin_commands,
    ResultItem, ResultKind, SystemControlAction,
};

struct LauncherIndex {
    applications: Vec<ResultItem>,
    commands: Vec<ResultItem>,
}

#[tauri::command]
fn get_settings(store: State<'_, SettingsStore>) -> Result<AppSettings, String> {
    store.get()
}

#[tauri::command]
fn save_settings(settings: AppSettings, store: State<'_, SettingsStore>) -> Result<(), String> {
    store.save(settings)
}

#[tauri::command]
fn search_results(query: String, index: State<'_, LauncherIndex>) -> Vec<ResultItem> {
    if query.trim().is_empty() {
        return Vec::new();
    }

    if let Some(action) = vela_core::system_control::parse_query(&query) {
        return vec![vela_core::system_control::result_item(action)];
    }

    let matcher = SkimMatcherV2::default();
    let mut results: Vec<(i64, &ResultItem)> = index
        .applications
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

    results
}

#[tauri::command]
async fn launch_result(item: ResultItem) -> Result<(), String> {
    match item.kind {
        ResultKind::Application { exec, .. } => {
            let clean = exec
                .split_whitespace()
                .filter(|argument| !argument.starts_with('%'))
                .collect::<Vec<_>>()
                .join(" ");
            ProcessCommand::new("sh")
                .arg("-c")
                .arg(&clean)
                .spawn()
                .map(|_| ())
                .map_err(|error| format!("Could not launch application: {error}"))
        }
        ResultKind::File { path } => ProcessCommand::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Could not open file: {error}")),
        ResultKind::Command { id } => {
            command_palette::run_command(&id);
            Ok(())
        }
        ResultKind::Calculation { .. } => Ok(()),
        ResultKind::SystemControl { action } => vela_core::system_control::apply(action)
            .await
            .map_err(|error| error.to_string()),
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let applications = index_applications();
    let commands = builtin_commands();
    let tray_available = Arc::new(AtomicBool::new(false));
    let setup_tray_available = Arc::clone(&tray_available);
    let close_tray_available = Arc::clone(&tray_available);
    tracing::info!(count = applications.len(), "Indexed applications");

    tauri::Builder::default()
        .manage(LauncherIndex {
            applications,
            commands,
        })
        .setup(move |app| {
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let settings_store =
                SettingsStore::load(settings_path).map_err(std::io::Error::other)?;
            let hotkey_binding = settings_store.hotkey_binding();
            app.manage(settings_store);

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
            let mut hotkey_events = vela_hotkey::spawn_listener(hotkey_binding);
            tauri::async_runtime::spawn(async move {
                while let Some(event) = hotkey_events.recv().await {
                    if matches!(event, vela_hotkey::HotkeyEvent::Launch) {
                        if let Some(window) = app_handle.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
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
            search_results,
            launch_result
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Vela");
}
