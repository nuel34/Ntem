//! Talks to KDE Plasma 6. Its window manager, KWin, runs small scripts for other
//! programs, and that is how Ntem sees the open windows and switches between
//! them. Keyboard shortcuts go to the service that looks after all those of KDE,
//! so they are listed in System Settings too.

use crate::{
    keymap::Keymap,
    settings::HotkeyPreference,
    windows::{ActiveWindow, Window},
};
use gio::{
    glib::{
        variant::{ToVariant, Variant},
        MainContext, MainLoop,
    },
    BusType, Cancellable, DBusCallFlags, DBusConnection, DBusNodeInfo, DBusSignalFlags,
};
use serde_json::Value;
use std::{
    fs::File,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
    thread::sleep,
    time::{Duration, Instant},
};

const TIMEOUT: i32 = 3000;
const PAUSE: Duration = Duration::from_millis(5);

fn session() -> Result<DBusConnection, String> {
    gio::bus_get_sync(BusType::Session, Cancellable::NONE).map_err(|error| error.to_string())
}

fn call(
    connection: &DBusConnection,
    (service, path, interface): (&str, &str, &str),
    method: &str,
    values: Option<&Variant>,
) -> Result<Variant, String> {
    connection
        .call_sync(
            Some(service),
            path,
            interface,
            method,
            values,
            None,
            DBusCallFlags::NONE,
            TIMEOUT,
            Cancellable::NONE,
        )
        .map_err(|error| error.to_string())
}

// Scripts

const SCRIPTING: (&str, &str, &str) = ("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting");
const ANSWER: &str = "com.ntem.Answer";
const ANSWER_XML: &str = r#"<node><interface name="com.ntem.Answer">
    <method name="Give"><arg name="json" type="s" direction="in"/></method>
</interface></node>"#;
/// KWin may give a script the number of one that runs already, which then is
/// in its way. The next one gets another number.
const TRIES: u32 = 6;
/// The answer leaves KWin before it says that the script is done.
const ANSWER_TIME: Duration = Duration::from_millis(200);

/// Lets KWin run `function`, written in JavaScript, and gives back its result.
fn ask(function: &str) -> Result<Value, String> {
    let connection = session()?;
    let context = MainContext::new();
    context
        .with_thread_default(|| ask_in(&connection, &context, function))
        .map_err(|error| error.to_string())?
}

fn ask_in(
    connection: &DBusConnection,
    context: &MainContext,
    function: &str,
) -> Result<Value, String> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let name = format!("ntem-{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
    let path = format!("/com/ntem/{}", name.replace('-', "_"));
    let address = connection.unique_name().ok_or("No name on the bus")?;

    let answer: Arc<Mutex<Option<String>>> = Arc::default();
    let heard = Arc::clone(&answer);
    let interface = DBusNodeInfo::for_xml(ANSWER_XML)
        .map_err(|error| error.to_string())?
        .lookup_interface(ANSWER)
        .ok_or("No interface to answer to")?;
    let object = connection
        .register_object(
            &path,
            &interface,
            move |_, _, _, _, _, values, call| {
                if let (Ok(mut heard), Some(text)) = (heard.lock(), values.child_value(0).str()) {
                    *heard = Some(text.to_string());
                }
                call.return_value(None);
            },
            |_, _, _, _, _| ().to_variant(),
            |_, _, _, _, _, _| false,
        )
        .map_err(|error| error.to_string())?;

    let script = format!(
        "let answer; try {{ answer = ({function})(); }} catch (error) {{ answer = {{ failed: String(error) }}; }}\n\
         callDBus(\"{address}\", \"{path}\", \"{ANSWER}\", \"Give\", JSON.stringify(answer ?? null));\n"
    );
    let result = ScriptFile::write(&name, &script).and_then(|file| {
        let take = || answer.lock().ok().and_then(|mut answer| answer.take());
        let text = run(connection, context, &file.0, &name, &take)?;
        let answer: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        match answer["failed"].as_str() {
            Some(error) => Err(format!("KDE could not do it: {error}")),
            None => Ok(answer),
        }
    });
    let _ = connection.unregister_object(object);
    result
}

