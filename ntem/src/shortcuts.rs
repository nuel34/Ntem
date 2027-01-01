//! Keyboard shortcuts that open an app or a command from anywhere.
//!
//! Hyprland and Sway are asked to run `ntem --open <item>` for the keys, for as
//! long as they run; their configuration files stay as they are. On X11, Ntem
//! listens for the keys itself. Other desktops do not let apps do this, but
//! their own keyboard settings can run the same command.

use crate::{
    hyper,
    settings::{HotkeyPreference, HyperTap, Shortcut},
    windows::{desktop, run, Desktop},
};
use ntem_core::web_search::encode_path;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{ConnectionExt, GrabMode, ModMask},
        Event,
    },
    rust_connection::RustConnection,
};

type Open = Arc<dyn Fn(&str) + Send + Sync>;

/// Key codes of X11 and Wayland are this much higher than those of Linux.
const KEYCODE_OFFSET: u16 = 8;
const WATCH_RETRY: Duration = Duration::from_secs(5);

pub struct Shortcuts {
    bound: Arc<Mutex<Vec<Shortcut>>>,
    open: Open,
    x11: OnceLock<Arc<RustConnection>>,
    watching: OnceLock<()>,
    /// What a tap of the Hyper key does, if Caps Lock is one.
    hyper: Arc<Mutex<Option<HyperTap>>>,
    listening_for_taps: OnceLock<()>,
}

pub fn are_possible() -> bool {
    desktop().is_some()
}

/// What a desktop runs to open an item. Anything special in `item` is encoded,
/// so it means nothing to a shell or to a desktop's configuration.
pub fn command(item: &str) -> String {
    format!("ntem --open {}", encode(item))
}

fn encode(item: &str) -> String {
    encode_path(Path::new(item)).replace('/', "%2F")
}

pub fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        if first == b'%' {
            let digits = std::str::from_utf8(after.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(first);
            rest = after;
        }
    }
    String::from_utf8(bytes).ok()
}

/// The same, with the full path of this Ntem where that is safe to write.
fn full_command(item: &str) -> String {
    format!("{} --open {}", program(), encode(item))
}

pub fn program() -> String {
    let plain = |path: &PathBuf| {
        path.to_str().is_some_and(|path| {
            path.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        })
    };
    match std::env::current_exe().ok().filter(plain) {
        Some(path) => path.display().to_string(),
        None => "ntem".to_string(),
    }
}

impl Shortcuts {
    /// `open` is called with the item when its keys are pressed on X11.
    pub fn new(open: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self {
            bound: Arc::default(),
            open: Arc::new(open),
            x11: OnceLock::new(),
            watching: OnceLock::new(),
            hyper: Arc::default(),
            listening_for_taps: OnceLock::new(),
        }
    }

    /// Sets up the saved shortcuts when Ntem starts. One that fails does not
    /// keep the others from working.
    pub fn start(&self, saved: &[Shortcut], hyper: Option<HyperTap>) {
        if desktop().is_none() {
            return;
        }
        if hyper.is_some() {
            if let Err(error) = self.set_hyper(hyper) {
                tracing::warn!(%error, "No Hyper key");
            }
        }
        for shortcut in saved {
            match self.bind(shortcut) {
                Ok(()) => self.lock().push(shortcut.clone()),
                Err(error) => tracing::warn!(%error, name = shortcut.name, "Shortcut not set up"),
            }
        }
        self.watch();
    }

    /// Changes the shortcuts in use to `wanted`, or leaves them as they were.
    pub fn change(&self, wanted: &[Shortcut]) -> Result<(), String> {
        let before = self.lock().clone();
        let result = self.switch(wanted);
        if result.is_err() {
            let _ = self.switch(&before);
        }
        self.watch();
        result
    }

