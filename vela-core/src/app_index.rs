//! Indexes installed desktop applications from XDG data directories.

use crate::{ResultItem, ResultKind};
use freedesktop_entry_parser::parse_entry;
use walkdir::WalkDir;
use xdg::BaseDirectories;

/// Scans all XDG application directories and returns a list of app result items.
pub fn index_applications() -> Vec<ResultItem> {
    let xdg = BaseDirectories::new().expect("failed to init XDG base dirs");
    let mut apps = Vec::new();

    let mut data_dirs = xdg.get_data_dirs();
    data_dirs.insert(0, xdg.get_data_home());

    for dir in data_dirs {
        let app_dir = dir.join("applications");
        if !app_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&app_dir)
            .follow_links(true)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "desktop").unwrap_or(false))
        {
            if let Ok(parsed) = parse_entry(entry.path()) {
                let Some(section) = parsed.section("Desktop Entry") else {
                    continue;
                };
                let name = section
                    .attr("Name")
                    .first()
                    .map(String::as_str)
                    .unwrap_or_default()
                    .to_string();
                let exec = section
                    .attr("Exec")
                    .first()
                    .map(String::as_str)
                    .unwrap_or_default()
                    .to_string();
                let icon = section
                    .attr("Icon")
                    .first()
                    .map(String::as_str)
                    .map(str::to_string);
                let no_display = section
                    .attr("NoDisplay")
                    .first()
                    .map(|s| s == "true")
                    .unwrap_or(false);
                if no_display || name.is_empty() {
                    continue;
                }
                apps.push(ResultItem {
                    title: name,
                    subtitle: None,
                    kind: ResultKind::Application { exec, icon },
                });
            }
        }
    }

    apps
}
