use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
use vela_hotkey::HotkeyBinding;

const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub onboarding_complete: bool,
    #[serde(default)]
    pub hotkey: HotkeyPreference,
    #[serde(default)]
    pub theme: ThemePreference,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            onboarding_complete: false,
            hotkey: HotkeyPreference::default(),
            theme: ThemePreference::default(),
        }
    }
}

impl AppSettings {
    fn hotkey_binding(&self) -> Result<HotkeyBinding, String> {
        if self.version != SETTINGS_VERSION {
            return Err(format!(
                "Unsupported settings version {} (expected {})",
                self.version, SETTINGS_VERSION
            ));
        }

        self.hotkey.to_binding()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyPreference {
    pub modifiers: Vec<String>,
    pub key: String,
}

impl Default for HotkeyPreference {
    fn default() -> Self {
        Self {
            modifiers: vec!["super".to_string()],
            key: "Space".to_string(),
        }
    }
}

impl HotkeyPreference {
    fn to_binding(&self) -> Result<HotkeyBinding, String> {
        if self.modifiers.is_empty() {
            return Err("Choose at least one modifier for the launcher hotkey".to_string());
        }

        let mut seen = HashSet::new();
        let mut modifier_codes = Vec::with_capacity(self.modifiers.len());
        for modifier in &self.modifiers {
            if !seen.insert(modifier.as_str()) {
                return Err(format!("Duplicate hotkey modifier: {modifier}"));
            }
            let codes = match modifier.as_str() {
                "super" => vec![125, 126],
                "ctrl" => vec![29, 97],
                "alt" => vec![56, 100],
                "shift" => vec![42, 54],
                _ => return Err(format!("Unsupported hotkey modifier: {modifier}")),
            };
            modifier_codes.push(codes);
        }

        let key_code =
            key_code(&self.key).ok_or_else(|| format!("Unsupported hotkey key: {}", self.key))?;

        Ok(HotkeyBinding {
            modifier_codes,
            key_code,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    Light,
    Dark,
    #[default]
    System,
}

pub struct SettingsStore {
    path: PathBuf,
    settings: RwLock<AppSettings>,
    hotkey_binding: Arc<RwLock<HotkeyBinding>>,
}

impl SettingsStore {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let settings = match fs::read(&path) {
            Ok(data) => serde_json::from_slice::<AppSettings>(&data)
                .map_err(|error| format!("Could not parse {}: {error}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AppSettings::default(),
            Err(error) => {
                return Err(format!("Could not read {}: {error}", path.display()));
            }
        };
        let hotkey_binding = settings.hotkey_binding()?;

        Ok(Self {
            path,
            settings: RwLock::new(settings),
            hotkey_binding: Arc::new(RwLock::new(hotkey_binding)),
        })
    }

    pub fn hotkey_binding(&self) -> Arc<RwLock<HotkeyBinding>> {
        Arc::clone(&self.hotkey_binding)
    }

    pub fn get(&self) -> Result<AppSettings, String> {
        self.settings
            .read()
            .map(|settings| settings.clone())
            .map_err(|_| "Settings lock was poisoned".to_string())
    }

    pub fn save(&self, settings: AppSettings) -> Result<(), String> {
        let hotkey_binding = settings.hotkey_binding()?;
        let data = serde_json::to_vec_pretty(&settings)
            .map_err(|error| format!("Could not serialize settings: {error}"))?;

        let mut current_settings = self
            .settings
            .write()
            .map_err(|_| "Settings lock was poisoned".to_string())?;
        let mut current_binding = self
            .hotkey_binding
            .write()
            .map_err(|_| "Hotkey settings lock was poisoned".to_string())?;

        write_atomic(&self.path, &data)?;
        *current_settings = settings;
        *current_binding = hotkey_binding;
        Ok(())
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Settings path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;

    let temporary_path = path.with_extension("tmp");
    fs::write(&temporary_path, data)
        .map_err(|error| format!("Could not write {}: {error}", temporary_path.display()))?;
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "Could not replace settings file {}: {error}",
            path.display()
        ));
    }
    Ok(())
}

fn key_code(key: &str) -> Option<u16> {
    if let Some(letter) = key.strip_prefix("Key") {
        return match letter {
            "A" => Some(30),
            "B" => Some(48),
            "C" => Some(46),
            "D" => Some(32),
            "E" => Some(18),
            "F" => Some(33),
            "G" => Some(34),
            "H" => Some(35),
            "I" => Some(23),
            "J" => Some(36),
            "K" => Some(37),
            "L" => Some(38),
            "M" => Some(50),
            "N" => Some(49),
            "O" => Some(24),
            "P" => Some(25),
            "Q" => Some(16),
            "R" => Some(19),
            "S" => Some(31),
            "T" => Some(20),
            "U" => Some(22),
            "V" => Some(47),
            "W" => Some(17),
            "X" => Some(45),
            "Y" => Some(21),
            "Z" => Some(44),
            _ => None,
        };
    }

    if let Some(digit) = key.strip_prefix("Digit") {
        return match digit {
            "0" => Some(11),
            "1" => Some(2),
            "2" => Some(3),
            "3" => Some(4),
            "4" => Some(5),
            "5" => Some(6),
            "6" => Some(7),
            "7" => Some(8),
            "8" => Some(9),
            "9" => Some(10),
            _ => None,
        };
    }

    match key {
        "Space" => Some(57),
        "Enter" => Some(28),
        "Escape" => Some(1),
        "Tab" => Some(15),
        "Backspace" => Some(14),
        "Delete" => Some(111),
        "ArrowUp" => Some(103),
        "ArrowDown" => Some(108),
        "ArrowLeft" => Some(105),
        "ArrowRight" => Some(106),
        "F1" => Some(59),
        "F2" => Some(60),
        "F3" => Some(61),
        "F4" => Some(62),
        "F5" => Some(63),
        "F6" => Some(64),
        "F7" => Some(65),
        "F8" => Some(66),
        "F9" => Some(67),
        "F10" => Some(68),
        "F11" => Some(87),
        "F12" => Some(88),
        _ => None,
    }
}

fn default_version() -> u32 {
    SETTINGS_VERSION
}

#[cfg(test)]
mod tests {
    use super::{AppSettings, HotkeyPreference, SettingsStore, ThemePreference};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    use vela_hotkey::HotkeyBinding;

    static NEXT_TEST_PATH: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "vela-settings-{}-{}",
            std::process::id(),
            NEXT_TEST_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn defaults_to_first_run_with_super_space_and_system_theme() {
        let settings = AppSettings::default();
        assert!(!settings.onboarding_complete);
        assert_eq!(settings.hotkey, HotkeyPreference::default());
        assert_eq!(settings.theme, ThemePreference::System);
    }

    #[test]
    fn validates_hotkey_modifiers_and_keys() {
        let path = test_path().join("settings.json");
        let store = SettingsStore::load(path.clone()).unwrap();

        let mut invalid_settings = store.get().unwrap();
        invalid_settings.hotkey.modifiers.clear();
        assert!(store.save(invalid_settings).is_err());

        let mut invalid_settings = store.get().unwrap();
        invalid_settings.hotkey.modifiers = vec!["ctrl".to_string(), "ctrl".to_string()];
        assert!(store.save(invalid_settings).is_err());

        let mut invalid_settings = store.get().unwrap();
        invalid_settings.hotkey.key = "Unsupported".to_string();
        assert!(store.save(invalid_settings).is_err());

        let mut valid_settings = store.get().unwrap();
        valid_settings.hotkey = HotkeyPreference {
            modifiers: vec!["ctrl".to_string(), "alt".to_string()],
            key: "KeyA".to_string(),
        };
        store.save(valid_settings.clone()).unwrap();
        assert_eq!(store.get().unwrap(), valid_settings);
        assert_eq!(
            *store.hotkey_binding().read().unwrap(),
            HotkeyBinding {
                modifier_codes: vec![vec![29, 97], vec![56, 100]],
                key_code: 30,
            }
        );
        assert_eq!(
            SettingsStore::load(path.clone()).unwrap().get().unwrap(),
            valid_settings
        );
        assert!(path.exists());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
