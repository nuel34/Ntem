//! Main launcher window: search bar + result list.

use crate::theme;
use crate::TrayAction;
use iced::{
    widget::{button, checkbox, column, container, row, scrollable, text, text_input, Column},
    Alignment, Color, Element, Length, Task, Theme,
};
use tokio::sync::{broadcast, watch};
use vela_core::{
    app_index::index_applications, command_palette::builtin_commands, ResultItem, ResultKind,
};
use vela_hotkey::{HotkeyEvent, HotkeySettings};

/// Top-level iced state.
#[derive(Debug, Clone)]
pub struct LauncherApp {
    query: String,
    results: Vec<ResultItem>,
    selected: usize,
    app_index: Vec<ResultItem>,
    settings: HotkeySettings,
    shortcut_draft: String,
    settings_status: Option<String>,
    settings_tx: watch::Sender<HotkeySettings>,
    hotkey_events: broadcast::Sender<HotkeyEvent>,
    tray_events: broadcast::Sender<TrayAction>,
    hide_to_tray_on_close: bool,
    page: Page,
    window_visible: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    ResultSelected(usize),
    Launch(usize),
    OpenSettings,
    CloseSettings,
    ShortcutDraftChanged(String),
    SaveShortcut,
    TouchpadGestureChanged(bool),
    ResetSettings,
    HotkeyTriggered(HotkeyEvent),
    TrayAction(TrayAction),
    WindowEvent(iced::window::Id, iced::window::Event),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Launcher,
    Settings,
}

pub fn run(
    settings: HotkeySettings,
    settings_tx: watch::Sender<HotkeySettings>,
    hotkey_events: broadcast::Sender<HotkeyEvent>,
    tray_events: broadcast::Sender<TrayAction>,
    tray_available: bool,
) -> iced::Result {
    let hide_to_tray_on_close = tray_available && std::env::var_os("WAYLAND_DISPLAY").is_none();
    iced::application("Vela", update, view)
        .subscription(subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(680.0, 480.0),
            resizable: false,
            decorations: false,
            transparent: true,
            exit_on_close_request: !hide_to_tray_on_close,
            ..Default::default()
        })
        .theme(|_| Theme::Dark)
        .run_with(move || {
            (
                LauncherApp::new(
                    settings,
                    settings_tx,
                    hotkey_events,
                    tray_events,
                    hide_to_tray_on_close,
                ),
                Task::none(),
            )
        })
}

impl LauncherApp {
    fn new(
        settings: HotkeySettings,
        settings_tx: watch::Sender<HotkeySettings>,
        hotkey_events: broadcast::Sender<HotkeyEvent>,
        tray_events: broadcast::Sender<TrayAction>,
        hide_to_tray_on_close: bool,
    ) -> Self {
        let app_index = index_applications();
        tracing::info!("Indexed {} applications", app_index.len());
        Self {
            query: String::new(),
            results: app_index.clone(),
            selected: 0,
            app_index,
            shortcut_draft: settings.shortcut.clone(),
            settings,
            settings_status: None,
            settings_tx,
            hotkey_events,
            tray_events,
            hide_to_tray_on_close,
            page: Page::Launcher,
            window_visible: true,
        }
    }

    fn search(&self, query: &str) -> Vec<ResultItem> {
        if query.is_empty() {
            return self.app_index.clone();
        }
        use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};

        let matcher = SkimMatcherV2::default();
        let all: Vec<ResultItem> = self
            .app_index
            .iter()
            .cloned()
            .chain(builtin_commands().into_iter())
            .collect();

        let mut results: Vec<(i64, ResultItem)> = all
            .iter()
            .filter_map(|item| {
                matcher
                    .fuzzy_match(&item.title, query)
                    .map(|s| (s, item.clone()))
            })
            .collect();

        results.sort_by(|a, b| b.0.cmp(&a.0));
        results.into_iter().take(20).map(|(_, item)| item).collect()
    }
}

