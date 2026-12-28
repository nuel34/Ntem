//! Recognises copies that a password manager marked as secret.

use std::{
    error::Error,
    time::{Duration, Instant},
};
use wl_clipboard_rs::paste::{get_mime_types, ClipboardType, Error as PasteError, Seat};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{AtomEnum, ConnectionExt, CreateWindowAux, WindowClass},
        Event,
    },
    CURRENT_TIME,
};

/// Offered next to the text by KeePassXC, Bitwarden, KDE and others.
const HINT: &str = "x-kde-passwordManagerHint";
const X11_TIMEOUT: Duration = Duration::from_millis(250);

pub fn is_secret() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        match get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
            Ok(types) => return types.contains(HINT),
            Err(PasteError::ClipboardEmpty | PasteError::NoMimeType) => return false,
            // Some desktops, such as GNOME, only share it through X11.
            Err(_) => {}
        }
    }
    x11_offers_hint().unwrap_or_else(|error| {
        tracing::debug!(%error, "Could not ask X11 what the clipboard holds");
        false
    })
}

fn x11_offers_hint() -> Result<bool, Box<dyn Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let window = connection.generate_id()?;
    connection.create_window(
        0,
        window,
        connection.setup().roots[screen].root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new(),
    )?;
    let atom = |name: &str| -> Result<u32, Box<dyn Error>> {
        Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    let (clipboard, targets, hint) = (atom("CLIPBOARD")?, atom("TARGETS")?, atom(HINT)?);
    if connection.get_selection_owner(clipboard)?.reply()?.owner == x11rb::NONE {
        return Ok(false);
    }

    connection.convert_selection(window, clipboard, targets, targets, CURRENT_TIME)?;
    connection.flush()?;
    let deadline = Instant::now() + X11_TIMEOUT;
    while Instant::now() < deadline {
        match connection.poll_for_event()? {
            Some(Event::SelectionNotify(event)) if event.property == x11rb::NONE => {
                return Ok(false);
            }
            Some(Event::SelectionNotify(_)) => {
                let types = connection
                    .get_property(false, window, targets, AtomEnum::ATOM, 0, 1024)?
                    .reply()?;
                return Ok(types
                    .value32()
                    .is_some_and(|mut types| types.any(|kind| kind == hint)));
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    Err("the program that owns the clipboard did not answer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use arboard::{Clipboard, SetExtLinux};

    /// Replaces the clipboard, so give it an X server of its own:
    /// `Xvfb :9 & env -u WAYLAND_DISPLAY DISPLAY=:9 cargo test -p ntem x11 -- --ignored`
    #[test]
    #[ignore = "needs an X server and replaces its clipboard"]
    fn x11_copies_marked_secret_are_recognised() {
        assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
        assert!(!is_secret(), "nothing copied yet");
        let mut clipboard = Clipboard::new().unwrap();
        clipboard.set().exclude_from_history().text("dummy").unwrap();
        assert!(is_secret());
        clipboard.set_text("ordinary").unwrap();
        assert!(!is_secret());
    }
}
