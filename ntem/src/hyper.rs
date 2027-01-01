//! Makes Caps Lock a Hyper key: held down, it is Ctrl, Alt, Shift and Super at
//! once, for every program. Shift and Caps Lock do what Caps Lock did.
//!
//! The desktop tells which keyboard layout is in use, and gets the same one back
//! with only Caps Lock changed. That lasts for as long as the desktop runs, or
//! until it reads its configuration again; no configuration file is touched.

use crate::windows::{desktop, run, Desktop};
use std::{
    fs::File,
    io::Write,
    os::{fd::OwnedFd, unix::fs::FileExt, unix::fs::OpenOptionsExt},
    path::PathBuf,
    process::{Command, Stdio},
};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_keyboard::{self, WlKeyboard},
        wl_registry::{self, WlRegistry},
        wl_seat::{self, WlSeat},
    },
    Connection, Dispatch, QueueHandle,
};

const CAPS: &str = "key <CAPS>";
/// More than any layout needs.
const LARGEST: usize = 4 * 1024 * 1024;

pub fn is_possible() -> bool {
    match desktop() {
        Some(Desktop::X11) => run("xkbcomp", &["-version"]).is_ok(),
        other => other.is_some(),
    }
}

/// Turns the key on, unless it is on already.
pub fn turn_on() -> Result<(), String> {
    let file = file("ntem-keyboard.xkb")?;
    let path = file.to_str().ok_or("The path of the layout is not plain text")?;
    let desktop = desktop().ok_or("This desktop does not let apps change a key")?;
    if desktop == Desktop::Hyprland {
        match hyprland_file()?.as_str() {
            "" => {}
            used if used == path => return Ok(()),
            _ => return Err("Your Hyprland configuration has a keyboard file of its own (kb_file)".to_string()),
        }
    }
    let layout = match desktop {
        Desktop::X11 => x11_layout()?,
        _ => wayland_layout().map_err(|error| format!("Could not read the keyboard layout: {error}"))?,
    };
    if is_on(&layout) {
        return Ok(());
    }
    let changed = with_hyper(&layout).ok_or("This keyboard layout has no Caps Lock")?;
    save(&file, &changed)?;
    match desktop {
        Desktop::Hyprland => set_hyprland_file(path),
        Desktop::Sway => run("swaymsg", &["--", "input", "type:keyboard", "xkb_file", &format!("\"{path}\"")]).map(|_| ()),
        Desktop::X11 => {
            save(&self::file("ntem-keyboard-before.xkb")?, &layout)?;
            set_x11_layout(path)
        }
    }
}

pub fn turn_off() -> Result<(), String> {
    match desktop() {
        Some(Desktop::Hyprland) if hyprland_file()?.ends_with("/ntem-keyboard.xkb") => set_hyprland_file(""),
        // Sway has no other way back to the layout of its configuration.
        Some(Desktop::Sway) if wayland_layout().is_ok_and(|layout| is_on(&layout)) => {
            run("swaymsg", &["reload"]).map(|_| ())
        }
        Some(Desktop::X11) if is_on(&x11_layout()?) => {
            let before = file("ntem-keyboard-before.xkb")?;
            set_x11_layout(before.to_str().ok_or("The path of the layout is not plain text")?)
        }
        _ => Ok(()),
    }
}

/// Where the definition of Caps Lock is, from `key` up to the last `;`.
fn caps(layout: &str) -> Option<(usize, usize)> {
    let start = layout.find(CAPS)?;
    let mut depth = 0;
    for (at, byte) in layout[start..].bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b';' if depth == 0 => return Some((start, start + at + 1)),
            _ => {}
        }
    }
    None
}

fn is_on(layout: &str) -> bool {
    caps(layout).is_some_and(|(start, end)| {
        let key = &layout[start..end];
        key.contains("SetMods") && key.contains("Control") && key.contains("Mod4")
    })
}

fn with_hyper(layout: &str) -> Option<String> {
    let (start, end) = caps(layout)?;
    // Some have the key for typing accents and signs here, and need it.
    let (symbol, action) = if layout[start..end].contains("Multi_key") {
        ("Multi_key", "NoAction()")
    } else {
        ("Caps_Lock", "LockMods(modifiers=Lock)")
    };
    Some(format!(
        "{}{CAPS} {{ type= \"TWO_LEVEL\", repeat= No, symbols[Group1]= [ NoSymbol, {symbol} ], \
         actions[Group1]= [ SetMods(modifiers=Shift+Control+Mod1+Mod4), {action} ] }};{}",
        &layout[..start],
        &layout[end..],
    ))
}

