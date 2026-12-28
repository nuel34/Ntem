use crate::settings::ClipboardHistorySettings;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    hash::{Hash, Hasher},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const DAY_MILLIS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClipboardContent {
    Text {
        text: String,
    },
    Html {
        html: String,
        text: Option<String>,
    },
    Files {
        paths: Vec<PathBuf>,
    },
    Image {
        width: usize,
        height: usize,
        fingerprint: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: u64,
    pub content: ClipboardContent,
    pub copied_at: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardEntryData {
    id: u64,
    copied_at: u64,
    content: Option<ClipboardContent>,
    text: Option<String>,
}

impl<'de> Deserialize<'de> for ClipboardEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let data = ClipboardEntryData::deserialize(deserializer)?;
        let content = data
            .content
            .or_else(|| data.text.map(|text| ClipboardContent::Text { text }))
            .ok_or_else(|| serde::de::Error::missing_field("content"))?;
        Ok(Self {
            id: data.id,
            content,
            copied_at: data.copied_at,
        })
    }
}

pub struct ClipboardHistoryStore {
    path: PathBuf,
    entries: Mutex<Vec<ClipboardEntry>>,
}

impl ClipboardHistoryStore {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let entries = match fs::read(&path) {
            Ok(data) => {
                // Earlier versions let other users of the computer read this.
                make_private(&path);
                serde_json::from_slice(&data)
                    .map_err(|error| format!("Could not parse {}: {error}", path.display()))?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                return Err(format!("Could not read {}: {error}", path.display()));
            }
        };

