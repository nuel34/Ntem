//! What this computer is and what runs on it, read from files that every Linux
//! system has. What a system does not tell is left out.

use crate::{rank::Ranker, ResultItem, ResultKind};
use std::{collections::HashSet, fs, path::Path, process::Command};

pub fn search(query: &str) -> Vec<ResultItem> {
    let details = details();
    let query = query.trim();
    let ranker = Ranker::new(query);
    let all: Vec<_> = details.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    let mut items: Vec<_> = details
        .into_iter()
        .filter(|(name, value)| {
            query.is_empty() || ranker.score(name, &[value.clone()], 0.0).is_some()
        })
        .map(|(name, value)| item(&name, value.clone(), value))
        .collect();
    if query.is_empty() {
        items.push(item("Copy everything", "To ask for help, for example".into(), all.join("\n")));
    }
    items
}

fn item(title: &str, subtitle: String, text: String) -> ResultItem {
    ResultItem {
        title: title.to_string(),
        subtitle: Some(subtitle),
        kind: ResultKind::Detail { text },
    }
}

fn details() -> Vec<(String, String)> {
    let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
    let variable = |name| std::env::var(name).unwrap_or_default();
    let board = |name| read(&format!("/sys/class/dmi/id/{name}"));
    let computer = model(&board("sys_vendor"), &board("product_name"), &board("product_version"))
        // Small computers with an ARM processor have this instead.
        .or_else(|| known(read("/proc/device-tree/model").trim_end_matches('\0')));
    let mut details = vec![
        ("Computer", computer),
        ("Name", known(&read("/proc/sys/kernel/hostname"))),
        ("Processor", processor(&read("/proc/cpuinfo"))),
        ("Graphics", graphics()),
        ("Memory", memory(&read("/proc/meminfo"))),
    ];
    let storage = storage(&read("/proc/mounts"));
    details.extend(storage.into_iter().map(|line| ("Storage", Some(line))));
    details.extend([
        ("System", system(&read("/etc/os-release"))),
        (
            "Kernel",
            known(&read("/proc/sys/kernel/osrelease"))
                .map(|kernel| format!("Linux {kernel}, {}", std::env::consts::ARCH)),
        ),
        ("Desktop", desktop(&variable("XDG_CURRENT_DESKTOP"), &variable("XDG_SESSION_TYPE"))),
        ("On for", uptime(&read("/proc/uptime"))),
    ]);
    details.into_iter().filter_map(|(name, value)| Some((name.to_string(), value?))).collect()
}

/// Leaves out what makers forgot to fill in.
fn known(value: &str) -> Option<String> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let empty = [
        "", "none", "default string", "system manufacturer", "system product name",
        "system version", "to be filled by o.e.m.", "not applicable", "not specified", "o.e.m.",
        "unknown", "invalid",
    ];
    (!empty.contains(&value.to_lowercase().as_str())).then_some(value)
}

fn model(maker: &str, product: &str, version: &str) -> Option<String> {
    let mut maker = known(maker).unwrap_or_default();
    for end in [" Inc.", ", Inc", " Corporation", " Corp.", " Co., Ltd.", " COMPUTER INC."] {
        maker = maker.trim_end_matches(end).to_string();
    }
    // Lenovo has a number there, and the name people know under "version".
    let product = match maker.eq_ignore_ascii_case("lenovo") {
        true => known(version).or_else(|| known(product)),
        false => known(product),
    }?;
    let named = product.to_lowercase().starts_with(&maker.to_lowercase());
    Some(if named { product } else { format!("{maker} {product}") })
}

fn processor(info: &str) -> Option<String> {
    let values = |wanted: &'static str| {
        info.lines().filter_map(move |line| {
            let (name, value) = line.split_once(':')?;
            (name.trim() == wanted).then(|| value.trim())
        })
    };
    let name = values("model name").next().or_else(|| values("Hardware").next());
    let name = name.map(|name| name.replace("(R)", "").replace("(TM)", "").replace(" CPU", ""));
    let name = name.and_then(|name| known(name.split(" @ ").next()?));
    let threads = values("processor").count();
    let cores: HashSet<_> = values("physical id").zip(values("core id")).collect();
    let count = match (cores.len(), threads) {
        (0, 0) => None,
        (0, threads) => Some(format!("{threads} cores")),
        (cores, threads) if cores < threads => Some(format!("{cores} cores, {threads} threads")),
        (cores, _) => Some(format!("{cores} cores")),
    };
    let parts: Vec<_> = [name, count].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn graphics() -> Option<String> {
    let lists =
        ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"];
    // This list of names is not all in UTF-8.
    let list = lists.iter().find_map(|path| fs::read(path).ok()).unwrap_or_default();
    let list = String::from_utf8_lossy(&list);
    let mut cards: Vec<_> = fs::read_dir("/sys/bus/pci/devices")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|device| {
            let read = |name| fs::read_to_string(device.path().join(name)).ok();
            // Class 03 is for what shows a picture.
            read("class")?.starts_with("0x03").then_some(())?;
            let id = |name| Some(read(name)?.trim().trim_start_matches("0x").to_string());
            card(&list, &id("vendor")?, &id("device")?)
        })
        .collect();
    cards.sort();
    (!cards.is_empty()).then(|| cards.join(" and "))
}

