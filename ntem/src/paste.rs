//! Pastes what was just copied into the window that was in use, by pressing
//! the keys for it. Works where `windows` can tell which window that is.

use crate::{
    kde,
    keymap::Keymap,
    windows::{self, ActiveWindow, Desktop},
};
use std::{
    error::Error,
    fs::File,
    io::Write,
    os::fd::AsFd,
    thread::sleep,
    time::{Duration, Instant},
};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;
use x11rb::{
    connection::Connection as _,
    protocol::{
        xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
        xtest::ConnectionExt as _,
    },
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// How long the other window may take to come back.
const FOCUS_TIME: Duration = Duration::from_millis(800);
/// Apps need a moment to notice that they have the keyboard, or a new one.
const SETTLE: Duration = Duration::from_millis(80);
const KEY_TIME: Duration = Duration::from_millis(20);

/// Terminals use Ctrl+V for something else, and paste with Ctrl+Shift+V.
const TERMINALS: [&str; 19] = [
    "alacritty",
    "contour",
    "foot",
    "footclient",
    "ghostty",
    "gnome-terminal",
    "kgx",
    "kitty",
    "konsole",
    "lxterminal",
    "mate-terminal",
    "ptyxis",
    "rio",
    "terminator",
    "terminology",
    "tilix",
    "warp",
    "wezterm",
    "xfce4-terminal",
];

pub fn is_possible() -> bool {
    match windows::desktop() {
        Some(Desktop::Kde) => kde_allows_it(),
        desktop => desktop.is_some(),
    }
}

/// Call this once Ntem's own window is hidden.
pub fn into_active_window() -> std::result::Result<(), String> {
    let started = Instant::now();
    let window = loop {
        match windows::active() {
            Some(window) if !window.app.eq_ignore_ascii_case("ntem") => break window,
            _ if started.elapsed() > FOCUS_TIME => {
                return Err("No window to paste into".to_string());
            }
            _ => sleep(Duration::from_millis(25)),
        }
    };
    sleep(SETTLE);
    let shift = is_terminal(&window);
    let pressed = match windows::desktop() {
        Some(Desktop::Kde) => on_kde(shift),
        Some(Desktop::X11) => on_x11(shift),
        _ => on_wayland(shift),
    };
    pressed.map_err(|error| format!("Could not press the keys: {error}"))
}

/// A terminal may show a program under a name of its own, so the process counts too.
fn is_terminal(window: &ActiveWindow) -> bool {
    let program = window
        .pid
        .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok());
    is_terminal_name(&window.app) || program.is_some_and(|name| is_terminal_name(name.trim()))
}

fn is_terminal_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // "org.kde.konsole" and "gnome-terminal-server", but not "footage".
    let last = name.rsplit('.').next().unwrap_or_default();
    TERMINALS.iter().any(|terminal| {
        last.strip_prefix(terminal)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    }) || name == "org.gnome.terminal"
        || name == "org.gnome.console"
}

/// A plain US keyboard, so that V is V whatever the user's own layout is.
const KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes { include "evdev+aliases(qwerty)" };
    xkb_types { include "complete" };
    xkb_compat { include "complete" };
    xkb_symbols { include "pc+us+inet(evdev)" };
};"#;
const CTRL: (u32, u32) = (29, 4);
const SHIFT: (u32, u32) = (42, 1);
const V: u32 = 47;

struct NoEvents;

fn on_wayland(shift: bool) -> Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<NoEvents>(&connection)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let manager: ZwpVirtualKeyboardManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
    let keymap = keymap_file()?;
    // 1 stands for the XKB text format. The size counts the closing zero.
    keyboard.keymap(1, keymap.as_fd(), KEYMAP.len() as u32 + 1);

    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u32;
    let held = if shift { vec![CTRL, SHIFT] } else { vec![CTRL] };
    for (key, _) in &held {
        keyboard.key(now(), *key, 1);
    }
    keyboard.modifiers(held.iter().map(|(_, mask)| mask).sum(), 0, 0, 0);
    queue.roundtrip(&mut NoEvents)?;
    // Apps read the new layout first, and some lose a key that comes at once.
    sleep(SETTLE);
    keyboard.key(now(), V, 1);
    queue.roundtrip(&mut NoEvents)?;
    sleep(KEY_TIME);
    keyboard.key(now(), V, 0);
    for (key, _) in held.iter().rev() {
        keyboard.key(now(), *key, 0);
    }
    keyboard.modifiers(0, 0, 0, 0);
    keyboard.destroy();
    queue.roundtrip(&mut NoEvents)?;
    Ok(())
}

/// KDE lets a program press keys if its desktop file asks for that, and only the
/// program that the file starts. So it works once Ntem is installed.
fn kde_allows_it() -> bool {
    let all = Connection::connect_to_env()
        .ok()
        .and_then(|connection| registry_queue_init::<NoEvents>(&connection).ok());
    all.is_some_and(|(globals, _)| {
        let name = OrgKdeKwinFakeInput::interface().name;
        globals.contents().with_list(|list| list.iter().any(|one| one.interface == name))
    })
}

/// KDE has no keyboard of its own for an app, so this presses the keys of the
/// person's keyboard, wherever they are on it.
fn on_kde(shift: bool) -> Result<()> {
    press_on_kde(|keymap, layout| {
        let mut keys = vec![keymap.key_of("Control_L", layout, CTRL.0)];
        if shift {
            keys.push(keymap.key_of("Shift_L", layout, SHIFT.0));
        }
        keys.push(keymap.key_of("v", layout, V));
        keys
    })
}

