//! Finds, installs and removes software with the system's own package manager:
//! pacman, apt, dnf, zypper, apk or xbps. On Arch it also knows the AUR, and on Omarchy its
//! installers. Searching uses the lists already on the computer.
//!
//! This works out what to run. As nobody is there to answer questions, it also
//! tells beforehand what else would change.

use crate::{terminal, updates, web_search, PackageTask, ResultItem, ResultKind};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    time::SystemTime,
};

/// Programs that install from the AUR, which pacman itself does not.
/// Only where the system keeps them, as they get rights.
const AUR_HELPERS: [&str; 4] =
    ["/usr/bin/yay", "/usr/bin/paru", "/usr/local/bin/yay", "/usr/local/bin/paru"];
pub(crate) const UNKNOWN: &str = "Ntem does not know this system's package manager";
const AUR: &str = "https://aur.archlinux.org";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manager {
    Pacman,
    Apt,
    Dnf,
    /// `rolling` as in Tumbleweed, where the packages belong together.
    Zypper { rolling: bool },
    Apk,
    Xbps,
}

impl Manager {
    pub(crate) fn here() -> Option<Self> {
        static HERE: OnceLock<Option<Manager>> = OnceLock::new();
        *HERE.get_or_init(|| {
            // There, nothing can change the running system.
            let fixed = ["/run/ostree-booted", "/usr/sbin/transactional-update"];
            if fixed.iter().any(|path| Path::new(path).exists()) {
                return None;
            }
            let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            Self::of_system(&release).filter(|manager| {
                manager.programs().iter().all(|program| terminal::is_installed(program))
            })
        })
    }

    /// Goes by the system's name, as a program called "pacman" can be a game.
    fn of_system(release: &str) -> Option<Self> {
        let names = [field(release, "ID"), field(release, "ID_LIKE")].join(" ");
        names.split_whitespace().find_map(|name| match name {
            "arch" => Some(Self::Pacman),
            "debian" | "ubuntu" => Some(Self::Apt),
            "fedora" | "rhel" | "centos" => Some(Self::Dnf),
            "opensuse-tumbleweed" | "opensuse-slowroll" => Some(Self::Zypper { rolling: true }),
            "opensuse" | "suse" | "opensuse-leap" => Some(Self::Zypper { rolling: false }),
            "alpine" => Some(Self::Apk),
            "void" => Some(Self::Xbps),
            _ => None,
        })
    }

    fn programs(self) -> &'static [&'static str] {
        match self {
            Self::Pacman => &["pacman"],
            Self::Apt => &["apt", "apt-cache", "apt-mark", "dpkg-query"],
            Self::Dnf => &["dnf", "rpm"],
            Self::Zypper { .. } => &["zypper", "rpm"],
            Self::Apk => &["apk"],
            Self::Xbps => &["xbps-query", "xbps-install", "xbps-remove"],
        }
    }

    /// Files that change when packages or the lists of them do.
    fn traces(self) -> Vec<PathBuf> {
        let folders: &[&str] = match self {
            Self::Pacman => &["/var/lib/pacman/local", "/var/lib/pacman/sync"],
            Self::Apt => &["/var/lib/dpkg/status", "/var/lib/apt/lists"],
            Self::Dnf => &["/usr/lib/sysimage/rpm", "/var/lib/rpm", DNF_CACHE],
            Self::Zypper { .. } => &["/usr/lib/sysimage/rpm", "/var/lib/rpm", ZYPPER_LISTS],
            Self::Apk => &["/lib/apk/db", "/usr/lib/apk/db", APK_LISTS],
            Self::Xbps => &["/var/db/xbps"],
        };
        let mut traces: Vec<_> = folders.iter().map(PathBuf::from).collect();
        // The first of these holds a folder for every package.
        for folder in folders.iter().filter(|folder| **folder != "/var/lib/pacman/local") {
            let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
            traces.extend(inside.map(|entry| entry.path()));
        }
        // Reading the list of rpm changes this one.
        traces.retain(|path| !path.to_string_lossy().ends_with("-shm"));
        traces.sort();
        traces
    }

    fn packages(self) -> Result<Vec<Package>, String> {
        let system = &*system_name();
        Ok(match self {
            Self::Pacman => merge(
                read_pacman(&output("pacman", &["--color", "never", "-Ss"])?),
                read_pacman(&output("pacman", &["--color", "never", "-Qs"])?),
                &output("pacman", &["-Qqe"])?,
            ),
            Self::Apt => merge(
                read_apt(&output("apt-cache", &["search", "."])?, system),
                read_dpkg(&output("dpkg-query", &["-W", "-f", DPKG_FORMAT])?),
                &output("apt-mark", &["showmanual"])?,
            ),
            Self::Dnf => {
                // Else dnf 5 first copies this whole folder for each user.
                let shared = Path::new(DNF_CACHE).is_dir();
                let cache = if shared { DNF_CACHE_OPTION } else { "-q" };
                let query = ["-q", "-C", cache, "repoquery", "--qf"];
                let offered = [&query[..], &[DNF_FORMAT, "--latest-limit=1"]].concat();
                let chosen = [&query[..], &["%{name}\n", "--userinstalled"]].concat();
                merge(
                    read_tabs(&output("dnf", &offered)?, system),
                    read_tabs(&output("rpm", &["-qa", "--qf", RPM_FORMAT])?, ""),
                    &output("dnf", &chosen)?,
                )
            }
            Self::Zypper { .. } => {
                let search = ["--no-refresh", "-q", "-x", "search", "-t", "package"];
                let offered = output("zypper", &search)?;
                let offered = read_zypper(&offered);
                let installed = output("rpm", &["-qa", "--qf", RPM_FORMAT])?;
                let installed = read_tabs(&installed, "");
                // Only what came along with something else is written down.
                let along = std::fs::read_to_string("/var/lib/zypp/AutoInstalled");
                let along = along.unwrap_or_default();
                let along: HashSet<_> = along.lines().collect();
                let chosen: Vec<_> = installed
                    .iter()
                    .map(|listed| listed.name)
                    .filter(|name| !along.contains(name))
                    .collect();
                let chosen = chosen.join("\n");
                let offered = offered
                    .iter()
                    .map(|(name, about)| Listed { name, about, source: system })
                    .collect();
                merge(offered, installed, &chosen)
            }
            Self::Apk => {
                let world = std::fs::read_to_string("/etc/apk/world").unwrap_or_default();
                // "name=1.0" or "name@repository" asks for a certain one.
                let world: Vec<_> = world
                    .split_whitespace()
                    .filter_map(|name| name.split(['=', '<', '>', '~', '@']).next())
                    .collect();
                merge(
                    read_apk(&output("apk", &["search", "-v"])?, system),
                    read_apk(&output("apk", &["info", "-v"])?, ""),
                    &world.join("\n"),
                )
            }
            Self::Xbps => {
                let chosen = output("xbps-query", &["-m"])?;
                let chosen: Vec<_> = chosen.lines().filter_map(name_in_xbps).collect();
                merge(
                    read_xbps(&output("xbps-query", &["-Rs", ""])?, system),
                    read_xbps(&output("xbps-query", &["-l"])?, ""),
                    &chosen.join("\n"),
                )
            }
        })
    }
}

const DPKG_FORMAT: &str = "${db:Status-Abbrev}\t${Package}\t${binary:Summary}\n";
const RPM_FORMAT: &str = "%{NAME}\t%{SUMMARY}\n";
const DNF_FORMAT: &str = "%{name}\t%{summary}\n";

pub(crate) const ZYPPER_LISTS: &str = "/var/cache/zypp/raw";
pub(crate) const APK_LISTS: &str = "/var/cache/apk";
pub(crate) const DNF_CACHE: &str = "/var/cache/libdnf5";
pub(crate) const DNF_CACHE_OPTION: &str = "--setopt=cachedir=/var/cache/libdnf5";

/// "Debian GNU/Linux" and "Fedora Linux" are shown by their first word.
pub(crate) fn system_name() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = field(&release, "NAME");
    name.split_whitespace().next().unwrap_or_default().to_string()
}

pub(crate) fn user_id() -> u32 {
    use std::os::unix::fs::MetadataExt;
    Path::new("/proc/self").metadata().map_or(0, |data| data.uid())
}

/// A value from `/etc/os-release`.
fn field(release: &str, name: &str) -> String {
    let value = release.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
    value.unwrap_or_default().trim_matches(['"', '\'']).to_string()
}