fn run(
    connection: &DBusConnection,
    context: &MainContext,
    file: &Path,
    name: &str,
    take: &dyn Fn() -> Option<String>,
) -> Result<String, String> {
    let mut loaded = Vec::new();
    let mut result = Err("KDE did not answer".to_string());
    for number in 0..TRIES {
        let name = format!("{name}-{number}");
        let values = (&*file.to_string_lossy(), name.as_str()).to_variant();
        let id = match call(connection, SCRIPTING, "loadScript", Some(&values)) {
            Ok(id) => id.child_value(0).get::<i32>().unwrap_or(-1),
            Err(error) => {
                result = Err(error);
                break;
            }
        };
        loaded.push(name);
        if id < 0 {
            continue;
        }
        let script = (SCRIPTING.0, format!("/Scripting/Script{id}"));
        let script = (script.0, script.1.as_str(), "org.kde.kwin.Script");
        if call(connection, script, "run", None).is_err() {
            continue;
        }
        let done = Instant::now();
        let mut text = None;
        while text.is_none() && done.elapsed() < ANSWER_TIME {
            while context.iteration(false) {}
            text = take();
            if text.is_none() {
                sleep(PAUSE);
            }
        }
        if let Some(text) = text {
            result = Ok(text);
            break;
        }
    }
    for name in loaded {
        let _ = call(connection, SCRIPTING, "unloadScript", Some(&(name.as_str(),).to_variant()));
    }
    result
}

/// A script for KWin, which only reads them from files. Gone once it has run.
struct ScriptFile(PathBuf);

impl ScriptFile {
    fn write(name: &str, text: &str) -> Result<Self, String> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
        let path = Path::new(&folder).join(format!("{name}.js"));
        let _ = std::fs::remove_file(&path);
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|error| error.to_string())?;
        let file_path = Self(path);
        file.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
        Ok(file_path)
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// Windows

/// The open windows, the top one first.
pub fn windows() -> Result<Vec<Window>, String> {
    let all = ask(
        "() => {
            const all = workspace.stackingOrder, found = [];
            for (let at = all.length - 1; at >= 0; at--) {
                const one = all[at];
                if ((one.normalWindow || one.dialog) && !one.skipTaskbar) found.push({
                    id: String(one.internalId),
                    title: String(one.caption),
                    app: String(one.resourceClass || one.desktopFileName),
                });
            }
            return found;
        }",
    )?;
    Ok(read_windows(&all))
}

fn read_windows(all: &Value) -> Vec<Window> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let all = all.as_array().into_iter().flatten();
    all.map(|one| Window {
        id: text(&one["id"]),
        title: text(&one["title"]),
        app: text(&one["app"]),
    })
    .collect()
}

pub fn active() -> Option<ActiveWindow> {
    let window = ask(
        "() => {
            const one = workspace.activeWindow;
            return one && { app: String(one.resourceClass || one.desktopFileName), pid: one.pid };
        }",
    )
    .ok()?;
    Some(ActiveWindow {
        app: window["app"].as_str()?.to_string(),
        pid: window["pid"].as_u64().and_then(|pid| pid.try_into().ok()),
    })
}

/// Whether this is how KWin writes the name of a window: `{0a1b-…}`.
fn is_window(id: &str) -> bool {
    id.strip_prefix('{').and_then(|id| id.strip_suffix('}')).is_some_and(|id| {
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    })
}

pub fn switch_to(id: &str) -> Result<(), String> {
    if !is_window(id) {
        return Err("That is not a window".to_string());
    }
    if activate(&format!("String(one.internalId) === \"{id}\""), "")? {
        Ok(())
    } else {
        Err("That window is closed".to_string())
    }
}

/// Goes to the window for which `test` is true, if there is one, and then does
/// what `more` says.
fn activate(test: &str, more: &str) -> Result<bool, String> {
    let found = ask(&format!(
        "() => {{
            const all = workspace.stackingOrder;
            for (let at = all.length - 1; at >= 0; at--) {{
                const one = all[at];
                if ({test}) {{
                    workspace.activeWindow = one;
                    {more}
                    return true;
                }}
            }}
            return false;
        }}"
    ))?;
    Ok(found == true)
}

