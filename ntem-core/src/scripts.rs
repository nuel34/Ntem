//! Script commands: single files that say in their comments how to show them.
//!
//! The comments are the ones of Raycast's script commands, so those work as
//! they are where they use nothing that only Macs have. See `docs/scripts.md`.

use crate::{terminal::is_installed, web_search::encode, ResultItem, ResultKind};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use walkdir::WalkDir;

/// The comments are at the top, so the rest of a large file is not read.
const HEAD_BYTES: u64 = 32 * 1024;
const MAX_DEPTH: usize = 5;
const MAX_SCRIPTS: usize = 500;
const MIN_REFRESH: Duration = Duration::from_secs(10);
const OWNERS: [&str; 3] = ["ntem", "raycast", "vicinae"];

/// What becomes of what a script prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// All of it is shown.
    FullOutput,
    /// The last line is shown once it is done.
    Compact,
    /// Ntem closes at once, and the last line is a notification.
    Silent,
    /// The first line is shown next to its name, and read again now and then.
    Inline,
    /// It runs in a terminal window.
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArgumentKind {
    Text,
    Password,
    Dropdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub title: String,
    pub value: String,
}

/// Something to fill in before a script runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Argument {
    #[serde(rename = "type")]
    pub kind: ArgumentKind,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub percent_encoded: bool,
    #[serde(default, rename = "data")]
    pub choices: Vec<Choice>,
    /// The variable that holds a password, as everyone on the computer can read
    /// what a program is started with. Its place stays empty then.
    #[serde(default, rename = "env")]
    pub variable: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Script {
    /// `script:` and its place in the folder, such as `script:work/start.sh`.
    pub id: String,
    pub title: String,
    /// What it belongs to, or the folder it is in.
    pub package: String,
    pub mode: Mode,
    /// An emoji, or the full path of a picture.
    pub icon: Option<String>,
    /// Whether to ask before it runs.
    pub confirm: bool,
    pub arguments: Vec<Argument>,
    #[serde(skip)]
    pub keywords: Vec<String>,
    /// How old the line of an inline script may get.
    #[serde(skip)]
    pub refresh: Duration,
    /// The program that runs it, its arguments, and the script itself.
    #[serde(skip)]
    command: Vec<String>,
    #[serde(skip)]
    folder: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Loaded {
    pub scripts: Vec<Script>,
    /// Scripts that could not be used, with the reason.
    pub problems: Vec<(String, String)>,
}

/// Reads every script in `folder` and the folders in it. Other files are left alone.
pub fn load(folder: &Path) -> Loaded {
    let mut loaded = Loaded::default();
    let files = WalkDir::new(folder)
        .follow_links(true)
        .max_depth(MAX_DEPTH)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
        })
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file());
    for file in files {
        if loaded.scripts.len() >= MAX_SCRIPTS {
            break;
        }
        let path = file.path();
        let name = path.strip_prefix(folder).unwrap_or(path).to_string_lossy().into_owned();
        // These have to be filled in and renamed before they can run.
        if name.contains(".template.") {
            continue;
        }
        let Some(head) = read_head(path) else { continue };
        match read_script(folder, path, &name, &head) {
            Ok(Some(script)) => loaded.scripts.push(script),
            Ok(None) => {}
            Err(reason) => loaded.problems.push((name, reason)),
        }
    }
    loaded
}

fn read_head(path: &Path) -> Option<String> {
    let mut head = Vec::new();
    fs::File::open(path).ok()?.take(HEAD_BYTES).read_to_end(&mut head).ok()?;
    Some(String::from_utf8_lossy(&head).into_owned())
}

/// `title` and `Say hello` in a line such as `# @raycast.title Say hello`.
fn directive(line: &str) -> Option<(&str, &str)> {
    let comment = line.trim_start_matches(|one: char| one != '@' && !one.is_alphanumeric());
    let (owner, rest) = comment.strip_prefix('@')?.split_once('.')?;
    if !OWNERS.contains(&owner) {
        return None;
    }
    let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Some((name, value.trim()))
}