#[derive(Debug, Clone, PartialEq)]
struct Package {
    name: String,
    about: String,
    /// Where it comes from, as shown.
    source: String,
    installed: bool,
    /// Installed because someone asked for it, not because another needs it.
    chosen: bool,
}

/// One of Omarchy's installers, which also set the app up.
#[derive(Debug, Clone, PartialEq)]
struct Installer {
    title: String,
    about: String,
    /// What follows `omarchy install`.
    arguments: String,
}

#[derive(Default)]
pub struct Catalogue {
    packages: Vec<Package>,
    installers: Vec<Installer>,
    changed: Vec<Option<SystemTime>>,
}

pub fn supported() -> bool {
    Manager::here().is_some()
}

pub fn aur_helper() -> Option<&'static str> {
    if Manager::here() != Some(Manager::Pacman) {
        return None;
    }
    AUR_HELPERS.into_iter().find(|helper| Path::new(helper).is_file())
}

/// When packages were last installed or removed, and the lists last fetched.
pub(crate) fn last_changes(manager: Manager) -> Vec<Option<SystemTime>> {
    let changed = |path: PathBuf| path.metadata().and_then(|data| data.modified()).ok();
    manager.traces().into_iter().map(changed).collect()
}

fn output(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not run {program}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{program} could not answer"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

impl Catalogue {
    pub fn read() -> Result<Self, String> {
        let manager = Manager::here().ok_or(UNKNOWN)?;
        let changed = last_changes(manager);
        let packages = manager.packages()?;
        if packages.is_empty() {
            return Err("The list of packages could not be read".to_string());
        }
        let installers = if terminal::is_installed("omarchy") {
            output("omarchy", &["commands", "--json"]).map_or(Vec::new(), |json| installers(&json))
        } else {
            Vec::new()
        };
        Ok(Self { packages, installers, changed })
    }

    pub fn is_current(&self) -> bool {
        Manager::here().is_some_and(|manager| self.changed == last_changes(manager))
    }

    /// What matches `query`. With `installed` only what can be removed, which
    /// starts as everything that was installed by choice. Otherwise it starts
    /// with Omarchy's installers.
    pub fn search(&self, query: &str, installed: bool, limit: usize) -> Vec<ResultItem> {
        let query = query.trim().to_lowercase();
        if query.is_empty() && !installed {
            return self.installers.iter().map(Installer::item).collect();
        }
        if query.is_empty() {
            let mut chosen: Vec<_> = self.packages.iter().filter(|p| p.chosen).collect();
            chosen.sort_by_key(|package| package.name.as_str());
            return chosen.into_iter().map(Package::item).collect();
        }
        let installers = self.installers.iter().filter(|_| !installed).filter_map(|installer| {
            let rank = rank(&installer.title.to_lowercase(), &installer.about, &query)?;
            // The description of an installer names much that it is not for.
            (rank.0 < 4).then(|| ((rank, 1), installer.item()))
        });
        let packages = self.packages.iter().filter(|package| package.installed || !installed);
        let packages = packages.filter_map(|package| {
            let rank = rank(&package.name, &package.about, &query)?;
            // An installer also sets the app up, so it comes before the bare package.
            Some(((rank, if package.installed { 0 } else { 2 }), package.item()))
        });
        let mut found: Vec<_> = installers.chain(packages).collect();
        found.sort_by(|(left, _), (right, _)| left.cmp(right));
        found.truncate(limit);
        found.into_iter().map(|(_, item)| item).collect()
    }

    /// Asks the AUR, where anyone can add packages. This sends `query` there.
    pub fn search_aur(&self, query: &str, limit: usize) -> Result<Vec<ResultItem>, String> {
        let words = query.trim().to_lowercase();
        let encoded = web_search::encode(&words);
        let answer = ask_aur(&format!("/rpc/v5/search/{encoded}?by=name-desc"), 5_000_000)?;
        let installed: HashSet<_> = self
            .packages
            .iter()
            .filter(|package| package.installed)
            .map(|package| package.name.as_str())
            .collect();
        read_aur(&answer, &words, &installed, limit)
    }
}

impl Package {
    fn item(&self) -> ResultItem {
        ResultItem {
            title: self.name.clone(),
            subtitle: Some(self.about.clone()).filter(|about| !about.is_empty()),
            kind: ResultKind::Package {
                name: self.name.clone(),
                task: if self.installed { PackageTask::Remove } else { PackageTask::Install },
                source: self.source.clone(),
            },
        }
    }
}

impl Installer {
    fn item(&self) -> ResultItem {
        ResultItem {
            title: self.title.clone(),
            subtitle: Some(self.about.clone()),
            kind: ResultKind::Package {
                name: self.arguments.clone(),
                task: PackageTask::InstallOmarchy,
                source: "Omarchy".to_string(),
            },
        }
    }
}

/// Lower comes first: the exact name, how it starts, a word in it, any part of
/// it, then the description. Short names win from long ones.
fn rank(name: &str, about: &str, query: &str) -> Option<(u8, usize)> {
    let words: Vec<_> = query.split_whitespace().collect();
    // "visual studio" also stands for "visual-studio".
    let joined = words.join("-");
    let starts_in = |text: &str, word: &str| {
        text.match_indices(word)
            .any(|(at, _)| !text[..at].ends_with(|letter: char| letter.is_alphanumeric()))
    };
    let kind = if name == query || name == joined {
        0
    } else if name.starts_with(query) || name.starts_with(&joined) {
        1
    } else if words.iter().all(|word| starts_in(name, word)) {
        2
    } else if words.iter().all(|word| name.contains(word)) {
        3
    } else {
        // Whole words, or "foot" would find everything with a small footprint.
        let about = about.to_lowercase();
        let about: Vec<_> = about.split(|letter: char| !letter.is_alphanumeric()).collect();
        if !words.iter().all(|word| name.contains(word) || about.contains(word)) {
            return None;
        }
        4
    };
    Some((kind, name.len()))
}

/// A package in a list: its name, description, and where it comes from.
struct Listed<'a> {
    name: &'a str,
    about: &'a str,
    source: &'a str,
}

/// Reads `pacman -Ss` or `-Qs`: "repository/name version [notes]", and the
/// description on the next line.
fn read_pacman(list: &str) -> Vec<Listed<'_>> {
    let mut found = Vec::new();
    let mut lines = list.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((repository, rest)) = line.split_once('/') else { continue };
        if line.starts_with(' ') {
            continue;
        }
        found.push(Listed {
            name: rest.split(' ').next().unwrap_or_default(),
            about: lines.next_if(|line| line.starts_with(' ')).unwrap_or_default().trim(),
            source: match repository {
                "core" | "extra" | "multilib" => "Arch",
                "omarchy" => "Omarchy",
                other => other,
            },
        });
    }
    found
}

/// Reads `apt-cache search`: "name - description".
fn read_apt<'a>(list: &'a str, source: &'a str) -> Vec<Listed<'a>> {
    list.lines()
        .filter_map(|line| line.split_once(" - "))
        .map(|(name, about)| Listed { name, about, source })
        .collect()
}

/// Leaves out packages of which only the settings remain.
fn read_dpkg(list: &str) -> Vec<Listed<'_>> {
    list.lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(state, _)| state.chars().nth(1) == Some('i'))
        .filter_map(|(_, rest)| rest.split_once('\t'))
        .map(|(name, about)| Listed { name, about, source: "" })
        .collect()
}

fn read_tabs<'a>(list: &'a str, source: &'a str) -> Vec<Listed<'a>> {
    list.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, about)| Listed { name, about, source })
        .collect()
}

