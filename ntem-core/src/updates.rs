//! Lists the software that has a newer version.
//!
//! On Arch and Tumbleweed the packages of the system belong together: a new one may need new
//! versions of others, and the package manager does not always notice when those are left
//! out. They can be chosen one by one, but the window warns about that.

use crate::{
    packages::{self, Manager, APK_LISTS, DNF_CACHE, DNF_CACHE_OPTION, ZYPPER_LISTS},
    terminal, PackageTask, ResultItem, ResultKind,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

/// Stands for all packages of the system. No package can have this name.
pub const SYSTEM: &str = "@@system";
/// Comes before the name of a single package of the system, to tell it from
/// one of the AUR.
pub const OF_SYSTEM: char = '@';
/// Asking again costs a download, so an answer is kept for a while.
const KEPT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, PartialEq)]
struct Update {
    name: String,
    versions: String,
    source: String,
    /// Part of a system whose packages belong together.
    together: bool,
}

pub struct Updates {
    updates: Vec<Update>,
    download: u64,
    /// How old the lists are, if they were not fetched for this.
    age: Option<Duration>,
    read_at: Instant,
    changed: Vec<Option<SystemTime>>,
}

impl Updates {
    pub fn read() -> Result<Self, String> {
        let manager = Manager::here().ok_or(packages::UNKNOWN)?;
        let mut age = None;
        let updates = match manager {
            Manager::Pacman => {
                let system = if terminal::is_installed("checkupdates") {
                    // It fetches the lists into a folder of its own.
                    ask("checkupdates", &["--nocolor"], &[2])
                        .map_err(|_| "Could not fetch the lists. Check the internet connection")?
                } else {
                    age = age_of_lists(manager);
                    ask("pacman", &["--color", "never", "-Qu"], &[1])?
                };
                let mut updates = read_pacman(&system, "System", true);
                if let Some(helper) = packages::aur_helper() {
                    // The rest is still worth showing without the AUR.
                    let aur = ask(helper, &["-Qua", "--color", "never"], &[1]).unwrap_or_default();
                    updates.extend(read_pacman(&aur, "AUR", false));
                }
                updates
            }
            Manager::Apt => {
                age = age_of_lists(manager);
                read_apt(&ask("apt", &["list", "--upgradable"], &[])?, &packages::system_name())
            }
            Manager::Dnf => {
                age = age_of_lists(manager);
                let new = dnf_updates("%{name}\\t%{evr}\\n", &[])?;
                let format = "%{NAME}\\t%{VERSION}-%{RELEASE}\\n";
                read_dnf(&new, &ask("rpm", &["-qa", "--qf", format], &[])?, &packages::system_name())
            }
            Manager::Zypper { rolling } => {
                age = age_of_lists(manager);
                let list = ask("zypper", &["--no-refresh", "-q", "-x", "list-updates"], &[])?;
                let source = if rolling { "System".to_string() } else { packages::system_name() };
                read_zypper(&list, &source, rolling)
            }
            Manager::Apk => {
                age = age_of_lists(manager);
                read_apk(&ask("apk", &["version", "-l", "<"], &[])?, &packages::system_name())
            }
            Manager::Xbps => {
                // This fetches the lists, but only for itself.
                let new = ask("xbps-install", &["-Mun"], &[])
                    .map_err(|_| "Could not fetch the lists. Check the internet connection")?;
                read_xbps(&new, &ask("xbps-query", &["-l"], &[])?, &packages::system_name())
            }
        };
        let system = updates.iter().any(|update| update.together);
        let names: Vec<_> =
            // Those of the system are counted as a whole.
            updates.iter().filter(|update| !update.together).map(|update| &*update.name).collect();
        let download = if updates.is_empty() { 0 } else { download(manager, system, &names) };
        let changed = packages::last_changes(manager);
        Ok(Self { updates, download, age, read_at: Instant::now(), changed })
    }

    pub fn is_current(&self) -> bool {
        self.read_at.elapsed() < KEPT
            && Manager::here().is_some_and(|here| self.changed == packages::last_changes(here))
    }

    /// What all of them download together, where it is the same for `name`.
    pub fn known_download(&self, task: PackageTask, name: &str) -> Option<u64> {
        let all = task == PackageTask::Update || name.split(' ').any(|word| word == SYSTEM);
        all.then_some(self.download)
    }