/// KDE puts a new window a little below and next to the others.
const TO_THE_MIDDLE: &str = "
    const room = workspace.clientArea(KWin.PlacementArea, one);
    const { width, height } = one.frameGeometry;
    one.frameGeometry = {
        x: Math.round(room.x + (room.width - width) / 2),
        y: Math.round(room.y + (room.height - height) / 2),
        width,
        height,
    };";

/// KDE may leave the keyboard with the window that had it when an app shows one
/// of its own accord. This is called when the person has asked for Ntem.
pub fn focus_own_window() {
    const TIME: Duration = Duration::from_millis(1000);
    std::thread::spawn(|| {
        let started = Instant::now();
        // The window takes a moment to appear.
        while started.elapsed() < TIME {
            match activate(&format!("one.pid === {}", std::process::id()), TO_THE_MIDDLE) {
                Ok(false) => sleep(Duration::from_millis(20)),
                Ok(true) => return,
                Err(error) => {
                    tracing::warn!(%error, "Could not go to Ntem's window");
                    return;
                }
            }
        }
    });
}

// Keyboard

/// Which of the person's keyboard layouts is in use, counted from 0.
pub fn layout() -> usize {
    let keyboard = ("org.kde.keyboard", "/Layouts", "org.kde.KeyboardLayouts");
    session()
        .and_then(|connection| call(&connection, keyboard, "getLayout", None))
        .ok()
        .and_then(|values| values.child_value(0).get::<u32>())
        .map_or(0, |layout| layout as usize)
}

const SHORTCUTS: (&str, &str, &str) =
    ("org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel");
/// The group that Ntem's shortcuts are in.
const GROUP: &str = "ntem-shortcuts";
/// The shortcut is in use now, and these keys count, not ones from before.
const IN_USE_NOW: u32 = 2 | 4;

const SHIFT: i32 = 0x0200_0000;

/// A key that is the same on every layout, as KDE numbers it.
fn fixed_key(name: &str) -> Option<i32> {
    Some(match name {
        "Space" => 0x20,
        "Escape" => 0x0100_0000,
        "Tab" => 0x0100_0001,
        "Backspace" => 0x0100_0003,
        "Enter" => 0x0100_0004,
        "Delete" => 0x0100_0007,
        "ArrowLeft" => 0x0100_0012,
        "ArrowUp" => 0x0100_0013,
        "ArrowRight" => 0x0100_0014,
        "ArrowDown" => 0x0100_0015,
        _ => {
            let number: i32 = name.strip_prefix('F')?.parse().ok()?;
            0x0100_0030 + number - 1
        }
    })
}

/// The character that a layout calls by this name. It has those of the letter
/// and number keys on layouts with Latin letters.
fn character(symbol: &str) -> Option<char> {
    let mut all = symbol.chars();
    if let (Some(one), None) = (all.next(), all.next()) {
        return Some(one);
    }
    const NAMES: [(&str, char); 47] = [
        ("exclam", '!'),
        ("quotedbl", '"'),
        ("numbersign", '#'),
        ("dollar", '$'),
        ("percent", '%'),
        ("ampersand", '&'),
        ("apostrophe", '\''),
        ("parenleft", '('),
        ("parenright", ')'),
        ("asterisk", '*'),
        ("plus", '+'),
        ("comma", ','),
        ("minus", '-'),
        ("period", '.'),
        ("slash", '/'),
        ("colon", ':'),
        ("semicolon", ';'),
        ("less", '<'),
        ("equal", '='),
        ("greater", '>'),
        ("question", '?'),
        ("at", '@'),
        ("bracketleft", '['),
        ("bracketright", ']'),
        ("asciicircum", '^'),
        ("underscore", '_'),
        ("sterling", '£'),
        ("currency", '¤'),
        ("section", '§'),
        ("degree", '°'),
        ("agrave", 'à'),
        ("aacute", 'á'),
        ("ccedilla", 'ç'),
        ("egrave", 'è'),
        ("eacute", 'é'),
        ("iacute", 'í'),
        ("ograve", 'ò'),
        ("ugrave", 'ù'),
        ("yacute", 'ý'),
        ("ccaron", 'č'),
        ("ecaron", 'ě'),
        ("rcaron", 'ř'),
        ("scaron", 'š'),
        ("zcaron", 'ž'),
        ("uring", 'ů'),
        ("lstroke", 'ł'),
        ("numerosign", '№'),
    ];
    NAMES.iter().find(|(name, _)| *name == symbol).map(|(_, one)| *one)
}

