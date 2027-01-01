//! Remembers what was opened from the launcher, on this computer only.

use crate::ResultKind;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::RwLock,
    time::{SystemTime, UNIX_EPOCH},
};

/// After this long without use, an item counts half as much.
const HALF_LIFE_SECONDS: f64 = 14.0 * 24.0 * 3600.0;
const FORGET_BELOW: f64 = 0.05;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Usage {
    score: f64,
    last_used: u64,
}

impl Usage {
    fn at(self, now: u64) -> f64 {
        let age = now.saturating_sub(self.last_used) as f64;
        self.score * 0.5_f64.powf(age / HALF_LIFE_SECONDS)
    }
}

pub struct UsageStore {
    path: PathBuf,
    entries: RwLock<HashMap<String, Usage>>,
}

impl UsageStore {
    /// An unreadable file only costs the ranking, so it starts empty.
    pub fn load(path: PathBuf) -> Self {
        let entries = fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            path,
            entries: RwLock::new(entries),
        }
    }

    pub fn score(&self, kind: &ResultKind) -> f64 {
        let Some(key) = key(kind) else { return 0.0 };
        self.entries
            .read()
            .ok()
            .and_then(|entries| entries.get(&key).map(|usage| usage.at(now())))
            .unwrap_or(0.0)
    }

    /// The files opened from Ntem that still exist, most used first.
    pub fn files(&self) -> Vec<PathBuf> {
        self.used("file:")
            .into_iter()
            .map(PathBuf::from)
            .filter(|path| path.exists())
            .collect()
    }

    pub fn emoji(&self) -> Vec<String> {
        self.used("emoji:")
    }

    fn used(&self, prefix: &str) -> Vec<String> {
        let Ok(entries) = self.entries.read() else {
            return Vec::new();
        };
        let now = now();
        let mut used: Vec<_> = entries
            .iter()
            .filter_map(|(key, usage)| Some((usage.at(now), key.strip_prefix(prefix)?)))
            .collect();
        used.sort_by(|left, right| right.0.total_cmp(&left.0));
        used.into_iter().map(|(_, key)| key.to_string()).collect()
    }

    pub fn record(&self, kind: &ResultKind) -> Result<(), String> {
        match key(kind) {
            Some(key) => self.record_at(key, now()),
            None => Ok(()),
        }
    }

    fn record_at(&self, key: String, now: u64) -> Result<(), String> {
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "Usage lock was poisoned".to_string())?;
        let score = entries.get(&key).map_or(0.0, |usage| usage.at(now)) + 1.0;
        entries.insert(key, Usage { score, last_used: now });
        entries.retain(|_, usage| usage.at(now) >= FORGET_BELOW);
        self.write(&entries)
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "Usage lock was poisoned".to_string())?;
        entries.clear();
        self.write(&entries)
    }

    fn write(&self, entries: &HashMap<String, Usage>) -> Result<(), String> {
        let save = || -> std::io::Result<()> {
            if let Some(parent) = self.path.parent() {
                fs::create_dir_all(parent)?;
            }
            let temporary = self.path.with_extension("json.tmp");
            fs::write(&temporary, serde_json::to_vec(entries)?)?;
            fs::rename(&temporary, &self.path)
        };
        save().map_err(|error| format!("Could not save recent items: {error}"))
    }
}

fn key(kind: &ResultKind) -> Option<String> {
    match kind {
        ResultKind::Application { exec, .. } => Some(format!("app:{exec}")),
        ResultKind::Command { id } => Some(format!("command:{id}")),
        ResultKind::Script { id, .. } => Some(id.clone()),
        ResultKind::File { path, .. } => Some(format!("file:{}", path.display())),
        ResultKind::Emoji { text } => Some(format!("emoji:{text}")),
        _ => None,
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    #[test]
    fn use_fades_and_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("ntem-usage-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let store = UsageStore::load(path.clone());
        let start = now();
        store.record_at("app:a".into(), start - 14 * DAY).unwrap();
        store.record_at("app:b".into(), start - 400 * DAY).unwrap();
        store.record_at("app:c".into(), start).unwrap();

        let store = UsageStore::load(path.clone());
        let score = |exec: &str| {
            store.score(&ResultKind::Application {
                exec: exec.into(),
                icon: None,
                terminal: false,
                keywords: Vec::new(),
                id: String::new(),
                actions: Vec::new(),
                window_class: None,
            })
        };
        assert!((score("a") - 0.5).abs() < 0.01);
        assert_eq!(score("b"), 0.0);
        assert!((score("c") - 1.0).abs() < 0.01);

        store.clear().unwrap();
        assert_eq!(UsageStore::load(path.clone()).entries.read().unwrap().len(), 0);
        let _ = fs::remove_file(path);
    }
}
