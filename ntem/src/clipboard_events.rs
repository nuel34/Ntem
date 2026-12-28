//! Sleeps until something new is copied, instead of looking again and again.

use std::error::Error;
use wayland_client::{
    event_created_child,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
};
use wayland_protocols::ext::data_control::v1::client as ext;
use wayland_protocols_wlr::data_control::v1::client as wlr;
use x11rb::{
    connection::Connection as _,
    protocol::{
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{ConnectionExt as _, CreateWindowAux, WindowClass},
        Event,
    },
    rust_connection::RustConnection,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub enum ClipboardEvents {
    Wayland(EventQueue<Changes>, Changes),
    X11(RustConnection),
}

#[derive(Default)]
pub struct Changes {
    copied: bool,
    finished: bool,
}

impl ClipboardEvents {
    /// What is on the clipboard already does not count as new.
    pub fn new() -> Result<Self> {
        let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        if is_set("WAYLAND_DISPLAY") {
            match wayland() {
                Ok(events) => return Ok(events),
                // Some desktops, such as GNOME, only share it through X11.
                Err(error) => tracing::debug!(%error, "No clipboard events from Wayland"),
            }
        }
        x11()
    }

    /// Returns once something new is copied.
    pub fn wait(&mut self) -> Result<()> {
        match self {
            Self::Wayland(queue, changes) => {
                while !changes.copied {
                    if changes.finished {
                        return Err("the desktop stopped sharing the clipboard".into());
                    }
                    queue.blocking_dispatch(changes)?;
                }
                changes.copied = false;
                Ok(())
            }
            Self::X11(connection) => loop {
                if let Event::XfixesSelectionNotify(_) = connection.wait_for_event()? {
                    return Ok(());
                }
            },
        }
    }
}

fn wayland() -> Result<ClipboardEvents> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Changes>(&connection)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    type ExtManager = ext::ext_data_control_manager_v1::ExtDataControlManagerV1;
    type WlrManager = wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;
    if let Ok(manager) = globals.bind::<ExtManager, _, _>(&handle, 1..=1, ()) {
        manager.get_data_device(&seat, &handle, ());
    } else {
        let manager: WlrManager = globals.bind(&handle, 1..=1, ())?;
        manager.get_data_device(&seat, &handle, ());
    }
    // The desktop first tells what is on the clipboard now.
    let mut changes = Changes::default();
    queue.roundtrip(&mut changes)?;
    changes.copied = false;
    Ok(ClipboardEvents::Wayland(queue, changes))
}

fn x11() -> Result<ClipboardEvents> {
    let (connection, screen) = x11rb::connect(None)?;
    connection.xfixes_query_version(5, 0)?.reply()?;
    let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    let window = connection.generate_id()?;
    let root = connection.setup().roots[screen].root;
    let kind = WindowClass::INPUT_ONLY;
    let look = CreateWindowAux::new();
    connection.create_window(0, window, root, 0, 0, 1, 1, 0, kind, 0, &look)?;
    connection
        .xfixes_select_selection_input(window, clipboard, SelectionEventMask::SET_SELECTION_OWNER)?
        .check()?;
    Ok(ClipboardEvents::X11(connection))
}

/// For objects whose events do not matter here.
macro_rules! ignore_events {
    ($($object:ty => $data:ty),* $(,)?) => {$(
        impl Dispatch<$object, $data> for Changes {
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

/// The two protocols are the same apart from their names.
macro_rules! watch_device {
    ($device:ty, $offer:ty, $event:path, $offer_event:path) => {
        impl Dispatch<$device, ()> for Changes {
            fn event(
                changes: &mut Self,
                _: &$device,
                event: <$device as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                use $event as Event;
                match event {
                    Event::Selection { id } => {
                        // Nothing is read through this offer, so it can go at once.
                        if let Some(offer) = id {
                            offer.destroy();
                            changes.copied = true;
                        }
                    }
                    Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
                    Event::Finished => changes.finished = true,
                    _ => {}
                }
            }

            event_created_child!(Changes, $device, [$offer_event => ($offer, ())]);
        }
    };
}

ignore_events!(
    WlRegistry => GlobalListContents,
    WlSeat => (),
    ext::ext_data_control_manager_v1::ExtDataControlManagerV1 => (),
    ext::ext_data_control_offer_v1::ExtDataControlOfferV1 => (),
    wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1 => (),
    wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1 => (),
);
watch_device!(
    ext::ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext::ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext::ext_data_control_device_v1::Event,
    ext::ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE
);
watch_device!(
    wlr::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    wlr::zwlr_data_control_device_v1::Event,
    wlr::zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE
);

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    /// Replaces the clipboard, so give it a desktop of its own, as for the
    /// X11 test in `secret_clipboard`.
    #[test]
    #[ignore = "needs a desktop and replaces its clipboard"]
    fn reports_new_copies_only() {
        let mut clipboard = arboard::Clipboard::new().unwrap();
        clipboard.set_text("from before").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let mut events = ClipboardEvents::new().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            while events.wait().is_ok() {
                sender.send(()).unwrap();
            }
        });
        let wait = Duration::from_millis(700);
        assert!(receiver.recv_timeout(wait).is_err(), "nothing new yet");
        for text in ["one", "two", "two"] {
            clipboard.set_text(text).unwrap();
            receiver.recv_timeout(wait).expect(text);
            while receiver.recv_timeout(Duration::from_millis(100)).is_ok() {}
        }
    }
}
