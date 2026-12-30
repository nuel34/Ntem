//! Web shortcuts: a keyword and an address, such as `g cats` for Google.

use crate::{ResultItem, ResultKind};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, os::unix::ffi::OsStrExt, path::Path};

/// Words Ntem uses itself, so nothing else may claim them.
pub const RESERVED_KEYWORDS: [&str; 7] = [
    "clipboard", "snippet", "snippets", "file", "files", "volume", "brightness",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebShortcut {
    pub keyword: String,
    pub name: String,
    /// The address, with `%s` where the search goes.
    pub url: String,
}

pub fn default_shortcuts() -> Vec<WebShortcut> {
    [
        ("g", "Google", "https://www.google.com/search?q=%s"),
        ("yt", "YouTube", "https://www.youtube.com/results?search_query=%s"),
        ("gh", "GitHub", "https://github.com/search?q=%s"),
        ("w", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"),
        ("map", "OpenStreetMap", "https://www.openstreetmap.org/search?query=%s"),
    ]
    .into_iter()
    .map(|(keyword, name, url)| WebShortcut {
        keyword: keyword.to_string(),
        name: name.to_string(),
        url: url.to_string(),
    })
    .collect()
}

/// Checks a keyword and gives the reason if it cannot be used.
pub fn check_keyword(keyword: &str) -> Result<(), String> {
    if keyword.is_empty() || keyword.contains(char::is_whitespace) {
        return Err("A keyword must be one word".to_string());
    }
    if RESERVED_KEYWORDS.contains(&keyword.to_lowercase().as_str()) {
        return Err(format!("Ntem already uses the keyword \"{keyword}\""));
    }
    Ok(())
}

pub fn validate(shortcuts: &[WebShortcut]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for shortcut in shortcuts {
        check_keyword(&shortcut.keyword)?;
        if !seen.insert(shortcut.keyword.to_lowercase()) {
            return Err(format!(
                "Two web shortcuts use the keyword \"{}\"",
                shortcut.keyword
            ));
        }
        if shortcut.name.trim().is_empty() {
            return Err("A web shortcut needs a name".to_string());
        }
        if !is_web_address(&shortcut.url) || !shortcut.url.contains("%s") {
            return Err(format!(
                "The address for {} must start with https:// and contain %s",
                shortcut.name
            ));
        }
    }
    Ok(())
}

pub fn is_web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn result(shortcut: &WebShortcut, query: &str) -> ResultItem {
    ResultItem {
        title: format!("Search {} for “{query}”", shortcut.name),
        subtitle: None,
        kind: ResultKind::Web {
            url: shortcut.url.replace("%s", &encode(query)),
        },
    }
}

pub fn encode(text: &str) -> String {
    encode_bytes(text.as_bytes(), false)
}

/// A file path as it appears in a `file://` address.
pub fn encode_path(path: &Path) -> String {
    encode_bytes(path.as_os_str().as_bytes(), true)
}

fn encode_bytes(bytes: &[u8], keep_slashes: bool) -> String {
    bytes
        .iter()
        .map(|&byte| match byte {
            b'/' if keep_slashes => "/".to_string(),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_is_encoded_into_the_address() {
        let item = result(&default_shortcuts()[0], "c++ & ɛ%s");
        let ResultKind::Web { url } = item.kind else {
            panic!("expected a web result");
        };
        assert_eq!(
            url,
            "https://www.google.com/search?q=c%2B%2B%20%26%20%C9%9B%25s"
        );
    }

    #[test]
    fn a_path_cannot_break_out_of_its_address() {
        assert_eq!(
            encode_path(Path::new("/home/a/it's 1.pdf")),
            "/home/a/it%27s%201.pdf"
        );
    }

    #[test]
    fn bad_shortcuts_are_refused() {
        assert!(validate(&default_shortcuts()).is_ok());
        let with = |change: fn(&mut WebShortcut)| {
            let mut shortcuts = default_shortcuts();
            change(&mut shortcuts[1]);
            validate(&shortcuts)
        };
        assert!(with(|s| s.keyword = "G".into()).is_err());
        assert!(with(|s| s.keyword = "two words".into()).is_err());
        assert!(with(|s| s.keyword = "Files".into()).is_err());
        assert!(with(|s| s.url = "file:///etc/passwd?%s".into()).is_err());
        assert!(with(|s| s.url = "https://example.com".into()).is_err());
    }
}
