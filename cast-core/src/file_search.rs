//! Basic recursive file search using fuzzy matching.

use crate::{ResultItem, ResultKind};
use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use walkdir::WalkDir;

/// Search for files under `root` matching `query` using fuzzy matching.
/// Returns up to `limit` results sorted by score.
pub fn search_files(root: &std::path::Path, query: &str, limit: usize) -> Vec<ResultItem> {
    let matcher = SkimMatcherV2::default();
    let mut scored: Vec<(i64, ResultItem)> = WalkDir::new(root)
        .follow_links(false)
        .max_depth(8)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            matcher.fuzzy_match(&name, query).map(|score| {
                (
                    score,
                    ResultItem {
                        title: name,
                        subtitle: Some(e.path().display().to_string()),
                        kind: ResultKind::File { path: e.into_path() },
                    },
                )
            })
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, item)| item).collect()
}
