//! Main launcher window: search bar + result list.

use crate::theme;
use cast_core::{
    app_index::index_applications,
    command_palette::builtin_commands,
    ResultItem, ResultKind,
};
use iced::{
    widget::{column, container, scrollable, text, text_input, Column},
    Color, Element, Length, Task, Theme,
};

/// Top-level iced state.
#[derive(Debug, Clone)]
pub struct LauncherApp {
    query: String,
    results: Vec<ResultItem>,
    selected: usize,
    app_index: Vec<ResultItem>,
}

#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    ResultSelected(usize),
    Launch(usize),
}

pub fn run() -> iced::Result {
    iced::application("Cast", update, view)
        .window(iced::window::Settings {
            size: iced::Size::new(680.0, 480.0),
            resizable: false,
            decorations: false,
            transparent: true,
            ..Default::default()
        })
        .theme(|_| Theme::Dark)
        .run_with(|| (LauncherApp::new(), Task::none()))
}

impl LauncherApp {
    fn new() -> Self {
        let app_index = index_applications();
        tracing::info!("Indexed {} applications", app_index.len());
        Self {
            query: String::new(),
            results: app_index.clone(),
            selected: 0,
            app_index,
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
            .filter_map(|item| matcher.fuzzy_match(&item.title, query).map(|s| (s, item.clone())))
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
    }

    Task::none()
}

fn view(state: &LauncherApp) -> Element<'_, Message> {
    let search_bar = text_input("Search apps, files, commands…", &state.query)
        .on_input(Message::QueryChanged)
        .padding(14)
        .size(20);

    let result_rows: Column<Message> = state.results.iter().enumerate().fold(
        Column::new().spacing(2),
        |col, (i, item)| {
            let is_selected = i == state.selected;
            let title_color = if is_selected { theme::ACCENT } else { theme::TEXT_PRIMARY };
            let row = column![
                text(&item.title).color(title_color).size(15),
                text(item.subtitle.as_deref().unwrap_or("")).color(theme::TEXT_SECONDARY).size(12),
            ]
            .padding([6, 12])
            .spacing(2);

            col.push(
                container(row)
                    .width(Length::Fill)
                    .style(move |_theme| {
                        let bg = if is_selected { theme::SURFACE } else { Color::TRANSPARENT };
                        iced::widget::container::Style {
                            background: Some(iced::Background::Color(bg)),
                            border: iced::Border {
                                radius: 6.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }
                    }),
            )
        },
    );

    let content = column![search_bar, scrollable(result_rows).height(Length::Fill)].spacing(0);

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
            let _ = std::process::Command::new("sh").arg("-c").arg(&clean).spawn();
        }
        ResultKind::File { path } => {
            let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        }
        ResultKind::Command { id } => {
            cast_core::command_palette::run_command(id);
        }
    }
}