/// A value in a line of XML from zypper.
pub(crate) fn attribute(line: &str, name: &str) -> Option<String> {
    let value = line.split_once(&format!(" {name}=\""))?.1.split('"').next()?;
    let plain = [("&quot;", "\""), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    let mut value = value.to_string();
    for (written, meant) in plain {
        value = value.replace(written, meant);
    }
    Some(value)
}

/// Reads `<solvable status="…" name="…" summary="…" …/>`.
fn read_zypper(list: &str) -> Vec<(String, String)> {
    list.lines()
        .filter(|line| line.starts_with("<solvable "))
        .filter_map(|line| Some((attribute(line, "name")?, attribute(line, "summary")?)))
        .collect()
}

/// Takes the version off "gtk+3.0-3.24.1-r0".
pub(crate) fn name_in_apk(package: &str) -> Option<&str> {
    package.rsplitn(3, '-').nth(2)
}

/// Takes the version off "ncurses-libs-6.6_1".
pub(crate) fn name_in_xbps(package: &str) -> Option<&str> {
    Some(package.trim().rsplit_once('-')?.0)
}

/// Reads "name-1.0-r0 - description", or the first part alone.
fn read_apk<'a>(list: &'a str, source: &'a str) -> Vec<Listed<'a>> {
    list.lines()
        .filter_map(|line| {
            let (package, about) = line.split_once(" - ").unwrap_or((line, ""));
            Some(Listed { name: name_in_apk(package)?, about, source })
        })
        .collect()
}

/// Reads "[*] name-1.0_1   description", or with "ii" for what is installed.
fn read_xbps<'a>(list: &'a str, source: &'a str) -> Vec<Listed<'a>> {
    list.lines()
        .filter_map(|line| {
            let (package, about) = line.split_once(' ')?.1.trim_start().split_once(' ')?;
            Some(Listed { name: name_in_xbps(package)?, about: about.trim(), source })
        })
        .collect()
}

fn merge(offered: Vec<Listed>, installed: Vec<Listed>, chosen: &str) -> Vec<Package> {
    let chosen: HashSet<_> = chosen.lines().collect();
    let mut installed: HashMap<_, _> =
        installed.into_iter().map(|listed| (listed.name, listed)).collect();
    // How rpm lists the keys of repositories.
    installed.remove("gpg-pubkey");
    let mut seen = HashSet::new();
    let mut packages = Vec::new();
    let mut add = |listed: Listed, installed| {
        packages.push(Package {
            name: listed.name.to_string(),
            about: listed.about.to_string(),
            source: listed.source.to_string(),
            installed,
            chosen: installed && chosen.contains(listed.name),
        });
    };
    for listed in offered {
        // A package comes from the first place that has it.
        if seen.insert(listed.name) {
            let installed = installed.remove(listed.name).is_some();
            add(listed, installed);
        }
    }
    // The rest came from elsewhere, such as the AUR or a file.
    for listed in installed.into_values() {
        add(listed, true);
    }
    packages
}

#[derive(Deserialize)]
struct OmarchyCommands {
    commands: Vec<OmarchyCommand>,
}

#[derive(Deserialize)]
struct OmarchyCommand {
    route: String,
    #[serde(default)]
    args: Option<String>,
    #[serde(default)]
    summary: Option<String>,
}

/// The installers that need nothing more, or only a choice such as `<foot|kitty>`.
fn installers(json: &str) -> Vec<Installer> {
    let Ok(list) = serde_json::from_str::<OmarchyCommands>(json) else {
        return Vec::new();
    };
    let mut installers = Vec::new();
    for command in list.commands {
        let Some(route) = command.route.strip_prefix("omarchy install ") else { continue };
        let about = command.summary.unwrap_or_default();
        let options = command.args.unwrap_or_default();
        let options = options.trim();
        let mut add = |title: &str, arguments: String| {
            if is_safe(&arguments) {
                let mut letters = title.chars();
                let first = letters.next().map(|letter| letter.to_uppercase().to_string());
                installers.push(Installer {
                    title: first.unwrap_or_default() + letters.as_str(),
                    about: about.clone(),
                    arguments,
                });
            }
        };
        let choice = options.strip_prefix('<').and_then(|rest| rest.strip_suffix('>'));
        if options.is_empty() || (options.starts_with('[') && !options.contains('<')) {
            // "service signal": the first word only says what kind it is.
            add(route.split_once(' ').map_or(route, |(_, name)| name), route.to_string());
        } else if let Some(choice) = choice.filter(|choice| {
            choice.contains('|') && !choice.contains([' ', '<', '>']) && !choice.contains("--")
        }) {
            for name in choice.split('|') {
                add(name, format!("{route} {name}"));
            }
        }
    }
    installers
}

#[derive(Deserialize)]
struct AurAnswer {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    results: Vec<AurPackage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AurPackage {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    popularity: f64,
    /// When someone said there is a newer version.
    #[serde(default)]
    out_of_date: Option<u64>,
}

/// Gets `address` from the AUR, or nothing if it is longer than `limit`.
fn ask_aur(address: &str, limit: u32) -> Result<Vec<u8>, String> {
    let answer = Command::new("curl")
        .args(["-fsS", "--compressed", "--proto", "=https", "--max-time", "10"])
        .args(["--max-filesize", &limit.to_string(), "-A", "ntem", &format!("{AUR}{address}")])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not run curl: {error}"))?;
    if !answer.status.success() || answer.stdout.len() > limit as usize {
        return Err("Could not reach the AUR. Check the internet connection.".to_string());
    }
    Ok(answer.stdout)
}

/// One of the texts that a package is built with.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct BuildFile {
    pub name: String,
    pub text: String,
}

/// What runs on this computer to build and install a package of the AUR.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Build {
    /// The build script, and what runs as root when the package is installed.
    pub scripts: Vec<BuildFile>,
    /// The maker's other files, such as changes to the source.
    pub others: Vec<String>,
}

fn aur_build(name: &str) -> Result<Build, String> {
    const LIMIT: u32 = 500_000;
    let failed = |error| format!("Could not get what {name} is built with. {error}");
    let info = ask_aur(&format!("/rpc/v5/info/{}", web_search::encode(name)), LIMIT).map_err(failed)?;
    let base = base_in_aur(&info).ok_or_else(|| format!("The AUR has no package {name}"))?;
    let get = |file: &str| -> Result<String, String> {
        let [file, base] = [file, &base].map(web_search::encode);
        let text = ask_aur(&format!("/cgit/aur.git/plain/{file}?h={base}"), LIMIT).map_err(failed)?;
        Ok(nothing_hidden(&String::from_utf8_lossy(&text)))
    };
    let (installs, others) = files_in_srcinfo(&get(".SRCINFO")?);
    let mut build = Build { scripts: Vec::new(), others };
    for name in std::iter::once("PKGBUILD".to_string()).chain(installs) {
        build.scripts.push(BuildFile { text: get(&name)?, name });
    }
    Ok(build)
}

/// Several packages can be built together, under the name of one.
fn base_in_aur(json: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(json).ok()?;
    let base = answer["results"][0]["PackageBase"].as_str()?;
    (is_safe(base) && !base.contains(' ')).then(|| base.to_string())
}

/// The install scripts, and the other files that are not from the internet.
fn files_in_srcinfo(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut installs, mut others) = (Vec::new(), Vec::new());
    for (key, file) in text.lines().filter_map(|line| line.trim().split_once(" = ")) {
        let list = match key {
            "install" => &mut installs,
            _ if key == "source" || key.starts_with("source_") => &mut others,
            _ => continue,
        };
        if !file.contains("://") && !list.iter().any(|one| one == file) {
            list.push(file.to_string());
        }
    }
    (installs, others)
}

/// Shows signs that would hide or turn around a part of the text.
fn nothing_hidden(text: &str) -> String {
    text.chars()
        .map(|letter| match letter {
            '\n' | '\t' => letter,
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' => '\u{fffd}',
            _ if letter.is_control() => '\u{fffd}',
            _ => letter,
        })
        .collect()
}

/// The page of a package, with what others say about it.
pub fn aur_page(name: &str) -> Result<String, String> {
    if !is_safe(name) || name.contains(' ') {
        return Err("That is not a package name".to_string());
    }
    Ok(format!("{AUR}/packages/{}", web_search::encode(name)))
}

fn read_aur(
    json: &[u8],
    query: &str,
    installed: &HashSet<&str>,
    limit: usize,
) -> Result<Vec<ResultItem>, String> {
    let answer: AurAnswer = serde_json::from_slice(json)
        .map_err(|_| "The AUR gave an answer Ntem can't read".to_string())?;
    if let Some(error) = answer.error {
        return Err(format!("The AUR says: {}", error.trim_end_matches('.')));
    }
    let mut packages = answer.results;
    packages.retain(|package| is_safe(&package.name));
    packages.sort_by(|left, right| right.popularity.total_cmp(&left.popularity));
    packages.sort_by_key(|package| package.name != query);
    packages.truncate(limit);
    Ok(packages
        .into_iter()
        .map(|package| {
            let about = package.description.unwrap_or_default();
            let old = if package.out_of_date.is_some() { "Out of date · " } else { "" };
            ResultItem {
                subtitle: Some(format!("{old}{about}")).filter(|about| !about.is_empty()),
                kind: ResultKind::Package {
                    task: if installed.contains(package.name.as_str()) {
                        PackageTask::Remove
                    } else {
                        PackageTask::InstallAur
                    },
                    source: "AUR".to_string(),
                    name: package.name.clone(),
                },
                title: package.name,
            }
        })
        .collect())
}