    /// Makes Caps Lock a Hyper key that does this when it is only tapped.
    pub fn set_hyper(&self, tap: Option<HyperTap>) -> Result<(), String> {
        match tap {
            Some(tap) => hyper::turn_on(tap)?,
            None => hyper::turn_off()?,
        }
        *lock_hyper(&self.hyper) = tap;
        if tap == Some(HyperTap::Capitals) && desktop() == Some(Desktop::X11) {
            self.listening_for_taps.get_or_init(|| {
                let hyper = Arc::clone(&self.hyper);
                std::thread::spawn(move || {
                    let wanted = || *lock_hyper(&hyper) == Some(HyperTap::Capitals);
                    if let Err(error) = hyper::listen_for_taps_on_x11(wanted) {
                        tracing::warn!(%error, "A tap of the Hyper key does nothing");
                    }
                });
            });
        }
        self.watch();
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Shortcut>> {
        self.bound
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn switch(&self, wanted: &[Shortcut]) -> Result<(), String> {
        let bound = self.lock().clone();
        for old in bound.iter().filter(|old| !wanted.contains(old)) {
            self.unbind(&old.keys)?;
            self.lock().retain(|one| one != old);
        }
        for new in wanted.iter().filter(|new| !bound.contains(new)) {
            self.bind(new)?;
            self.lock().push(new.clone());
        }
        Ok(())
    }

    fn bind(&self, shortcut: &Shortcut) -> Result<(), String> {
        match desktop() {
            Some(Desktop::Hyprland) => bind_on_hyprland(shortcut),
            Some(Desktop::Sway) => bind_on_sway(shortcut),
            Some(Desktop::X11) => self.bind_on_x11(&shortcut.keys),
            None => Err("This desktop does not let apps set shortcuts".to_string()),
        }
    }

    fn unbind(&self, keys: &HotkeyPreference) -> Result<(), String> {
        match desktop() {
            Some(Desktop::Hyprland) => unbind_on_hyprland(keys),
            Some(Desktop::Sway) => {
                run("swaymsg", &["--", "unbindcode", &sway_keys(keys)?]).map(|_| ())
            }
            Some(Desktop::X11) => self.unbind_on_x11(keys),
            None => Ok(()),
        }
    }

    /// Hyprland and Sway forget the shortcuts and the Hyper key when they read
    /// their configuration again, so they are then set up anew.
    fn watch(&self) {
        let nothing = self.lock().is_empty() && lock_hyper(&self.hyper).is_none();
        if nothing || !matches!(desktop(), Some(Desktop::Hyprland | Desktop::Sway)) {
            return;
        }
        self.watching.get_or_init(|| {
            let (bound, hyper) = (Arc::clone(&self.bound), Arc::clone(&self.hyper));
            let again = move || {
                if let Some(tap) = *lock_hyper(&hyper) {
                    if let Err(error) = hyper::turn_on(tap) {
                        tracing::warn!(%error, "Hyper key lost");
                    }
                }
                let bound = bound.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                for shortcut in bound.iter() {
                    let result = match desktop() {
                        Some(Desktop::Hyprland) => bind_on_hyprland(shortcut),
                        _ => bind_on_sway(shortcut),
                    };
                    if let Err(error) = result {
                        tracing::warn!(%error, name = shortcut.name, "Shortcut lost");
                    }
                }
            };
            std::thread::spawn(move || loop {
                let _ = match desktop() {
                    Some(Desktop::Hyprland) => wait_for_hyprland_reloads(&again),
                    _ => wait_for_sway_reloads(&again),
                };
                std::thread::sleep(WATCH_RETRY);
            });
        });
    }

    fn x11(&self) -> Result<&Arc<RustConnection>, String> {
        if let Some(connection) = self.x11.get() {
            return Ok(connection);
        }
        let (connection, _) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let connection = self.x11.get_or_init(|| Arc::new(connection));
        let (listener, bound, open) = (
            Arc::clone(connection),
            Arc::clone(&self.bound),
            Arc::clone(&self.open),
        );
        std::thread::spawn(move || listen_on_x11(&listener, &bound, open.as_ref()));
        Ok(connection)
    }

    fn bind_on_x11(&self, keys: &HotkeyPreference) -> Result<(), String> {
        let (modifiers, code) = x11_keys(keys)?;
        let connection = self.x11()?;
        for lock in x11_locks() {
            for screen in &connection.setup().roots {
                let taken = connection
                    .grab_key(false, screen.root, modifiers | lock, code, GrabMode::ASYNC, GrabMode::ASYNC)
                    .map_err(|error| error.to_string())?
                    .check()
                    .is_err();
                if taken {
                    let _ = self.unbind_on_x11(keys);
                    return Err(format!("{} is already used by another program", keys.label()));
                }
            }
        }
        Ok(())
    }

    fn unbind_on_x11(&self, keys: &HotkeyPreference) -> Result<(), String> {
        let (modifiers, code) = x11_keys(keys)?;
        let connection = self.x11()?;
        for lock in x11_locks() {
            for screen in &connection.setup().roots {
                connection
                    .ungrab_key(code, screen.root, modifiers | lock)
                    .map_err(|error| error.to_string())?;
            }
        }
        connection.flush().map_err(|error| error.to_string())
    }
}

fn lock_hyper(hyper: &Mutex<Option<HyperTap>>) -> std::sync::MutexGuard<'_, Option<HyperTap>> {
    hyper.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn keycode(keys: &HotkeyPreference) -> Result<u16, String> {
    keys.key_code()
        .map(|code| code + KEYCODE_OFFSET)
        .ok_or_else(|| format!("{} can't be used", keys.key))
}

fn has(keys: &HotkeyPreference, modifier: &str) -> bool {
    keys.modifiers.iter().any(|one| one == modifier)
}

// Hyprland

fn hyprland_modifiers(keys: &HotkeyPreference) -> u64 {
    [("shift", 1), ("ctrl", 4), ("alt", 8), ("super", 64)]
        .into_iter()
        .filter(|(name, _)| has(keys, name))
        .map(|(_, bit)| bit)
        .sum()
}

/// `SUPER + ALT + code:56`. A code stands for the place of a key, so it is the
/// key that was pressed on any keyboard layout.
fn hyprland_keys(keys: &HotkeyPreference, between: &str) -> Result<String, String> {
    let mut parts: Vec<String> = keys.modifiers.iter().map(|one| one.to_uppercase()).collect();
    parts.push(format!("code:{}", keycode(keys)?));
    Ok(parts.join(between))
}

/// Writes `text` as a string of Lua.
pub fn lua(text: &str) -> String {
    let mut quoted = String::from("\"");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b" -_./%:+".contains(&byte) {
            quoted.push(char::from(byte));
        } else {
            quoted.push_str(&format!("\\{byte:03}"));
        }
    }
    quoted.push('"');
    quoted
}

pub fn hyprctl(arguments: &[&str]) -> Result<(), String> {
    let answer = run("hyprctl", arguments)?;
    match answer.trim() {
        "ok" => Ok(()),
        other => Err(format!("Hyprland refused it: {other}")),
    }
}

fn remove_in_lua(name: &str) -> String {
    format!(
        "local all = _G.ntem_shortcuts or {{}}; local old = all[{name}]; \
         if old and tostring(old) ~= \"HL.Keybind(expired)\" then old:unbind() end; \
         all[{name}] = nil; _G.ntem_shortcuts = all"
    )
}

fn bind_on_hyprland(shortcut: &Shortcut) -> Result<(), String> {
    let keys = &shortcut.keys;
    // One from before Ntem was restarted may still be there.
    unbind_on_hyprland(keys)?;
    let binds = run("hyprctl", &["binds", "-j"])?;
    if let Some(user) = used_on_hyprland(&binds, keys) {
        return Err(if user.is_empty() {
            format!("{} is already used on this desktop", keys.label())
        } else {
            format!("{} is already used for “{user}”", keys.label())
        });
    }
    let name = lua(&hyprland_keys(keys, " + ")?);
    let command = full_command(&shortcut.item);
    let code = format!(
        "_G.ntem_shortcuts = _G.ntem_shortcuts or {{}}; \
         _G.ntem_shortcuts[{name}] = hl.bind({name}, hl.dsp.exec_cmd({}), {{ description = {} }})",
        lua(&command),
        lua(&shortcut.name),
    );
    // Before its Lua configuration, Hyprland had commands for this.
    hyprctl(&["eval", &code]).or_else(|error| {
        let bind = format!("{},exec,{command}", old_hyprland_keys(keys)?);
        hyprctl(&["keyword", "bind", &bind]).map_err(|_| error)
    })
}

fn old_hyprland_keys(keys: &HotkeyPreference) -> Result<String, String> {
    let keys = hyprland_keys(keys, " ")?;
    let (modifiers, key) = keys.rsplit_once(' ').ok_or("A modifier is missing")?;
    Ok(format!("{modifiers},{key}"))
}

fn unbind_on_hyprland(keys: &HotkeyPreference) -> Result<(), String> {
    let name = lua(&hyprland_keys(keys, " + ")?);
    if hyprctl(&["eval", &remove_in_lua(&name)]).is_ok() {
        return Ok(());
    }
    // The older command removes everything on these keys, so only if it is ours.
    let binds: Vec<Value> =
        serde_json::from_str(&run("hyprctl", &["binds", "-j"])?).unwrap_or_default();
    let ours = binds.iter().any(|bind| {
        is_on(bind, keys) && bind["arg"].as_str().is_some_and(|arg| arg.contains("ntem --open "))
    });
    if ours {
        hyprctl(&["keyword", "unbind", &old_hyprland_keys(keys)?])?;
    }
    Ok(())
}

fn is_on(bind: &Value, keys: &HotkeyPreference) -> bool {
    bind["modmask"].as_u64() == Some(hyprland_modifiers(keys))
        && bind["submap"].as_str().unwrap_or_default().is_empty()
        && (bind["keycode"].as_u64() == keycode(keys).ok().map(u64::from)
            || bind["key"]
                .as_str()
                .is_some_and(|key| key.eq_ignore_ascii_case(keys.key_name())))
}

/// What the keys already do, which may have no description.
fn used_on_hyprland(json: &str, keys: &HotkeyPreference) -> Option<String> {
    let binds: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    binds
        .iter()
        .find(|bind| is_on(bind, keys))
        .map(|bind| bind["description"].as_str().unwrap_or_default().to_string())
}

fn wait_for_hyprland_reloads(again: &impl Fn()) -> Option<()> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
    let events = UnixStream::connect(folder.join(".socket2.sock")).ok()?;
    for line in BufReader::new(events).split(b'\n') {
        if line.ok()?.starts_with(b"configreloaded>>") {
            again();
        }
    }
    Some(())
}

