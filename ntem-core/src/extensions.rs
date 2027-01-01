//! Extensions: folders with an `extension.json` and a program in any language.
//!
//! Ntem runs `<command> search <query>` and reads a JSON list of results from
//! its output. A result can open or copy something, or call the program again
//! with `<command> run <arguments>`. See `docs/extensions.md`.

use crate::{extension_list, web_search::check_keyword, ResultItem, ResultKind};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const MAX_OUTPUT_BYTES: u64 = 512 * 1024;
const MAX_RESULTS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extension {
    /// The name of its folder.
    #[serde(skip_deserializing)]
    pub id: String,
    #[serde(skip)]
    dir: PathBuf,
    pub name: String,
    pub keyword: String,
    #[serde(default)]
    pub description: String,
    #[serde(skip_serializing)]
    pub(crate) command: Vec<String>,
    /// Its version in Ntem's own list, if it was installed from there.
    #[serde(skip_deserializing)]
    pub listed_version: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Loaded {
    pub extensions: Vec<Extension>,
    /// Folders that could not be used, with the reason.
    pub problems: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionAction {
    /// A web address or an absolute path.
    Open(String),
    Copy(String),
    Run(Vec<String>),
}

#[derive(Deserialize)]
struct ExtensionResult {
    title: String,
    subtitle: Option<String>,
    action: ExtensionAction,
}

/// Reads every extension in `folder`. A broken one never affects the others.
pub fn load(folder: &Path) -> Loaded {
    let mut dirs: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        // One that is being installed or removed.
        .filter(|path| !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')))
        .collect();
    dirs.sort();

    let mut loaded = Loaded::default();
    let mut keywords = HashSet::new();
    for dir in dirs {
        let id = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let extension = read_extension(&id, dir).and_then(|extension| {
            if keywords.insert(extension.keyword.to_lowercase()) {
                Ok(extension)
            } else {
                Err(format!(
                    "Another extension uses the keyword \"{}\"",
                    extension.keyword
                ))
            }
        });
        match extension {
            Ok(extension) => loaded.extensions.push(extension),
            Err(reason) => loaded.problems.push((id, reason)),
        }
    }
    loaded
}

pub(crate) fn read_extension(id: &str, dir: PathBuf) -> Result<Extension, String> {
    let text = fs::read_to_string(dir.join("extension.json"))
        .map_err(|error| format!("Could not read extension.json: {error}"))?;
    let mut extension: Extension = serde_json::from_str(&text)
        .map_err(|error| format!("extension.json is not right: {error}"))?;
    check_keyword(&extension.keyword)?;
    if extension.command.is_empty() {
        return Err("extension.json has an empty command".to_string());
    }
    extension.id = id.to_string();
    extension.listed_version = extension_list::installed_version(&dir);
    extension.dir = dir;
    Ok(extension)
}

impl Extension {
    fn command(&self, arguments: &[&str]) -> Command {
        // A program inside the folder comes before one of the same name on PATH.
        let own = self.dir.join(&self.command[0]);
        let program = if own.is_file() {
            own
        } else {
            PathBuf::from(&self.command[0])
        };
        let mut command = Command::new(program);
        command
            .args(&self.command[1..])
            .args(arguments)
            .current_dir(&self.dir);
        command
    }

    /// Asks the extension for results and stops it if it takes too long.
    pub fn search(&self, query: &str, timeout: Duration) -> Result<Vec<ResultItem>, String> {
        let mut child = self
            .command(&["search", query])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not start {}: {error}", self.name))?;
        let output = child.stdout.take().expect("stdout is piped");
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let result = output
                .take(MAX_OUTPUT_BYTES)
                .read_to_string(&mut text)
                .map(|_| text);
            let _ = sender.send(result);
        });
        let received = receiver.recv_timeout(timeout);
        // It has said all it can by now, or it is too late.
        let _ = child.kill();
        let _ = child.wait();

        let text = received
            .map_err(|_| format!("{} took too long to answer", self.name))?
            .map_err(|error| format!("Could not read from {}: {error}", self.name))?;
        let results: Vec<ExtensionResult> = serde_json::from_str(&text)
            .map_err(|error| format!("{} gave an answer Ntem can't read: {error}", self.name))?;
        Ok(results
            .into_iter()
            .take(MAX_RESULTS)
            .map(|result| ResultItem {
                title: result.title,
                subtitle: result.subtitle,
                kind: ResultKind::Extension {
                    id: self.id.clone(),
                    action: result.action,
                },
            })
            .collect())
    }

    /// What carries out a result's `run` action.
    pub fn run(&self, arguments: &[String]) -> Command {
        let arguments: Vec<_> = std::iter::once("run")
            .chain(arguments.iter().map(String::as_str))
            .collect();
        self.command(&arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ntem-ext-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        /// Adds an extension whose program is a line of shell.
        fn add(&self, id: &str, keyword: &str, script: &str) {
            let dir = self.0.join(id);
            fs::create_dir_all(&dir).unwrap();
            let manifest = serde_json::json!({
                "name": id, "keyword": keyword, "command": ["sh", "-c", script, "sh"],
            });
            fs::write(dir.join("extension.json"), manifest.to_string()).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn passes_the_query_untouched_and_reads_the_results() {
        let folder = Folder::new("search");
        folder.add(
            "echo",
            "e",
            r#"printf '[{"title":"%s","action":{"copy":"%s"}}]' "$1" "$2""#,
        );
        let loaded = load(&folder.0);
        let results = loaded.extensions[0].search("a; echo $HOME", SECOND).unwrap();
        assert_eq!(results[0].title, "search");
        assert!(matches!(
            &results[0].kind,
            ResultKind::Extension { id, action: ExtensionAction::Copy(text) }
                if id == "echo" && text == "a; echo $HOME"
        ));
    }

    #[test]
    fn a_slow_or_broken_program_gives_an_error() {
        let folder = Folder::new("broken");
        folder.add("noise", "n", "echo hello");
        folder.add("slow", "s", "sleep 5");
        let loaded = load(&folder.0);
        assert!(loaded.extensions[0].search("", SECOND).is_err());
        let start = Instant::now();
        let error = loaded.extensions[1]
            .search("", Duration::from_millis(100))
            .unwrap_err();
        assert!(error.contains("too long"));
        assert!(start.elapsed() < SECOND);
    }

    #[test]
    fn run_calls_the_program_again_in_its_own_folder() {
        let folder = Folder::new("run");
        folder.add("write", "w", r#"echo "$@" > done"#);
        let extension = load(&folder.0).extensions.remove(0);
        extension.run(&["a b".into(), "c".into()]).status().unwrap();
        let written = fs::read_to_string(folder.0.join("write/done")).unwrap();
        assert_eq!(written, "run a b c\n");
    }

    #[test]
    fn unusable_folders_are_reported_and_the_rest_still_load() {
        let folder = Folder::new("problems");
        folder.add("a", "same", "");
        folder.add("b", "SAME", "");
        folder.add("c", "clipboard", "");
        fs::create_dir_all(folder.0.join("d")).unwrap();
        let loaded = load(&folder.0);
        assert_eq!(loaded.extensions.len(), 1);
        let ids: Vec<_> = loaded.problems.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["b", "c", "d"]);
        assert!(load(Path::new("/nonexistent")).extensions.is_empty());
    }
}
