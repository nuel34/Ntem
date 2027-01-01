//! Tells when a newer Ntem is out. Asks GitHub at most once a day, and only
//! says so: nothing is downloaded or installed.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const ADDRESS: &str = "https://api.github.com/repos/nuel34/Ntem/releases/latest";
/// Where people get the new version.
pub const PAGE: &str = "https://github.com/nuel34/Ntem/releases/latest";
const DAY: u64 = 86_400;
/// How long to wait after a try that failed, such as without a connection.
const RETRY: u64 = 3_600;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Answer {
    /// When to ask again, in seconds since 1970.
    ask_again_at: u64,
    newest: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

type Version = [u32; 3];

/// Reads `1.2.3` or `v1.2.3`, and nothing else.
fn parse(text: &str) -> Option<Version> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut number = || parts.next()?.parse().ok();
    let version = [number()?, number()?, number()?];
    parts.next().is_none().then_some(version)
}

/// The newest version, if it is newer than `current`.
pub fn newer_than(current: &str, cache: &Path) -> Option<String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    newer_at(current, cache, now, fetch)
}

fn newer_at(
    current: &str,
    cache: &Path,
    now: u64,
    fetch: impl FnOnce() -> Option<Version>,
) -> Option<String> {
    let mut answer: Answer = fs::read(cache)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    // A time further away than a day comes from a clock that was wrong.
    if answer.ask_again_at <= now || answer.ask_again_at > now + DAY {
        match fetch() {
            Some([major, minor, patch]) => {
                answer.newest = Some(format!("{major}.{minor}.{patch}"));
                answer.ask_again_at = now + DAY;
            }
            None => answer.ask_again_at = now + RETRY,
        }
        if let Some(folder) = cache.parent() {
            let _ = fs::create_dir_all(folder);
        }
        if let Ok(data) = serde_json::to_vec(&answer) {
            let _ = fs::write(cache, data);
        }
    }
    answer
        .newest
        .filter(|newest| parse(newest) > parse(current))
}

fn fetch() -> Option<Version> {
    let output = Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "6", "--max-filesize", "200000"])
        .args(["-A", "ntem", ADDRESS])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let release: Release = serde_json::from_slice(&output.stdout).ok()?;
    parse(&release.tag_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_plain_versions() {
        assert_eq!(parse("v0.7.0"), Some([0, 7, 0]));
        assert_eq!(parse("1.20.3"), Some([1, 20, 3]));
        for wrong in ["", "v1", "1.2", "1.2.3.4", "1.2.3-beta", "1.2.x", "<b>1.2.3"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn asks_once_a_day_and_keeps_the_answer() {
        let cache = std::env::temp_dir().join(format!("ntem-version-{}.json", std::process::id()));
        let _ = fs::remove_file(&cache);
        let never = || -> Option<Version> { panic!("asked too soon") };
        let now = 1_800_000_000;
        let found = Some("0.10.0".to_string());

        // Without a connection it waits an hour.
        assert_eq!(newer_at("0.9.0", &cache, now, || None), None);
        assert_eq!(newer_at("0.9.0", &cache, now + RETRY - 1, never), None);
        // 0.10 comes after 0.9.
        let now = now + RETRY;
        assert_eq!(newer_at("0.9.0", &cache, now, || Some([0, 10, 0])), found);
        assert_eq!(newer_at("0.9.0", &cache, now + DAY - 1, never), found);
        // It is gone once the new version runs, without asking again.
        assert_eq!(newer_at("0.10.0", &cache, now + 1, never), None);
        assert_eq!(newer_at("0.11.0", &cache, now + 1, never), None);
        // A failure later on does not lose what was known.
        assert_eq!(newer_at("0.9.0", &cache, now + DAY, || None), found);
        // The clock was set back.
        assert_eq!(newer_at("0.9.0", &cache, 1_000, || Some([0, 10, 0])), found);
        fs::remove_file(cache).unwrap();
    }
}
