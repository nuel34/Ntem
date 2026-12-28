//! File name search over a list kept in memory, so typing never waits for the disk.

use crate::{ResultItem, ResultKind};
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 200_000;
/// Folders full of generated files, which would bury the useful results.
const SKIPPED: [&str; 5] = ["node_modules", "target", "__pycache__", "venv", "build"];

pub struct FileEntry {
    path: PathBuf,
    lowercase_name: String,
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
        .map(|entry| FileEntry {
            lowercase_name: entry.file_name().to_string_lossy().to_lowercase(),
            path: entry.into_path(),
        })
        .collect()
}

fn is_useful(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    entry.depth() == 0
        || !(name.starts_with('.')
            || entry.file_type().is_dir() && SKIPPED.contains(&name.as_ref()))
}

/// Finds names that contain every word of `query`. Names that start with the
/// query come first, then the least deeply nested.
pub fn search_files(
    files: &[FileEntry],
    query: &str,
    home: &Path,
    limit: usize,
) -> Vec<ResultItem> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = files
        .iter()
        .filter(|file| words.iter().all(|word| file.lowercase_name.contains(word)))
        .map(|file| {
            let rank = (
                !file.lowercase_name.starts_with(&query),
                file.path.components().count(),
                file.lowercase_name.len(),
            );
            (rank, file)
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(limit)
        .map(|(_, file)| ResultItem {
            title: file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            subtitle: file.path.parent().map(|parent| {
                match parent.strip_prefix(home) {
                    Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
                    Ok(rest) => format!("~/{}", rest.display()),
                    Err(_) => parent.display().to_string(),
                }
            }),
            kind: ResultKind::File {
                path: file.path.clone(),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_useful_files_and_puts_the_closest_first() {
        let root = std::env::temp_dir().join(format!("vela-files-{}", std::process::id()));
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
            search_files(&files, query, &root, 10)
                .into_iter()
                .map(|item| (item.title, item.subtitle.unwrap()))
                .collect::<Vec<_>>()
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            titles("REPORT"),
            [
                pair("report.txt", "~"),
                pair("Report 2026.pdf", "~/work/deep"),
                pair("old report.txt", "~"),
            ]
        );
        assert_eq!(titles("2026 rep"), [pair("Report 2026.pdf", "~/work/deep")]);
        assert!(titles("  ").is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