/// In a folder that only this person can open, and that is emptied when they log out.
fn file(name: &str) -> Result<PathBuf, String> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(folder).join(name))
}

fn save(path: &PathBuf, layout: &str) -> Result<(), String> {
    File::options()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(layout.as_bytes()))
        .map_err(|error| format!("Could not save the keyboard layout: {error}"))
}

// Hyprland

fn hyprland_file() -> Result<String, String> {
    let answer = run("hyprctl", &["getoption", "input:kb_file", "-j"])?;
    let option: serde_json::Value = serde_json::from_str(&answer).unwrap_or_default();
    let path = option["str"].as_str().unwrap_or_default();
    Ok(if path == "[[EMPTY]]" { String::new() } else { path.to_string() })
}

fn set_hyprland_file(path: &str) -> Result<(), String> {
    let lua = format!("hl.config({{ input = {{ kb_file = {} }} }})", crate::shortcuts::lua(path));
    let done = |answer: Result<String, String>| answer.is_ok_and(|answer| answer.trim() == "ok");
    if done(run("hyprctl", &["eval", &lua])) || done(run("hyprctl", &["keyword", "input:kb_file", path])) {
        Ok(())
    } else {
        Err("Hyprland did not take the keyboard layout".to_string())
    }
}

// X11

fn x11_display() -> Result<String, String> {
    std::env::var("DISPLAY").map_err(|_| "DISPLAY is not set".to_string())
}

fn x11_layout() -> Result<String, String> {
    run("xkbcomp", &["-w0", "-xkb", &x11_display()?, "-"])
}

fn set_x11_layout(path: &str) -> Result<(), String> {
    let status = Command::new("xkbcomp")
        .args(["-w0", path, &x11_display()?])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        _ => Err("Could not change the keyboard layout with xkbcomp".to_string()),
    }
}

// Wayland

#[derive(Default)]
struct Reader {
    layout: Option<(OwnedFd, usize)>,
}

/// Every program gets the layout from the desktop, to know what the keys mean.
fn wayland_layout() -> Result<String, Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Reader>(&connection)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let _keyboard = seat.get_keyboard(&handle, ());
    let mut reader = Reader::default();
    queue.roundtrip(&mut reader)?;
    let (file, size) = reader.layout.ok_or("there is no keyboard")?;
    if size > LARGEST {
        return Err("it is too large".into());
    }
    let mut bytes = vec![0; size];
    // The place in the file is shared with others, so it is not moved.
    File::from(file).read_exact_at(&mut bytes, 0)?;
    bytes.truncate(bytes.iter().position(|byte| *byte == 0).unwrap_or(size));
    Ok(String::from_utf8(bytes)?)
}

impl Dispatch<WlKeyboard, ()> for Reader {
    fn event(
        reader: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Keymap { fd, size, .. } = event {
            reader.layout = Some((fd, size as usize));
        }
    }
}

impl Dispatch<WlSeat, ()> for Reader {
    fn event(_: &mut Self, _: &WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlRegistry, GlobalListContents> for Reader {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_caps_lock() {
        let plain = "a;\n\tkey <CAPS> {\t[ Caps_Lock ] };\n\tkey <LFSH> { [ Shift_L ] };\n\tmodifier_map Lock { <CAPS> };\n";
        assert!(!is_on(plain));
        let changed = with_hyper(plain).unwrap();
        assert!(is_on(&changed));
        assert!(changed.contains("[ NoSymbol, Caps_Lock ]"));
        assert!(changed.starts_with("a;\n\tkey <CAPS> { type"));
        assert!(changed.ends_with("};\n\tkey <LFSH> { [ Shift_L ] };\n\tmodifier_map Lock { <CAPS> };\n"));

        let accents = "key <CAPS> { type= \"TWO_LEVEL\", symbols[1]= [ { a, b }, Multi_key ],\n actions[1]= [ LockMods(modifiers=Lock), NoAction() ] };\nx";
        let changed = with_hyper(accents).unwrap();
        assert!(changed.contains("[ NoSymbol, Multi_key ]") && changed.ends_with("};\nx"));
        assert_eq!(with_hyper("key <LFSH> { [ Shift_L ] };"), None);
        assert_eq!(with_hyper("key <CAPS> { [ Caps_Lock ]"), None);
    }
}