fn update(state: &mut LauncherApp, message: Message) -> Task<Message> {
    match message {
        Message::QueryChanged(q) => {
            state.query = q.clone();
            state.selected = 0;
            state.results = state.search(&q);
        }
        Message::ResultSelected(i) => {
            state.selected = i;
        }
        Message::Launch(i) => {
            if let Some(item) = state.results.get(i) {
                launch_item(item);
            }
        }
        Message::OpenSettings => {
            state.shortcut_draft = state.settings.shortcut.clone();
            state.settings_status = None;
            state.page = Page::Settings;
        }
        Message::CloseSettings => {
            state.page = Page::Launcher;
        }
        Message::ShortcutDraftChanged(shortcut) => {
            state.shortcut_draft = shortcut;
            state.settings_status = None;
        }
        Message::SaveShortcut => {
            let shortcut = state.shortcut_draft.trim().to_string();
            match vela_hotkey::parse_shortcut(&shortcut) {
                Ok(_) => {
                    let mut settings = state.settings.clone();
                    settings.shortcut = shortcut;
                    state.settings_status = Some(match save_settings(state, settings) {
                        Ok(()) => "Shortcut saved.".to_string(),
                        Err(err) => format!("Could not save shortcut: {err}"),
                    });
                }
                Err(err) => state.settings_status = Some(err),
            }
        }
        Message::TouchpadGestureChanged(enabled) => {
            let mut settings = state.settings.clone();
            settings.touchpad_gesture_enabled = enabled;
            state.settings_status = Some(match save_settings(state, settings) {
                Ok(()) => {
                    if enabled {
                        "Three-finger touchpad tap enabled.".to_string()
                    } else {
                        "Three-finger touchpad tap disabled.".to_string()
                    }
                }
                Err(err) => format!("Could not save setting: {err}"),
            });
        }
        Message::ResetSettings => {
            state.shortcut_draft = HotkeySettings::default().shortcut.clone();
            state.settings_status = Some(match save_settings(state, HotkeySettings::default()) {
                Ok(()) => "Default settings restored.".to_string(),
                Err(err) => format!("Could not restore defaults: {err}"),
            });
        }
        Message::HotkeyTriggered(event) => {
            tracing::info!("Global launcher trigger received: {:?}", event);
            state.window_visible = !state.window_visible;
            let mode = if state.window_visible {
                iced::window::Mode::Windowed
            } else {
                iced::window::Mode::Hidden
            };
            return iced::window::get_latest().then(move |id| {
                if let Some(id) = id {
                    let change_mode = iced::window::change_mode::<Message>(id, mode);
                    if mode == iced::window::Mode::Windowed {
                        Task::batch([change_mode, iced::window::gain_focus::<Message>(id)])
                    } else {
                        change_mode
                    }
                } else {
                    Task::none()
                }
            });
        }
        Message::TrayAction(action) => match action {
            TrayAction::Show => {
                state.window_visible = true;
                return set_window_visible(true);
            }
            TrayAction::Quit => return close_window(),
        },
        Message::WindowEvent(id, event) => {
            if matches!(event, iced::window::Event::CloseRequested) {
                if state.hide_to_tray_on_close {
                    state.window_visible = false;
                    return iced::window::change_mode(id, iced::window::Mode::Hidden);
                }
            }
        }
    }

    Task::none()
}

fn save_settings(state: &mut LauncherApp, settings: HotkeySettings) -> Result<(), String> {
    vela_hotkey::save_settings(&settings).map_err(|err| err.to_string())?;
    state.settings_tx.send_replace(settings.clone());
    state.settings = settings;
    Ok(())
}

fn subscription(state: &LauncherApp) -> iced::Subscription<Message> {
    let hotkey_receiver = state.hotkey_events.subscribe();
    let hotkey_events = iced::futures::stream::unfold(hotkey_receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(event) => return Some((Message::HotkeyTriggered(event), receiver)),
                Err(broadcast::error::RecvError::Lagged(count)) => {
                    tracing::warn!(count, "Skipped queued hotkey events");
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });

    let tray_receiver = state.tray_events.subscribe();
    let tray_events = iced::futures::stream::unfold(tray_receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(action) => return Some((Message::TrayAction(action), receiver)),
                Err(broadcast::error::RecvError::Lagged(count)) => {
                    tracing::warn!(count, "Skipped queued tray actions");
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });

    iced::Subscription::batch([
        iced::Subscription::run_with_id("vela-global-hotkey-events", hotkey_events),
        iced::Subscription::run_with_id("vela-system-tray-actions", tray_events),
        iced::window::events().map(|(id, event)| Message::WindowEvent(id, event)),
    ])
}

