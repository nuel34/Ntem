//! Fits Vela into the desktop: app icons, theme colours, and starting at login.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs,
    path::{Path, PathBuf},
};

const AUTOSTART_FILE: &str = "com.vela.launcher.desktop";
const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
/// Sharp at the size Vela draws, without loading needlessly large pictures.
const ICON_SIZES: [&str; 13] = [
    "scalable", "64x64", "64", "72x72", "96x96", "128x128", "128", "256x256", "48x48", "48",
    "512x512", "32x32", "32",
];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn xdg_dir(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    std::iter::once(xdg_dir("XDG_DATA_HOME", ".local/share"))
        .chain(system.split(':').map(PathBuf::from))
        .collect()
}

/// Finds an icon by the name or path given in a desktop entry.
fn find_icon(name: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|path| path.is_file());
    }
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let base = [".png", ".svg", ".xpm"]
        .iter()
        .find_map(|extension| name.strip_suffix(extension))
        .unwrap_or(name);
    for dir in data_dirs {
        for theme in ["hicolor", "Adwaita"] {
            for size in ICON_SIZES {
                for extension in ["svg", "png"] {
                    let path = dir
                        .join("icons")
                        .join(theme)
                        .join(size)
                        .join(format!("apps/{base}.{extension}"));
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
    }
    data_dirs
        .iter()
        .flat_map(|dir| ["svg", "png"].map(|ext| dir.join(format!("pixmaps/{base}.{ext}"))))
        .find(|path| path.is_file())
}

/// An app's icon as a `data:` address, or nothing if there is none to show.
#[tauri::command(async)]
pub fn app_icon(name: String) -> Option<String> {
    let path = find_icon(&name, &data_dirs())?;
    let kind = match path.extension()?.to_str()? {
        "svg" => "svg+xml",
        "png" => "png",
        _ => return None,
    };
    if fs::metadata(&path).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    let data = STANDARD.encode(fs::read(path).ok()?);
    Some(format!("data:image/{kind};base64,{data}"))
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Palette {
    background: String,
    foreground: String,
    accent: String,
    dark: bool,
}

/// The colours of the current Omarchy theme. Other desktops have none, and
/// Vela then follows their light or dark preference.
#[tauri::command(async)]
pub fn desktop_palette() -> Option<Palette> {
    let theme = xdg_dir("XDG_STATE_HOME", ".local/state").join("omarchy/current/theme/colors.toml");
    parse_palette(&fs::read_to_string(theme).ok()?)
}

fn parse_palette(text: &str) -> Option<Palette> {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim().trim_matches('"').to_string())
        })
    };
    let colour = |key: &str| {
        value(key).filter(|value| {
            value.len() == 7
                && value.starts_with('#')
                && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    };
    let background = colour("background")?;
    let channel = |at: usize| u32::from_str_radix(&background[at..at + 2], 16).unwrap_or(0);
    let brightness = (channel(1) * 299 + channel(3) * 587 + channel(5) * 114) / 1000;
    Some(Palette {
        foreground: colour("foreground")?,
        accent: colour("accent")?,
        dark: brightness < 128,
        background,
    })
}

fn autostart_path() -> PathBuf {
    xdg_dir("XDG_CONFIG_HOME", ".config")
        .join("autostart")
        .join(AUTOSTART_FILE)
}

#[tauri::command]
pub fn get_autostart() -> bool {
    autostart_path().is_file()
}

#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    write_autostart(&autostart_path(), &program, enabled)
        .map_err(|error| format!("Could not change what starts at login: {error}"))
}

fn write_autostart(path: &Path, program: &Path, enabled: bool) -> std::io::Result<()> {
    if !enabled {
        return match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        path,
        format!(
            "[Desktop Entry]\nType=Application\nName=Vela\nComment=Start the Vela launcher in the background\nExec=\"{}\" --background\nTerminal=false\n",
            program.display()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_theme_and_rejects_anything_that_is_not_a_colour() {
        let theme = "mode = \"dark\"\naccent = \"#e68e0d\"\nbackground = \"#121212\"\nforeground = \"#bebebe\"\n";
        assert_eq!(
            parse_palette(theme),
            Some(Palette {
                background: "#121212".into(),
                foreground: "#bebebe".into(),
                accent: "#e68e0d".into(),
                dark: true,
            })
        );
        assert!(!parse_palette(&theme.replace("#121212", "#fafafa")).unwrap().dark);
        assert_eq!(parse_palette(&theme.replace("#e68e0d", "red;}")), None);
        assert_eq!(parse_palette(""), None);
    }

    #[test]
    fn finds_icons_and_turns_autostart_on_and_off() {
        let root = std::env::temp_dir().join(format!("vela-desktop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let icon = root.join("icons/hicolor/48x48/apps/org.example.App.png");
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, "x").unwrap();
        let dirs = [root.clone()];
        assert_eq!(find_icon("org.example.App", &dirs), Some(icon.clone()));
        assert_eq!(find_icon(icon.to_str().unwrap(), &dirs), Some(icon));
        assert_eq!(find_icon("../../secret", &dirs), None);
        assert_eq!(find_icon("missing", &dirs), None);

        let entry = root.join("autostart/vela.desktop");
        write_autostart(&entry, Path::new("/opt/my apps/vela"), true).unwrap();
        let text = fs::read_to_string(&entry).unwrap();
        assert!(text.contains("Exec=\"/opt/my apps/vela\" --background"));
        write_autostart(&entry, Path::new("/x"), false).unwrap();
        write_autostart(&entry, Path::new("/x"), false).unwrap();
        assert!(!entry.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