    /// The updates whose name holds `query`, after the choice to take them all.
    pub fn search(&self, query: &str) -> Vec<ResultItem> {
        let query = query.trim().to_lowercase();
        let matching = |update: &&Update| update.name.to_lowercase().contains(&query);
        let mut items = Vec::new();
        if query.is_empty() && !self.updates.is_empty() {
            let mut about = vec![count(self.updates.len())];
            if self.download > 0 {
                about.push(format!("{} MB to download", self.download.div_ceil(1_000_000)));
            }
            if let Some(days) = self.age.map(|age| age.as_secs() / 86400).filter(|days| *days > 0) {
                let days = if days == 1 { "a day".to_string() } else { format!("{days} days") };
                about.push(format!("last checked {days} ago"));
            }
            items.push(item("Update all", about.join(" · "), "", PackageTask::Update, ""));
            let system = self.updates.iter().filter(|update| update.together).count();
            if system > 0 {
                let about = format!("{}, best updated together", count(system));
                items.push(item("System", about, SYSTEM, PackageTask::UpdateSome, "System"));
            }
        }
        items.extend(self.updates.iter().filter(matching).map(|update| {
            let name = match update.together {
                true => &format!("{OF_SYSTEM}{}", update.name),
                false => &update.name,
            };
            let versions = update.versions.clone();
            item(&update.name, versions, name, PackageTask::UpdateSome, &update.source)
        }));
        items
    }
}

fn count(packages: usize) -> String {
    if packages == 1 { "1 package".to_string() } else { format!("{packages} packages") }
}

fn item(title: &str, about: String, name: &str, task: PackageTask, source: &str) -> ResultItem {
    ResultItem {
        title: title.to_string(),
        subtitle: Some(about),
        kind: ResultKind::Package { name: name.to_string(), task, source: source.to_string() },
    }
}

/// Runs a program that tells "nothing found" by ending with one of `nothing`.
fn ask(program: &str, arguments: &[&str], nothing: &[i32]) -> Result<String, String> {
    let answer = Command::new(program)
        .args(arguments)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not run {program}: {error}"))?;
    let found_nothing = answer.status.code().is_some_and(|code| nothing.contains(&code));
    if !answer.status.success() && !found_nothing {
        return Err(format!("{program} could not list the updates"));
    }
    Ok(String::from_utf8_lossy(&answer.stdout).into_owned())
}

fn age_of_lists(manager: Manager) -> Option<Duration> {
    let folder = Path::new(match manager {
        Manager::Pacman => "/var/lib/pacman/sync",
        Manager::Apt => "/var/lib/apt/lists",
        Manager::Dnf => DNF_CACHE,
        Manager::Zypper { .. } => ZYPPER_LISTS,
        Manager::Apk => APK_LISTS,
        Manager::Xbps => "/var/db/xbps",
    });
    let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let paths = inside.map(|entry| entry.path()).chain([folder.to_path_buf()]);
    let newest = paths.filter_map(|path| path.metadata().and_then(|data| data.modified()).ok()).max();
    newest?.elapsed().ok()
}

/// Reads "name 1.0-1 -> 1.1-1". What is set to stay ends with "[ignored]".
fn read_pacman(list: &str, source: &str, together: bool) -> Vec<Update> {
    list.lines()
        .filter(|line| !line.trim_end().ends_with(']'))
        .filter_map(|line| {
            let (name, versions) = line.trim().split_once(' ')?;
            let (old, new) = versions.split_once(" -> ")?;
            packages::is_safe(name).then(|| Update {
                name: name.to_string(),
                versions: format!("{} → {}", old.trim(), new.trim()),
                source: source.to_string(),
                together,
            })
        })
        .collect()
}

/// Reads "name/stable 1.1 amd64 [upgradable from: 1.0]".
fn read_apt(list: &str, source: &str) -> Vec<Update> {
    let mut seen = HashSet::new();
    list.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once('/')?;
            let new = rest.split(' ').nth(1)?;
            let old = rest.split_once("from: ")?.1.trim_end_matches(']');
            (packages::is_safe(name) && seen.insert(name)).then(|| Update {
                name: name.to_string(),
                versions: format!("{old} → {new}"),
                source: source.to_string(),
                together: false,
            })
        })
        .collect()
}