/// Whether `text` is one or more plain names, which a shell takes as they are
/// and no program takes for an option.
pub(crate) fn is_safe(text: &str) -> bool {
    text.split(' ').all(|word| {
        word.starts_with(|letter: char| letter.is_ascii_alphanumeric() || "@_".contains(letter))
            && word.chars().all(|letter| letter.is_ascii_alphanumeric() || "@._+-".contains(letter))
    })
}

/// The line that does `task` without asking anything. `helper` installs from
/// the AUR.
fn shell_line(
    manager: Manager,
    task: PackageTask,
    name: &str,
    helper: Option<&str>,
    omarchy: bool,
) -> Result<String, String> {
    use Manager::{Apk, Apt, Dnf, Pacman, Xbps, Zypper};
    use PackageTask::{Install, InstallAur, InstallOmarchy, Remove, Update, UpdateSome};
    // Waits for other updates to finish, and keeps settings that were changed.
    const APT: &str = "sudo env DEBIAN_FRONTEND=noninteractive apt-get -y \
        -o DPkg::Lock::Timeout=120 -o Dpkg::Options::=--force-confold";
    let many = matches!(task, InstallOmarchy | UpdateSome);
    if task != Update && !is_safe(name) || !many && name.contains(' ') {
        return Err("That is not a package name".to_string());
    }
    // From 100 to 103 it worked, but something has to be started again.
    let zypper =
        |rest: &str| format!("sudo zypper -n {rest}; case $? in 0|10[0-3]) ;; *) false ;; esac");
    Ok(match (task, manager) {
        (Update, _) if omarchy => "omarchy-update -y".to_string(),
        (Update, Pacman) => match helper {
            Some(helper) => format!("{helper} -Syu --noconfirm"),
            None => "sudo pacman -Syu --noconfirm".to_string(),
        },
        (Update, Apt) => format!("sudo apt-get update && {APT} upgrade"),
        (Update, Dnf) => "sudo dnf upgrade -y --refresh".to_string(),
        (Update, Zypper { rolling: true }) => zypper("dist-upgrade"),
        (Update, Zypper { rolling: false }) => zypper("update"),
        (Update, Apk) => "sudo apk upgrade -U".to_string(),
        // It refuses to update anything before itself.
        (Update, Xbps) => "sudo xbps-install -Suy xbps && sudo xbps-install -uy".to_string(),
        (UpdateSome, Pacman) => {
            let (system, aur): (Vec<_>, Vec<_>) =
                name.split(' ').partition(|word| *word == updates::SYSTEM);
            let (single, aur): (Vec<_>, Vec<_>) =
                aur.into_iter().partition(|word| word.starts_with(updates::OF_SYSTEM));
            let single: Vec<_> =
                single.iter().map(|word| word.trim_start_matches(updates::OF_SYSTEM)).collect();
            if single.iter().any(|word| !is_safe(word)) {
                return Err("That is not a package name".to_string());
            }
            let system = match system.is_empty() {
                true if single.is_empty() => None,
                // The lists have to be new, or there is no new version in them.
                true => Some(format!("sudo pacman -Sy --needed --noconfirm -- {}", single.join(" "))),
                // It does the AUR as well.
                false if omarchy => return Ok("omarchy-update -y".to_string()),
                false => Some("sudo pacman -Syu --noconfirm".to_string()),
            };
            let aur = match (aur.is_empty(), helper) {
                (true, _) => None,
                (false, None) => return Err("Updating from the AUR needs yay or paru".to_string()),
                (false, Some(helper)) => {
                    Some(format!("{helper} -S --aur --noconfirm -- {}", aur.join(" ")))
                }
            };
            system.into_iter().chain(aur).collect::<Vec<_>>().join(" && ")
        }
        (UpdateSome, Apt) => {
            format!("sudo apt-get update && {APT} install --only-upgrade -- {name}")
        }
        (UpdateSome, Dnf) => format!("sudo dnf upgrade -y --refresh -- {name}"),
        (UpdateSome, Zypper { rolling }) => {
            if rolling && name.split(' ').any(|word| word == updates::SYSTEM) {
                return Ok(zypper("dist-upgrade"));
            }
            let names: Vec<_> = name
                .split(' ')
                .map(|word| word.strip_prefix(updates::OF_SYSTEM).unwrap_or(word))
                .collect();
            if !names.iter().all(|name| is_safe(name)) {
                return Err("That is not a package name".to_string());
            }
            zypper(&format!("update -- {}", names.join(" ")))
        }
        (UpdateSome, Apk) => format!("sudo apk upgrade -U -- {name}"),
        (UpdateSome, Xbps) => {
            format!("sudo xbps-install -Suy xbps && sudo xbps-install -uy -- {name}")
        }
        (Install, Pacman) => format!("sudo pacman -S --needed --noconfirm -- {name}"),
        (Install, Apt) => format!("{APT} install -- {name}"),
        (Install, Dnf) => format!("sudo dnf install -y -- {name}"),
        (Install, Zypper { .. }) => zypper(&format!("install -- {name}")),
        (Install, Apk) => format!("sudo apk add -U -- {name}"),
        (Install, Xbps) => format!("sudo xbps-install -Sy -- {name}"),
        (Remove, Pacman) => format!("sudo pacman -Rns --noconfirm -- {name}"),
        (Remove, Apt) => format!("{APT} remove -- {name}"),
        (Remove, Dnf) => format!("sudo dnf remove -y -- {name}"),
        (Remove, Zypper { .. }) => zypper(&format!("remove -- {name}")),
        (Remove, Apk) => format!("sudo apk del -- {name}"),
        (Remove, Xbps) => format!("sudo xbps-remove -Ry -- {name}"),
        (InstallAur, _) => {
            let helper = helper.ok_or("Installing from the AUR needs yay or paru")?;
            format!("{helper} -S --needed --noconfirm -- {name}")
        }
        (InstallOmarchy, _) => format!("omarchy install {name}"),
    })
}

pub fn command_line(task: PackageTask, name: &str) -> Result<String, String> {
    let manager = Manager::here().ok_or(UNKNOWN)?;
    let omarchy = terminal::is_installed("omarchy-update");
    let line = shell_line(manager, task, name, aur_helper(), omarchy)?;
    if task == PackageTask::Remove && matches!(manager, Manager::Zypper { .. }) {
        return remove_with_rpm(&removed_with(manager, name)?);
    }
    if task == PackageTask::UpdateSome && manager == Manager::Apk {
        let names = with_siblings(&output("apk", &["list", "-I"])?, name);
        return shell_line(manager, task, &names, None, omarchy);
    }
    Ok(line)
}

/// Whether all that `line` asks root for is to run pacman.
pub fn needs_only_pacman(line: &str) -> bool {
    let mut programs = line.split(" && ").map(|part| part.strip_prefix("sudo ").unwrap_or(part));
    programs.all(|part| {
        let program = part.split(' ').next().unwrap_or_default();
        program == "pacman" || AUR_HELPERS.contains(&program)
    })
}

/// Adds the packages made from the same source. Those often need the very same
/// version, and apk does nothing, without a word, when one of them is missing.
/// Reads "name-1.0-r0 x86_64 {source} (license) [installed]".
fn with_siblings(installed: &str, names: &str) -> String {
    let installed: Vec<_> = installed
        .lines()
        .filter_map(|line| {
            let source = line.split_once('{')?.1.split_once('}')?.0;
            Some((name_in_apk(line.split(' ').next()?)?, source))
        })
        .collect();
    let mut all: Vec<_> = names.split(' ').collect();
    let sources: HashSet<_> =
        installed.iter().filter(|(name, _)| all.contains(name)).map(|(_, source)| *source).collect();
    for (name, source) in installed {
        if sources.contains(source) && !all.contains(&name) {
            all.push(name);
        }
    }
    all.join(" ")
}