/// Nothing if the file is no script command at all.
fn read_script(root: &Path, path: &Path, name: &str, head: &str) -> Result<Option<Script>, String> {
    let mut said: HashMap<&str, &str> = HashMap::new();
    for (name, value) in head.lines().filter_map(directive) {
        said.entry(name).or_insert(value);
    }
    if said.is_empty() {
        return Ok(None);
    }
    let text = |name: &str| said.get(name).copied().filter(|value| !value.is_empty());
    let title = text("title").ok_or("It has no title")?.to_string();
    let mut arguments = Vec::new();
    for name in ["argument1", "argument2", "argument3"] {
        if let Some(json) = text(name) {
            arguments.push(read_argument(json).map_err(|error| format!("Its {name} is not right: {error}"))?);
        }
    }
    let refresh = match text("refreshTime") {
        Some(time) => Some(read_time(time).ok_or(format!("Ntem can't read the time \"{time}\""))?),
        None => None,
    };
    let mode = match text("mode").unwrap_or("fullOutput") {
        "fullOutput" => Mode::FullOutput,
        "silent" => Mode::Silent,
        "terminal" => Mode::Terminal,
        // Without a time, or with something to fill in, it can't refresh by itself.
        "inline" if refresh.is_some() && arguments.iter().all(|one| one.optional) => Mode::Inline,
        "compact" | "inline" => Mode::Compact,
        other => return Err(format!("Ntem does not know the mode \"{other}\"")),
    };
    // A terminal may already run, and then it doesn't pass variables on.
    if mode == Mode::Terminal && arguments.iter().any(|one| one.variable.is_some()) {
        return Err("An \"env\" does not work in the mode \"terminal\"".to_string());
    }
    let here = path.parent().unwrap_or(root);
    let folder = match text("currentDirectoryPath") {
        Some(folder) => resolve(folder, here),
        None => here.to_path_buf(),
    };
    let package = text("packageName").map(str::to_string).unwrap_or_else(|| {
        let name = here.strip_prefix(root).ok().and_then(Path::file_name);
        name.map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    });
    let mut keywords: Vec<String> = text("keywords")
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    keywords.push(package.clone());
    Ok(Some(Script {
        id: format!("script:{name}"),
        title,
        package,
        mode,
        icon: text("icon").and_then(|icon| read_icon(icon, here)),
        confirm: text("needsConfirmation") == Some("true"),
        arguments,
        keywords,
        refresh: refresh.unwrap_or(MIN_REFRESH).max(MIN_REFRESH),
        command: command_line(path, head)?,
        folder,
    }))
}

fn read_argument(json: &str) -> Result<Argument, String> {
    let mut argument: Argument = serde_json::from_str(json).map_err(|error| error.to_string())?;
    // How passwords were marked before they had a type.
    if serde_json::from_str::<serde_json::Value>(json).is_ok_and(|value| value["secure"] == true) {
        argument.kind = ArgumentKind::Password;
    }
    if argument.kind == ArgumentKind::Dropdown && argument.choices.is_empty() {
        return Err("there is nothing to choose from".to_string());
    }
    if let Some(name) = &argument.variable {
        let plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
        if !name.starts_with(|letter: char| letter.is_ascii_uppercase()) || !name.chars().all(plain) {
            return Err(format!("“{name}” can't be the name of a variable"));
        }
        if argument.kind != ArgumentKind::Password {
            return Err("only a password can have an \"env\"".to_string());
        }
    }
    Ok(argument)
}

/// Such as `30s`, `5m`, `12h` or `1d`.
fn read_time(text: &str) -> Option<Duration> {
    let unit = match text.chars().last()? {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 24 * 3600,
        _ => return None,
    };
    let count: u64 = text[..text.len() - 1].trim().parse().ok()?;
    Some(Duration::from_secs(count.checked_mul(unit)?))
}

fn resolve(path: &str, folder: &Path) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match (path.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => folder.join(path),
    }
}

