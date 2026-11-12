//! Main launcher window: search bar + result list.

use crate::theme;
use crate::TrayAction;
use iced::{
    widget::{column, container, scrollable, text, text_input, Column},
    Color, Element, Length, Task, Theme,
};
use tokio::sync::broadcast;
use vela_core::{
    app_index::index_applications, calculator, command_palette::builtin_commands, ResultItem,
    ResultKind, SystemControlAction,
};

const WINDOW_WIDTH: f32 = 760.0;
const COLLAPSED_HEIGHT: f32 = 64.0;
const EXPANDED_HEIGHT: f32 = 480.0;

/// Top-level iced state.
#[derive(Debug, Clone)]
pub struct LauncherApp {
    query: String,
    results: Vec<ResultItem>,
    selected: usize,
    app_index: Vec<ResultItem>,
    tray_events: broadcast::Sender<TrayAction>,
    hide_to_tray_on_close: bool,
    status: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    ResultSelected(usize),
    Launch(usize),
    ControlFinished {
        action: SystemControlAction,
        result: Result<(), String>,
    },
    TrayAction(TrayAction),
    WindowEvent(iced::window::Id, iced::window::Event),
}

pub fn run(tray_events: broadcast::Sender<TrayAction>, tray_available: bool) -> iced::Result {
    let hide_to_tray_on_close = tray_available && std::env::var_os("WAYLAND_DISPLAY").is_none();
    iced::application("Vela", update, view)
        .subscription(subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(WINDOW_WIDTH, COLLAPSED_HEIGHT),
            resizable: false,
            decorations: false,
            transparent: true,
            exit_on_close_request: !hide_to_tray_on_close,
            ..Default::default()
        })
        .theme(|_| Theme::Dark)
        .run_with(move || {
            (
                LauncherApp::new(tray_events, hide_to_tray_on_close),
                Task::none(),
            )
        })
}

impl LauncherApp {
    fn new(tray_events: broadcast::Sender<TrayAction>, hide_to_tray_on_close: bool) -> Self {
        let app_index = index_applications();
        tracing::info!("Indexed {} applications", app_index.len());
        Self {
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            app_index,
            tray_events,
            hide_to_tray_on_close,
            status: None,
        }
    }

    fn search(&self, query: &str) -> Vec<ResultItem> {
        if query.trim().is_empty() {
            return Vec::new();
        }
        use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};

        let matcher = SkimMatcherV2::default();
        let all: Vec<ResultItem> = self
            .app_index
            .iter()
            .cloned()
            .chain(builtin_commands().into_iter())
            .collect();

        if let Some(action) = vela_core::system_control::parse_query(query) {
            return vec![vela_core::system_control::result_item(action)];
        }

        let mut results: Vec<(i64, ResultItem)> = all
            .iter()
            .filter_map(|item| {
                matcher
                    .fuzzy_match(&item.title, query)
                    .map(|s| (s, item.clone()))
            })
            .collect();

        results.sort_by(|a, b| b.0.cmp(&a.0));
        let mut results = results
            .into_iter()
            .take(20)
            .map(|(_, item)| item)
            .collect::<Vec<_>>();

        if query
            .chars()
            .any(|character| matches!(character, '+' | '-' | '*' | '/' | '%' | '('))
        {
            if let Ok(value) = calculator::evaluate(query) {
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
}

fn update(state: &mut LauncherApp, message: Message) -> Task<Message> {
    match message {
        Message::QueryChanged(q) => {
            let was_empty = state.query.trim().is_empty();
            let is_empty = q.trim().is_empty();
            state.query = q.clone();
            state.selected = 0;
            state.status = None;
            state.results = state.search(&q);
            if was_empty != is_empty {
                return resize_launcher(if is_empty {
                    COLLAPSED_HEIGHT
                } else {
                    EXPANDED_HEIGHT
                });
            }
        }
        Message::ResultSelected(i) => {
            state.selected = i;
        }
        Message::Launch(i) => {
            if let Some(item) = state.results.get(i) {
                if let ResultKind::SystemControl { action } = &item.kind {
                    let action = *action;
                    state.status = Some(format!(
                        "Setting {} to {}%...",
                        action.control.label(),
                        action.percentage
                    ));
                    return Task::perform(
                        vela_core::system_control::apply(action),
                        move |result| Message::ControlFinished {
                            action,
                            result: result.map_err(|error| error.to_string()),
                        },
                    );
                }
                launch_item(item);
            }
        }
        Message::ControlFinished { action, result } => match result {
            Ok(()) => {
                state.status = Some(format!(
                    "Set {} to {}%",
                    action.control.label(),
                    action.percentage
                ));
            }
            Err(error) => {
                tracing::error!(
                    control = action.control.label(),
                    percentage = action.percentage,
                    %error,
                    "Failed to apply system control"
                );
                state.status = Some(format!("Could not set {}: {error}", action.control.label()));
            }
        },
        Message::TrayAction(action) => match action {
            TrayAction::Show => return set_window_visible(true),
            TrayAction::Quit => return close_window(),
        },
        Message::WindowEvent(id, event) => {
            if matches!(event, iced::window::Event::CloseRequested) {
                if state.hide_to_tray_on_close {
                    return iced::window::change_mode(id, iced::window::Mode::Hidden);
                }
            }
        }
    }

    Task::none()
}

fn subscription(state: &LauncherApp) -> iced::Subscription<Message> {
    let receiver = state.tray_events.subscribe();
    let tray_events = iced::futures::stream::unfold(receiver, |mut receiver| async move {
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

fn resize_launcher(height: f32) -> Task<Message> {
    iced::window::get_latest().then(move |id| {
        if let Some(id) = id {
            iced::window::resize(id, iced::Size::new(WINDOW_WIDTH, height))
        } else {
            Task::none()
        }
    })
}

fn view(state: &LauncherApp) -> Element<'_, Message> {
    let search_bar = text_input("Search for apps or commands…", &state.query)
        .on_input(Message::QueryChanged)
        .padding([12, 16])
        .size(18)
        .style(|_theme, _status| iced::widget::text_input::Style {
            background: iced::Background::Color(theme::SURFACE),
            border: iced::Border {
                radius: 10.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
            icon: theme::TEXT_SECONDARY,
            placeholder: theme::TEXT_SECONDARY,
            value: theme::TEXT_PRIMARY,
            selection: theme::ACCENT,
        });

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

    let mut content = column![container(search_bar).padding(6)].spacing(0);
    if !state.query.trim().is_empty() {
        if state.results.is_empty() {
            content = content.push(
                container(text("No results").color(theme::TEXT_SECONDARY).size(14))
                    .padding([16, 12]),
            );
        } else {
            content = content.push(scrollable(result_rows).height(Length::Fill));
        }
    }
    if let Some(status) = &state.status {
        content =
            content.push(container(text(status).color(theme::TEXT_SECONDARY).size(12)).padding(10));
    }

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
        ResultKind::Calculation { .. } => {}
        ResultKind::SystemControl { .. } => {}
    }
}