/// zypper may remove more than it was asked to, and only tells root. This takes
/// away exactly what was announced, or nothing if something else needs it.
fn remove_with_rpm(names: &[String]) -> Result<String, String> {
    if names.is_empty() || !names.iter().all(|name| is_safe(name)) {
        return Err("That is not a package name".to_string());
    }
    Ok(format!("sudo rpm -e --allmatches -- {}", names.join(" ")))
}

/// What there is to know before saying yes.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Other packages that go too.
    pub also_removed: Vec<String>,
    /// How many bytes come from the internet, where that can be told.
    pub download: Option<u64>,
    /// Omarchy's updater takes the AUR along, whether it was chosen or not.
    pub with_aur: bool,
    /// What a package of the AUR runs, to be read first.
    pub build: Option<Build>,
}

/// `known` is the size of the download, if that was worked out before.
pub fn plan(task: PackageTask, name: &str, known: Option<u64>) -> Result<Plan, String> {
    let manager = Manager::here().ok_or(UNKNOWN)?;
    command_line(task, name)?;
    let mut plan = Plan::default();
    match (task, manager) {
        _ if known.is_some() => plan.download = known,
        (PackageTask::Update, _) => {
            plan.download = Some(updates::download(manager, true, &[]));
        }
        (PackageTask::UpdateSome, _) => {
            let (system, names): (Vec<_>, Vec<_>) =
                name.split(' ').partition(|word| *word == updates::SYSTEM);
            plan.download = Some(updates::download(manager, !system.is_empty(), &names));
        }
        (PackageTask::Remove, _) => {
            plan.also_removed = removed_with(manager, name)?;
            plan.also_removed.retain(|other| other != name);
        }
        (PackageTask::InstallAur, _) => plan.build = Some(aur_build(name)?),
        (PackageTask::Install, Manager::Pacman) => {
            let sizes = output("pacman", &["-Sp", "--print-format", "%s", "--", name]);
            let sizes = sizes.unwrap_or_default();
            plan.download = Some(sizes.lines().filter_map(|size| size.parse::<u64>().ok()).sum());
        }
        (PackageTask::Install, Manager::Apt) => {
            let files = output("apt-get", &["install", "-qq", "--print-uris", "--", name]);
            plan.download = Some(download_of_apt(&files.unwrap_or_default()));
        }
        (PackageTask::Install, Manager::Xbps) => {
            let files = output("xbps-install", &["-n", "--", name]);
            plan.download = Some(download_of_xbps(&files.unwrap_or_default()));
        }
        _ => {}
    }
    plan.with_aur = task == PackageTask::UpdateSome
        && name.split(' ').any(|word| word == updates::SYSTEM)
        && terminal::is_installed("omarchy-update");
    plan.download = plan.download.filter(|bytes| *bytes > 0);
    Ok(plan)
}

/// Adds up lines like "name-1.0_1 install x86_64 https://… 200 100".
pub(crate) fn download_of_xbps(files: &str) -> u64 {
    files.lines().filter_map(|line| line.split(' ').nth(5)?.parse::<u64>().ok()).sum()
}

/// Adds up lines like `'https://…' name.deb 1234 SHA256:…`.
pub(crate) fn download_of_apt(files: &str) -> u64 {
    files.lines().filter_map(|line| line.split(' ').nth(2)?.parse::<u64>().ok()).sum()
}

fn removed_with(manager: Manager, name: &str) -> Result<Vec<String>, String> {
    let ask = |program: &str, arguments: &[&str]| {
        let answer = Command::new(program)
            .args(arguments)
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("Could not run {program}: {error}"))?;
        let text = [answer.stdout, answer.stderr].concat();
        Ok::<_, String>((answer.status.success(), String::from_utf8_lossy(&text).into_owned()))
    };
    match manager {
        Manager::Pacman => {
            let (works, text) = ask("pacman", &["-Rsp", "--print-format", "%n", "--", name])?;
            if works {
                return Ok(text.lines().filter(|line| is_safe(line)).map(String::from).collect());
            }
            let mut needing: Vec<_> = text
                .lines()
                .filter_map(|line| line.split(" required by ").nth(1))
                .map(|other| other.trim().to_string())
                .collect();
            needing.dedup();
            Err(cannot_remove(name, &needing))
        }
        Manager::Apt => {
            let (works, text) = ask("apt-get", &["-s", "remove", "--", name])?;
            if text.contains("essential packages will be removed") {
                return Err(format!("{name} can't be removed: the system does not work without it"));
            }
            if !works {
                return Err(cannot_remove(name, &needing_in_apt(&text, name)));
            }
            let removed = text.lines().filter_map(|line| line.strip_prefix("Remv "));
            Ok(removed.filter_map(|line| line.split(' ').next()).map(String::from).collect())
        }
        Manager::Apk => {
            let (_, text) = ask("apk", &["del", "-s", "--", name])?;
            let removed = purged_by_apk(&text);
            // It calls it a success when it leaves the package where it is.
            if removed.iter().any(|other| other == name) {
                return Ok(removed);
            }
            Err(cannot_remove(name, &needing_in_apk(&text, name)))
        }
        Manager::Xbps => {
            let (works, text) = ask("xbps-remove", &["-Rn", "--", name])?;
            if works {
                let removed = text.lines().filter(|line| line.contains(" remove "));
                let removed = removed.filter_map(|line| name_in_xbps(line.split(' ').next()?));
                return Ok(removed.map(String::from).collect());
            }
            Err(cannot_remove(name, &needing_in_xbps(&text)))
        }
        // Without rights dnf and zypper do not say. rpm names what needs a package, and
        // then what needs those.
        Manager::Dnf | Manager::Zypper { .. } => {
            let mut removed = vec![name.to_string()];
            loop {
                let mut arguments = vec!["-e", "--test", "--"];
                arguments.extend(removed.iter().map(String::as_str));
                let (works, text) = ask("rpm", &arguments)?;
                let needing = needing_in_rpm(&text);
                let new: Vec<_> =
                    needing.into_iter().filter(|other| !removed.contains(other)).collect();
                if new.is_empty() {
                    let unclear = !works && !text.contains("lock");
                    return if unclear { Err(format!("{name} can't be removed")) } else { Ok(removed) };
                }
                removed.extend(new);
            }
        }
    }
}

fn cannot_remove(name: &str, needing: &[String]) -> String {
    match needing {
        [] => format!("{name} can't be removed"),
        [one] => format!("{name} can't be removed: {one} needs it"),
        [one, others @ ..] => {
            format!("{name} can't be removed: {one} and {} more need it", others.len())
        }
    }
}

/// Finds "(1/2) Purging name (1.0-r0)".
fn purged_by_apk(text: &str) -> Vec<String> {
    let names = text.lines().filter_map(|line| line.split_once(") Purging ")?.1.split(' ').next());
    names.map(String::from).collect()
}

/// Finds "  name: other other", which goes on in lines that are set in further.
fn needing_in_apk(text: &str, name: &str) -> Vec<String> {
    let start = format!("  {name}: ");
    let mut lines = text.lines().skip_while(|line| !line.starts_with(&start));
    let first = lines.next().and_then(|line| line.strip_prefix(&start)).unwrap_or_default();
    let more = lines.take_while(|line| line.starts_with("     "));
    std::iter::once(first).chain(more).flat_map(str::split_whitespace).map(String::from).collect()
}

/// Finds "… breaks installed pkg `other-1.0_1'".
fn needing_in_xbps(text: &str) -> Vec<String> {
    let mut names: Vec<_> = text
        .lines()
        .filter_map(|line| line.split_once("breaks installed pkg `")?.1.split('\'').next())
        .filter_map(name_in_xbps)
        .map(String::from)
        .collect();
    names.dedup();
    names
}

/// Finds " other : Depends: name (>= 1) but it is not going to be installed".
fn needing_in_apt(text: &str, name: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.split_once(" : Depends: "))
        .filter(|(_, needed)| needed.split(' ').next() == Some(name))
        .map(|(other, _)| other.trim().to_string())
        .collect()
}

