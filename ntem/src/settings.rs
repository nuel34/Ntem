use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
use ntem_core::web_search::{self, WebShortcut};
use ntem_hotkey::HotkeyBinding;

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
    #[serde(default)]
    pub clipboard_history: ClipboardHistorySettings,
    #[serde(default = "default_search_files")]
    pub search_files: bool,
    /// Paste copied items, emoji and snippets at once, not only copy them.
    #[serde(default = "default_paste_directly")]
    pub paste_directly: bool,
    /// Ask GitHub once a day whether a newer Ntem is out.
    #[serde(default = "default_tell_new_versions")]
    pub tell_new_versions: bool,
    #[serde(default)]
    pub layout: Layout,
    #[serde(default = "web_search::default_shortcuts")]
    pub web_shortcuts: Vec<WebShortcut>,
    /// The commands of apps that always come first, in order.
    #[serde(default)]
    pub pinned_apps: Vec<String>,
    /// Keys that open an app or a command from anywhere.
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
    /// Holding Caps Lock is Ctrl, Alt, Shift and Super at once.
    #[serde(default)]
    pub hyper_key: bool,
    /// What a quick press of the Hyper key does.
    #[serde(default)]
    pub hyper_tap: HyperTap,
    /// Short names for apps and commands, by their ID.
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// The IDs of apps and commands that are left out of the results.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// The folder names of extensions that are turned off.
    #[serde(default)]
    pub extensions_off: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HyperTap {
    /// Turns capitals on or off, as Caps Lock always did.
    #[default]
    Capitals,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub keys: HotkeyPreference,
    /// The ID of an app or a command.
    pub item: String,
    /// What to call it, also once the app is gone.
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// A slim bar that grows once there is something to show.
    #[default]
    Compact,
    /// Always the full window.
    Normal,
}

fn default_paste_directly() -> bool {
    true
}

fn default_tell_new_versions() -> bool {
    true
}

fn default_search_files() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            onboarding_complete: false,
            hotkey: HotkeyPreference::default(),
            theme: ThemePreference::default(),
            clipboard_history: ClipboardHistorySettings::default(),
            search_files: default_search_files(),
            paste_directly: default_paste_directly(),
            tell_new_versions: default_tell_new_versions(),
            layout: Layout::default(),
            web_shortcuts: web_search::default_shortcuts(),
            pinned_apps: Vec::new(),
            shortcuts: Vec::new(),
            hyper_key: false,
            hyper_tap: HyperTap::default(),
            aliases: BTreeMap::new(),
            hidden: Vec::new(),
            extensions_off: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHistorySettings {
    #[serde(default = "default_capture_enabled")]
    pub capture_enabled: bool,
    #[serde(default = "default_retention_days")]
    pub retention_days: Option<u32>,
    #[serde(default = "default_max_items")]
    pub max_items: Option<usize>,
}

