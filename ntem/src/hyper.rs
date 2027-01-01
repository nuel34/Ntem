//! Makes Caps Lock a Hyper key: held down, it is Ctrl, Alt, Shift and Super at
//! once, for every program. Shift and Caps Lock do what Caps Lock did.
//!
//! A quick press can still turn capitals on and off. One key can't do both by
//! itself, so the desktop tells when it was tapped. On X11, Caps Lock is then
//! switched. Wayland has no way to ask for that, so there the desktop gets a
//! second layout in which letters are capitals and the light of Caps Lock is on.
//!
//! The desktop tells which keyboard layout is in use, and gets the same one back
//! with only Caps Lock changed. That lasts for as long as the desktop runs, or
//! until it reads its configuration again; no configuration file is touched.

use crate::{
    settings::HyperTap,
    shortcuts::{hyprctl, lua, program},
    windows::{desktop, run, Desktop},
};
use std::{
    collections::HashSet,
    fs::File,
    io::Write,
    os::{fd::OwnedFd, unix::fs::FileExt, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use x11rb::{
    connection::Connection as _,
    protocol::{
        xinput::{self, ConnectionExt as _},
        xkb::{self, ConnectionExt as _},
        xproto::{ConnectionExt as _, KeyButMask, ModMask},
        Event,
    },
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

/// What Sway runs for a tap.
pub const CAPITALS: &str = "--capitals";
const CAPS: &str = "key <CAPS>";
/// The same key for X11 and Wayland.
const CAPS_CODE: u32 = 66;
/// Both sides of Shift, Ctrl, Alt and Super.
const MODIFIER_CODES: [u32; 8] = [50, 62, 37, 105, 64, 108, 133, 134];
/// A longer press is not a tap, in milliseconds.
const TAP: u32 = 400;
const LAYOUT: &str = "ntem-keyboard.xkb";
const CAPITALS_LAYOUT: &str = "ntem-keyboard-capitals.xkb";
/// More than any layout needs.
const LARGEST: usize = 4 * 1024 * 1024;

pub fn is_possible() -> bool {
    match desktop() {
        Some(Desktop::X11) => run("xkbcomp", &["-version"]).is_ok(),
        other => other.is_some(),
    }
}

/// Turns the key on, unless it is on already, and sets what a tap does.
pub fn turn_on(tap: HyperTap) -> Result<(), String> {
    let desktop = desktop().ok_or("This desktop does not let apps change a key")?;
    let path = text(&file(LAYOUT)?)?;
    let on = match desktop {
        Desktop::Hyprland => {
            let used = hyprland_file()?;
            if !used.is_empty() && !is_ours(&used) {
                return Err("Your Hyprland configuration has a keyboard file of its own (kb_file)".to_string());
            }
            !used.is_empty()
        }
        _ => is_on(&layout(desktop)?),
    };
    if !on {
        let before = layout(desktop)?;
        let changed = with_hyper(&before).ok_or("This keyboard layout has no Caps Lock")?;
        save(&file(LAYOUT)?, &changed)?;
        match desktop {
            Desktop::Hyprland => set_hyprland_file(&path)?,
            Desktop::Sway => set_sway_file(&path)?,
            Desktop::X11 => {
                save(&file("ntem-keyboard-before.xkb")?, &before)?;
                set_x11_layout(&path)?;
            }
        }
    }
    if desktop != Desktop::X11 && tap == HyperTap::Capitals {
        let hyper = std::fs::read_to_string(&path)
            .map_err(|error| format!("Could not read the keyboard layout: {error}"))?;
        save(&file(CAPITALS_LAYOUT)?, &with_capitals(&hyper))?;
    }
    match desktop {
        Desktop::Hyprland => set_hyprland_tap(tap),
        Desktop::Sway => set_sway_tap(tap),
        Desktop::X11 => Ok(()),
    }
}

pub fn turn_off() -> Result<(), String> {
    match desktop() {
        Some(Desktop::Hyprland) if is_ours(&hyprland_file()?) => {
            set_hyprland_tap(HyperTap::Nothing)?;
            set_hyprland_file("")
        }
        // Sway has no other way back to the layout of its configuration.
        Some(Desktop::Sway) if wayland_layout().is_ok_and(|layout| is_on(&layout)) => {
            run("swaymsg", &["reload"]).map(|_| ())
        }
        Some(Desktop::X11) if is_on(&x11_layout()?) => {
            set_x11_layout(&text(&file("ntem-keyboard-before.xkb")?)?)
        }
        _ => Ok(()),
    }
}

fn layout(desktop: Desktop) -> Result<String, String> {
    match desktop {
        Desktop::X11 => x11_layout(),
        _ => wayland_layout().map_err(|error| format!("Could not read the keyboard layout: {error}")),
    }
}

fn is_ours(path: &str) -> bool {
    [LAYOUT, CAPITALS_LAYOUT]
        .iter()
        .any(|name| path.strip_suffix(name).is_some_and(|folder| folder.ends_with('/')))
}

fn text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| "The path of the layout is not plain text".to_string())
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
    // Hyprland gives the number of a sign in place of its name.
    let key = &layout[start..end];
    let (symbol, action) = if key.contains("Multi_key") || key.contains("0xff20") {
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

const CAPITALS_LIGHT: &str = "indicator \"Caps Lock\" {";

/// The same layout as if Caps Lock were on all the time.
fn with_capitals(layout: &str) -> String {
    let mut changed = String::with_capacity(layout.len() + 4096);
    let mut rest = layout;
    while let Some(start) = [rest.find("type \""), rest.find(CAPITALS_LIGHT)].into_iter().flatten().min() {
        let Some(length) = rest[start..].find("};") else { break };
        let end = start + length + 2;
        changed.push_str(&rest[..start]);
        let block = &rest[start..end];
        if block.starts_with(CAPITALS_LIGHT) {
            // Lit whichever language is in use, so always.
            changed.push_str(&format!("{CAPITALS_LIGHT} whichGroupState= Effective; groups= All; }};"));
        } else {
            changed.push_str(&capitals_type(block).unwrap_or_else(|| block.to_string()));
        }
        rest = &rest[end..];
    }
    changed.push_str(rest);
    changed
}

fn is_with_capitals(layout: &str) -> bool {
    layout
        .split_once(CAPITALS_LIGHT)
        .and_then(|(_, after)| after.split_once("};"))
        .is_some_and(|(light, _)| light.contains("whichGroupState"))
}

/// A key type says which modifiers give which symbol of a key. Here, Caps Lock is
/// swapped with no Caps Lock. Keys for commands, such as Ctrl + C, stay the same.
fn capitals_type(block: &str) -> Option<String> {
    let (name, body) = block.strip_suffix("};")?.split_once('{')?;
    let list = |text: &str| -> Vec<String> {
        text.split('+')
            .map(|one| one.trim().to_string())
            .filter(|one| !one.is_empty() && !one.eq_ignore_ascii_case("none"))
            .collect()
    };
    let (mut modifiers, mut levels, mut names) = (Vec::new(), Vec::new(), String::new());
    for (key, value) in body.split(';').filter_map(|line| line.split_once('=')) {
        let key = key.trim();
        if key == "modifiers" {
            modifiers = list(value);
        } else if let Some(map) = key.strip_prefix("map[").and_then(|map| map.strip_suffix(']')) {
            levels.push((list(map), value.trim()));
        } else if key.starts_with("level_name") {
            names.push_str(&format!(" {key}={value};"));
        }
    }
    let is_lock = |one: &String| one == "Lock";
    if !modifiers.iter().any(is_lock) {
        return None;
    }
    let commands: Vec<String> = ["Control", "Mod1", "Mod4"]
        .iter()
        .map(ToString::to_string)
        .filter(|one| !modifiers.contains(one))
        .collect();

    let join = |modifiers: &[String]| match modifiers {
        [] => "None".to_string(),
        some => some.join("+"),
    };
    let mut changed = format!(
        "{name}{{ modifiers= {};",
        join(&[modifiers.as_slice(), &commands].concat())
    );
    for (held, level) in &levels {
        let mut swapped: Vec<String> = held.iter().filter(|one| !is_lock(one)).cloned().collect();
        if swapped.len() == held.len() {
            swapped.push("Lock".to_string());
        }
        changed.push_str(&format!(" map[{}]= {level};", join(&swapped)));
    }
    if !levels.iter().any(|(held, _)| held.is_empty()) {
        levels.push((Vec::new(), "1"));
    }
    for choice in 1..1 << commands.len() {
        let chosen: Vec<String> = commands
            .iter()
            .enumerate()
            .filter(|(at, _)| choice & (1 << at) != 0)
            .map(|(_, one)| one.clone())
            .collect();
        for (held, level) in &levels {
            let all = join(&[held.as_slice(), &chosen].concat());
            // Programs must still see that Ctrl is held.
            changed.push_str(&format!(" map[{all}]= {level}; preserve[{all}]= {};", join(&chosen)));
        }
    }
    Some(format!("{changed}{names} }};"))
}

/// In a folder that only this person can open, and that is emptied when they log out.
fn file(name: &str) -> Result<PathBuf, String> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(folder).join(name))
}

fn save(path: &Path, layout: &str) -> Result<(), String> {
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
    let lua = format!("hl.config({{ input = {{ kb_file = {} }} }})", lua(path));
    let done = |answer: Result<String, String>| answer.is_ok_and(|answer| answer.trim() == "ok");
    if done(run("hyprctl", &["eval", &lua])) || done(run("hyprctl", &["keyword", "input:kb_file", path])) {
        Ok(())
    } else {
        Err("Hyprland did not take the keyboard layout".to_string())
    }
}

/// Hyprland tells its configuration about every key, with the time.
fn set_hyprland_tap(tap: HyperTap) -> Result<(), String> {
    let stop = "if _G.ntem_tap then pcall(function() _G.ntem_tap:remove() end) end; _G.ntem_tap = nil; ";
    let used = hyprland_file()?;
    let plain = text(&file(LAYOUT)?)?;
    let capitals = text(&file(CAPITALS_LAYOUT)?)?;
    if tap == HyperTap::Nothing {
        // Versions without Lua never had it.
        let _ = hyprctl(&["eval", stop]);
        return if used == capitals { set_hyprland_file(&plain) } else { Ok(()) };
    }
    let modifiers = MODIFIER_CODES.map(|code| format!("[{code}]=true")).join(",");
    // An input method sends each key on once more, with the time it had. The
    // layout changes only after Hyprland is done with the key.
    let code = format!(
        "{stop}local modifiers, held = {{{modifiers}}}, {{}}; \
         local capitals, down, last, done = {}, nil, nil, nil; \
         _G.ntem_tap = hl.on('input.keyboard.key', function(code, time, state) \
           if code ~= {CAPS_CODE} then \
             if modifiers[code] then held[code] = state ~= 0 or nil end; \
             if state ~= 0 then down = nil end; \
             return \
           end; \
           if state ~= 0 then \
             if time ~= last and not (done and done >= time and done - time < 5000) then \
               last = time; down = next(held) == nil and time or nil \
             end; \
             return \
           end; \
           local tapped = down and time - down < {TAP}; \
           down, done = nil, time; \
           if not tapped then return end; \
           capitals = not capitals; \
           _G.ntem_tap_timer = hl.timer(function() \
             hl.config({{ input = {{ kb_file = capitals and {} or {} }} }}) \
           end, {{ timeout = 1, type = 'oneshot' }}) \
         end)",
        used == capitals,
        lua(&capitals),
        lua(&plain),
    );
    hyprctl(&["eval", &code])
        .map_err(|error| format!("A tap of the Hyper key needs a newer Hyprland: {error}"))
}

// Sway

fn set_sway_file(path: &str) -> Result<(), String> {
    run("swaymsg", &["--", "input", "type:keyboard", "xkb_file", &format!("\"{path}\"")]).map(|_| ())
}

/// Sway runs a shortcut for letting go of a key only when no other was pressed.
fn set_sway_tap(tap: HyperTap) -> Result<(), String> {
    let code = CAPS_CODE.to_string();
    if tap == HyperTap::Capitals {
        let command = format!("{} {CAPITALS}", program());
        return run("swaymsg", &["--", "bindcode", "--no-warn", "--release", &code, "exec", &command])
            .map(|_| ());
    }
    // There may be none.
    let _ = run("swaymsg", &["--", "unbindcode", "--release", &code]);
    if is_with_capitals(&layout(Desktop::Sway)?) {
        set_sway_file(&text(&file(LAYOUT)?)?)?;
    }
    Ok(())
}

pub fn switch_capitals_on_sway() -> Result<(), String> {
    let now = layout(Desktop::Sway)?;
    if !is_on(&now) {
        return Err("The Hyper key is off".to_string());
    }
    let next = if is_with_capitals(&now) { LAYOUT } else { CAPITALS_LAYOUT };
    set_sway_file(&text(&file(next)?)?)
}

// X11

/// Switches Caps Lock whenever its key is only tapped, for as long as `wanted` says so.
pub fn listen_for_taps_on_x11(wanted: impl Fn() -> bool) -> Result<(), Box<dyn std::error::Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    connection.xkb_use_extension(1, 0)?.reply()?;
    connection.xinput_xi_query_version(2, 2)?.reply()?;
    let mask = xinput::EventMask {
        deviceid: xinput::Device::ALL_MASTER.into(),
        mask: vec![xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE],
    };
    connection.xinput_xi_select_events(root, &[mask])?.check()?;
    let mut held = HashSet::new();
    let mut down = None;
    loop {
        match connection.wait_for_event()? {
            Event::XinputRawKeyPress(event) if event.detail == CAPS_CODE => {
                let repeated = event.flags.contains(xinput::KeyEventFlags::KEY_REPEAT);
                if !repeated {
                    down = held.is_empty().then_some(event.time);
                }
            }
            Event::XinputRawKeyPress(event) => {
                down = None;
                if MODIFIER_CODES.contains(&event.detail) {
                    held.insert(event.detail);
                }
            }
            Event::XinputRawKeyRelease(event) if event.detail == CAPS_CODE => {
                let tapped = down.take().is_some_and(|down| event.time.wrapping_sub(down) < TAP);
                if !tapped || !wanted() {
                    continue;
                }
                let now = connection.query_pointer(root)?.reply()?.mask;
                let lock = if now.contains(KeyButMask::LOCK) { ModMask::from(0u16) } else { ModMask::LOCK };
                connection
                    .xkb_latch_lock_state(
                        xkb::ID::USE_CORE_KBD.into(),
                        ModMask::LOCK,
                        lock,
                        false,
                        xkb::Group::M1,
                        ModMask::from(0u16),
                        false,
                        0,
                    )?
                    .check()?;
            }
            Event::XinputRawKeyRelease(event) => {
                held.remove(&event.detail);
            }
            _ => {}
        }
    }
}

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
        let numbers = accents.replace("Multi_key", "0xff20");
        assert_eq!(with_hyper(&numbers).unwrap(), changed);
        assert_eq!(with_hyper("key <LFSH> { [ Shift_L ] };"), None);
        assert_eq!(with_hyper("key <CAPS> { [ Caps_Lock ]"), None);
    }

    #[test]
    fn makes_a_layout_with_capitals_on() {
        let layout = "xkb_types {\n type \"ALPHABETIC\" {\n modifiers= Shift+Lock;\n map[Shift]= 2;\n map[Lock]= 2;\n \
            level_name[1]= \"Base\";\n };\n type \"TWO_LEVEL\" {\n modifiers= Shift;\n map[Shift]= 2;\n };\n};\n\
            indicator \"Caps Lock\" {\n whichModState= locked;\n modifiers= Lock;\n };\n\
            key <AC01> { type= \"ALPHABETIC\" };";
        assert!(!is_with_capitals(layout));
        let capitals = with_capitals(layout);
        assert!(is_with_capitals(&capitals));
        for part in [
            "modifiers= Shift+Lock+Control+Mod1+Mod4;",
            " map[Shift+Lock]= 2;",
            " map[None]= 2;",
            " map[Control]= 1; preserve[Control]= Control;",
            " map[Shift+Control+Mod4]= 2; preserve[Shift+Control+Mod4]= Control+Mod4;",
            "level_name[1]= \"Base\";",
            "type \"TWO_LEVEL\" {\n modifiers= Shift;\n map[Shift]= 2;\n };",
            "key <AC01> { type= \"ALPHABETIC\" };",
        ] {
            assert!(capitals.contains(part), "{part} in {capitals}");
        }
        assert!(!capitals.contains(" map[Shift]= 2; map"));
    }

    #[test]
    fn knows_its_own_files() {
        assert!(is_ours("/run/user/1000/ntem-keyboard.xkb"));
        assert!(is_ours("/run/user/1000/ntem-keyboard-capitals.xkb"));
        assert!(!is_ours("") && !is_ours("/home/me/my-ntem-keyboard.xkb"));
    }
}
