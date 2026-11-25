//! Snippet manager: local persistence, keyword trigger matching, and fuzzy search.

use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: u64,
    pub title: String,
    pub keyword: String,
    pub content: String,
    pub updated_at: u64,
}

pub struct SnippetStore {
    path: PathBuf,
    snippets: Mutex<Vec<Snippet>>,
}

impl SnippetStore {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let snippets = match fs::read(&path) {
            Ok(data) => serde_json::from_slice::<Vec<Snippet>>(&data)
                .map_err(|error| format!("Could not parse {}: {error}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                return Err(format!("Could not read {}: {error}", path.display()));
            }
        };

        Ok(Self {
            path,
            snippets: Mutex::new(snippets),
        })
    }

    pub fn list(&self) -> Result<Vec<Snippet>, String> {
        let guard = self
            .snippets
            .lock()
            .map_err(|_| "Snippet store lock was poisoned".to_string())?;
        let mut items = guard.clone();
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
        Ok(items)
    }

    pub fn get(&self, id: u64) -> Result<Snippet, String> {
        let guard = self
            .snippets
            .lock()
            .map_err(|_| "Snippet store lock was poisoned".to_string())?;
        guard
            .iter()
            .find(|snippet| snippet.id == id)
            .cloned()
            .ok_or_else(|| format!("Snippet {id} was not found"))
    }

    pub fn upsert(
        &self,
        id: Option<u64>,
        title: String,
        keyword: String,
        content: String,
    ) -> Result<Snippet, String> {
        let title = title.trim().to_string();
        let keyword = keyword.trim().to_string();
        if title.is_empty() {
            return Err("Snippet title cannot be empty".to_string());
        }
        if keyword.is_empty() || keyword.chars().any(char::is_whitespace) {
            return Err("Snippet keyword must be a non-empty trigger without spaces".to_string());
        }
        if content.trim().is_empty() {
            return Err("Snippet content cannot be empty".to_string());
        }

        let mut guard = self
            .snippets
            .lock()
            .map_err(|_| "Snippet store lock was poisoned".to_string())?;

        if guard.iter().any(|existing| {
            Some(existing.id) != id && existing.keyword.eq_ignore_ascii_case(&keyword)
        }) {
            return Err(format!("Snippet keyword '{keyword}' is already in use"));
        }

        let now = now_millis();
        let saved = if let Some(existing_id) = id {
            let Some(existing) = guard.iter_mut().find(|item| item.id == existing_id) else {
                return Err(format!("Snippet {existing_id} was not found"));
            };
            existing.title = title;
            existing.keyword = keyword;
            existing.content = content;
            existing.updated_at = now;
            existing.clone()
        } else {
            let next_id = guard.iter().map(|item| item.id).max().unwrap_or(0) + 1;
            let snippet = Snippet {
                id: next_id,
                title,
                keyword,
                content,
                updated_at: now,
            };
            guard.push(snippet.clone());
            snippet
        };

        write_atomic(&self.path, &guard)?;
        Ok(saved)
    }

    pub fn delete(&self, id: u64) -> Result<(), String> {
        let mut guard = self
            .snippets
            .lock()
            .map_err(|_| "Snippet store lock was poisoned".to_string())?;
        let original_len = guard.len();
        guard.retain(|item| item.id != id);
        if guard.len() == original_len {
            return Err(format!("Snippet {id} was not found"));
        }
        write_atomic(&self.path, &guard)
    }

    /// Searches snippets by keyword trigger, title, and content.
    /// Exact and prefix keyword matches are ranked highest.
    pub fn search(&self, query: &str) -> Result<Vec<Snippet>, String> {
        let trimmed = query.trim();
        let guard = self
            .snippets
            .lock()
            .map_err(|_| "Snippet store lock was poisoned".to_string())?;

        if trimmed.is_empty() {
            let mut all = guard.clone();
            all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
            return Ok(all);
        }

        let lower_query = trimmed.to_ascii_lowercase();
        let matcher = SkimMatcherV2::default();
        let mut scored = guard
            .iter()
            .filter_map(|snippet| {
                let lower_keyword = snippet.keyword.to_ascii_lowercase();
                let score = if lower_keyword == lower_query {
                    10_000
                } else if lower_keyword.starts_with(&lower_query) {
                    5_000
                } else {
                    let haystack = format!("{} {} {}", snippet.keyword, snippet.title, snippet.content);
                    matcher.fuzzy_match(&haystack, trimmed)?
                };
                Some((score, snippet.clone()))
            })
            .collect::<Vec<_>>();

        scored.sort_by(|(a_score, a), (b_score, b)| {
            b_score
                .cmp(a_score)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });

        Ok(scored.into_iter().map(|(_, snippet)| snippet).collect())
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn write_atomic(path: &Path, snippets: &[Snippet]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Snippet store path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;

    let data = serde_json::to_vec_pretty(snippets)
        .map_err(|error| format!("Could not serialize snippets: {error}"))?;
    let temporary_path = path.with_extension("tmp");
    fs::write(&temporary_path, data)
        .map_err(|error| format!("Could not write {}: {error}", temporary_path.display()))?;
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "Could not replace snippet store {}: {error}",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::SnippetStore;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "vela-snippets-{}-{}",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn creates_updates_searches_and_deletes_snippets() {
        let dir = test_path();
        let path = dir.join("snippets.json");
        let store = SnippetStore::load(path.clone()).unwrap();

        let created = store
            .upsert(
                None,
                "Email Signature".to_string(),
                ";sig".to_string(),
                "Best,\nEmmanuel".to_string(),
            )
            .unwrap();
        assert_eq!(created.id, 1);

        // Rejects duplicate keyword case-insensitively.
        assert!(store
            .upsert(
                None,
                "Other".to_string(),
                ";SIG".to_string(),
                "Hello".to_string()
            )
            .is_err());

        // Exact keyword match comes first.
        let matches = store.search(";sig").unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].title, "Email Signature");

        // Update existing snippet.
        let updated = store
            .upsert(
                Some(created.id),
                "Work Signature".to_string(),
                ";wsig".to_string(),
                "Regards,\nEmmanuel".to_string(),
            )
            .unwrap();
        assert_eq!(updated.keyword, ";wsig");
        assert_eq!(store.list().unwrap().len(), 1);

        // Reload from disk.
        let reloaded = SnippetStore::load(path.clone()).unwrap();
        assert_eq!(reloaded.get(created.id).unwrap().title, "Work Signature");

        reloaded.delete(created.id).unwrap();
        assert!(reloaded.list().unwrap().is_empty());

        fs::remove_dir_all(&dir).unwrap();
    }
}
