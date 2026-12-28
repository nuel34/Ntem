//! Searches file names in a list kept in memory, and the text inside files by
//! reading them when asked. Nothing that is read is kept.

use crate::{ResultItem, ResultKind};
use regex::bytes::RegexBuilder;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use walkdir::{DirEntry, WalkDir};

const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 200_000;
/// Larger files are seldom something a person wrote.
const MAX_TEXT_SIZE: u64 = 2 * 1024 * 1024;
const READERS: usize = 4;
/// Folders full of generated files, which would bury the useful results.
const SKIPPED: [&str; 5] = ["node_modules", "target", "__pycache__", "venv", "build"];

pub struct FileEntry {
    path: PathBuf,
    /// The path below the home folder, for matching.
    lowercase_path: String,
    /// Where the name starts in `lowercase_path`.
    name_at: usize,
    folder: bool,
    /// Not a folder, link, pipe or device, so it is safe to read.
    regular: bool,
    modified: Option<SystemTime>,
}

/// Lists files and folders below `root`, leaving out hidden ones.
pub fn index_files(root: &Path) -> Vec<FileEntry> {
    WalkDir::new(root)
        .min_depth(1)
        .max_depth(MAX_DEPTH)
        .into_iter()
        .filter_entry(is_useful)
        .filter_map(Result::ok)
        .take(MAX_FILES)
        .map(|entry| {
            let below = entry.path().strip_prefix(root).unwrap_or(entry.path());
            let folder = below.parent().unwrap_or(Path::new(""));
            let mut lowercase_path = folder.to_string_lossy().to_lowercase();
            lowercase_path.push('/');
            let name_at = lowercase_path.len();
            lowercase_path.push_str(&entry.file_name().to_string_lossy().to_lowercase());
            FileEntry {
                lowercase_path,
                name_at,
                folder: entry.file_type().is_dir(),
                regular: entry.file_type().is_file(),
                modified: entry.metadata().ok().and_then(|data| data.modified().ok()),
                path: entry.into_path(),
            }
        })
        .collect()
}

fn is_useful(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    entry.depth() == 0
        || !(name.starts_with('.')
            || entry.file_type().is_dir() && SKIPPED.contains(&name.as_ref()))
}

/// Finds files whose name and folders together contain every word of `query`,
/// with at least one word in the name. Names that hold all the words come
/// first, then those opened before (`used`), those that start with the query,
/// and the least deeply nested.
pub fn search_files(
    files: &[FileEntry],
    query: &str,
    home: &Path,
    limit: usize,
    used: impl Fn(&Path) -> bool,
) -> Vec<ResultItem> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = files
        .iter()
        .filter_map(|file| {
            let name = &file.lowercase_path[file.name_at..];
            let in_name = words.iter().filter(|word| name.contains(**word)).count();
            if in_name == 0 || !words.iter().all(|word| file.lowercase_path.contains(word)) {
                return None;
            }
            let rank = (
                in_name < words.len(),
                !used(&file.path),
                !name.starts_with(&query),
                file.path.components().count(),
                name.len(),
            );
            Some((rank, file))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(limit)
        .map(|(_, file)| result(&file.path, file.folder, home))
        .collect()
}

/// The files whose text can be searched, newest first.
pub fn readable_files(files: &[FileEntry]) -> Vec<PathBuf> {
    let mut files: Vec<_> = files.iter().filter(|file| file.regular).collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.modified));
    files.into_iter().map(|file| file.path.clone()).collect()
}

#[derive(Debug, serde::Serialize)]
pub struct ContentMatches {
    pub items: Vec<ResultItem>,
    /// False when time ran out before every file was read.
    pub complete: bool,
}

/// Finds text files that contain `query`, whatever its case. Stops at `limit`
/// matches, after `time`, or once `cancelled` says so.
pub fn search_contents(
    files: &[PathBuf],
    query: &str,
    home: &Path,
    limit: usize,
    time: Duration,
    cancelled: impl Fn() -> bool + Sync,
) -> ContentMatches {
    let pattern = RegexBuilder::new(&regex::escape(query.trim()))
        .case_insensitive(true)
        .build();
    let Ok(pattern) = pattern else {
        return ContentMatches { items: Vec::new(), complete: true };
    };
    let deadline = Instant::now() + time;
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    let enough = || found.lock().map_or(true, |found| found.len() >= limit);
    std::thread::scope(|scope| {
        for _ in 0..READERS {
            scope.spawn(|| {
                while Instant::now() < deadline && !cancelled() && !enough() {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(index) else { return };
                    let Some(text) = read_text(path) else { continue };
                    let Some(hit) = pattern.find(&text) else { continue };
                    let line = line_around(&text, hit.start(), hit.end());
                    if let Ok(mut found) = found.lock() {
                        found.push((index, path, line));
                    }
                }
            });
        }
    });
    let complete = next.load(Ordering::Relaxed) >= files.len() || enough();
    let mut found = found.into_inner().unwrap_or_default();
    found.sort_by_key(|(index, ..)| *index);
    found.truncate(limit);
    let items = found
        .into_iter()
        .map(|(_, path, line)| {
            let mut item = result(path, false, home);
            let folder = item.subtitle.unwrap_or_default();
            item.subtitle = Some(format!("{line}  ·  {folder}"));
            item
        })
        .collect();
    ContentMatches { items, complete }
}