impl Default for ClipboardHistorySettings {
    fn default() -> Self {
        Self {
            capture_enabled: true,
            retention_days: Some(7),
            max_items: Some(500),
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != SETTINGS_VERSION {
            return Err(format!(
                "Unsupported settings version {} (expected {})",
                self.version, SETTINGS_VERSION
            ));
        }

        self.hotkey.to_binding()?;
        web_search::validate(&self.web_shortcuts)?;
        self.validate_shortcuts()?;
        self.validate_aliases()?;
        if self.hidden.iter().any(|id| id == "ntem.settings") {
            return Err("Settings can't be hidden, or you could not get back to them".to_string());
        }
        self.clipboard_history.validate()
    }

    fn validate_aliases(&self) -> Result<(), String> {
        let mut seen = HashSet::new();
        for alias in self.aliases.values() {
            if alias.is_empty() || alias.chars().count() > 30 || alias.trim() != alias {
                return Err("An alias has 1 to 30 letters, with no space around it".to_string());
            }
            if alias.chars().any(char::is_control) || alias.to_lowercase() != *alias {
                return Err("An alias has small letters only".to_string());
            }
            let first = alias.split(' ').next().unwrap_or_default();
            if web_search::RESERVED_KEYWORDS.contains(&first) {
                return Err(format!("Ntem already uses “{first}” for something else"));
            }
            if !seen.insert(alias) {
                return Err(format!("Something else already has the alias “{alias}”"));
            }
        }
        Ok(())
    }

    fn validate_shortcuts(&self) -> Result<(), String> {
        for (index, shortcut) in self.shortcuts.iter().enumerate() {
            let keys = &shortcut.keys;
            keys.to_binding()?;
            if keys.modifiers == ["shift"] && !keys.is_function_key() {
                return Err("Hold Super, Ctrl or Alt as well, or Shift would stop typing that key".to_string());
            }
            if keys.is_same(&self.hotkey) {
                return Err(format!("{} already shows Ntem", keys.label()));
            }
            if let Some(other) = self.shortcuts[..index].iter().find(|other| other.keys.is_same(keys)) {
                return Err(format!("{} already opens “{}”", keys.label(), other.name));
            }
            if shortcut.item.is_empty() || shortcut.item.len() > 512 || shortcut.item.contains('\0') {
                return Err("That can't have a shortcut".to_string());
            }
        }
        Ok(())
    }
}

impl ClipboardHistorySettings {
    fn validate(&self) -> Result<(), String> {
        if !matches!(self.retention_days, Some(1 | 7 | 30) | None) {
            return Err("Clipboard retention must be 1, 7, or 30 days, or forever".to_string());
        }
        if !matches!(self.max_items, Some(100 | 500 | 1000) | None) {
            return Err(
                "Clipboard history size must be 100, 500, or 1000 items, or unlimited".to_string(),
            );
        }
        Ok(())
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
    pub fn key_code(&self) -> Option<u16> {
        key_code(&self.key)
    }

    fn is_function_key(&self) -> bool {
        self.key_code().is_some_and(|code| matches!(code, 59..=68 | 87 | 88))
    }

    /// The order in which the modifiers were given does not matter.
    fn is_same(&self, other: &Self) -> bool {
        self.key == other.key
            && self.modifiers.len() == other.modifiers.len()
            && self.modifiers.iter().all(|one| other.modifiers.contains(one))
    }

    /// The key as desktops call it on a US keyboard, such as `B` or `Return`.
    pub fn key_name(&self) -> &str {
        match self.key.as_str() {
            "Enter" => "Return",
            key => key
                .strip_prefix("Key")
                .or_else(|| key.strip_prefix("Digit"))
                .or_else(|| key.strip_prefix("Arrow"))
                .unwrap_or(key),
        }
    }

    /// For people, such as `Super + Alt + B`.
    pub fn label(&self) -> String {
        if self.modifiers.len() == 4 {
            return format!("Hyper + {}", self.key_name());
        }
        let mut parts: Vec<String> = self
            .modifiers
            .iter()
            .map(|one| one[..1].to_uppercase() + &one[1..])
            .collect();
        parts.push(self.key_name().to_string());
        parts.join(" + ")
    }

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
        settings.validate()?;
        let hotkey_binding = settings.hotkey.to_binding()?;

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
        settings.validate()?;
        let hotkey_binding = settings.hotkey.to_binding()?;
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
        drop(current_binding);
        ntem_hotkey::binding_changed();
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

fn default_capture_enabled() -> bool {
    true
}

fn default_retention_days() -> Option<u32> {
    Some(7)
}

fn default_max_items() -> Option<usize> {
    Some(500)
}
#[cfg(test)]
mod tests {
    use super::{
        AppSettings, ClipboardHistorySettings, HotkeyPreference, SettingsStore, ThemePreference,
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    use ntem_hotkey::HotkeyBinding;

    static NEXT_TEST_PATH: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "ntem-settings-{}-{}",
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
        assert_eq!(
            settings.clipboard_history,
            ClipboardHistorySettings::default()
        );
    }

    #[test]
    fn loads_existing_settings_without_clipboard_preferences() {
        let path = test_path().join("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"version":1,"onboardingComplete":true,"hotkey":{"modifiers":["super"],"key":"Space"},"theme":"system"}"#,
        )
        .unwrap();

        let settings = SettingsStore::load(path.clone()).unwrap().get().unwrap();
        assert_eq!(
            settings.clipboard_history,
            ClipboardHistorySettings::default()
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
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

        let mut invalid_settings = store.get().unwrap();
        invalid_settings.clipboard_history.retention_days = Some(2);
        assert!(store.save(invalid_settings).is_err());

        let mut invalid_settings = store.get().unwrap();
        invalid_settings.clipboard_history.max_items = Some(0);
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

    #[test]
    fn refuses_shortcuts_that_clash_or_stop_typing() {
        let shortcut = |modifiers: &[&str], key: &str| super::Shortcut {
            keys: HotkeyPreference {
                modifiers: modifiers.iter().map(ToString::to_string).collect(),
                key: key.to_string(),
            },
            item: "ntem.files".to_string(),
            name: "Find files".to_string(),
        };
        let check = |shortcuts| {
            AppSettings { shortcuts, ..AppSettings::default() }
                .validate()
                .map_err(|error| error.to_lowercase())
        };
        check(vec![shortcut(&["super"], "KeyB"), shortcut(&["super", "alt"], "KeyB")]).unwrap();
        check(vec![shortcut(&["shift"], "F5")]).unwrap();
        assert!(check(vec![shortcut(&["shift"], "KeyA")]).unwrap_err().contains("typing"));
        assert!(check(vec![shortcut(&[], "KeyA")]).is_err());
        assert!(check(vec![shortcut(&["super"], "Space")]).unwrap_err().contains("shows ntem"));
        let twice = vec![shortcut(&["ctrl", "alt"], "KeyB"), shortcut(&["alt", "ctrl"], "KeyB")];
        assert_eq!(check(twice).unwrap_err(), "alt + ctrl + b already opens “find files”");
    }

    #[test]
    fn aliases_are_plain_and_belong_to_one_thing() {
        let with = |aliases: &[(&str, &str)]| {
            let mut settings = AppSettings::default();
            for (item, alias) in aliases {
                settings.aliases.insert(item.to_string(), alias.to_string());
            }
            settings.validate()
        };
        assert!(with(&[("kitty", "te"), ("ntem.files", "my files")]).is_ok());
        assert!(with(&[("kitty", "te"), ("foot", "te")]).is_err());
        for wrong in ["", " te", "TE", "a\nb", "clipboard", "file x", &"a".repeat(31)] {
            assert!(with(&[("kitty", wrong)]).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_way_to_settings_stays() {
        let hidden = |id: &str| AppSettings { hidden: vec![id.to_string()], ..AppSettings::default() };
        assert!(hidden("ntem.emoji").validate().is_ok());
        assert!(hidden("ntem.settings").validate().is_err());
    }
}