fn number(one: char) -> i32 {
    // All of these have a capital of one character, or none.
    one.to_uppercase().next().unwrap_or(one) as i32
}

/// The keys as KDE numbers them. It goes by what a key gives, not by its place,
/// so there is one for every layout in use, the first layout first.
fn numbers(keys: &HotkeyPreference, keymap: &Keymap) -> Result<Vec<i32>, String> {
    let mut modifiers = 0;
    for one in &keys.modifiers {
        modifiers |= match one.as_str() {
            "shift" => SHIFT,
            "ctrl" => 0x0400_0000,
            "alt" => 0x0800_0000,
            "super" => 0x1000_0000,
            _ => return Err(format!("{one} can't be used")),
        };
    }
    if let Some(key) = fixed_key(&keys.key) {
        return Ok(vec![modifiers | key]);
    }
    let code = keys.key_code().ok_or_else(|| format!("{} can't be used", keys.key))?;
    let mut found = Vec::new();
    for layout in 0..keymap.layouts() {
        let symbols = keymap.symbols(code.into(), layout);
        let on = |level: usize| symbols.get(level).and_then(|symbol| character(symbol));
        let key = match on(1).filter(|_| modifiers & SHIFT != 0) {
            // Shift has done its work once it turns 1 into an exclamation mark.
            Some(one) if !one.is_alphabetic() => Some((modifiers & !SHIFT) | number(one)),
            Some(one) => Some(modifiers | number(one)),
            None => on(0).map(|one| modifiers | number(one)),
        };
        found.extend(key.filter(|key| !found.contains(key)));
    }
    if found.is_empty() && keymap.layouts() == 0 {
        found.extend(keys.key_name().chars().next().map(|one| modifiers | number(one)));
    }
    if found.is_empty() {
        // KDE looks for a Latin letter in the other layouts, but here is none.
        return Err(format!(
            "KDE knows {} only with a layout that has Latin letters, such as English, next to yours",
            keys.key_name()
        ));
    }
    Ok(found)
}

fn sequence(key: i32) -> (Vec<i32>,) {
    (vec![key, 0, 0, 0],)
}

/// Sets up a shortcut. `action` comes back to `listen` when its keys are pressed.
pub fn bind(keys: &HotkeyPreference, action: &str, name: &str) -> Result<(), String> {
    let wanted = numbers(keys, &Keymap::read())?;
    let connection = session()?;
    let taken = |by: Option<String>| match by.filter(|by| !by.is_empty()) {
        Some(other) => format!("{} is already used for “{other}”", keys.label()),
        None => format!("{} is already used on this desktop", keys.label()),
    };
    // Since Plasma 6.4, KDE lets two things have the same keys, and only one gets them.
    if let Some(other) = used_for(&connection, wanted[0]) {
        return Err(taken(Some(other)));
    }
    let id = vec![GROUP, action, "Ntem", name];
    call(&connection, SHORTCUTS, "doRegister", Some(&(&id,).to_variant()))?;
    let sequences: Vec<_> = wanted.iter().copied().map(sequence).collect();
    let values = (&id, sequences, IN_USE_NOW).to_variant();
    let given = call(&connection, SHORTCUTS, "setShortcutKeys", Some(&values))?;
    // Before that, it left out keys that something else has.
    if first_keys(&given.child_value(0)).contains(&wanted[0]) {
        return Ok(());
    }
    let _ = unbind(action);
    Err(taken(None))
}

fn first_keys(sequences: &Variant) -> Vec<i32> {
    sequences
        .iter()
        .filter_map(|sequence| sequence.child_value(0).iter().next()?.get())
        .collect()
}

