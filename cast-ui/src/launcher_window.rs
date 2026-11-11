//! Main launcher window: search bar + result list.

use cast_core::{
    app_index::index_applications,
    command_palette::builtin_commands,
    ResultItem, ResultKind,
};
use iced::{
    widget::{column, container, scrollable, text, text_input, Column},
    Application, Color, Command, Element, Length, Theme,
};
use crate::theme;

/// Top-level iced Application state.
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

impl Application for LauncherApp {
    type Executor = iced::executor::Default;
    type Message = Message;
    type Theme = Theme;
    type Flags = ();

    fn new(_flags: ()) -> (Self, Command<Message>) {
        let app_index = index_applications();
        tracing::info!("Indexed {} applications", app_index.len());
        (
            Self {
                query: String::new(),
                results: app_index.clone(),
                selected: 0,
                app_index,
            },
            Command::none(),
        )
    }

    fn title(&self) -> String {
        "Cast".to_string()
    }

    fn update(&mut self, message: Message) -> Command<Message> {
        match message {
            Message::QueryChanged(q) => {
                self.query = q.clone();
                self.selected = 0;
                self.results = self.search(&q);
            }
            Message::ResultSelected(i) => {
                self.selected = i;
            }
            Message::Launch(i) => {
                if let Some(item) = self.results.get(i) {
                    launch_item(item);
                }
            }
        }
        Command::none()
    }

    fn view(&self) -> Element<Message> {
        let search_bar = text_input("Search apps, files, commands…", &self.query)
            .on_input(Message::QueryChanged)
            .padding(14)
            .size(20);

        let result_rows: Column<Message> = self.results.iter().enumerate().fold(
            Column::new().spacing(2),
            |col, (i, item)| {
                let is_selected = i == self.selected;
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

        let content = column![
            search_bar,
            scrollable(result_rows).height(Length::Fill),
        ]
        .spacing(0);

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

    fn theme(&self) -> Theme {
        Theme::Dark
    }
}

impl LauncherApp {
    fn search(&self, query: &str) -> Vec<ResultItem> {
        if query.is_empty() {
            return self.app_index.clone();
        }
        use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
        let matcher = SkimMatcherV2::default();
        let mut all: Vec<ResultItem> = self.app_index.iter().cloned()
            .chain(builtin_commands().into_iter())
            .collect();
        let mut results: Vec<(i64, ResultItem)> = all
            .iter()
            .filter_map(|item| matcher.fuzzy_match(&item.title, query).map(|s| (s, item.clone())))
            .collect();
        results.sort_by(|a, b| b.0.cmp(&a.0));
        results.into_iter().take(20).map(|(_, i)| i).collect()
    }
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