fn read_dnf(new: &str, installed: &str, source: &str) -> Vec<Update> {
    let installed: HashMap<_, _> =
        installed.lines().filter_map(|line| line.split_once('\t')).collect();
    let mut seen = HashSet::new();
    new.lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, _)| packages::is_safe(name) && seen.insert(*name))
        .map(|(name, new)| Update {
            name: name.to_string(),
            versions: match installed.get(name) {
                Some(old) => format!("{old} → {new}"),
                None => new.to_string(),
            },
            source: source.to_string(),
            together: false,
        })
        .collect()
}

/// Reads `<update kind="package" name="…" edition="new" … edition-old="old">`.
fn read_zypper(list: &str, source: &str, together: bool) -> Vec<Update> {
    let mut seen = HashSet::new();
    list.split("<update ")
        .skip(1)
        .filter_map(|update| {
            let update = format!(" {}", update.split('>').next()?);
            let value = |name| packages::attribute(&update, name);
            let (name, new) = (value("name")?, value("edition")?);
            let fits = value("kind")? == "package" && packages::is_safe(&name);
            (fits && seen.insert(name.clone())).then(|| Update {
                name,
                versions: match value("edition-old") {
                    Some(old) => format!("{old} → {new}"),
                    None => new,
                },
                source: source.to_string(),
                together,
            })
        })
        .collect()
}

/// Reads "name-1.0-r0    < 1.1-r0".
fn read_apk(list: &str, source: &str) -> Vec<Update> {
    list.lines()
        .filter_map(|line| {
            let (package, new) = line.split_once(" < ")?;
            let package = package.trim();
            let name = packages::name_in_apk(package).filter(|name| packages::is_safe(name))?;
            let old = &package[name.len() + 1..];
            Some(Update {
                name: name.to_string(),
                versions: format!("{old} → {}", new.trim()),
                source: source.to_string(),
                together: false,
            })
        })
        .collect()
}

/// Reads "name-1.1_1 update x86_64 …", with the old versions from the list of
/// what is installed: "ii name-1.0_1   description".
fn read_xbps(new: &str, installed: &str, source: &str) -> Vec<Update> {
    let parts = |package| {
        let name: &str = packages::name_in_xbps(package)?;
        Some((name, &package[name.len() + 1..]))
    };
    let installed: HashMap<_, _> =
        installed.lines().filter_map(|line| parts(line.split_whitespace().nth(1)?)).collect();
    new.lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            let (name, new) = parts(words.next()?)?;
            let fits = words.next()? == "update" && packages::is_safe(name);
            fits.then(|| Update {
                name: name.to_string(),
                versions: match installed.get(name) {
                    Some(old) => format!("{old} → {new}"),
                    None => new.to_string(),
                },
                source: source.to_string(),
                together: false,
            })
        })
        .collect()
}

fn dnf_updates(format: &str, names: &[&str]) -> Result<String, String> {
    let shared = Path::new(DNF_CACHE).is_dir();
    let cache = if shared { DNF_CACHE_OPTION } else { "-q" };
    let query = ["-q", "-C", cache, "repoquery", "--upgrades", "--latest-limit=1", "--qf", format];
    ask("dnf", &[&query[..], names].concat(), &[])
}

