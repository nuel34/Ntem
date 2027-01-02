//! Ntem's own list of extensions: made from the `extensions` folder of this
//! repository by `packaging/extension-list.py`, and kept next to the packages.
//!
//! The list is signed with the key of Ntem's packages, which is part of Ntem, so
//! a list from anyone else is refused, wherever it comes from. Every file is
//! checked against the list before anything is put in place, and only folders that came from the list are ever replaced or removed.

use crate::{
    extensions::{load, read_extension},
    terminal::is_installed,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const ADDRESS: &str = "https://nuel34.github.io/Ntem/extensions";
const CODE: &str = "https://github.com/nuel34/Ntem/tree/main/extensions";
/// A folder to use instead, for trying out an extension before it is listed.
const LOCAL_LIST: &str = "NTEM_EXTENSION_LIST";
/// Marks a folder that came from the list, and holds its version.
const MARK: &str = ".from-ntem-list";

/// The same key as `ntem-signing-key.asc`, in the form that `gpgv` reads.
const KEY: &[u8] = include_bytes!("../../packaging/ntem-signing-key.gpg");

const MAX_LIST_BYTES: u64 = 1024 * 1024;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListedExtension {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub description: String,
    pub author: String,
    pub version: u32,
    pub command: Vec<String>,
    /// Programs that have to be on the computer already.
    pub needs: Vec<String>,
    /// Those of them that are not.
    #[serde(skip_deserializing)]
    pub missing: Vec<String>,
    #[serde(skip_serializing)]
    files: Vec<ListedFile>,
}

#[derive(Debug, Clone, Deserialize)]
struct ListedFile {
    path: String,
    sha256: String,
    executable: bool,
}

#[derive(Deserialize)]
struct List {
    extensions: Vec<ListedExtension>,
}

/// Gets the list. Entries that Ntem could not install safely are left out.
pub fn fetch() -> Result<Vec<ListedExtension>, String> {
    let get = |name: &str| {
        get(name, MAX_LIST_BYTES)
            .map_err(|error| format!("Could not get the list of extensions. {error}"))
    };
    let data = get("index.json")?;
    // A folder of your own needs no signature.
    if std::env::var_os(LOCAL_LIST).is_none() {
        check_signature(&data, &get("index.json.sig")?, KEY)?;
    }
    read(&data)
}

/// Whether `signature` was made for `data` with the one key in `key`.
fn check_signature(data: &[u8], signature: &[u8], key: &[u8]) -> Result<(), String> {
    if !is_installed("gpgv") {
        return Err("Checking the list of extensions needs gpgv, which is not installed".to_string());
    }
    let run = || -> std::io::Result<bool> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let folder =
            std::env::temp_dir().join(format!("ntem-signature-{}-{time}", std::process::id()));
        // This fails if someone else has made it.
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let folder = Unfinished(folder);
        let (keys, signed) = (folder.0.join("key.gpg"), folder.0.join("list.sig"));
        fs::write(&keys, key)?;
        fs::write(&signed, signature)?;
        let mut child = Command::new("gpgv")
            .arg("--homedir")
            .arg(&folder.0)
            .arg("--keyring")
            .arg(&keys)
            .arg(&signed)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // It may stop reading once it knows that the signature is wrong.
        let _ = child.stdin.take().expect("stdin is piped").write_all(data);
        Ok(child.wait()?.success())
    };
    match run() {
        Ok(true) => Ok(()),
        Ok(false) => Err("The list of extensions is not signed by Ntem, so it is not used. \
                          Try again later"
            .to_string()),
        Err(error) => Err(format!("Could not check the list of extensions: {error}")),
    }
}

fn read(data: &[u8]) -> Result<Vec<ListedExtension>, String> {
    let list: List = serde_json::from_slice(data)
        .map_err(|error| format!("Could not read the list of extensions: {error}"))?;
    Ok(list
        .extensions
        .into_iter()
        .filter(|extension| match check(extension) {
            Ok(()) => true,
            Err(reason) => {
                eprintln!("Left out the extension {:?}: {reason}", extension.id);
                false
            }
        })
        .map(|mut extension| {
            extension.missing = extension
                .needs
                .iter()
                .filter(|program| !is_installed(program))
                .cloned()
                .collect();
            extension
        })
        .collect())
}

/// The name becomes a folder, so nothing but plain names will do.
fn check_id(id: &str) -> Result<(), String> {
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    if id.is_empty() || id.len() > 40 || id.starts_with('-') || !id.bytes().all(plain) {
        return Err("Its name is not allowed".to_string());
    }
    Ok(())
}