/// Pictures from the internet are left out, so that showing a list asks no website.
fn read_icon(icon: &str, folder: &Path) -> Option<String> {
    if icon.contains("://") {
        return None;
    }
    if !icon.is_ascii() && !icon.contains(['/', '.']) {
        return Some(icon.to_string());
    }
    let path = resolve(icon, folder);
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

/// What runs the script: the program its first line names, or the usual one for
/// its kind. It then does not matter whether the file is marked as a program.
fn command_line(path: &Path, head: &str) -> Result<Vec<String>, String> {
    let file = path.to_string_lossy().into_owned();
    let first = head.lines().next().unwrap_or_default();
    let mut words: Vec<String> = match first.strip_prefix("#!") {
        Some(line) => line.split_whitespace().map(str::to_string).collect(),
        None => {
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            let program = match extension.as_ref() {
                "sh" | "bash" => "bash",
                "py" => "python3",
                "js" | "mjs" => "node",
                "rb" => "ruby",
                "pl" => "perl",
                "php" => "php",
                "applescript" | "scpt" => "osascript",
                _ if is_program(path) => return Ok(vec![file]),
                _ => return Err("Its first line should say what runs it, such as #!/bin/bash".to_string()),
            };
            vec![program.to_string()]
        }
    };
    let name = |word: &str| word.rsplit('/').next().unwrap_or_default().to_string();
    if words.first().is_some_and(|word| name(word) == "env") {
        words.remove(0);
        if words.first().is_some_and(|word| word == "-S") {
            words.remove(0);
        }
    }
    let program = words.first().ok_or("Its first line does not say what runs it")?.clone();
    // Programs are elsewhere on Macs, such as in /opt/homebrew/bin.
    if !(program.starts_with('/') && is_program(Path::new(&program))) {
        let name = name(&program);
        if name == "osascript" {
            return Err("It is written in AppleScript, which only Macs have".to_string());
        }
        if !is_installed(&name) {
            return Err(format!("It needs {name}, which is not installed"));
        }
        words[0] = name;
    }
    words.push(file);
    Ok(words)
}

fn is_program(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
}

impl Script {
    /// `line` is what an inline script said last.
    pub fn result(&self, line: Option<&str>) -> ResultItem {
        ResultItem {
            title: self.title.clone(),
            subtitle: Some(line.unwrap_or(&self.package).to_string()).filter(|text| !text.is_empty()),
            kind: ResultKind::Script {
                id: self.id.clone(),
                mode: self.mode,
                icon: self.icon.clone(),
                confirm: self.confirm,
                arguments: self.arguments.clone(),
            },
        }
    }

    /// Whether it can run without asking anything first.
    pub fn runs_by_itself(&self) -> bool {
        !self.confirm && self.arguments.is_empty()
    }

    /// What runs it with what was filled in, in the order of its arguments.
    pub fn command(&self, values: &[String]) -> Result<Command, String> {
        let mut command = Command::new(&self.command[0]);
        command.args(&self.command[1..]);
        for (at, argument) in self.arguments.iter().enumerate() {
            let value = values.get(at).map(String::as_str).unwrap_or_default();
            if value.is_empty() {
                if !argument.optional {
                    return Err(format!("Fill in “{}” first", argument.placeholder));
                }
            } else if value.contains('\0') {
                return Err("That text can't be given to a script".to_string());
            } else if argument.kind == ArgumentKind::Dropdown
                && !argument.choices.iter().any(|choice| choice.value == value)
            {
                return Err(format!("That is not a choice for “{}”", argument.placeholder));
            }
            let value = match argument.percent_encoded {
                true => encode(value),
                false => value.to_string(),
            };
            match &argument.variable {
                Some(name) => command.env(name, value).arg(""),
                None => command.arg(value),
            };
        }
        if !self.folder.is_dir() {
            return Err(format!("The folder {} is not there", self.folder.display()));
        }
        command.current_dir(&self.folder);
        Ok(command)
    }
}

/// Takes out the codes that colour text in a terminal.
pub fn without_colours(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(one) = rest.next() {
        if one != '\u{1b}' {
            plain.push(one);
        } else if rest.next_if_eq(&'[').is_some() {
            // Ends with a letter, or another sign of the same range.
            for code in rest.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&code) {
                    break;
                }
            }
        }
    }
    plain
}

