//! Asks the desktop for the launcher's shortcut, through the GlobalShortcuts
//! portal. GNOME 48 and KDE Plasma have it. It needs no access to `/dev/input`.
//!
//! The desktop ends a session as soon as the connection that made it closes, so
//! one connection stays open for as long as the shortcut is in use.

use gio::{
    glib::{
        variant::{ObjectPath, ToVariant, Variant},
        MainContext, VariantDict,
    },
    prelude::*,
    BusType, Cancellable, DBusCallFlags, DBusConnection, DBusConnectionFlags, DBusSignalFlags,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock, RwLock},
};
use tokio::sync::mpsc;

use crate::{HotkeyBinding, HotkeyEvent};

const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
/// The name of Ntem's desktop file, by which the desktop knows it.
const APP_ID: &str = "ntem";
const TIMEOUT: i32 = 5000;

/// Where the listener waits, once it does.
static WAITING: OnceLock<MainContext> = OnceLock::new();

/// Call this when the binding has changed.
pub fn wake() {
    if let Some(context) = WAITING.get() {
        context.wakeup();
    }
}

/// Formats a `HotkeyBinding` into an XDG GlobalShortcuts `preferred_trigger` string
/// (e.g. `LOGO+space`, `CTRL+ALT+a`).
pub fn format_portal_trigger(binding: &HotkeyBinding) -> Option<String> {
    let mut parts = Vec::with_capacity(binding.modifier_codes.len() + 1);
    for group in &binding.modifier_codes {
        let modifier = if group.contains(&125) || group.contains(&126) {
            "LOGO"
        } else if group.contains(&29) || group.contains(&97) {
            "CTRL"
        } else if group.contains(&56) || group.contains(&100) {
            "ALT"
        } else if group.contains(&42) || group.contains(&54) {
            "SHIFT"
        } else {
            return None;
        };
        parts.push(modifier.to_string());
    }

    let key = evdev_code_to_xkb_name(binding.key_code)?;
    parts.push(key.to_string());
    Some(parts.join("+"))
}

fn evdev_code_to_xkb_name(code: u16) -> Option<&'static str> {
    match code {
        57 => Some("space"),
        28 => Some("Return"),
        1 => Some("Escape"),
        15 => Some("Tab"),
        14 => Some("BackSpace"),
        111 => Some("Delete"),
        103 => Some("Up"),
        108 => Some("Down"),
        105 => Some("Left"),
        106 => Some("Right"),
        30 => Some("a"),
        48 => Some("b"),
        46 => Some("c"),
        32 => Some("d"),
        18 => Some("e"),
        33 => Some("f"),
        34 => Some("g"),
        35 => Some("h"),
        23 => Some("i"),
        36 => Some("j"),
        37 => Some("k"),
        38 => Some("l"),
        50 => Some("m"),
        49 => Some("n"),
        24 => Some("o"),
        25 => Some("p"),
        16 => Some("q"),
        19 => Some("r"),
        31 => Some("s"),
        20 => Some("t"),
        22 => Some("u"),
        47 => Some("v"),
        17 => Some("w"),
        45 => Some("x"),
        21 => Some("y"),
        44 => Some("z"),
        11 => Some("0"),
        2 => Some("1"),
        3 => Some("2"),
        4 => Some("3"),
        5 => Some("4"),
        6 => Some("5"),
        7 => Some("6"),
        8 => Some("7"),
        9 => Some("8"),
        10 => Some("9"),
        59 => Some("F1"),
        60 => Some("F2"),
        61 => Some("F3"),
        62 => Some("F4"),
        63 => Some("F5"),
        64 => Some("F6"),
        65 => Some("F7"),
        66 => Some("F8"),
        67 => Some("F9"),
        68 => Some("F10"),
        87 => Some("F11"),
        88 => Some("F12"),
        _ => None,
    }
}

/// The desktop keeps the keys it once gave to an ID, whatever is asked later. So
/// other keys need another ID.
fn shortcut_id(trigger: &str) -> String {
    format!("launch-{}", trigger.replace('+', "-"))
}