fn check(extension: &ListedExtension) -> Result<(), String> {
    check_id(&extension.id)?;
    if extension.files.is_empty() || extension.files.len() > MAX_FILES {
        return Err("It has no files, or too many".to_string());
    }
    for file in &extension.files {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
        // Names that start with a dot rule out "..", and Ntem's own mark.
        let allowed = |part: &str| !part.is_empty() && !part.starts_with('.') && part.bytes().all(plain);
        if file.path.len() > 200 || !file.path.split('/').all(allowed) {
            return Err(format!("The file name {:?} is not allowed", file.path));
        }
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!("{} has no usable checksum", file.path));
        }
    }
    Ok(())
}

/// Gets one file of the list.
fn get(name: &str, limit: u64) -> Result<Vec<u8>, String> {
    match std::env::var_os(LOCAL_LIST) {
        Some(folder) => {
            let path = Path::new(&folder).join(name);
            fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
        }
        None => download(&format!("{ADDRESS}/{name}"), limit),
    }
}

fn download(address: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut child = Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "20", "-A", "ntem", address])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("stdout is piped")
        .take(limit + 1)
        .read_to_end(&mut data);
    let too_big = data.len() as u64 > limit;
    if too_big {
        let _ = child.kill();
    }
    let finished = child.wait().is_ok_and(|status| status.success());
    if too_big {
        return Err("The download is larger than allowed.".to_string());
    }
    if read.is_err() || !finished {
        return Err("Check the internet connection.".to_string());
    }
    Ok(data)
}

/// The version of an extension that came from the list.
pub(crate) fn installed_version(dir: &Path) -> Option<u32> {
    fs::read_to_string(dir.join(MARK)).ok()?.trim().parse().ok()
}

/// Puts a listed extension in `folder`, in place of an older version of it.
pub fn install(folder: &Path, extension: &ListedExtension) -> Result<(), String> {
    install_with(folder, extension, |hash| get(&format!("files/{hash}"), MAX_FILE_BYTES))
}

fn install_with(
    folder: &Path,
    extension: &ListedExtension,
    get: impl Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    check(extension)?;
    let target = folder.join(&extension.id);
    if target.symlink_metadata().is_ok() && installed_version(&target).is_none() {
        return Err(format!(
            "You have a folder of your own named \"{}\" in the extensions folder",
            extension.id
        ));
    }
    let same_keyword = load(folder).extensions.into_iter().find(|other| {
        other.id != extension.id && other.keyword.to_lowercase() == extension.keyword.to_lowercase()
    });
    if let Some(other) = same_keyword {
        return Err(format!(
            "{} already uses the keyword \"{}\"",
            other.name, extension.keyword
        ));
    }

    let mut files = Vec::new();
    for file in &extension.files {
        let data = get(&file.sha256.to_lowercase())
            .map_err(|error| format!("Could not get {}. {error}", extension.name))?;
        if !format!("{:x}", Sha256::digest(&data)).eq_ignore_ascii_case(&file.sha256) {
            return Err(format!(
                "{} was not installed: {} is not the file that was listed",
                extension.name, file.path
            ));
        }
        files.push((file, data));
    }

    let failed = |error: std::io::Error| format!("Could not save {}: {error}", extension.name);
    let new = Unfinished::create(folder.join(format!(".{}.new", extension.id))).map_err(failed)?;
    for (file, data) in files {
        let path = new.0.join(&file.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        fs::write(&path, data).map_err(failed)?;
        let mode = if file.executable { 0o755 } else { 0o644 };
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).map_err(failed)?;
    }
    fs::write(new.0.join(MARK), extension.version.to_string()).map_err(failed)?;

    // What was shown before installing has to be what runs afterwards.
    let saved = read_extension(&extension.id, new.0.clone())?;
    if saved.command != extension.command || saved.keyword != extension.keyword {
        return Err(format!(
            "{} was not installed: it is not what the list says it is",
            extension.name
        ));
    }

    let old = set_aside(folder, &extension.id).map_err(failed)?;
    if let Err(error) = fs::rename(&new.0, &target) {
        if let Some(mut old) = old {
            let _ = fs::rename(&old.0, &target);
            old.0 = PathBuf::new();
        }
        return Err(failed(error));
    }
    Ok(())
}

/// Removes an extension that came from the list.
pub fn remove(folder: &Path, id: &str) -> Result<(), String> {
    check_id(id)?;
    if installed_version(&folder.join(id)).is_none() {
        return Err("Only extensions from the list can be removed here".to_string());
    }
    set_aside(folder, id)
        .map(drop)
        .map_err(|error| format!("Could not remove {id}: {error}"))
}