/// Looks a card up in the list, where the devices of a maker are set in below it.
fn card(list: &str, maker: &str, device: &str) -> Option<String> {
    let brand = match maker {
        "8086" => "Intel",
        "10de" => "NVIDIA",
        "1002" => "AMD",
        _ => "",
    };
    let mut lines = list.lines().skip_while(|line| !line.starts_with(&format!("{maker}  ")));
    let full = lines.next().and_then(|line| line.split_once("  ")).map_or("", |(_, name)| name);
    let start = format!("\t{device}  ");
    let name = lines
        .take_while(|line| line.starts_with(['\t', '#']) || line.is_empty())
        .find_map(|line| line.strip_prefix(&start));
    // "GP107M [GeForce GTX 1050 Mobile]" has the name on the box in brackets.
    let name = name.map(|name| match name.split_once('[').and_then(|(_, rest)| rest.split_once(']')) {
        Some((sold_as, _)) => sold_as,
        None => name,
    });
    let brand = if brand.is_empty() { full } else { brand };
    match (brand, name) {
        ("", _) => None,
        (brand, Some(name)) => Some(format!("{brand} {name}")),
        (brand, None) => Some(format!("{brand} graphics")),
    }
}

fn memory(info: &str) -> Option<String> {
    let size = |name: &str| {
        let line = info.lines().find_map(|line| line.strip_prefix(name))?;
        line.split_whitespace().next()?.parse::<f64>().ok().map(|kib| kib / 1024.0 / 1024.0)
    };
    let total = size("MemTotal:")?;
    let used = size("MemAvailable:").map(|free| format!(", {:.1} GB in use", total - free));
    Some(format!("{total:.1} GB{}", used.unwrap_or_default()))
}

/// The disks in use, without those over a network, which may not answer.
fn places(mounts: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut places = vec!["/".to_string()];
    for line in mounts.lines() {
        let mut words = line.split(' ');
        let (Some(device), Some(place)) = (words.next(), words.next()) else { continue };
        if place == "/" {
            seen.insert(device);
        }
    }
    for line in mounts.lines() {
        let mut words = line.split(' ');
        let (Some(device), Some(place)) = (words.next(), words.next()) else { continue };
        let starts = |folder: &str| Path::new(place).starts_with(folder);
        let disk = device.starts_with("/dev/") && !device.starts_with("/dev/loop");
        let small = starts("/boot") || starts("/efi") || starts("/etc") || starts("/snap");
        if disk && !small && seen.insert(device) {
            // How spaces are written there.
            places.push(place.replace("\\040", " "));
        }
    }
    places
}

fn storage(mounts: &str) -> Vec<String> {
    let places = places(mounts);
    let sizes = Command::new("df").args(["-P", "-k", "--"]).args(&places).env("LC_ALL", "C").output();
    let sizes = sizes.map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned());
    read_sizes(&sizes.unwrap_or_default())
}

/// Reads "/dev/sda1  1000  400  600  40% /home".
fn read_sizes(list: &str) -> Vec<String> {
    let lines = list.lines().skip(1).filter_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let at = words.iter().position(|word| word.ends_with('%') && word.len() > 1)?;
        let size = |back: usize| {
            let kib = words.get(at.checked_sub(back)?)?.parse::<f64>().ok()?;
            Some(kib * 1024.0 / 1e9)
        };
        let (total, free) = (size(3)?, size(1)?);
        let place = words[at + 1..].join(" ");
        let place = if place == "/" { String::new() } else { format!(" on {place}") };
        Some(format!("{free:.0} GB free of {total:.0} GB{place}"))
    });
    lines.collect()
}

fn system(release: &str) -> Option<String> {
    let field = |name: &str| {
        let value = release.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='))?;
        known(value.trim_matches(['"', '\'']))
    };
    let name = field("PRETTY_NAME").or_else(|| field("NAME"))?;
    let version = field("VERSION_ID").filter(|_| !name.contains(|letter: char| letter.is_ascii_digit()));
    Some(version.map_or(name.clone(), |version| format!("{name} {version}")))
}

/// "ubuntu:GNOME" goes from the special to the general.
fn desktop(names: &str, session: &str) -> Option<String> {
    let name = known(names.rsplit(':').next()?)?;
    Some(match session {
        "wayland" => format!("{name}, Wayland"),
        "x11" => format!("{name}, X11"),
        _ => name,
    })
}

