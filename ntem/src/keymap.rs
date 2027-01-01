//! Reads the keyboard layouts of a Wayland desktop, to know what is on a key.

use std::{
    collections::HashMap,
    error::Error,
    fs::File,
    os::{
        fd::OwnedFd,
        unix::fs::{FileExt, MetadataExt},
    },
};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_keyboard::{self, KeymapFormat, WlKeyboard},
        wl_registry::{self, WlRegistry},
        wl_seat::{self, Capability, WlSeat},
    },
    Connection, Dispatch, QueueHandle, WEnum,
};

/// Key codes in a layout are this much higher than those of Linux.
const OFFSET: u32 = 8;

/// What is on each key, in each layout that the person has set up. Without a
/// layout to read it is empty.
#[derive(Debug, Default)]
pub struct Keymap(Vec<Key>);

#[derive(Debug)]
struct Key {
    code: u32,
    /// For each layout: what the key gives by itself, with Shift, and so on.
    layouts: Vec<Vec<String>>,
}

impl Key {
    /// A key with fewer layouts than the others starts over with its first.
    fn layout(&self, number: usize) -> Option<&[String]> {
        let number = number.checked_rem(self.layouts.len())?;
        self.layouts.get(number).map(Vec::as_slice)
    }

    fn gives(&self, symbol: &str, layout: usize) -> bool {
        self.layout(layout).and_then(<[String]>::first).is_some_and(|first| first == symbol)
    }
}

impl Keymap {
    /// The layouts in use on this desktop.
    pub fn read() -> Self {
        match read_text() {
            Ok(text) => Self::parse(&text),
            Err(error) => {
                tracing::warn!(%error, "Could not read the keyboard layout");
                Self::default()
            }
        }
    }

    /// The key that gives `symbol` in this layout or else in another one, as
    /// next to Russian. Otherwise its usual place, which apps also go by.
    pub fn key_of(&self, symbol: &str, layout: usize, usual: u32) -> u32 {
        std::iter::once(layout)
            .chain(0..self.layouts())
            .find_map(|layout| self.0.iter().find(|key| key.gives(symbol, layout)))
            .map_or(usual, |key| key.code)
    }

    /// What a key gives in this layout: by itself, with Shift, and so on.
    pub fn symbols(&self, code: u32, layout: usize) -> &[String] {
        self.0
            .iter()
            .find(|key| key.code == code)
            .and_then(|key| key.layout(layout))
            .unwrap_or_default()
    }

    pub fn layouts(&self) -> usize {
        self.0.iter().map(|key| key.layouts.len()).max().unwrap_or(0)
    }

    /// Reads the text format of XKB, which every desktop writes with the same library.
    fn parse(text: &str) -> Self {
        let (names, symbols) = text.split_once("xkb_symbols").unwrap_or_default();
        let codes: HashMap<&str, u32> = names
            .lines()
            .filter_map(|line| {
                let (name, code) = line.trim().strip_suffix(';')?.split_once('=')?;
                Some((name.trim().strip_prefix('<')?, code.trim().parse().ok()?))
            })
            .collect();
        let keys = symbols.split("key <").skip(1).filter_map(|part| {
            let (name, rest) = part.split_once('>')?;
            let code = codes.get(format!("{name}>").as_str())?.checked_sub(OFFSET)?;
            let layouts = lists(rest.split("};").next()?);
            Some(Key { code, layouts })
        });
        Self(keys.collect())
    }
}

/// The lists in `{ [ v, V ] }`, or in `{ symbols[1]= [ v, V ], symbols[2]= [ m, M ] }`.
fn lists(text: &str) -> Vec<Vec<String>> {
    let (mut found, mut rest, mut label) = (Vec::new(), text, "");
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, next)) = after.split_once(']') else { break };
        if next.trim_start().starts_with('=') {
            label = before.trim();
        } else {
            // A key can also have a list of things to do.
            if !label.ends_with("actions") {
                found.push(inside.split(',').map(|one| one.trim().to_string()).collect());
            }
            label = "";
        }
        rest = next;
    }
    found
}

#[derive(Default)]
struct Reader {
    has_keyboard: bool,
    text: Option<Result<String, Box<dyn Error>>>,
}

fn read_text() -> Result<String, Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Reader>(&connection)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let mut reader = Reader::default();
    queue.roundtrip(&mut reader)?;
    if !reader.has_keyboard {
        return Err("There is no keyboard".into());
    }
    seat.get_keyboard(&handle, ());
    queue.roundtrip(&mut reader)?;
    reader.text.ok_or("The desktop gave no layout")?
}

/// The desktop may share one file with every app, so this leaves its place alone.
fn read_file(file: OwnedFd, size: u32) -> Result<String, Box<dyn Error>> {
    let file = File::from(file);
    let size = u64::from(size).min(file.metadata()?.size());
    let mut text = vec![0; size.try_into()?];
    file.read_exact_at(&mut text, 0)?;
    let end = text.iter().position(|byte| *byte == 0).unwrap_or(text.len());
    text.truncate(end);
    Ok(String::from_utf8(text)?)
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

impl Dispatch<WlSeat, ()> for Reader {
    fn event(
        reader: &mut Self,
        _: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(all) } = event {
            reader.has_keyboard = all.contains(Capability::Keyboard);
        }
    }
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
        if let wl_keyboard::Event::Keymap {
            format: WEnum::Value(KeymapFormat::XkbV1),
            fd,
            size,
        } = event
        {
            reader.text = Some(read_file(fd, size));
        }
    }
}

#[cfg(test)]
impl Keymap {
    pub fn of(text: &str) -> Self {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_keys_in_any_layout() {
        let text = r#"xkb_keymap {
xkb_keycodes "(unnamed)" {
	minimum = 8;
	<LCTL>               = 37;
	<AB04>               = 55;
	<AC09>               = 46;
	<AE01>               = 10;
	indicator 1 = "Caps Lock";
	alias <AB> = <AB04>;
};
xkb_types "(unnamed)" { };
xkb_symbols "(unnamed)" {
	name[1]="English (US)";
	key <LCTL>               {	[       Control_L ] };
	key <AB04>               {
		type[1]= "ALPHABETIC",
		symbols[1]= [               v,               V ],
		symbols[2]= [     Cyrillic_em,     Cyrillic_EM ]
	};
	key <AC09>               {
		symbols[Group1]= [ l, L ],
		actions[Group1]= [ NoAction(), NoAction() ],
		symbols[Group2]= [ v, V ]
	};
	key <AE01>               {	[               1,          exclam ] };
	modifier_map Control { <LCTL> };
};
};"#;
        let keymap = Keymap::parse(text);
        assert_eq!(keymap.layouts(), 2);
        assert_eq!(keymap.key_of("v", 0, 1), 47);
        assert_eq!(keymap.key_of("v", 1, 1), 38);
        assert_eq!(keymap.key_of("Cyrillic_em", 0, 1), 47);
        assert_eq!(keymap.key_of("Control_L", 1, 1), 29);
        assert_eq!(keymap.key_of("x", 0, 45), 45);
        assert_eq!(keymap.symbols(2, 1), ["1", "exclam"]);
        assert!(keymap.symbols(3, 0).is_empty());
        assert_eq!(Keymap::default().key_of("v", 0, 47), 47);
    }
}