/// Finds "… is needed by (installed) name-version-release.arch".
fn needing_in_rpm(text: &str) -> Vec<String> {
    let mut names: Vec<_> = text
        .lines()
        .filter_map(|line| line.split(" is needed by (installed) ").nth(1))
        .filter_map(|package| package.trim().rsplitn(3, '-').nth(2))
        .map(String::from)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Lets the window of the desktop ask for the password, and never the terminal.
pub const ASK: &str = "pkexec --disable-internal-agent";

/// The command with that window in place of `sudo`, which asks once for all of
/// it. The AUR and Omarchy's own programs call `sudo` themselves, time and
/// again, so those need more help.
pub fn window_line(line: &str) -> Option<String> {
    let parts: Option<Vec<_>> = line.split(" && ").map(|part| part.strip_prefix("sudo ")).collect();
    Some(match parts?.as_slice() {
        [only] => format!("{ASK} {only}"),
        // Names can't hold quotes, and nothing else here does.
        many => format!("{ASK} sh -c '{}'", many.join(" && ")),
    })
}

/// Whether a change has to be made in a terminal, as nothing else can ask.
pub fn needs_terminal(task: PackageTask, name: &str) -> Result<bool, String> {
    command_line(task, name)?;
    Ok(!terminal::is_installed("pkexec") || asks_questions(task, name))
}

/// Whether one of Omarchy's installers asks things, for which it needs a window.
pub fn asks_questions(task: PackageTask, name: &str) -> bool {
    if task != PackageTask::InstallOmarchy || !is_safe(name) {
        return false;
    }
    let words: Vec<_> = name.split(' ').collect();
    let path = std::env::var_os("PATH").unwrap_or_default();
    // The last words may be a choice, and not part of the program's name.
    let script = (1..=words.len()).rev().find_map(|count| {
        let program = format!("omarchy-install-{}", words[..count].join("-"));
        std::env::split_paths(&path).find_map(|dir| std::fs::read_to_string(dir.join(&program)).ok())
    });
    script.is_none_or(|script| {
        ["gum choose", "gum confirm", "gum input", "omarchy-launch-floating-terminal"]
            .iter()
            .any(|question| script.contains(question))
    })
}

/// Runs `line` in a window, for installers that ask questions.
pub fn in_terminal(line: &str) -> Result<Vec<String>, String> {
    const OMARCHY_WINDOW: &str = "omarchy-launch-floating-terminal-with-presentation";
    if terminal::is_installed(OMARCHY_WINDOW) {
        return Ok(vec![OMARCHY_WINDOW.to_string(), line.to_string()]);
    }
    let script = format!("{line}; echo; printf 'Press Enter to close. '; read -r _");
    terminal::wrap_in_terminal(vec!["sh".to_string(), "-c".to_string(), script])
        .ok_or_else(|| "No terminal was found".to_string())
}

/// The package that a file belongs to.
pub fn owner_of(file: &Path) -> Option<String> {
    let file = file.to_str()?;
    let answer = match Manager::here()? {
        Manager::Pacman => output("pacman", &["-Qqo", "--", file]),
        Manager::Apt => output("dpkg-query", &["-S", "--", file]),
        Manager::Dnf | Manager::Zypper { .. } => output("rpm", &["-qf", "--qf", "%{NAME}\n", "--", file]),
        // "/the/file is owned by name-1.0-r0"
        Manager::Apk => {
            let answer = output("apk", &["info", "-W", file]).ok()?;
            let owner = answer.lines().find_map(|line| line.split_once(" is owned by "))?.1;
            return name_in_apk(owner.trim()).map(String::from);
        }
        // "name-1.0_1: /the/file (regular file)"
        Manager::Xbps => {
            let answer = output("xbps-query", &["-o", file]).ok()?;
            return name_in_xbps(answer.lines().next()?.split(": ").next()?).map(String::from);
        }
    };
    // dpkg writes "name:amd64: /the/file".
    let answer = answer.ok()?;
    let name = answer.lines().next()?.split([':', ',']).next()?;
    is_safe(name).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFERED: &str = "omarchy/firefox 162.0-1
    Fast, Private & Safe Web Browser
omarchy/firefox-i18n-ach 162.0-2
    Acholi language pack for Firefox
extra/foot 1.28.0-2 [installed]
    Fast Wayland terminal
extra/firefox 161.0-1 (group one) [installed: 160.0-1]
    Browser
extra/w3m 0.5-1
    Text-based web browser
";
    const INSTALLED: &str = "local/foot 1.28.0-2
    Fast Wayland terminal
local/my-aur-app 1-1
    From the AUR
local/firefox 160.0-1
    Browser
";

    fn catalogue() -> Catalogue {
        let json = r#"{"ok":true,"commands":[
            {"route":"omarchy install service signal","args":null,"summary":"Install Signal."},
            {"route":"omarchy install browser","args":"<firefox|zen>","summary":"Install a browser"},
            {"route":"omarchy install ai cli","args":"[--check] <agent>","summary":"x"},
            {"route":"omarchy install hermes cli","args":"<--check|--now>","summary":"x"},
            {"route":"omarchy install dictation hex","args":"[--background]","summary":"x"},
            {"route":"omarchy theme set","args":"<name>","summary":"x"}]}"#;
        Catalogue {
            packages: merge(read_pacman(OFFERED), read_pacman(INSTALLED), "foot\nmy-aur-app\n"),
            installers: installers(json),
            changed: Vec::new(),
        }
    }

    fn found(query: &str) -> Vec<(String, PackageTask, String)> {
        search(query, false)
    }

    fn search(query: &str, installed: bool) -> Vec<(String, PackageTask, String)> {
        let items = catalogue().search(query, installed, 10).into_iter();
        items
            .filter_map(|item| match item.kind {
                ResultKind::Package { name, task, source } => Some((name, task, source)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn finds_packages_and_puts_the_closest_first() {
        let names: Vec<_> = found("Firefox").into_iter().map(|(name, ..)| name).collect();
        assert_eq!(names, ["firefox", "browser firefox", "firefox-i18n-ach"], "each only once");
        assert_eq!(found("firefox")[0].1, PackageTask::Remove, "it is installed");
        assert_eq!(found("zen")[0].1, PackageTask::InstallOmarchy);
        assert!(found("brows").is_empty(), "only whole words of a description");
        assert_eq!(found("text browser")[0].0, "w3m", "by its description");
        assert_eq!(found("w3m")[0], ("w3m".into(), PackageTask::Install, "Arch".into()));
        assert!(found("nothing-like-it").is_empty());
    }

    #[test]
    fn lists_what_was_installed_by_choice() {
        assert_eq!(found(" ")[0].1, PackageTask::InstallOmarchy);
        let removable: Vec<_> = search("", true).into_iter().map(|(name, ..)| name).collect();
        assert_eq!(removable, ["foot", "my-aur-app"]);
        assert_eq!(search("firefox", true).len(), 1, "not what could be installed");
    }

    #[test]
    fn offers_omarchys_installers_that_need_no_more_than_a_choice() {
        let all = catalogue().installers.into_iter();
        let all: Vec<_> = all.map(|found| (found.title, found.arguments)).collect();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            all,
            [
                pair("Signal", "service signal"),
                pair("Firefox", "browser firefox"),
                pair("Zen", "browser zen"),
                pair("Hex", "dictation hex"),
            ]
        );
    }

    #[test]
    fn reads_answers_from_the_aur() {
        let json = br#"{"resultcount":4,"results":[
            {"Name":"zed-git","Description":"Editor","Popularity":0.5,"OutOfDate":1700000000},
            {"Name":"zedless","Description":null,"Popularity":3.5,"OutOfDate":null},
            {"Name":"x; rm","Description":"","Popularity":9},
            {"Name":"zed","Description":"Editor","Popularity":0.1}]}"#;
        let items = read_aur(json, "zed", &HashSet::from(["zedless"]), 10).unwrap();
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["zed", "zedless", "zed-git"]);
        assert_eq!(items[2].subtitle.as_deref(), Some("Out of date · Editor"));
        assert!(matches!(items[1].kind, ResultKind::Package { task: PackageTask::Remove, .. }));
        let error = read_aur(br#"{"error":"Too many package results."}"#, "a", &HashSet::new(), 10);
        assert_eq!(error.unwrap_err(), "The AUR says: Too many package results");
    }

    #[test]
    fn finds_what_a_package_of_the_aur_runs() {
        let info = br#"{"results":[{"Name":"zed-git","PackageBase":"zed"}]}"#;
        assert_eq!(base_in_aur(info).as_deref(), Some("zed"));
        assert_eq!(base_in_aur(br#"{"results":[]}"#), None);
        assert_eq!(base_in_aur(br#"{"results":[{"PackageBase":"../a"}]}"#), None);
        let about = "pkgbase = zed\n\tinstall = zed.install\n\tsource = fix.patch\n\
                     \tsource = zed.zip::https://zed.dev/zed.zip\n\tsource_x86_64 = run.sh\n\
                     \npkgname = zed\n\tinstall = zed.install\n\npkgname = zed-git\n\tinstall = git.install\n";
        let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(files_in_srcinfo(about), (list(&["zed.install", "git.install"]), list(&["fix.patch", "run.sh"])));
        assert_eq!(nothing_hidden("a\tb\n\u{202e}c\u{200b}\rd é"), "a\tb\n\u{fffd}c\u{fffd}\u{fffd}d é");
        assert!(aur_page("a b").is_err() && aur_page("../a").is_err());
        assert!(aur_page("zed-git").unwrap().ends_with("/packages/zed-git"));
    }

    #[test]
    fn rights_go_no_further_than_needed() {
        for line in [
            "/usr/bin/yay -S --needed --noconfirm -- zed-git",
            "sudo pacman -Syu --noconfirm && /usr/bin/paru -S --aur --noconfirm -- a",
        ] {
            assert!(needs_only_pacman(line), "{line}");
        }
        for line in ["omarchy-update -y", "sudo apt-get update", "/tmp/yay -S a", "sudo pacman -Sy && omarchy install a"] {
            assert!(!needs_only_pacman(line), "{line}");
        }
    }

    #[test]
    fn runs_only_what_it_should() {
        use PackageTask::{Install, InstallAur, InstallOmarchy, Remove, Update, UpdateSome};
        let line = |task, name| shell_line(Manager::Pacman, task, name, Some("yay"), true);
        assert_eq!(line(Install, "gtk+3.0").unwrap(), "sudo pacman -S --needed --noconfirm -- gtk+3.0");
        assert_eq!(line(Remove, "foot").unwrap(), "sudo pacman -Rns --noconfirm -- foot");
        assert_eq!(line(InstallAur, "zed-git").unwrap(), "yay -S --needed --noconfirm -- zed-git");
        assert_eq!(line(InstallOmarchy, "browser zen").unwrap(), "omarchy install browser zen");
        assert_eq!(line(Update, "").unwrap(), "omarchy-update -y");
        let plain = |manager, task, name| shell_line(manager, task, name, None, false);
        assert_eq!(plain(Manager::Pacman, Update, "").unwrap(), "sudo pacman -Syu --noconfirm");
        assert!(plain(Manager::Pacman, InstallAur, "zed-git").is_err());
        assert!(plain(Manager::Apt, Install, "g++").unwrap().ends_with("force-confold install -- g++"));
        assert_eq!(plain(Manager::Dnf, Remove, "foot").unwrap(), "sudo dnf remove -y -- foot");
        assert_eq!(line(UpdateSome, "@@system zed-git").unwrap(), "omarchy-update -y");
        assert_eq!(line(UpdateSome, "a b").unwrap(), "yay -S --aur --noconfirm -- a b");
        assert_eq!(
            shell_line(Manager::Pacman, UpdateSome, "a @@system", Some("paru"), false).unwrap(),
            "sudo pacman -Syu --noconfirm && paru -S --aur --noconfirm -- a"
        );
        assert!(plain(Manager::Pacman, UpdateSome, "a").is_err());
        assert_eq!(
            line(UpdateSome, "@foot b @glibc").unwrap(),
            "sudo pacman -Sy --needed --noconfirm -- foot glibc && yay -S --aur --noconfirm -- b"
        );
        assert!(line(UpdateSome, "@").is_err());
        assert!(line(UpdateSome, "@-Rdd").is_err());
        assert!(plain(Manager::Dnf, UpdateSome, "a b").unwrap().ends_with("--refresh -- a b"));
        assert!(plain(Manager::Apt, UpdateSome, "a; b").is_err());
        let rolling = Manager::Zypper { rolling: true };
        assert!(plain(rolling, Update, "").unwrap().starts_with("sudo zypper -n dist-upgrade;"));
        assert!(plain(rolling, UpdateSome, "@@system").unwrap().contains(" dist-upgrade;"));
        assert!(plain(rolling, UpdateSome, "@a @b").unwrap().contains(" update -- a b;"));
        assert!(plain(rolling, UpdateSome, "@-a").is_err());
        let window = |line: Result<String, String>| window_line(&line.unwrap());
        assert_eq!(
            window(line(Install, "foot")).unwrap(),
            "pkexec --disable-internal-agent pacman -S --needed --noconfirm -- foot"
        );
        assert_eq!(
            window(plain(Manager::Xbps, UpdateSome, "foot")).unwrap(),
            "pkexec --disable-internal-agent sh -c 'xbps-install -Suy xbps && xbps-install -uy -- foot'"
        );
        assert_eq!(window(line(Update, "")), None);
        assert_eq!(window(line(InstallAur, "zed-git")), None);
        assert_eq!(window(line(UpdateSome, "@foot b")), None);
        let names = ["a".to_string(), "b".to_string()];
        assert_eq!(remove_with_rpm(&names).unwrap(), "sudo rpm -e --allmatches -- a b");
        assert!(remove_with_rpm(&["a; b".to_string()]).is_err());
        assert!(remove_with_rpm(&[]).is_err());
        assert_eq!(plain(Manager::Apk, Remove, "foot").unwrap(), "sudo apk del -- foot");
        assert_eq!(plain(Manager::Xbps, Install, "foot").unwrap(), "sudo xbps-install -Sy -- foot");
        assert!(plain(Manager::Apt, UpdateSome, "a -b").is_err());
        for name in ["", "a b", "--root=/", "a;reboot", "$(reboot)", "a\nb", "a'b"] {
            assert!(line(Install, name).is_err(), "{name:?}");
            assert!(line(Remove, name).is_err(), "{name:?}");
        }
        for name in ["", "a  b", "browser --now", "a;b"] {
            assert!(line(InstallOmarchy, name).is_err(), "{name:?}");
        }
    }
    #[test]
    fn tells_what_else_changes() {
        let rpm = "error: Failed dependencies:\n\tlibx.so()(64bit) is needed by (installed) foo-bar-1.0-2.fc44.x86_64\n\tx is needed by (installed) foo-bar-1.0-2.fc44.x86_64\n";
        assert_eq!(needing_in_rpm(rpm), ["foo-bar"]);
        let apt = "'https://x/a.deb' a_1.deb 100 SHA256:0\n'https://x/b.deb' b_1.deb 20 SHA256:0\n";
        assert_eq!(download_of_apt(apt), 120);
        let apt = " dpkg : Depends: tar (>= 1.28-1) but it is not going to be installed\n       Recommends: x\n";
        let needing = needing_in_apt(apt, "tar");
        assert_eq!(cannot_remove("tar", &needing), "tar can't be removed: dpkg needs it");
    }

    #[test]
    fn knows_the_package_manager_of_a_system() {
        let of = |release| Manager::of_system(release);
        assert_eq!(of("NAME=\"Omarchy\"\nID=omarchy\nID_LIKE=arch"), Some(Manager::Pacman));
        assert_eq!(of("ID=ubuntu\nID_LIKE=debian"), Some(Manager::Apt));
        assert_eq!(of("ID=linuxmint\nID_LIKE=\"ubuntu debian\""), Some(Manager::Apt));
        assert_eq!(of("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\""), Some(Manager::Dnf));
        assert_eq!(of("ID=nixos\nVARIANT_ID=arch"), None);
        let suse = |id: &str| Manager::of_system(&format!("ID=\"opensuse-{id}\"\nID_LIKE=\"suse opensuse\""));
        assert_eq!(suse("leap"), Some(Manager::Zypper { rolling: false }));
        assert_eq!(suse("tumbleweed"), Some(Manager::Zypper { rolling: true }));
        assert_eq!(of("ID=postmarketos\nID_LIKE=\"alpine\""), Some(Manager::Apk));
        assert_eq!(of("ID=\"void\""), Some(Manager::Xbps));
    }

    #[test]
    fn reads_the_lists_of_zypper_apk_and_xbps() {
        let zypper = "<solvable-list>\n<solvable status=\"installed\" name=\"2048-cli\" summary=\"The &quot;2048&quot; &amp;lt; game\" kind=\"package\"/>\n";
        let expected = ("2048-cli".to_string(), "The \"2048\" &lt; game".to_string());
        assert_eq!(read_zypper(zypper), [expected]);
        let apk = read_apk("gtk+3.0-3.24.1-r0 - Toolkit - version 3\nmusl-1.2-r7\n", "Alpine");
        assert_eq!((apk[0].name, apk[0].about), ("gtk+3.0", "Toolkit - version 3"));
        assert_eq!((apk[1].name, apk[1].about), ("musl", ""));
        let xbps = read_xbps("[*] ncurses-libs-6.6_1   Libraries\nii bzip2-1.0.8_2  A compressor\n", "");
        assert_eq!((xbps[0].name, xbps[0].about), ("ncurses-libs", "Libraries"));
        assert_eq!(xbps[1].name, "bzip2");
    }

    #[test]
    fn sees_what_apk_and_xbps_would_remove() {
        let kept = "World updated, but the following packages are not removed due to:\n  musl: build-base apk-tools\n        busybox\n\nOK: 279 MiB in 48 packages\n";
        let installed = "busybox-1.38.0-r9 x86_64 {busybox} (GPL-2.0-only) [installed]\nmusl-1.2.6-r7 x86_64 {musl} (MIT) [installed]\nssl_client-1.38.0-r9 x86_64 {busybox} (GPL-2.0-only) [installed]\n";
        assert_eq!(with_siblings(installed, "ssl_client"), "ssl_client busybox");
        assert_eq!(with_siblings(installed, "musl other"), "musl other");
        assert!(purged_by_apk(kept).is_empty());
        assert_eq!(needing_in_apk(kept, "musl"), ["build-base", "apk-tools", "busybox"]);
        assert_eq!(purged_by_apk("(1/2) Purging a (1-r0)\n(2/2) Purging b (2-r0)\n"), ["a", "b"]);
        let breaks = "ncurses-libs-6.6_1 in transaction breaks installed pkg `libedit-2026.3.1_1'\n";
        assert_eq!(needing_in_xbps(breaks), ["libedit"]);
        let files = "a-1_1 install x86_64 https://x 100 40\nb-1_1 update x86_64 https://x 10 2\n";
        assert_eq!(download_of_xbps(files), 42);
    }

    #[test]
    fn reads_the_lists_of_apt_and_dnf() {
        let apt = merge(
            read_apt("vlc - multimedia player - and streamer\ng++ - GNU C++ compiler\n", "Debian"),
            read_dpkg("ii \tg++\tGNU C++ compiler\nrc \tvlc\tmultimedia player\n"),
            "g++\n",
        );
        assert_eq!(apt[0].about, "multimedia player - and streamer");
        assert!(!apt[0].installed, "only its settings are left");
        assert!(apt[1].installed && apt[1].chosen);
        let offered = "foot\tTerminal\nfoot\tTerminal\n";
        let dnf = merge(read_tabs(offered, "Fedora"), read_tabs("foot\tTerminal\n", ""), "");
        assert_eq!(dnf.len(), 1, "one for each processor type");
        assert_eq!((dnf[0].source.as_str(), dnf[0].installed), ("Fedora", true));
    }
    /// `packaging/build.sh` runs this on each system Ntem has a package for.
    #[test]
    #[ignore = "needs pacman, apt or dnf, and its lists of packages"]
    fn reads_the_packages_of_this_system() {
        let started = std::time::Instant::now();
        let catalogue = Catalogue::read().unwrap();
        let count = |kept: fn(&&Package) -> bool| catalogue.packages.iter().filter(kept).count();
        println!(
            "{:?}: {} packages, {} installed, {} by choice, {} installers, in {:?}",
            Manager::here().unwrap(),
            catalogue.packages.len(),
            count(|package| package.installed),
            count(|package| package.chosen),
            catalogue.installers.len(),
            started.elapsed(),
        );
        assert!(catalogue.is_current());
        assert!(count(|package| !package.installed) > 1000);
        let first = |query: &str| {
            let items = catalogue.search(query, false, 50).into_iter();
            let mut packages = items.filter_map(|item| match item.kind {
                ResultKind::Package { name, task, source } if name == query => Some((task, source)),
                _ => None,
            });
            packages.next()
        };
        let (task, _) = first("bash").unwrap();
        assert_eq!(task, PackageTask::Remove, "it is installed");
        let other = catalogue.packages.iter().find(|package| !package.installed).unwrap();
        let (task, source) = first(&other.name).unwrap();
        assert_eq!(task, PackageTask::Install);
        assert!(!source.is_empty());
        let owners = ["/usr/bin/bash", "/bin/bash"].map(|path| owner_of(Path::new(path)));
        assert!(owners.contains(&Some("bash".to_string())), "{owners:?}");
        assert_eq!(owner_of(Path::new("/nonexistent")), None);
        // Much needs these, so they can't go alone. apt sees bash as a given.
        let needed = match Manager::here().unwrap() {
            Manager::Apt => "dpkg-dev",
            Manager::Apk => "musl",
            Manager::Xbps => "ncurses-libs",
            _ => "bash",
        };
        let removal = plan(PackageTask::Remove, needed, None);
        println!("removing {needed}: {removal:?}");
        assert!(removal.map_or_else(|error| error.contains("need"), |plan| !plan.also_removed.is_empty()));
        let install = plan(PackageTask::Install, "figlet", None).unwrap();
        println!("installing figlet: {install:?}");
        let tells = matches!(Manager::here(), Some(Manager::Pacman | Manager::Apt | Manager::Xbps));
        assert_eq!(install.download.is_some(), tells);
    }

    /// Really installs, updates and removes something, so only for a container.
    #[test]
    #[ignore = "changes the system it runs on"]
    fn changes_the_packages_of_this_container() {
        assert_eq!(std::env::var("NTEM_MAY_CHANGE_PACKAGES").as_deref(), Ok("yes"));
        let run = |task, name: &str| {
            let line = window_line(&command_line(task, name).unwrap()).unwrap();
            println!("$ {line}");
            // Nobody is here to answer, and this is root already.
            let line = line.replace(ASK, "");
            let status = Command::new("sh").args(["-c", &line]).stdin(Stdio::null()).status();
            assert!(status.unwrap().success(), "{line}");
        };
        let figlet = Path::new("/usr/bin/figlet");
        assert!(!figlet.exists());
        run(PackageTask::Install, "figlet");
        assert!(figlet.exists());
        // Debian has a link there, which belongs to no package.
        let program = figlet.canonicalize().unwrap();
        assert_eq!(owner_of(&program).as_deref(), Some("figlet"));
        plan(PackageTask::Remove, "figlet", None).unwrap();
        run(PackageTask::Remove, "figlet");
        assert!(!figlet.exists());

        let waiting = || -> Vec<String> {
            let items = updates::Updates::read().unwrap().search("").into_iter();
            let names = items.filter_map(|item| match item.kind {
                ResultKind::Package { name, task: PackageTask::UpdateSome, .. } => Some(name),
                _ => None,
            });
            names.filter(|name| name != updates::SYSTEM).collect()
        };
        let before = waiting();
        println!("updates waiting: {before:?}");
        // Each system has another way to say which is which, so the last will do.
        if let Some(name) = before.last() {
            run(PackageTask::UpdateSome, name);
            let after = waiting();
            assert!(!after.contains(name), "{name} is still waiting");
            println!("updated {name}: {} waited, now {}", before.len(), after.len());
        }

        // What disappears has to be what was announced. This comes last, as
        // some systems can't install anything after it.
        let (name, program, list): (_, _, &[&str]) = match Manager::here().unwrap() {
            Manager::Apt => ("dpkg-dev", "dpkg-query", &["-W", "-f", "${db:Status-Status} ${Package}\n"]),
            Manager::Zypper { .. } => ("libzypp", "rpm", &["-qa", "--qf", "%{NAME}\n"]),
            // pacman, apk and xbps refuse this, and dnf also cleans up.
            _ => return,
        };
        let installed = || -> HashSet<String> {
            let list = output(program, list).unwrap();
            // dpkg goes on listing what left its settings behind.
            let kept = list.lines().filter(|line| !line.starts_with("config-files "));
            kept.map(|line| line.trim_start_matches("installed ").to_string()).collect()
        };
        let mut announced = plan(PackageTask::Remove, name, None).unwrap().also_removed;
        announced.push(name.to_string());
        announced.sort();
        let before = installed();
        run(PackageTask::Remove, name);
        let mut gone: Vec<_> = before.difference(&installed()).cloned().collect();
        gone.sort();
        println!("announced {announced:?}, gone {gone:?}");
        assert_eq!(gone, announced);
    }
}
