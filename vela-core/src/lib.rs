//! vela-core: launcher engine, app indexing, file search, and command palette logic.

pub mod app_index;
pub mod calculator;
pub mod command_palette;
pub mod file_search;

/// A single result item shown in the launcher.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ResultItem {
    /// Display title shown in the UI.
    pub title: String,
    /// Optional subtitle / path / description.
    pub subtitle: Option<String>,
    /// What kind of result this is.
    pub kind: ResultKind,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ResultKind {
    Application { exec: String, icon: Option<String> },
    File { path: std::path::PathBuf },
    Command { id: String },
    Calculation { expression: String, value: f64 },
}
