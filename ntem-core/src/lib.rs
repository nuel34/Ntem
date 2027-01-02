//! ntem-core: launcher engine, app indexing, file search, and command palette logic.

pub mod about;
pub mod app_index;
pub mod calculator;
pub mod command_palette;
pub mod currencies;
pub mod desktop_exec;
pub mod emoji;
pub mod exchange_rates;
pub mod units;
pub mod extension_list;
pub mod extensions;
pub mod file_search;
pub mod new_version;
pub mod packages;
pub mod private_file;
pub mod rank;
pub mod scripts;
pub mod snippets;
pub mod system_control;
pub mod terminal;
pub mod usage;
pub mod updates;
pub mod web_search;

/// A single result item shown in the launcher.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ResultItem {
    /// Display title shown in the UI.
    pub title: String,
    /// Optional subtitle / path / description.
    pub subtitle: Option<String>,
    /// What kind of result this is.
    pub kind: ResultKind,
}

/// What choosing a package does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageTask {
    Install,
    InstallAur,
    InstallOmarchy,
    Remove,
    /// Everything there is.
    Update,
    /// Only the packages named, with spaces between them.
    UpdateSome,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppAction {
    pub name: String,
    pub exec: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ResultKind {
    Application {
        exec: String,
        icon: Option<String>,
        /// Whether the app has to run inside a terminal emulator.
        terminal: bool,
        /// Other words that find the app, such as "browser".
        #[serde(default)]
        keywords: Vec<String>,
        /// The name of its desktop file, such as "org.gnome.Papers".
        #[serde(default)]
        id: String,
        /// Other ways to open it, such as a private window.
        #[serde(default)]
        actions: Vec<AppAction>,
        /// What its windows are called, where the desktop file says so.
        #[serde(default)]
        window_class: Option<String>,
    },
    File {
        path: std::path::PathBuf,
        #[serde(default)]
        folder: bool,
    },
    Command { id: String },
    Emoji { text: String },
    /// Something about this computer, to copy.
    Detail { text: String },
    Window { id: String, icon: Option<String> },
    /// A network called `title`; `id` is set for saved ones.
    Wifi { id: Option<String>, state: WifiState },
    Bluetooth { path: String, connected: bool },
    /// Turns "wifi" or "bluetooth" on or off.
    Switch { device: String, on: bool },
    Calculation {
        /// What was asked, written neatly.
        expression: String,
        value: f64,
        /// What is written under the question and under the answer.
        names: [String; 2],
    },
    SystemControl { action: SystemControlAction },
    ClipboardHistory { id: u64 },
    Web { url: String },
    Package {
        /// The package, or what follows `omarchy install`.
        name: String,
        task: PackageTask,
        /// Where it comes from, such as "Debian".
        source: String,
    },
    Extension {
        id: String,
        action: extensions::ExtensionAction,
    },
    Snippet { id: u64, keyword: String, content: String },
    Script {
        id: String,
        mode: scripts::Mode,
        /// An emoji, or the full path of a picture.
        icon: Option<String>,
        /// Whether to ask before it runs.
        confirm: bool,
        arguments: Vec<scripts::Argument>,
    },
    /// Something that plays music or video, and what it plays.
    Player { id: String, name: String, state: PlayerState },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum WifiState {
    Connected,
    Saved,
    Open,
    /// Needs a password.
    Secured,
    /// Needs an account, as at a university or office.
    Enterprise,
}

/// In the order in which they are listed.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum PlayerState {
    Playing,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SystemControl {
    Brightness,
    Volume,
}

impl SystemControl {
    pub fn label(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::Volume => "volume",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SystemControlAction {
    pub control: SystemControl,
    pub percentage: u8,
}