/// How many bytes these updates download, or 0 where that can't be told, as
/// for the AUR. Without `names`, apt and dnf count everything.
pub(crate) fn download(manager: Manager, system: bool, names: &[&str]) -> u64 {
    match manager {
        Manager::Pacman => {
            let single: Vec<_> = names.iter().filter_map(|n| n.strip_prefix(OF_SYSTEM)).collect();
            if !system && single.is_empty() {
                return 0;
            }
            // Where checkupdates leaves the lists.
            let folder = std::env::temp_dir().join(format!("checkup-db-{}", packages::user_id()));
            let folder = folder.to_string_lossy();
            let what = if system { "-Sup" } else { "-Sp" };
            let mut arguments = vec![what, "--print-format", "%s"];
            if Path::new(&*folder).is_dir() {
                arguments.extend(["--dbpath", &folder]);
            }
            if !system {
                arguments.push("--");
                arguments.extend(single);
            }
            let sizes = ask("pacman", &arguments, &[]).unwrap_or_default();
            sizes.lines().filter_map(|size| size.parse::<u64>().ok()).sum()
        }
        Manager::Apt => {
            let mut arguments = vec!["-qq", "--print-uris"];
            if names.is_empty() {
                arguments.push("upgrade");
            } else {
                arguments.extend(["install", "--only-upgrade", "--"]);
                arguments.extend(names);
            }
            packages::download_of_apt(&ask("apt-get", &arguments, &[]).unwrap_or_default())
        }
        Manager::Xbps => {
            let arguments = [&["-Mun", "--"][..], names].concat();
            packages::download_of_xbps(&ask("xbps-install", &arguments, &[]).unwrap_or_default())
        }
        // zypper only tells this to root, and apk not at all.
        Manager::Zypper { .. } | Manager::Apk => 0,
        Manager::Dnf => {
            let sizes = dnf_updates("%{name}\\t%{downloadsize}\\n", names).unwrap_or_default();
            let sizes: HashMap<_, _> =
                sizes.lines().filter_map(|line| line.split_once('\t')).collect();
            sizes.values().filter_map(|size| size.parse::<u64>().ok()).sum()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn updates(updates: Vec<Update>) -> Updates {
        let age = Some(Duration::from_secs(3 * 86400));
        Updates { updates, download: 1_500_000, age, read_at: Instant::now(), changed: Vec::new() }
    }

    #[test]
    fn keeps_the_system_of_arch_together() {
        let mut found = read_pacman("glibc 2.44-1 -> 2.44-2\nfoot 1-1 -> 1-2\nheld 1 -> 2 [ignored]\n", "System", true);
        found.extend(read_pacman("zed-git r1-1 -> r2-1\n", "AUR", false));
        let rows: Vec<_> = updates(found)
            .search("")
            .into_iter()
            .map(|item| match item.kind {
                ResultKind::Package { name, .. } => (item.title, name, item.subtitle.unwrap()),
                _ => panic!("expected a package"),
            })
            .collect();
        let row = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            rows,
            [
                row("Update all", "", "3 packages · 2 MB to download · last checked 3 days ago"),
                row("System", SYSTEM, "2 packages, best updated together"),
                row("glibc", "@glibc", "2.44-1 → 2.44-2"),
                row("foot", "@foot", "1-1 → 1-2"),
                row("zed-git", "zed-git", "r1-1 → r2-1"),
            ]
        );
    }

    #[test]
    fn lists_single_updates_of_apt_and_dnf() {
        let list = "Listing...\nvim/stable-security 2:9.1 amd64 [upgradable from: 2:9.0]\n";
        let found = updates(read_apt(list, "Debian")).search("vi");
        assert_eq!(found.len(), 1, "without the choice to take them all");
        assert_eq!(found[0].subtitle.as_deref(), Some("2:9.0 → 2:9.1"));
        let found = read_dnf("vim\t2-1\nvim\t2-1\n", "vim\t1-1\nbash\t5-1\n", "Fedora");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].versions, "1-1 → 2-1");
        assert!(updates(Vec::new()).search("").is_empty());
    }

    #[test]
    fn lists_single_updates_of_zypper_apk_and_xbps() {
        let versions = |found: &[Update]| -> Vec<String> {
            found.iter().map(|update| format!("{} {}", update.name, update.versions)).collect()
        };
        let zypper = "<update-list>\n<update kind=\"package\" name=\"vim\" edition=\"2-1\" arch=\"x86_64\" edition-old=\"1-1\"><summary>x</summary></update><update kind=\"patch\" name=\"p\" edition=\"1\"></update>";
        assert_eq!(versions(&read_zypper(zypper, "openSUSE", false)), ["vim 1-1 → 2-1"]);
        let apk = "Installed:          Available:\nmusl-utils-1.2.6-r7     < 1.2.6-r9 \n";
        assert_eq!(versions(&read_apk(apk, "Alpine")), ["musl-utils 1.2.6-r7 → 1.2.6-r9"]);
        let new = "base-files-0.147_1 update x86_64 https://x 2 1\nnew-1_1 install x86_64 https://x 2 1\n";
        let found = read_xbps(new, "ii base-files-0.146_1   Files\n", "Void");
        assert_eq!(versions(&found), ["base-files 0.146_1 → 0.147_1"]);
    }

    /// `packaging/build.sh` runs this on each system Ntem has a package for.
    #[test]
    #[ignore = "needs pacman, apt or dnf, and its lists of packages"]
    fn reads_the_packages_with_updates() {
        let started = Instant::now();
        let updates = Updates::read().unwrap();
        println!(
            "{} updates, {} bytes, lists {:?} old, in {:?}: {:?}",
            updates.updates.len(),
            updates.download,
            updates.age,
            started.elapsed(),
            updates.updates.iter().take(3).collect::<Vec<_>>(),
        );
        assert!(updates.is_current());
    }
}