/// The first or last line that says something.
pub fn first_line(text: &str) -> Option<String> {
    without_colours(text).lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_string)
}

pub fn last_line(text: &str) -> Option<String> {
    without_colours(text).lines().map(str::trim).rfind(|line| !line.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ntem-scripts-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn add(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn said(command: &mut Command) -> String {
        String::from_utf8(command.output().unwrap().stdout).unwrap()
    }

    #[test]
    fn reads_a_script_made_for_raycast() {
        let folder = Folder::new("raycast");
        folder.add(
            "web/search.sh",
            r##"#!/bin/bash

# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title Search the shop
# @raycast.mode silent

# Optional parameters:
# @raycast.icon 🛒
# @raycast.needsConfirmation true
# @raycast.argument1 { "type": "text", "placeholder": "what", "percentEncoded": true }
# @raycast.argument2 { "type": "dropdown", "placeholder": "size", "optional": true, "data": [{"title": "Small", "value": "s"}] }
printf '%s|%s|%s' "$1" "$2" "$PWD"
"##,
        );
        folder.add("web/notes.txt", "Nothing to run");
        folder.add("web/shop.template.sh", "# @raycast.title Not yet");
        folder.add(".git/hook.sh", "# @raycast.title Hidden");
        let loaded = load(&folder.0);
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.scripts.len(), 1);
        let script = &loaded.scripts[0];
        assert_eq!(script.id, "script:web/search.sh");
        assert_eq!(script.title, "Search the shop");
        assert_eq!(script.package, "web");
        assert_eq!(script.mode, Mode::Silent);
        assert_eq!(script.icon.as_deref(), Some("🛒"));
        assert!(script.confirm && !script.runs_by_itself());

        let values = |some: &[&str]| some.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        // The file is not marked as a program, and nothing in the text is a command.
        let place = folder.0.join("web");
        let text = said(&mut script.command(&values(&["a b;$HOME", "s"])).unwrap());
        assert_eq!(text, format!("a%20b%3B%24HOME|s|{}", place.display()));
        assert_eq!(said(&mut script.command(&values(&["x"])).unwrap()), format!("x||{}", place.display()));
        assert!(script.command(&values(&[""])).unwrap_err().contains("“what”"));
        assert!(script.command(&values(&["x", "huge"])).unwrap_err().contains("“size”"));
    }

    #[test]
    fn a_password_can_stay_out_of_sight() {
        let folder = Folder::new("password");
        let script = |mode: &str, argument: &str| {
            folder.add(
                "log-in.sh",
                &format!(
                    r##"#!/bin/sh
# @raycast.schemaVersion 1
# @raycast.title Log in
# @raycast.mode {mode}
# @raycast.argument1 {{ "type": "text", "placeholder": "Name" }}
# @raycast.argument2 {argument}
printf '%s|%s|%s' "$1" "$TOKEN" "$2"
"##
                ),
            );
            load(&folder.0)
        };
        let values = ["me".to_string(), "hunter2".to_string()];
        let hidden = r#"{ "type": "password", "placeholder": "Token", "env": "TOKEN" }"#;
        let mut command = script("silent", hidden).scripts[0].command(&values).unwrap();
        assert!(!command.get_args().any(|part| part.to_string_lossy().contains("hunter2")));
        assert_eq!(said(&mut command), "me|hunter2|");
        // Scripts made for Raycast get it where they expect it.
        let loaded = script("silent", r#"{ "type": "password", "placeholder": "Token" }"#);
        assert_eq!(said(&mut loaded.scripts[0].command(&values).unwrap()), "me||hunter2");

        for (mode, argument) in [
            ("terminal", hidden),
            ("silent", r#"{ "type": "text", "env": "TOKEN" }"#),
            ("silent", r#"{ "type": "password", "env": "A=b" }"#),
        ] {
            let loaded = script(mode, argument);
            assert!(loaded.scripts.is_empty() && loaded.problems.len() == 1, "{argument}");
        }
    }

    #[test]
    fn says_why_a_script_cannot_be_used() {
        let folder = Folder::new("problems");
        folder.add("a.applescript", "#!/usr/bin/osascript\n# @raycast.title Mac");
        folder.add("b.sh", "#!/usr/bin/env ntem-no-such-program\n# @raycast.title Missing");
        folder.add("c.sh", "#!/bin/sh\n# @raycast.mode silent");
        folder.add("d.sh", "#!/bin/sh\n# @raycast.title T\n# @raycast.mode loud");
        folder.add("e.sh", "#!/bin/sh\n# @raycast.title T\n# @raycast.argument1 { text }");
        folder.add("f", "// @ntem.title Nobody runs this");
        folder.add("g.sh", "#!/opt/homebrew/bin/sh\n# @vicinae.title Elsewhere");
        let loaded = load(&folder.0);
        let why = |name: &str| {
            let found = loaded.problems.iter().find(|(id, _)| id == name);
            found.map(|(_, reason)| reason.as_str()).unwrap_or_default()
        };
        assert!(why("a.applescript").contains("only Macs"));
        assert!(why("b.sh").contains("ntem-no-such-program"));
        assert!(why("c.sh").contains("title"));
        assert!(why("d.sh").contains("loud"));
        assert!(why("e.sh").contains("argument1"));
        assert!(why("f").contains("first line"));
        assert_eq!(loaded.scripts.len(), 1);
        assert_eq!(loaded.scripts[0].command[0], "sh");
        assert_eq!(loaded.scripts[0].mode, Mode::FullOutput);
        assert!(load(Path::new("/nonexistent")).scripts.is_empty());
    }

    #[test]
    fn inline_scripts_need_a_time_and_nothing_to_fill_in() {
        let folder = Folder::new("inline");
        let head = "#!/bin/sh\n# @raycast.title T\n# @raycast.mode inline\n";
        folder.add("a.sh", &format!("{head}# @raycast.refreshTime 5m"));
        folder.add("b.sh", head);
        folder.add("c.sh", &format!("{head}# @raycast.refreshTime 1s"));
        folder.add(
            "d.sh",
            &format!("{head}# @raycast.refreshTime 1m\n# @raycast.argument1 {{\"type\":\"text\"}}"),
        );
        let scripts = load(&folder.0).scripts;
        let modes: Vec<_> = scripts.iter().map(|script| script.mode).collect();
        assert_eq!(modes, [Mode::Inline, Mode::Compact, Mode::Inline, Mode::Compact]);
        assert_eq!(scripts[0].refresh, Duration::from_secs(300));
        assert_eq!(scripts[2].refresh, MIN_REFRESH);
        assert_eq!(read_time("x"), None);
        assert_eq!(read_time(""), None);
        assert_eq!(read_time("2é"), None);
        assert_eq!(scripts[0].result(Some("12 °C")).subtitle.as_deref(), Some("12 °C"));
        assert_eq!(scripts[0].result(None).subtitle, None);
    }

    #[test]
    fn finds_what_a_script_had_to_say() {
        let text = "\u{1b}[31;1mred\u{1b}[0m\n\n  all done \n\n";
        assert_eq!(first_line(text).as_deref(), Some("red"));
        assert_eq!(last_line(text).as_deref(), Some("all done"));
        assert_eq!(last_line("\n \n"), None);
        assert_eq!(without_colours("a\u{1b}[38;5;9mb\u{1b}"), "ab");
    }

    #[test]
    fn pictures_from_the_internet_are_left_out() {
        let here = Path::new("/nonexistent");
        assert_eq!(read_icon("🤖", here).as_deref(), Some("🤖"));
        assert_eq!(read_icon("https://example.com/a.png", here), None);
        assert_eq!(read_icon("images/a.png", here), None);
    }
}