fn set_window_visible(visible: bool) -> Task<Message> {
    iced::window::get_latest().then(move |id| {
        if let Some(id) = id {
            if visible {
                Task::batch([
                    iced::window::change_mode::<Message>(id, iced::window::Mode::Windowed),
                    iced::window::gain_focus::<Message>(id),
                ])
            } else {
                iced::window::change_mode(id, iced::window::Mode::Hidden)
            }
        } else {
            Task::none()
        }
    })
}

fn close_window() -> Task<Message> {
    iced::window::get_latest().then(|id| {
        if let Some(id) = id {
            iced::window::close(id)
        } else {
            Task::none()
        }
    })
}

fn view(state: &LauncherApp) -> Element<'_, Message> {
    let content: Element<'_, Message> = match state.page {
        Page::Launcher => launcher_page(state).into(),
        Page::Settings => settings_page(state).into(),
    };

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_theme| iced::widget::container::Style {
            background: Some(iced::Background::Color(theme::BACKGROUND)),
            border: iced::Border {
                radius: 12.0.into(),
                color: theme::BORDER,
                width: 1.0,
            },
            ..Default::default()
        })
        .into()
}

fn launcher_page(state: &LauncherApp) -> Column<'_, Message> {
    let header = row![
        text("Vela").size(18),
        button("Settings").on_press(Message::OpenSettings)
    ]
    .align_y(Alignment::Center)
    .spacing(12)
    .padding([10, 14]);

    let search_bar = text_input("Search apps, files, commands…", &state.query)
        .on_input(Message::QueryChanged)
        .padding(14)
        .size(20);

    let result_rows: Column<Message> =
        state
            .results
            .iter()
            .enumerate()
            .fold(Column::new().spacing(2), |col, (i, item)| {
                let is_selected = i == state.selected;
                let title_color = if is_selected {
                    theme::ACCENT
                } else {
                    theme::TEXT_PRIMARY
                };
                let row = column![
                    text(&item.title).color(title_color).size(15),
                    text(item.subtitle.as_deref().unwrap_or(""))
                        .color(theme::TEXT_SECONDARY)
                        .size(12),
                ]
                .padding([6, 12])
                .spacing(2);

                col.push(container(row).width(Length::Fill).style(move |_theme| {
                    let bg = if is_selected {
                        theme::SURFACE
                    } else {
                        Color::TRANSPARENT
                    };
                    iced::widget::container::Style {
                        background: Some(iced::Background::Color(bg)),
                        border: iced::Border {
                            radius: 6.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }))
            });

    column![
        header,
        search_bar,
        scrollable(result_rows).height(Length::Fill),
    ]
    .spacing(0)
}

fn settings_page(state: &LauncherApp) -> Column<'_, Message> {
    let mut content = column![
        row![
            text("Settings").size(20),
            button("Back").on_press(Message::CloseSettings),
        ]
        .align_y(Alignment::Center)
        .spacing(12),
        text("Global launcher shortcut"),
        text_input("Ctrl+Alt+K", &state.shortcut_draft)
            .on_input(Message::ShortcutDraftChanged)
            .padding(10),
        text("Use Ctrl, Alt, Shift, or Super plus A-Z, 0-9, Space, Enter, Tab, Escape, arrows, or F1-F12."),
        button("Save shortcut").on_press(Message::SaveShortcut),
        checkbox(
            "Enable three-finger touchpad tap",
            state.settings.touchpad_gesture_enabled
        )
        .on_toggle(Message::TouchpadGestureChanged),
        text("Touchpad gesture is optional and disabled by default."),
        button("Reset settings to defaults").on_press(Message::ResetSettings),
    ]
    .spacing(12)
    .padding(20);

    if let Some(status) = &state.settings_status {
        content = content.push(text(status).color(theme::TEXT_SECONDARY));
    }

    content
}

fn launch_item(item: &ResultItem) {
    match &item.kind {
        ResultKind::Application { exec, .. } => {
            let clean: String = exec
                .split_whitespace()
                .filter(|s| !s.starts_with('%'))
                .collect::<Vec<_>>()
                .join(" ");
            tracing::info!("Launching: {}", clean);
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg(&clean)
                .spawn();
        }
        ResultKind::File { path } => {
            let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        }
        ResultKind::Command { id } => {
            vela_core::command_palette::run_command(id);
        }
    }
}