// Sway

fn sway_keys(keys: &HotkeyPreference) -> Result<String, String> {
    let mut parts: Vec<String> = [("super", "Mod4"), ("ctrl", "Control"), ("alt", "Mod1"), ("shift", "Shift")]
        .into_iter()
        .filter(|(name, _)| has(keys, name))
        .map(|(_, name)| name.to_string())
        .collect();
    parts.push(keycode(keys)?.to_string());
    Ok(parts.join("+"))
}

fn bind_on_sway(shortcut: &Shortcut) -> Result<(), String> {
    let (keys, command) = (sway_keys(&shortcut.keys)?, full_command(&shortcut.item));
    run("swaymsg", &["--", "bindcode", "--no-warn", "--no-repeat", &keys, "exec", &command]).map(|_| ())
}

fn wait_for_sway_reloads(again: &impl Fn()) -> Option<()> {
    let mut events = Command::new("swaymsg")
        .args(["-r", "-m", "-t", "subscribe", r#"["workspace"]"#])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for line in BufReader::new(events.stdout.take()?).split(b'\n') {
        let Ok(line) = line else { break };
        let event: Value = serde_json::from_slice(&line).unwrap_or_default();
        if event["change"] == "reload" {
            again();
        }
    }
    let _ = events.kill();
    let _ = events.wait();
    Some(())
}

// X11

fn x11_keys(keys: &HotkeyPreference) -> Result<(ModMask, u8), String> {
    let modifiers = [
        ("super", ModMask::M4),
        ("ctrl", ModMask::CONTROL),
        ("alt", ModMask::M1),
        ("shift", ModMask::SHIFT),
    ]
    .into_iter()
    .filter(|(name, _)| has(keys, name))
    .fold(ModMask::from(0u16), |all, (_, one)| all | one);
    let code = u8::try_from(keycode(keys)?).map_err(|_| "That key can't be used")?;
    Ok((modifiers, code))
}

/// Caps Lock and Num Lock count as modifiers, and must not matter here.
fn x11_locks() -> [ModMask; 4] {
    [
        ModMask::from(0u16),
        ModMask::LOCK,
        ModMask::M2,
        ModMask::LOCK | ModMask::M2,
    ]
}

fn listen_on_x11(connection: &RustConnection, bound: &Mutex<Vec<Shortcut>>, open: &dyn Fn(&str)) {
    // A key that is held down is let go and pressed again at the same moment.
    let mut let_go = (0, 0);
    loop {
        match connection.wait_for_event() {
            Ok(Event::KeyRelease(event)) => let_go = (event.detail, event.time),
            Ok(Event::KeyPress(event)) if let_go != (event.detail, event.time) => {
                let matters = u16::from(ModMask::M4 | ModMask::CONTROL | ModMask::M1 | ModMask::SHIFT);
                let pressed = (ModMask::from(u16::from(event.state) & matters), event.detail);
                let item = bound
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .iter()
                    .find(|shortcut| x11_keys(&shortcut.keys).as_ref() == Ok(&pressed))
                    .map(|shortcut| shortcut.item.clone());
                if let Some(item) = item {
                    open(&item);
                }
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, "Keyboard shortcuts stopped");
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(modifiers: &[&str], key: &str) -> HotkeyPreference {
        HotkeyPreference {
            modifiers: modifiers.iter().map(ToString::to_string).collect(),
            key: key.to_string(),
        }
    }

    #[test]
    fn an_item_survives_the_way_through_a_desktop() {
        for item in ["ntem.files", "Google Photos", "a'b\"c;$(d)\\e,é/%"] {
            let text = encode(item);
            assert!(text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"%._-~".contains(&byte)));
            assert_eq!(decode(&text).as_deref(), Some(item));
        }
        assert_eq!(command("Google Photos"), "ntem --open Google%20Photos");
        for wrong in ["%", "%2", "%zz", "%ff", "%é"] {
            assert_eq!(decode(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn writes_keys_the_way_each_desktop_wants() {
        let keys = keys(&["super", "alt"], "KeyB");
        assert_eq!(hyprland_keys(&keys, " + ").unwrap(), "SUPER + ALT + code:56");
        assert_eq!(old_hyprland_keys(&keys).unwrap(), "SUPER ALT,code:56");
        assert_eq!(sway_keys(&keys).unwrap(), "Mod4+Mod1+56");
        assert_eq!(x11_keys(&keys).unwrap(), (ModMask::M4 | ModMask::M1, 56));
        assert_eq!(lua("Ann's \"notes\"\n"), r#""Ann\039s \034notes\034\010""#);
    }

    #[test]
    fn finds_what_uses_the_keys_on_hyprland() {
        let binds = r#"[
            {"modmask":64,"submap":"","key":"B","keycode":0,"description":"Browser"},
            {"modmask":64,"submap":"resize","key":"R","keycode":0,"description":"Only in a mode"},
            {"modmask":65,"submap":"","key":"","keycode":13,"description":""}]"#;
        let used = |modifiers: &[&str], key| used_on_hyprland(binds, &keys(modifiers, key));
        assert_eq!(used(&["super"], "KeyB").as_deref(), Some("Browser"));
        assert_eq!(used(&["super", "shift"], "Digit4").as_deref(), Some(""));
        assert_eq!(used(&["super", "alt"], "KeyB"), None);
        assert_eq!(used(&["super"], "KeyR"), None);
    }

    /// Needs an X server of its own: see `.github/workflows/test.yml`.
    #[test]
    #[ignore]
    fn caps_lock_becomes_a_hyper_key_on_x11() {
        use std::sync::mpsc;
        use x11rb::protocol::{xproto, xtest::ConnectionExt as _};

        const CAPS: u8 = 66;
        const B: u8 = 56;
        let (tx, rx) = mpsc::channel();
        let shortcuts = Shortcuts::new(move |item| tx.send(item.to_string()).unwrap());
        let all = Shortcut {
            keys: keys(&["super", "ctrl", "alt", "shift"], "KeyB"),
            item: "one".to_string(),
            name: "one".to_string(),
        };
        let (keyboard, _) = x11rb::connect(None).unwrap();
        let root = keyboard.setup().roots[0].root;
        let press = || {
            std::thread::sleep(Duration::from_millis(20));
            for (kind, code) in [
                (xproto::KEY_PRESS_EVENT, CAPS),
                (xproto::KEY_PRESS_EVENT, B),
                (xproto::KEY_RELEASE_EVENT, B),
                (xproto::KEY_RELEASE_EVENT, CAPS),
            ] {
                keyboard.xtest_fake_input(kind, code, 0, root, 0, 0, 0).unwrap().check().unwrap();
            }
        };
        let held = || u16::from(keyboard.query_pointer(root).unwrap().reply().unwrap().mask);
        let (soon, quiet) = (Duration::from_secs(3), Duration::from_millis(400));

        assert!(hyper::is_possible());
        shortcuts.set_hyper(Some(HyperTap::Nothing)).unwrap();
        shortcuts.set_hyper(Some(HyperTap::Capitals)).unwrap();
        shortcuts.change(&[all]).unwrap();
        press();
        assert_eq!(rx.recv_timeout(soon).unwrap(), "one");
        std::thread::sleep(quiet);
        assert_eq!(held(), 0);

        // Only a quick press with no other key turns capitals on and off.
        let tap = |hold: Duration| {
            for kind in [xproto::KEY_PRESS_EVENT, xproto::KEY_RELEASE_EVENT] {
                keyboard.xtest_fake_input(kind, CAPS, 0, root, 0, 0, 0).unwrap().check().unwrap();
                std::thread::sleep(hold);
            }
            std::thread::sleep(quiet);
        };
        let lock = u16::from(ModMask::LOCK);
        tap(Duration::from_millis(50));
        assert_eq!(held(), lock);
        tap(Duration::from_millis(700));
        assert_eq!(held(), lock);
        tap(Duration::from_millis(50));
        assert_eq!(held(), 0);
        shortcuts.set_hyper(Some(HyperTap::Nothing)).unwrap();
        tap(Duration::from_millis(50));
        assert_eq!(held(), 0);

        shortcuts.set_hyper(None).unwrap();
        press();
        assert!(rx.recv_timeout(quiet).is_err());
        assert_eq!(held(), u16::from(ModMask::LOCK));
    }

    /// Needs an X server of its own: see `.github/workflows/test.yml`.
    #[test]
    #[ignore]
    fn opens_changes_and_lets_go_on_x11() {
        use std::sync::mpsc;
        use x11rb::protocol::{xproto, xtest::ConnectionExt as _};

        let (tx, rx) = mpsc::channel();
        let shortcuts = Shortcuts::new(move |item| tx.send(item.to_string()).unwrap());
        let make = |modifiers: &[&str], key, item: &str| Shortcut {
            keys: keys(modifiers, key),
            item: item.to_string(),
            name: item.to_string(),
        };
        let (keyboard, _) = x11rb::connect(None).unwrap();
        let root = keyboard.setup().roots[0].root;
        let code_of = |symbol: u32| {
            let (min, max) = (keyboard.setup().min_keycode, keyboard.setup().max_keycode);
            let map = keyboard.get_keyboard_mapping(min, max - min + 1).unwrap().reply().unwrap();
            let place = map
                .keysyms
                .chunks(map.keysyms_per_keycode.into())
                .position(|symbols| symbols.contains(&symbol))
                .unwrap();
            min + u8::try_from(place).unwrap()
        };
        let control = code_of(0xffe3);
        let press = |codes: &[u8]| {
            // Pressed again at the moment it is let go, a key counts as held down.
            std::thread::sleep(Duration::from_millis(20));
            let events = codes
                .iter()
                .map(|code| (xproto::KEY_PRESS_EVENT, *code))
                .chain(codes.iter().rev().map(|code| (xproto::KEY_RELEASE_EVENT, *code)));
            for (kind, code) in events {
                keyboard.xtest_fake_input(kind, code, 0, root, 0, 0, 0).unwrap().check().unwrap();
            }
        };
        let soon = Duration::from_secs(3);
        let quiet = Duration::from_millis(400);

        let first = make(&["ctrl"], "KeyB", "one");
        shortcuts.change(std::slice::from_ref(&first)).unwrap();
        press(&[control, 56]);
        assert_eq!(rx.recv_timeout(soon).unwrap(), "one");
        press(&[56]);
        assert!(rx.recv_timeout(quiet).is_err());

        // Another program has the second one, so nothing changes.
        keyboard
            .grab_key(false, root, ModMask::CONTROL, 57, GrabMode::ASYNC, GrabMode::ASYNC)
            .unwrap()
            .check()
            .unwrap();
        let taken = make(&["ctrl"], "KeyN", "two");
        let error = shortcuts.change(&[taken]).unwrap_err();
        assert!(error.contains("Ctrl + N"), "{error}");
        press(&[control, 56]);
        assert_eq!(rx.recv_timeout(soon).unwrap(), "one");

        shortcuts.change(&[make(&["ctrl"], "KeyB", "three")]).unwrap();
        press(&[control, 56]);
        assert_eq!(rx.recv_timeout(soon).unwrap(), "three");
        shortcuts.change(&[]).unwrap();
        press(&[control, 56]);
        assert!(rx.recv_timeout(quiet).is_err());
    }
}