        Ok(Self {
            path,
            entries: Mutex::new(entries),
        })
    }

    pub fn record_text(
        &self,
        text: String,
        settings: &ClipboardHistorySettings,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.record(ClipboardContent::Text { text }, None, settings)
    }

    pub fn record_html(
        &self,
        html: String,
        text: Option<String>,
        settings: &ClipboardHistorySettings,
    ) -> Result<(), String> {
        if html.trim().is_empty() {
            return Ok(());
        }
        self.record(ClipboardContent::Html { html, text }, None, settings)
    }

    pub fn record_files(
        &self,
        paths: Vec<PathBuf>,
        settings: &ClipboardHistorySettings,
    ) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        self.record(ClipboardContent::Files { paths }, None, settings)
    }

    pub fn record_image(
        &self,
        width: usize,
        height: usize,
        bytes: &[u8],
        settings: &ClipboardHistorySettings,
    ) -> Result<(), String> {
        let expected_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "Clipboard image dimensions are too large".to_string())?;
        if width == 0 || height == 0 || bytes.len() != expected_len {
            return Err("Clipboard image has invalid dimensions or pixel data".to_string());
        }

        let fingerprint = image_fingerprint(width, height, bytes);
        self.record(
            ClipboardContent::Image {
                width,
                height,
                fingerprint,
            },
            Some(bytes),
            settings,
        )
    }

    fn record(
        &self,
        content: ClipboardContent,
        image_bytes: Option<&[u8]>,
        settings: &ClipboardHistorySettings,
    ) -> Result<(), String> {
        if !settings.capture_enabled {
            return Ok(());
        }

        let now = now_millis();
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| "Clipboard history lock was poisoned".to_string())?;
        let previous_entries = entries.clone();
        prune_entries(&mut entries, settings, now);
        entries.retain(|entry| entry.content != content);
        let id = entries
            .iter()
            .map(|entry| entry.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(now);

        if let Some(bytes) = image_bytes {
            let image_path = self.image_path(id);
            if let Err(error) = write_atomic(&image_path, bytes) {
                *entries = previous_entries;
                return Err(error);
            }
        }

        entries.insert(
            0,
            ClipboardEntry {
                id,
                content,
                copied_at: now,
            },
        );
        enforce_limit(&mut entries, settings.max_items);
        if let Err(error) = self.persist(&entries) {
            if image_bytes.is_some() {
                let _ = fs::remove_file(self.image_path(id));
            }
            *entries = previous_entries;
            return Err(error);
        }
        self.remove_unreferenced_images(&previous_entries, &entries)
    }

    pub fn list(&self, settings: &ClipboardHistorySettings) -> Result<Vec<ClipboardEntry>, String> {
        let now = now_millis();
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| "Clipboard history lock was poisoned".to_string())?;
        let previous_entries = entries.clone();
        prune_entries(&mut entries, settings, now);
        enforce_limit(&mut entries, settings.max_items);
        if entries.len() != previous_entries.len() {
            if let Err(error) = self.persist(&entries) {
                *entries = previous_entries;
                return Err(error);
            }
            self.remove_unreferenced_images(&previous_entries, &entries)?;
        }
        Ok(entries.clone())
    }

    pub fn get(&self, id: u64) -> Result<ClipboardEntry, String> {
        self.entries
            .lock()
            .map_err(|_| "Clipboard history lock was poisoned".to_string())?
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| format!("Clipboard history item {id} no longer exists"))
    }

    pub fn image_data(&self, entry: &ClipboardEntry) -> Result<(usize, usize, Vec<u8>), String> {
        let ClipboardContent::Image { width, height, .. } = &entry.content else {
            return Err(format!(
                "Clipboard history item {} is not an image",
                entry.id
            ));
        };
        let path = self.image_path(entry.id);
        let bytes = fs::read(&path).map_err(|error| {
            format!("Could not read clipboard image {}: {error}", path.display())
        })?;
        let expected_len = width
            .checked_mul(*height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "Clipboard image dimensions are too large".to_string())?;
        if bytes.len() != expected_len {
            return Err(format!(
                "Clipboard image {} has invalid pixel data",
                entry.id
            ));
        }
        Ok((*width, *height, bytes))
    }

    pub fn remove(&self, id: u64) -> Result<(), String> {
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| "Clipboard history lock was poisoned".to_string())?;
        let previous_entries = entries.clone();
        entries.retain(|entry| entry.id != id);
        if let Err(error) = self.persist(&entries) {
            *entries = previous_entries;
            return Err(error);
        }
        self.remove_unreferenced_images(&previous_entries, &entries)
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| "Clipboard history lock was poisoned".to_string())?;
        let previous_entries = entries.clone();
        entries.clear();
        if let Err(error) = self.persist(&entries) {
            *entries = previous_entries;
            return Err(error);
        }
        self.remove_unreferenced_images(&previous_entries, &entries)
    }

    fn image_path(&self, id: u64) -> PathBuf {
        self.path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("clipboard-images")
            .join(format!("{id}.rgba"))
    }

    fn remove_unreferenced_images(
        &self,
        previous: &[ClipboardEntry],
        current: &[ClipboardEntry],
    ) -> Result<(), String> {
        let current_images = current
            .iter()
            .filter_map(|entry| {
                matches!(&entry.content, ClipboardContent::Image { .. }).then_some(entry.id)
            })
            .collect::<HashSet<_>>();
        for entry in previous {
            if matches!(&entry.content, ClipboardContent::Image { .. })
                && !current_images.contains(&entry.id)
            {
                let path = self.image_path(entry.id);
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "Could not remove clipboard image {}: {error}",
                            path.display()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn persist(&self, entries: &[ClipboardEntry]) -> Result<(), String> {
        let data = serde_json::to_vec(entries)
            .map_err(|error| format!("Could not serialize clipboard history: {error}"))?;
        write_atomic(&self.path, &data)
    }
}

fn image_fingerprint(width: usize, height: usize, bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn prune_entries(entries: &mut Vec<ClipboardEntry>, settings: &ClipboardHistorySettings, now: u64) {
    if let Some(days) = settings.retention_days {
        let retention = u64::from(days) * DAY_MILLIS;
        entries.retain(|entry| now.saturating_sub(entry.copied_at) < retention);
    }
}

fn enforce_limit(entries: &mut Vec<ClipboardEntry>, max_items: Option<usize>) {
    if let Some(max_items) = max_items {
        entries.truncate(max_items);
    }
}

fn make_private(path: &Path) {
    let images = path.with_file_name("clipboard-images");
    for (path, mode) in [(path, 0o600), (images.as_path(), 0o700)] {
        if path.exists() {
            if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
                tracing::warn!(%error, path = %path.display(), "Could not make this private");
            }
        }
    }
}

/// Writes a file that only this user can read.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Clipboard history path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;

    let temporary_path = path.with_extension("tmp");
    let write = || {
        // A leftover file would keep its old permissions.
        let _ = fs::remove_file(&temporary_path);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary_path)?
            .write_all(data)
    };
    write()
        .map_err(|error| format!("Could not write {}: {error}", temporary_path.display()))?;
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "Could not replace clipboard history file {}: {error}",
            path.display()
        ));
    }
    Ok(())
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::{ClipboardContent, ClipboardEntry, ClipboardHistoryStore, DAY_MILLIS};
    use crate::settings::ClipboardHistorySettings;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_TEST_PATH: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "ntem-clipboard-{}-{}",
            std::process::id(),
            NEXT_TEST_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn records_persists_deduplicates_and_clears_text() {
        let path = test_path().join("history.json");
        let store = ClipboardHistoryStore::load(path.clone()).unwrap();
        let settings = ClipboardHistorySettings::default();

        store.record_text("first".to_string(), &settings).unwrap();
        store.record_text("second".to_string(), &settings).unwrap();
        store.record_text("first".to_string(), &settings).unwrap();

        let entries = store.list(&settings).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].content,
            ClipboardContent::Text {
                text: "first".to_string()
            }
        );
        assert_eq!(
            ClipboardHistoryStore::load(path.clone())
                .unwrap()
                .list(&settings)
                .unwrap(),
            entries
        );

        store.clear().unwrap();
        assert!(store.list(&settings).unwrap().is_empty());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn reads_legacy_text_entries() {
        let path = test_path().join("history.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"[{"id":7,"text":"old entry","copiedAt":123}]"#).unwrap();

        let entry = ClipboardHistoryStore::load(path.clone())
            .unwrap()
            .get(7)
            .unwrap();
        assert_eq!(
            entry.content,
            ClipboardContent::Text {
                text: "old entry".to_string()
            }
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn persists_images_separately_and_reads_their_pixels() {
        let path = test_path().join("history.json");
        let store = ClipboardHistoryStore::load(path.clone()).unwrap();
        let settings = ClipboardHistorySettings::default();
        let pixels = [255, 0, 0, 255, 0, 255, 0, 255];

        store.record_image(2, 1, &pixels, &settings).unwrap();
        let entry = store.list(&settings).unwrap().remove(0);
        assert!(matches!(&entry.content, ClipboardContent::Image { .. }));
        assert_eq!(store.image_data(&entry).unwrap(), (2, 1, pixels.to_vec()));

        let reloaded = ClipboardHistoryStore::load(path.clone()).unwrap();
        assert_eq!(
            reloaded.image_data(&entry).unwrap(),
            (2, 1, pixels.to_vec())
        );
        store.clear().unwrap();
        assert!(!path
            .parent()
            .unwrap()
            .join("clipboard-images")
            .join(format!("{}.rgba", entry.id))
            .exists());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn records_html_and_file_lists() {
        let path = test_path().join("history.json");
        let store = ClipboardHistoryStore::load(path.clone()).unwrap();
        let settings = ClipboardHistorySettings::default();
        let file = PathBuf::from("/tmp/example.txt");

        store
            .record_html(
                "<b>Rich text</b>".to_string(),
                Some("Rich text".to_string()),
                &settings,
            )
            .unwrap();
        store.record_files(vec![file.clone()], &settings).unwrap();

        let entries = store.list(&settings).unwrap();
        assert!(matches!(
            &entries[0].content,
            ClipboardContent::Files { .. }
        ));
        assert!(matches!(&entries[1].content, ClipboardContent::Html { .. }));
        assert_eq!(
            entries[0].content,
            ClipboardContent::Files { paths: vec![file] }
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn enforces_retention_and_history_size_settings() {
        let now = 40 * DAY_MILLIS;
        let mut entries = vec![
            ClipboardEntry {
                id: 1,
                content: ClipboardContent::Text {
                    text: "old".to_string(),
                },
                copied_at: now - 2 * DAY_MILLIS,
            },
            ClipboardEntry {
                id: 2,
                content: ClipboardContent::Text {
                    text: "new".to_string(),
                },
                copied_at: now,
            },
        ];
        let settings = ClipboardHistorySettings {
            capture_enabled: true,
            retention_days: Some(1),
            max_items: Some(1),
        };

        super::prune_entries(&mut entries, &settings, now);
        super::enforce_limit(&mut entries, settings.max_items);

        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].content,
            ClipboardContent::Text {
                text: "new".to_string()
            }
        );
    }

    #[test]
    fn does_not_record_when_capture_is_paused() {
        let path = test_path().join("history.json");
        let store = ClipboardHistoryStore::load(path.clone()).unwrap();
        let settings = ClipboardHistorySettings {
            capture_enabled: false,
            ..ClipboardHistorySettings::default()
        };

        store.record_text("private".to_string(), &settings).unwrap();
        assert!(store
            .list(&ClipboardHistorySettings::default())
            .unwrap()
            .is_empty());
        assert!(!path.exists());
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn removes_one_item_and_keeps_the_file_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("ntem-private-{}", std::process::id()));
        let path = folder.join("history.json");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "[]").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;

        let store = ClipboardHistoryStore::load(path.clone()).unwrap();
        assert_eq!(mode(), 0o600);
        let settings = ClipboardHistorySettings::default();
        store.record_text("one".into(), &settings).unwrap();
        store.record_text("two".into(), &settings).unwrap();
        assert_eq!(mode(), 0o600);

        let id = store.list(&settings).unwrap()[0].id;
        store.remove(id).unwrap();
        let left = ClipboardHistoryStore::load(path.clone()).unwrap();
        let left = left.list(&settings).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].content, ClipboardContent::Text { text: "one".into() });
        fs::remove_dir_all(folder).unwrap();
    }
}
