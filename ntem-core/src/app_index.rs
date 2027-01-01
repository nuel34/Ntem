//! Indexes installed desktop applications from XDG data directories.

use crate::{AppAction, ResultItem, ResultKind};
use freedesktop_entry_parser::parse_entry;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;
use xdg::BaseDirectories;

/// Scans all XDG application directories and returns a list of app result items.
pub fn index_applications() -> Vec<ResultItem> {
    let xdg = BaseDirectories::new().expect("failed to init XDG base dirs");
    let mut data_dirs = xdg.get_data_dirs();
    data_dirs.insert(0, xdg.get_data_home());
    index_data_dirs(&data_dirs)
}

/// The desktop files called `id`, the one in use first.
pub fn desktop_files(id: &str) -> Vec<PathBuf> {
    let Ok(xdg) = BaseDirectories::new() else {
        return Vec::new();
    };
    std::iter::once(xdg.get_data_home())
        .chain(xdg.get_data_dirs())
        .flat_map(|dir| {
            let app_dir = dir.join("applications");
            let entries = WalkDir::new(&app_dir).follow_links(true).into_iter();
            entries
                .filter_map(Result::ok)
                .map(walkdir::DirEntry::into_path)
                .filter(|path| desktop_file_id(&app_dir, path).strip_suffix(".desktop") == Some(id))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Scans `data_dirs` in order of priority. An entry in an earlier directory
/// replaces one with the same desktop file ID in a later directory, even when
/// it only hides the app.
fn index_data_dirs(data_dirs: &[PathBuf]) -> Vec<ResultItem> {
    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();

    for dir in data_dirs {
        let app_dir = dir.join("applications");
        if !app_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&app_dir)
            .follow_links(true)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
        {
            let id = desktop_file_id(&app_dir, entry.path());
            if !seen_ids.contains(&id) {
                apps.extend(read_application(entry.path(), id.trim_end_matches(".desktop")));
                seen_ids.insert(id);
            }
        }
    }

    apps
}

/// The path below `applications/` with `/` replaced by `-`, as the Desktop
/// Entry specification defines it.
fn desktop_file_id(app_dir: &Path, path: &Path) -> String {
    path.strip_prefix(app_dir)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('/', "-")
}

fn read_application(path: &Path, id: &str) -> Option<ResultItem> {
    let parsed = parse_entry(path).ok()?;
    let section = parsed.section("Desktop Entry")?;
    let text = |key: &str| {
        section
            .attr(key)
            .first()
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty())
    };
    let flag = |key: &str| text(key).is_some_and(|value| value == "true");

    let actions = text("Actions").unwrap_or_default();
    let actions = actions.split(';').filter_map(|action| {
        let section = parsed.section(format!("Desktop Action {}", action.trim()))?;
        let text = |key: &str| section.attr(key).first().filter(|value| !value.is_empty());
        Some(AppAction {
            name: text("Name")?.to_string(),
            exec: text("Exec")?.to_string(),
        })
    });

    if flag("NoDisplay") || flag("Hidden") {
        return None;
    }
    Some(ResultItem {
        title: text("Name")?,
        subtitle: text("Comment").or_else(|| text("GenericName")),
        kind: ResultKind::Application {
            exec: text("Exec")?,
            icon: text("Icon"),
            terminal: flag("Terminal"),
            keywords: text("GenericName")
                .into_iter()
                .chain(
                    text("Keywords")
                        .unwrap_or_default()
                        .split(';')
                        .map(|word| word.trim().to_string())
                        .filter(|word| !word.is_empty()),
                )
                .collect(),
            id: id.to_string(),
            actions: actions.collect(),
            window_class: text("StartupWMClass"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDirs(PathBuf);

    impl TempDirs {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("ntem-index-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            Self(root)
        }

        fn write(&self, file: &str, body: &str) {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("[Desktop Entry]\nType=Application\n{body}\n")).unwrap();
        }

        fn index(&self) -> Vec<ResultItem> {
            index_data_dirs(&[self.0.join("user"), self.0.join("system")])
        }
    }

    impl Drop for TempDirs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn user_entry_replaces_the_system_entry_with_the_same_id() {
        let dirs = TempDirs::new("override");
        dirs.write("user/applications/foot.desktop", "Name=Foot\nExec=my-foot");
        dirs.write("system/applications/foot.desktop", "Name=Foot\nExec=foot");

        let apps = dirs.index();
        assert_eq!(apps.len(), 1);
        assert!(
            matches!(&apps[0].kind, ResultKind::Application { exec, .. } if exec == "my-foot")
        );
    }

    #[test]
    fn hiding_an_app_in_the_user_directory_hides_the_system_entry() {
        let dirs = TempDirs::new("hidden");
        dirs.write("user/applications/a.desktop", "Name=A\nExec=a\nNoDisplay=true");
        dirs.write("user/applications/b.desktop", "Hidden=true");
        dirs.write("system/applications/a.desktop", "Name=A\nExec=a");
        dirs.write("system/applications/b.desktop", "Name=B\nExec=b");

        assert!(dirs.index().is_empty());
    }

    #[test]
    fn ids_include_subdirectories() {
        let dirs = TempDirs::new("subdir");
        dirs.write("user/applications/kde-app.desktop", "Name=Mine\nExec=mine");
        dirs.write("system/applications/kde/app.desktop", "Name=App\nExec=app");
        dirs.write("system/applications/app.desktop", "Name=Other\nExec=other");

        let mut titles: Vec<_> = dirs.index().into_iter().map(|app| app.title).collect();
        titles.sort();
        assert_eq!(titles, ["Mine", "Other"]);
    }

    #[test]
    fn keeps_the_description_and_search_words() {
        let dirs = TempDirs::new("keywords");
        dirs.write(
            "system/applications/web.desktop",
            "Name=Chrome\nGenericName=Web Browser\nComment=Access the Internet\nKeywords=www;internet;\nExec=web",
        );

        let app = dirs.index().remove(0);
        assert_eq!(app.subtitle.as_deref(), Some("Access the Internet"));
        let ResultKind::Application { keywords, .. } = app.kind else {
            panic!("expected an application");
        };
        assert_eq!(keywords, ["Web Browser", "www", "internet"]);
    }

    #[test]
    fn lists_the_other_ways_to_open_an_app() {
        let dirs = TempDirs::new("actions");
        dirs.write(
            "system/applications/org.web.desktop",
            "Name=Web\nExec=web %U\nActions=private;gone;empty;\n\n\
             [Desktop Action private]\nName=New Private Window\nExec=web --private\n\n\
             [Desktop Action empty]\nName=Nothing",
        );

        let app = dirs.index().remove(0);
        let ResultKind::Application { id, actions, .. } = app.kind else {
            panic!("expected an application");
        };
        assert_eq!(id, "org.web");
        let private = AppAction {
            name: "New Private Window".to_string(),
            exec: "web --private".to_string(),
        };
        assert_eq!(actions, [private]);
    }

    #[test]
    fn records_what_the_windows_are_called() {
        let dirs = TempDirs::new("class");
        dirs.write(
            "system/applications/chat.desktop",
            "Name=Chat\nExec=web --app=chat\nStartupWMClass=web-chat",
        );

        let ResultKind::Application { window_class, .. } = dirs.index().remove(0).kind else {
            panic!("expected an application");
        };
        assert_eq!(window_class.as_deref(), Some("web-chat"));
    }

    #[test]
    fn records_which_apps_need_a_terminal() {
        let dirs = TempDirs::new("terminal");
        dirs.write("system/applications/btop.desktop", "Name=btop\nExec=btop\nTerminal=true");
        dirs.write("system/applications/gui.desktop", "Name=Gui\nExec=gui");

        for app in dirs.index() {
            let ResultKind::Application { terminal, .. } = app.kind else {
                panic!("expected an application");
            };
            assert_eq!(terminal, app.title == "btop");
        }
    }
}