fn uptime(text: &str) -> Option<String> {
    let minutes = text.split('.').next()?.trim().parse::<u64>().ok()? / 60;
    let count = |number: u64, unit: &str| match number {
        0 => None,
        1 => Some(format!("1 {unit}")),
        _ => Some(format!("{number} {unit}s")),
    };
    let (days, hours) = (minutes / 1440, minutes / 60 % 24);
    let parts = [count(days, "day"), count(hours, "hour"), count(minutes % 60, "minute")];
    let parts: Vec<_> = parts.into_iter().flatten().take(2).collect();
    Some(if parts.is_empty() { "less than a minute".into() } else { parts.join(", ") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_computer() {
        let of = |maker, product, version| model(maker, product, version).unwrap_or_default();
        assert_eq!(of("Dell Inc.\n", "Latitude 5590\n", "\n"), "Dell Latitude 5590");
        assert_eq!(of("LENOVO", "20KH006", "ThinkPad X1 Carbon 6th"), "LENOVO ThinkPad X1 Carbon 6th");
        assert_eq!(of("HP", "HP EliteBook 840 G5", ""), "HP EliteBook 840 G5");
        assert_eq!(model("System manufacturer", "System Product Name", ""), None);
    }

    #[test]
    fn describes_the_parts() {
        let thread = |number, core| {
            format!("processor\t: {number}\nmodel name\t: Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz\nphysical id\t: 0\ncore id\t\t: {core}\n\n")
        };
        let info = [thread(0, 0), thread(1, 1), thread(2, 0), thread(3, 1)].concat();
        assert_eq!(processor(&info).unwrap(), "Intel Core i5-8250U, 2 cores, 4 threads");
        assert_eq!(processor("processor : 0\nprocessor : 1\n").unwrap(), "2 cores");
        assert_eq!(processor(""), None);
        let list = "10de  NVIDIA Corporation\n\t1c8d  GP107M [GeForce GTX 1050 Mobile]\n\t\t1028 07be  X\n8086  Intel Corporation\n\t5917  UHD Graphics 620\n";
        assert_eq!(card(list, "8086", "5917").unwrap(), "Intel UHD Graphics 620");
        assert_eq!(card(list, "10de", "1c8d").unwrap(), "NVIDIA GeForce GTX 1050 Mobile");
        assert_eq!(card(list, "10de", "5917").unwrap(), "NVIDIA graphics");
        assert_eq!(card("", "1234", "1"), None);
        let info = "MemTotal:  16777216 kB\nMemFree: 1 kB\nMemAvailable:  8388608 kB\n";
        assert_eq!(memory(info).unwrap(), "16.0 GB, 8.0 GB in use");
    }

    #[test]
    fn lists_each_disk_once() {
        let mounts = "/dev/mapper/root / btrfs rw 0 0\nproc /proc proc rw 0 0\n/dev/mapper/root /home btrfs rw 0 0\n/dev/sda1 /boot vfat rw 0 0\nnas:/x /mnt/nas nfs rw 0 0\n/dev/sdb1 /run/media/me/My\\040disk ext4 rw 0 0\n/dev/loop0 /snap/a squashfs ro 0 0\n";
        assert_eq!(places(mounts), ["/", "/run/media/me/My disk"]);
        let sizes = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/a 71401472 31507248 38162944 46% /\n/dev/b 1000000 0 1000000 0% /run/media/me/My disk\n";
        let expected = ["39 GB free of 73 GB", "1 GB free of 1 GB on /run/media/me/My disk"];
        assert_eq!(read_sizes(sizes), expected);
    }

    #[test]
    fn describes_the_system() {
        let of = |release| system(release).unwrap();
        assert_eq!(of("PRETTY_NAME=\"Omarchy\"\nVERSION_ID=\"4.6.3\""), "Omarchy 4.6.3");
        assert_eq!(of("PRETTY_NAME=\"Ubuntu 26.04 LTS\"\nVERSION_ID=\"26.04\""), "Ubuntu 26.04 LTS");
        assert_eq!(desktop("ubuntu:GNOME", "wayland").unwrap(), "GNOME, Wayland");
        assert_eq!(desktop("", "tty"), None);
        assert_eq!(uptime("11998.48 80075.34\n").unwrap(), "3 hours, 19 minutes");
        assert_eq!(uptime("90061.0 1").unwrap(), "1 day, 1 hour");
        assert_eq!(uptime("12.0 1").unwrap(), "less than a minute");
    }

    #[test]
    fn finds_a_single_detail() {
        assert!(search("").last().is_some_and(|item| item.title == "Copy everything"));
        assert_eq!(search("kernel")[0].title, "Kernel");
        assert!(search("zzqqxx").is_empty());
    }
}