/// Presses the keys that `choose` finds on the keyboard, all at once.
pub(crate) fn press_on_kde(choose: impl FnOnce(&Keymap, usize) -> Vec<u32>) -> Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<NoEvents>(&connection)?;
    let input: OrgKdeKwinFakeInput = globals.bind(&queue.handle(), 4..=5, ())?;
    input.authenticate("Ntem".into(), "Paste into the window in use".into());
    queue.roundtrip(&mut NoEvents)?;

    let keys = choose(&Keymap::read(), kde::layout());
    for key in &keys {
        input.keyboard_key(*key, 1);
    }
    queue.roundtrip(&mut NoEvents)?;
    sleep(KEY_TIME);
    for key in keys.iter().rev() {
        input.keyboard_key(*key, 0);
    }
    queue.roundtrip(&mut NoEvents)?;
    Ok(())
}

/// The desktop reads the layout from a file, which is gone once both close it.
fn keymap_file() -> Result<File> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let path = std::path::Path::new(&folder).join(format!("ntem-keymap-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut file = File::options().read(true).write(true).create_new(true).open(&path)?;
    std::fs::remove_file(&path)?;
    file.write_all(KEYMAP.as_bytes())?;
    file.write_all(&[0])?;
    Ok(file)
}

macro_rules! ignore_events {
    ($($object:ty => $data:ty),* $(,)?) => {$(
        impl Dispatch<$object, $data> for NoEvents {
            fn event(
                _: &mut Self,
                _: &$object,
                _: <$object as Proxy>::Event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
ignore_events!(
    WlRegistry => GlobalListContents,
    WlSeat => (),
    ZwpVirtualKeyboardManagerV1 => (),
    ZwpVirtualKeyboardV1 => (),
    OrgKdeKwinFakeInput => (),
);

/// The key for `symbol`: one that gives it by itself, or in a second layout, as
/// next to Russian. Otherwise its usual place, which apps also go by.
fn x11_key(rows: &[&[u32]], first: u8, symbol: u32, usual: u8) -> u8 {
    let alone = rows.iter().position(|symbols| symbols.first() == Some(&symbol));
    let at = alone.or_else(|| rows.iter().position(|symbols| symbols.contains(&symbol)));
    at.map_or(usual, |at| first + at as u8)
}

fn on_x11(shift: bool) -> Result<()> {
    const CONTROL_L: u32 = 0xffe3;
    const SHIFT_L: u32 = 0xffe1;
    let (connection, _) = x11rb::connect(None)?;
    let (first, last) = (connection.setup().min_keycode, connection.setup().max_keycode);
    let layout = connection.get_keyboard_mapping(first, last - first + 1)?.reply()?;
    let rows: Vec<_> = layout.keysyms.chunks(layout.keysyms_per_keycode.max(1).into()).collect();
    let mut keys = vec![x11_key(&rows, first, CONTROL_L, 37)];
    if shift {
        keys.push(x11_key(&rows, first, SHIFT_L, 50));
    }
    keys.push(x11_key(&rows, first, 'v' as u32, 55));
    let press = |kind, key| -> Result<()> {
        connection
            .xtest_fake_input(kind, key, x11rb::CURRENT_TIME, x11rb::NONE, 0, 0, 0)?
            .check()?;
        Ok(())
    };
    for key in &keys {
        press(KEY_PRESS_EVENT, *key)?;
    }
    sleep(KEY_TIME);
    for key in keys.iter().rev() {
        press(KEY_RELEASE_EVENT, *key)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    #[test]
    fn knows_terminals_by_their_names() {
        for name in [
            "foot",
            "Alacritty",
            "com.mitchellh.ghostty",
            "org.wezfurlong.wezterm",
            "wezterm-gui",
            "org.kde.konsole",
            "gnome-terminal-server",
            "org.gnome.Terminal",
            "org.gnome.Ptyxis",
        ] {
            assert!(is_terminal_name(name), "{name}");
        }
        for name in ["", "footage", "google-chrome", "org.gnome.TextEditor", "code"] {
            assert!(!is_terminal_name(name), "{name}");
        }
    }

    #[test]
    fn finds_the_key_in_any_layout() {
        let (v, m) = ('v' as u32, 0x6cd);
        assert_eq!(x11_key(&[&[1, v], &[v, 2]], 8, v, 55), 9);
        assert_eq!(x11_key(&[&[1, 2], &[m, m, v]], 8, v, 55), 9);
        assert_eq!(x11_key(&[&[m]], 8, v, 55), 55);
    }

    #[test]
    fn a_terminal_showing_a_program_is_still_a_terminal() {
        let folder = std::env::temp_dir().join(format!("ntem-paste-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("foot");
        std::fs::write(&program, "#!/bin/sh\nread -r _\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A program that another test starts may hold the new file open for a moment.
        let mut foot = (0..100)
            .find_map(|_| match Command::new(&program).stdin(Stdio::piped()).spawn() {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    sleep(Duration::from_millis(10));
                    None
                }
                started => Some(started.unwrap()),
            })
            .unwrap();
        let window = |pid| ActiveWindow { app: "org.example.notes".into(), pid };
        // The system gives a program its name a moment after it starts.
        let found = (0..100).any(|_| {
            sleep(Duration::from_millis(10));
            is_terminal(&window(Some(foot.id())))
        });
        foot.kill().unwrap();
        foot.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        assert!(found);
        assert!(!is_terminal(&window(Some(std::process::id()))));
        assert!(!is_terminal(&window(None)));
    }
}