/// Presses of the shortcut go to `tx`. `ready` is called each time the desktop
/// has agreed to one. Only returns when there is no way to go on.
pub fn run_portal_listener(
    tx: &mpsc::Sender<HotkeyEvent>,
    binding: &Arc<RwLock<HotkeyBinding>>,
    ready: &dyn Fn(),
) -> Result<(), String> {
    let context = WAITING.get_or_init(MainContext::new);
    let current = || {
        binding
            .read()
            .map(|binding| binding.clone())
            .map_err(|_| "Hotkey settings lock was poisoned".to_string())
    };
    context
        .with_thread_default(|| {
            while !tx.is_closed() {
                let wanted = current()?;
                let trigger = format_portal_trigger(&wanted).ok_or("These keys have no name")?;
                let connection = connect().map_err(|error| error.to_string())?;
                let session = Session::bind(&connection, context, &trigger, tx)?;
                ready();
                while !session.ended.get() && !tx.is_closed() && current()? == wanted {
                    context.iteration(true);
                }
                // This ends the session too.
                let _ = connection.close_sync(Cancellable::NONE);
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?
}

/// A connection of its own, so that closing it touches nothing else.
fn connect() -> Result<DBusConnection, gio::glib::Error> {
    let address = gio::dbus_address_get_for_bus_sync(BusType::Session, Cancellable::NONE)?;
    DBusConnection::for_address_sync(
        &address,
        DBusConnectionFlags::AUTHENTICATION_CLIENT | DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None,
        Cancellable::NONE,
    )
}

struct Session {
    /// The desktop ended it, or its portal was started again.
    ended: Rc<Cell<bool>>,
}

impl Session {
    fn bind(
        connection: &DBusConnection,
        context: &MainContext,
        trigger: &str,
        tx: &mpsc::Sender<HotkeyEvent>,
    ) -> Result<Self, String> {
        // Tells who is asking. Older portals do not have this, and guess.
        let nothing: HashMap<&str, Variant> = HashMap::new();
        let _ = call(
            connection,
            "org.freedesktop.host.portal.Registry",
            "Register",
            &(APP_ID, nothing.clone()).to_variant(),
        );

        let options = HashMap::from([
            ("handle_token", "ntem_create".to_variant()),
            ("session_handle_token", "ntem".to_variant()),
        ]);
        let made = request(connection, context, "ntem_create", "CreateSession", &(options,).to_variant())?;
        let session = made
            .lookup_value("session_handle", None)
            .and_then(|handle| handle.str().map(ToString::to_string))
            .ok_or("The desktop made no session")?;

        let id = shortcut_id(trigger);
        let ended = Rc::new(Cell::new(false));
        let pressed = {
            let (tx, session, id) = (tx.clone(), session.clone(), id.clone());
            move |values: &Variant| {
                let is = |at, text: &str| values.child_value(at).str() == Some(text);
                if values.n_children() > 1 && is(0, &session) && is(1, &id) {
                    // A full queue means that many presses are waiting already.
                    let _ = tx.try_send(HotkeyEvent::Launch);
                }
            }
        };
        on_signal(connection, PORTAL_IFACE, "Activated", Some(PORTAL_PATH), None, pressed);
        let end = Rc::clone(&ended);
        on_signal(connection, "org.freedesktop.portal.Session", "Closed", Some(&session), None, move |_| end.set(true));
        let end = Rc::clone(&ended);
        connection.signal_subscribe(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            None,
            Some(PORTAL_DEST),
            DBusSignalFlags::NONE,
            move |_, _, _, _, _, _| end.set(true),
        );

        let handle = ObjectPath::try_from(session).map_err(|error| error.to_string())?;
        let shortcut = HashMap::from([
            ("description", "Show or hide Ntem".to_variant()),
            ("preferred_trigger", trigger.to_variant()),
        ]);
        let options = HashMap::from([("handle_token", "ntem_bind".to_variant())]);
        let asked = (handle, vec![(id.as_str(), shortcut)], "", options).to_variant();
        let bound = request(connection, context, "ntem_bind", "BindShortcuts", &asked)?;
        if !has_keys(&bound) {
            return Err("The desktop gave the shortcut no keys".to_string());
        }
        Ok(Self { ended })
    }
}

/// Some desktops, such as Hyprland, agree but leave the keys to their own settings.
fn has_keys(bound: &VariantDict) -> bool {
    bound.lookup_value("shortcuts", None).is_some_and(|shortcuts| {
        shortcuts.iter().any(|shortcut| {
            VariantDict::new(Some(&shortcut.child_value(1)))
                .lookup_value("trigger_description", None)
                .is_some_and(|keys| keys.str().is_some_and(|keys| !keys.is_empty()))
        })
    })
}

fn call(
    connection: &DBusConnection,
    interface: &str,
    method: &str,
    values: &Variant,
) -> Result<Variant, gio::glib::Error> {
    connection.call_sync(
        Some(PORTAL_DEST),
        PORTAL_PATH,
        interface,
        method,
        Some(values),
        None,
        DBusCallFlags::NONE,
        TIMEOUT,
        Cancellable::NONE,
    )
}

fn on_signal(
    connection: &DBusConnection,
    interface: &str,
    signal: &str,
    path: Option<&str>,
    arg0: Option<&str>,
    handle: impl Fn(&Variant) + 'static,
) {
    connection.signal_subscribe(
        Some(PORTAL_DEST),
        Some(interface),
        Some(signal),
        path,
        arg0,
        DBusSignalFlags::NONE,
        move |_, _, _, _, _, values| handle(values),
    );
}

/// Calls a method that answers later, maybe after asking the person.
fn request(
    connection: &DBusConnection,
    context: &MainContext,
    token: &str,
    method: &str,
    values: &Variant,
) -> Result<VariantDict, String> {
    let name = connection.unique_name().ok_or("No name on the bus")?;
    let path = request_path(&name, token);
    let answer: Rc<RefCell<Option<Variant>>> = Rc::default();
    let heard = Rc::clone(&answer);
    // Before the call, since the answer may come first.
    on_signal(connection, "org.freedesktop.portal.Request", "Response", Some(&path), None, move |values| {
        *heard.borrow_mut() = Some(values.clone());
    });
    call(connection, PORTAL_IFACE, method, values)
        .map_err(|error| format!("GlobalShortcuts {method} failed: {error}"))?;
    loop {
        if let Some(values) = answer.take() {
            return match values.child_value(0).get::<u32>() {
                Some(0) => Ok(VariantDict::new(Some(&values.child_value(1)))),
                _ => Err(format!("GlobalShortcuts {method} was refused")),
            };
        }
        if connection.is_closed() {
            return Err("The session bus is gone".to_string());
        }
        context.iteration(true);
    }
}

fn request_path(name: &str, token: &str) -> String {
    let sender = name.trim_start_matches(':').replace('.', "_");
    format!("{PORTAL_PATH}/request/{sender}/{token}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::default_binding;

    #[test]
    fn formats_default_and_multi_modifier_triggers() {
        assert_eq!(
            format_portal_trigger(&default_binding()).as_deref(),
            Some("LOGO+space")
        );
        let binding = HotkeyBinding {
            modifier_codes: vec![vec![29, 97], vec![56, 100]],
            key_code: 30,
        };
        assert_eq!(format_portal_trigger(&binding).as_deref(), Some("CTRL+ALT+a"));
        assert_eq!(shortcut_id("CTRL+ALT+a"), "launch-CTRL-ALT-a");
    }

    #[test]
    fn knows_where_an_answer_comes() {
        assert_eq!(
            request_path(":1.42", "ntem_bind"),
            "/org/freedesktop/portal/desktop/request/1_42/ntem_bind"
        );
    }

    /// Needs a portal of its own: see `ntem-hotkey/tests/portal.sh`.
    #[test]
    #[ignore]
    fn hears_the_shortcut_and_changes_it() {
        let (tx, mut rx) = mpsc::channel(8);
        let binding = Arc::new(RwLock::new(default_binding()));
        let listener = Arc::clone(&binding);
        let (ready, is_ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = run_portal_listener(&tx, &listener, &|| ready.send(Ok(())).unwrap());
            let _ = ready.send(result);
        });
        let soon = std::time::Duration::from_secs(10);
        is_ready.recv_timeout(soon).unwrap().unwrap();
        assert_eq!(rx.blocking_recv(), Some(HotkeyEvent::Launch));

        binding.write().unwrap().modifier_codes = vec![vec![29, 97], vec![56, 100]];
        wake();
        is_ready.recv_timeout(soon).unwrap().unwrap();
        assert_eq!(rx.blocking_recv(), Some(HotkeyEvent::Launch));
    }
}