fn read_text(path: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_TEXT_SIZE {
        return None;
    }
    let mut data = Vec::new();
    file.take(MAX_TEXT_SIZE).read_to_end(&mut data).ok()?;
    let is_binary = data.iter().take(8192).any(|byte| *byte == 0);
    (!is_binary).then_some(data)
}

/// The line a match is on, cut to a readable length around the match.
fn line_around(text: &[u8], start: usize, end: usize) -> String {
    let from = text[..start].iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
    let to = text[end..].iter().position(|byte| *byte == b'\n').map_or(text.len(), |at| end + at);
    let before = String::from_utf8_lossy(&text[from..start]);
    let before = before.trim_start();
    let skipped = before.chars().count().saturating_sub(24);
    let mut line = if skipped > 0 { "…".to_string() } else { String::new() };
    line.extend(before.chars().skip(skipped));
    let after = String::from_utf8_lossy(&text[start..to]);
    line.extend(after.trim_end().chars().take(80));
    line
}

/// The files changed last, newest first.
pub fn recent_files(files: &[FileEntry], home: &Path, limit: usize) -> Vec<ResultItem> {
    let mut files: Vec<_> = files.iter().filter(|file| !file.folder).collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.modified));
    files
        .into_iter()
        .take(limit)
        .map(|file| result(&file.path, false, home))
        .collect()
}

pub fn result(path: &Path, folder: bool, home: &Path) -> ResultItem {
    ResultItem {
        title: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        subtitle: path.parent().map(|parent| match parent.strip_prefix(home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => parent.display().to_string(),
        }),
        kind: ResultKind::File {
            path: path.to_path_buf(),
            folder,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_useful_files_and_puts_the_closest_first() {
        let root = std::env::temp_dir().join(format!("ntem-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for file in [
            "work/deep/Report 2026.pdf",
            "report.txt",
            "old report.txt",
            ".secret/report.txt",
            "app/node_modules/report.js",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }

        let files = index_files(&root);
        let titles = |query: &str| {
            search_files(&files, query, &root, 10, |path| path.ends_with("old report.txt"))
                .into_iter()
                .map(|item| (item.title, item.subtitle.unwrap()))
                .collect::<Vec<_>>()
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            titles("REPORT"),
            [
                pair("old report.txt", "~"), // Opened before.
                pair("report.txt", "~"),
                pair("Report 2026.pdf", "~/work/deep"),
            ]
        );
        assert_eq!(titles("2026 rep"), [pair("Report 2026.pdf", "~/work/deep")]);
        assert_eq!(titles("deep pdf"), [pair("Report 2026.pdf", "~/work/deep")]);
        assert_eq!(titles("work"), [pair("work", "~")], "not everything inside it");
        assert!(titles("  ").is_empty());

        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        let changed = fs::File::options().write(true).open(root.join("work/deep/Report 2026.pdf"));
        changed.unwrap().set_modified(later).unwrap();
        let recent = recent_files(&index_files(&root), &root, 10);
        assert_eq!(recent[0].title, "Report 2026.pdf");
        assert_eq!(recent.len(), 3, "folders are left out");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_text_inside_files() {
        let root = std::env::temp_dir().join(format!("ntem-contents-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".keys")).unwrap();
        let long = format!("{} The Budget (draft) is here\nlast", "word ".repeat(50));
        fs::write(root.join("notes.md"), format!("first line\n{long}")).unwrap();
        fs::write(root.join("image.bin"), b"\0budget (draft)").unwrap();
        fs::write(root.join(".keys/secret"), "budget (draft)").unwrap();
        fs::write(root.join("huge.log"), vec![b'x'; MAX_TEXT_SIZE as usize + 1]).unwrap();

        let files = readable_files(&index_files(&root));
        let search = |query: &str, cancelled: bool| {
            search_contents(&files, query, &root, 10, Duration::from_secs(20), || cancelled)
        };
        let found = search("budget (DRAFT)", false);
        assert!(found.complete);
        assert_eq!(found.items.len(), 1, "no hidden or binary files");
        assert_eq!(found.items[0].title, "notes.md");
        let line = found.items[0].subtitle.as_deref().unwrap();
        assert!(line.starts_with('…') && line.ends_with("The Budget (draft) is here  ·  ~"), "{line}");
        assert!(search("budget.*draft", false).items.is_empty(), "not a pattern");
        assert!(!search("budget", true).complete);
        fs::remove_dir_all(root).unwrap();
    }
}