/// Takes a folder out of use at once. It is deleted when this is dropped.
fn set_aside(folder: &Path, id: &str) -> std::io::Result<Option<Unfinished>> {
    let target = folder.join(id);
    if target.symlink_metadata().is_err() {
        return Ok(None);
    }
    let old = Unfinished::create(folder.join(format!(".{id}.old")))?;
    // Renaming onto an empty folder replaces it.
    fs::rename(target, &old.0)?;
    Ok(Some(old))
}

/// A folder that is deleted again unless it was renamed.
struct Unfinished(PathBuf);

impl Unfinished {
    fn create(path: PathBuf) -> std::io::Result<Self> {
        if path.symlink_metadata().is_ok() {
            fs::remove_dir_all(&path)?;
        }
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

/// Where the code of a listed extension can be read.
pub fn code_page(id: &str) -> Result<String, String> {
    check_id(id)?;
    Ok(format!("{CODE}/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ntem-list-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const MANIFEST: &str = r#"{"name":"Demo","keyword":"demo","command":["./demo"]}"#;

    fn listed(id: &str, version: u32, files: &[(&str, &str)]) -> ListedExtension {
        let files: Vec<_> = files
            .iter()
            .map(|(path, text)| {
                serde_json::json!({
                    "path": path,
                    "sha256": format!("{:x}", Sha256::digest(text)),
                    "executable": *path == "demo",
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "Demo", "keyword": "demo", "description": "", "author": "Someone",
            "version": version, "command": ["./demo"], "needs": [], "files": files,
        }))
        .unwrap()
    }

    fn give(texts: &[&str]) -> impl Fn(&str) -> Result<Vec<u8>, String> {
        let texts: Vec<_> = texts.iter().map(|text| text.to_string()).collect();
        move |hash| {
            texts
                .iter()
                .find(|text| format!("{:x}", Sha256::digest(text)) == hash)
                .map(|text| text.clone().into_bytes())
                .ok_or_else(|| "not there".to_string())
        }
    }

    #[test]
    fn installs_updates_and_removes() {
        let folder = Temporary::new("install");
        let first = listed("demo", 1, &[("extension.json", MANIFEST), ("demo", "one"), ("old/a", "a")]);
        install_with(&folder.0, &first, give(&[MANIFEST, "one", "a"])).unwrap();
        let loaded = load(&folder.0);
        assert!(loaded.problems.is_empty());
        assert_eq!(loaded.extensions[0].listed_version, Some(1));
        let mode = fs::metadata(folder.0.join("demo/demo")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);

        let second = listed("demo", 2, &[("extension.json", MANIFEST), ("demo", "two")]);
        install_with(&folder.0, &second, give(&[MANIFEST, "two"])).unwrap();
        assert_eq!(load(&folder.0).extensions[0].listed_version, Some(2));
        assert_eq!(fs::read_to_string(folder.0.join("demo/demo")).unwrap(), "two");
        assert!(!folder.0.join("demo/old").exists());
        assert_eq!(folder.names(), ["demo"]);

        remove(&folder.0, "demo").unwrap();
        assert!(folder.names().is_empty());
    }

    #[test]
    fn a_failed_update_leaves_the_old_version() {
        let folder = Temporary::new("failed");
        let first = listed("demo", 1, &[("extension.json", MANIFEST), ("demo", "one")]);
        install_with(&folder.0, &first, give(&[MANIFEST, "one"])).unwrap();

        let second = listed("demo", 2, &[("extension.json", MANIFEST), ("demo", "two")]);
        assert!(install_with(&folder.0, &second, give(&[MANIFEST])).is_err());
        let changed = |_: &str| Ok(b"something else".to_vec());
        let error = install_with(&folder.0, &second, changed).unwrap_err();
        assert!(error.contains("not the file that was listed"), "{error}");

        // The list says one command and the extension another.
        let other = MANIFEST.replace("./demo", "./other");
        let third = listed("demo", 3, &[("extension.json", &other), ("demo", "two")]);
        let error = install_with(&folder.0, &third, give(&[&other, "two"])).unwrap_err();
        assert!(error.contains("not what the list says"), "{error}");

        assert_eq!(load(&folder.0).extensions[0].listed_version, Some(1));
        assert_eq!(folder.names(), ["demo"]);
    }

    #[test]
    fn leaves_folders_of_your_own_alone() {
        let folder = Temporary::new("own");
        fs::create_dir(folder.0.join("demo")).unwrap();
        fs::write(folder.0.join("demo/extension.json"), MANIFEST).unwrap();
        let files = [("extension.json", MANIFEST), ("demo", "one")];
        let give = give(&[MANIFEST, "one"]);
        assert!(install_with(&folder.0, &listed("demo", 1, &files), &give).is_err());
        assert!(remove(&folder.0, "demo").is_err());
        // The same keyword in a folder with another name.
        let error = install_with(&folder.0, &listed("demo-2", 1, &files), &give).unwrap_err();
        assert!(error.contains("already uses the keyword"), "{error}");
        assert_eq!(folder.names(), ["demo"]);
        assert!(remove(&folder.0, "../demo").is_err());
    }

    #[test]
    fn leaves_out_names_that_lead_elsewhere() {
        for path in ["../a", "/a", "a/../b", "a//b", ".from-ntem-list", "a b", ""] {
            assert!(check(&listed("demo", 1, &[(path, "")])).is_err(), "{path}");
        }
        for id in ["", "..", "a/b", ".a", "-a", "A"] {
            assert!(check(&listed(id, 1, &[("a", "")])).is_err(), "{id}");
        }
        assert!(check(&listed("demo", 1, &[("a/b_c-d.py", "")])).is_ok());
    }

    /// Makes a key of its own, and signs with the script that signs the real list.
    #[test]
    fn only_a_list_signed_by_ntem_will_do() {
        if !["gpg", "gpgv", "bash"].into_iter().all(is_installed) {
            return;
        }
        let work = Temporary::new("signature");
        let home = work.0.join("gpg");
        fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
        let gpg = |arguments: &[&str]| {
            let output = Command::new("gpg")
                .args(["--batch", "--quiet", "--passphrase", ""])
                .args(arguments)
                .env("GNUPGHOME", &home)
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            output.stdout
        };
        gpg(&["--quick-generate-key", "test", "ed25519", "sign", "1d"]);
        let key = gpg(&["--export", "test"]);
        let public = work.0.join("test.asc");
        fs::write(&public, gpg(&["--armor", "--export", "test"])).unwrap();
        let secret = String::from_utf8(gpg(&["--armor", "--export-secret-keys", "test"])).unwrap();
        let _ = Command::new("gpgconf").args(["--kill", "all"]).env("GNUPGHOME", &home).status();

        let list = br#"{"extensions": []}"#;
        fs::write(work.0.join("index.json"), list).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let signed = Command::new("bash")
            .arg(root.join("packaging/sign-list.sh"))
            .arg(&work.0)
            .env("PUBLIC_KEY", &public)
            .env("SIGNING_KEY", secret)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        let signature = fs::read(work.0.join("index.json.sig")).unwrap();

        check_signature(list, &signature, &key).unwrap();
        let wrong = |data: &[u8], signature: &[u8], key: &[u8]| {
            let error = check_signature(data, signature, key).unwrap_err();
            assert!(error.contains("not signed by Ntem"), "{error}");
        };
        wrong(br#"{"extensions": [1]}"#, &signature, &key);
        wrong(list, &signature, KEY);
        wrong(list, b"", &key);
        wrong(list, b"<html>Not found</html>", &key);
    }

    /// The key is there twice, for people and for `gpgv`.
    #[test]
    fn knows_the_key_that_people_are_told_to_trust() {
        if !is_installed("gpg") {
            return;
        }
        let asked = Command::new("gpg")
            .args(["--batch", "--dearmor", "--output", "-"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/ntem-signing-key.asc"))
            .output()
            .unwrap();
        assert!(asked.status.success() && asked.stdout == KEY);
    }

    #[test]
    fn every_extension_of_the_repository_can_be_installed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let made = Temporary::new("made");
        let site = made.0.join("site");
        let status = Command::new("python3")
            .arg(root.join("packaging/extension-list.py"))
            .args([&root.join("extensions"), &site])
            .status()
            .unwrap();
        assert!(status.success());

        let list = read(&fs::read(site.join("index.json")).unwrap()).unwrap();
        assert_eq!(list.len(), fs::read_dir(root.join("extensions")).unwrap().count());
        let folder = Temporary::new("all");
        for extension in &list {
            install_with(&folder.0, extension, |hash| {
                fs::read(site.join("files").join(hash)).map_err(|error| error.to_string())
            })
            .unwrap();
        }
        let loaded = load(&folder.0);
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.extensions.len(), list.len());
    }
}