/// What has these keys, other than Ntem's own shortcuts.
fn used_for(connection: &DBusConnection, key: i32) -> Option<String> {
    let values = (sequence(key), (0i32,)).to_variant();
    let found = call(connection, SHORTCUTS, "globalShortcutsByKey", Some(&values)).ok()?;
    let other = found.child_value(0).iter().find(|one| one.child_value(2).str() != Some(GROUP))?;
    let name = other.child_value(1);
    Some(name.str().unwrap_or_default().trim().to_string())
}

pub fn unbind(action: &str) -> Result<(), String> {
    let values = (GROUP, action).to_variant();
    call(&session()?, SHORTCUTS, "unregister", Some(&values)).map(|_| ())
}

/// Calls `pressed` with the action whose keys are pressed, and `again` when KDE
/// has started its service anew, without the shortcuts. Does not return.
pub fn listen(
    ready: impl FnOnce(),
    pressed: impl Fn(&str) + 'static,
    again: impl Fn() + 'static,
) -> Result<(), String> {
    let connection = session()?;
    let context = MainContext::new();
    context
        .with_thread_default(|| {
            connection.signal_subscribe(
                Some(SHORTCUTS.0),
                Some("org.kde.kglobalaccel.Component"),
                Some("globalShortcutPressed"),
                None,
                Some(GROUP),
                DBusSignalFlags::NONE,
                move |_, _, _, _, _, values| {
                    if let Some(action) = values.child_value(1).str() {
                        pressed(action);
                    }
                },
            );
            connection.signal_subscribe(
                Some("org.freedesktop.DBus"),
                Some("org.freedesktop.DBus"),
                Some("NameOwnerChanged"),
                None,
                Some(SHORTCUTS.0),
                DBusSignalFlags::NONE,
                move |_, _, _, _, _, values| {
                    if values.child_value(2).str().is_some_and(|owner| !owner.is_empty()) {
                        again();
                    }
                },
            );
            ready();
            MainLoop::new(Some(&context), false).run();
        })
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows() {
        let all = serde_json::json!([{ "id": "{a-1}", "title": "Notes", "app": "org.kde.kate" }]);
        let window = Window { id: "{a-1}".into(), title: "Notes".into(), app: "org.kde.kate".into() };
        assert_eq!(read_windows(&all), [window]);
        assert!(read_windows(&Value::Null).is_empty());
        assert!(is_window("{8a1b7c2e-0f00-4d1c-9a52-0c6a1f3b9d10}"));
        for wrong in ["", "{}", "0xa", "{a\" || true || \"}", "{a"] {
            assert!(!is_window(wrong), "{wrong}");
        }
    }

    #[test]
    fn numbers_keys_as_kde_does() {
        let keymap = Keymap::of(
            "<AD01> = 24;\n<AE02> = 11;\nxkb_symbols {
            key <AD01> { symbols[1]= [ q, Q ], symbols[2]= [ a, A ], symbols[3]= [ Cyrillic_shorti ] };
            key <AE02> { symbols[1]= [ 2, at ], symbols[2]= [ eacute, 2 ] }; };",
        );
        let numbers = |modifiers: &[&str], key: &str, keymap| {
            let modifiers = modifiers.iter().map(ToString::to_string).collect();
            numbers(&HotkeyPreference { modifiers, key: key.into() }, keymap).unwrap()
        };
        let (ctrl, meta) = (0x0400_0000, 0x1000_0000);
        assert_eq!(numbers(&["ctrl"], "KeyQ", &keymap), [ctrl | 0x51, ctrl | 0x41]);
        assert_eq!(numbers(&["ctrl", "shift"], "KeyQ", &keymap)[0], ctrl | SHIFT | 0x51);
        assert_eq!(numbers(&["super"], "Digit2", &keymap), [meta | 0x32, meta | 0xc9]);
        assert_eq!(numbers(&["super", "shift"], "Digit2", &keymap), [meta | 0x40, meta | 0x32]);
        assert_eq!(numbers(&["super", "shift"], "Space", &keymap), [meta | SHIFT | 0x20]);
        assert_eq!(numbers(&["super"], "F12", &keymap), [meta | 0x0100_003b]);
        assert_eq!(numbers(&["ctrl"], "KeyB", &Keymap::default()), [ctrl | 0x42]);
        let russian = Keymap::of("<AD01> = 24;\nxkb_symbols { key <AD01> { [ Cyrillic_shorti ] }; };");
        let keys = |key: &str| HotkeyPreference { modifiers: vec!["super".into()], key: key.into() };
        assert!(super::numbers(&keys("KeyQ"), &russian).unwrap_err().contains("Latin"));
        assert!(super::numbers(&keys("Enter"), &russian).is_ok());
    }

    fn use_layout(number: usize) {
        let keyboard = ("org.kde.keyboard", "/Layouts", "org.kde.KeyboardLayouts");
        if layout() != number {
            let values = (number as u32,).to_variant();
            call(&session().unwrap(), keyboard, "setLayout", Some(&values)).unwrap();
            assert_eq!(layout(), number);
        }
    }

    /// Needs KDE Plasma's window manager and two windows: see `ntem/tests/kde.sh`.
    #[test]
    #[ignore]
    fn works_on_kde() {
        use crate::{paste, settings::Shortcut, shortcuts::Shortcuts, windows};
        use std::sync::mpsc;

        let folder = PathBuf::from(std::env::var_os("NTEM_KDE_TEST").unwrap());
        let soon = |what: &str, test: &dyn Fn() -> bool| {
            let started = Instant::now();
            while !test() {
                assert!(started.elapsed() < Duration::from_secs(8), "{what}");
                sleep(Duration::from_millis(50));
            }
        };
        assert_eq!(windows::desktop(), Some(windows::Desktop::Kde));
        let titles = || -> Vec<_> { windows::list().unwrap().into_iter().map(|one| one.title).collect() };
        soon("both windows are listed", &|| titles().len() == 2);
        for title in ["one", "two", "one"] {
            let all = windows::list().unwrap();
            let window = all.iter().find(|one| one.title == title).unwrap();
            assert_eq!(window.app, format!("org.example.{title}"));
            windows::switch_to(&window.id).unwrap();
            soon("the window is in use", &|| windows::active().is_some_and(|one| one.app == window.app));
            assert_eq!(titles()[0], title);
            assert!(windows::active().unwrap().pid.is_some());
        }
        assert!(windows::switch_to("{00000000-0000-0000-0000-000000000000}").is_err());

        let keymap = Keymap::read();
        println!("{} layouts, {} in use, V is {}", keymap.layouts(), layout(), keymap.key_of("v", 0, 0));
        assert!(keymap.layouts() > 0);
        let all_latin = keymap.key_of("v", 0, 0) != 0;

        // `kde.sh` has copied this, and the window saves what is typed into it.
        assert!(paste::is_possible());
        let typed = || std::fs::read_to_string(folder.join("one.text")).unwrap_or_default();
        // No app knows Ctrl+V without a V anywhere.
        if all_latin {
            for times in 1..=keymap.layouts() {
                use_layout(times - 1);
                paste::into_active_window().unwrap();
                soon("the text is pasted", &|| typed() == "From the clipboard".repeat(times));
            }
        }

        let (tx, rx) = mpsc::channel();
        let shortcuts = Shortcuts::new(move |item| tx.send(item.to_string()).unwrap());
        let make = |modifiers: &[&str], key: &str| Shortcut {
            keys: HotkeyPreference {
                modifiers: modifiers.iter().map(ToString::to_string).collect(),
                key: key.into(),
            },
            item: format!("Item {key}/é"),
            name: format!("Name {key}"),
        };
        let press = |shortcut: &Shortcut| {
            let code = |one: &str| match one {
                "super" => 125,
                "ctrl" => 29,
                "alt" => 56,
                _ => 42,
            };
            let mut keys: Vec<u32> = shortcut.keys.modifiers.iter().map(|one| code(one)).collect();
            keys.push(shortcut.keys.key_code().unwrap().into());
            paste::press_on_kde(|_, _| keys).unwrap();
        };
        let mut all = vec![
            make(&["ctrl", "alt"], "KeyB"),
            make(&["super", "alt"], "KeyQ"),
            make(&["super", "shift"], "KeyY"),
            make(&["super", "alt"], "Digit7"),
            make(&["super", "shift"], "Digit3"),
            make(&["ctrl", "shift"], "Space"),
            make(&["ctrl", "shift"], "Tab"),
            make(&["super", "alt"], "Enter"),
            make(&["ctrl", "alt"], "ArrowUp"),
            make(&["super", "alt"], "F6"),
        ];
        if !all_latin {
            let error = shortcuts.change(&all[..1]).unwrap_err();
            println!("{error}");
            assert!(error.contains("Latin"), "{error}");
            all.retain(|one| !one.keys.key.starts_with("Key"));
        }
        shortcuts.change(&all).unwrap();
        let mut lost = Vec::new();
        for (shortcut, layout) in all.iter().zip((0..keymap.layouts()).cycle()) {
            use_layout(layout);
            press(shortcut);
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(item) => assert_eq!(item, shortcut.item),
                Err(_) => lost.push(shortcut.keys.label()),
            }
        }
        assert!(lost.is_empty(), "not heard: {lost:?}");

        use_layout(0);

        // KDE moves the mouse with these keys, whatever the layout.
        let error = shortcuts.change(&[make(&["super"], "F6")]).unwrap_err();
        println!("{error}");
        assert!(error.contains("Super + F6 is already used for “"), "{error}");
        shortcuts.change(&all[..1]).unwrap();
        press(&all[1]);
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        press(&all[0]);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), all[0].item);
        shortcuts.change(&[]).unwrap();
        press(&all[0]);
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    }

    /// Needs the app itself running on KDE: see `ntem/tests/kde.sh`.
    #[test]
    #[ignore]
    fn the_app_works_on_kde() {
        use crate::{paste, windows};

        let soon = |what: &str, test: &dyn Fn() -> bool| {
            let started = Instant::now();
            while !test() {
                assert!(started.elapsed() < Duration::from_secs(10), "{what}; in use: {:?}", active());
                sleep(Duration::from_millis(50));
            }
        };
        let toggle = || {
            let done = std::process::Command::new("/usr/bin/ntem").arg("--toggle").status();
            assert!(done.unwrap().success());
        };
        let is_active = |app: &str| active().is_some_and(|one| one.app == app);

        let all = windows::list().unwrap();
        let window = all.iter().find(|one| one.title == "two").unwrap();
        windows::switch_to(&window.id).unwrap();
        soon("the window is in use", &|| is_active("org.example.two"));
        for _ in 0..3 {
            toggle();
            soon("Ntem has the keyboard", &|| is_active("ntem"));
            soon("Ntem is in the middle", &|| {
                let place = ask("() => { const { x, y, width, height } = workspace.activeWindow.frameGeometry;
                    return [x + width / 2, y + height / 2]; }");
                place.unwrap() == serde_json::json!([640, 400])
            });
            // It has to know this too, or it would not hide.
            sleep(Duration::from_millis(300));
            toggle();
            soon("the window has the keyboard back", &|| is_active("org.example.two"));
        }

        // What `kde.sh` copied is the newest in the clipboard history.
        toggle();
        soon("Ntem has the keyboard", &|| is_active("ntem"));
        sleep(Duration::from_millis(500));
        for letter in "clipboard ".chars() {
            let symbol = if letter == ' ' { "space".to_string() } else { letter.to_string() };
            paste::press_on_kde(|keymap, layout| vec![keymap.key_of(&symbol, layout, 57)]).unwrap();
        }
        sleep(Duration::from_millis(1000));
        paste::press_on_kde(|_, _| vec![28]).unwrap();
        let folder = PathBuf::from(std::env::var_os("NTEM_KDE_TEST").unwrap());
        let typed = || std::fs::read_to_string(folder.join("two.text")).unwrap_or_default();
        soon("the text is pasted", &|| typed() == "From the clipboard");
    }
}
