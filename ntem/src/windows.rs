//! Lists the open windows and switches to one. Hyprland, Sway, KDE Plasma and
//! X11 allow this; other desktops, such as GNOME, keep it to themselves.

use crate::kde;
use ntem_core::{desktop_exec, ResultKind};
use serde_json::Value;
use std::{error::Error, process::Command};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window as XWindow},
    rust_connection::RustConnection,
};

#[derive(Debug, PartialEq)]
pub struct Window {
    pub id: String,
    pub title: String,
    pub app: String,
}

/// The window that has the keyboard.
#[derive(Debug, PartialEq)]
pub struct ActiveWindow {
    pub app: String,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desktop {
    Hyprland,
    Sway,
    Kde,
    X11,
}

pub fn desktop() -> Option<Desktop> {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if is_set("HYPRLAND_INSTANCE_SIGNATURE") {
        Some(Desktop::Hyprland)
    } else if is_set("SWAYSOCK") {
        Some(Desktop::Sway)
    } else if is_set("WAYLAND_DISPLAY") && is_kde() {
        Some(Desktop::Kde)
    } else if is_set("DISPLAY") && !is_set("WAYLAND_DISPLAY") {
        Some(Desktop::X11)
    } else {
        None
    }
}

/// Plasma 5 is left out, as its windows go by other names.
fn is_kde() -> bool {
    let value = |name| std::env::var(name).unwrap_or_default();
    value("XDG_CURRENT_DESKTOP").split(':').any(|name| name == "KDE")
        && value("KDE_SESSION_VERSION") != "5"
}

pub fn can_list() -> bool {
    desktop().is_some()
}

pub fn active() -> Option<ActiveWindow> {
    match desktop()? {
        Desktop::Hyprland => active_on_hyprland(&run("hyprctl", &["activewindow", "-j"]).ok()?),
        Desktop::Sway => active_on_sway(&run("swaymsg", &["-r", "-t", "get_tree"]).ok()?),
        Desktop::Kde => kde::active(),
        Desktop::X11 => active_on_x11().ok().flatten(),
    }
}

/// The open windows, last used first where the desktop tells.
pub fn list() -> Result<Vec<Window>, String> {
    let mut windows = match desktop() {
        Some(Desktop::Hyprland) => from_hyprland(&run("hyprctl", &["clients", "-j"])?),
        Some(Desktop::Sway) => from_sway(&run("swaymsg", &["-r", "-t", "get_tree"])?),
        Some(Desktop::Kde) => kde::windows()?,
        Some(Desktop::X11) => {
            from_x11().map_err(|error| format!("Could not list the windows: {error}"))?
        }
        None => return Err("This desktop does not let apps see other windows".to_string()),
    };
    windows.retain(|window| !window.app.eq_ignore_ascii_case("ntem"));
    Ok(windows)
}

/// The window of `app` that was used last, if it has one open.
pub fn of_app(windows: Vec<Window>, app: &ResultKind) -> Option<Window> {
    let ResultKind::Application { exec, terminal, id, window_class, .. } = app else {
        return None;
    };
    // With more to it, a command may be a terminal or a browser that runs the
    // app, and any window of that would match.
    let command = desktop_exec::parse(exec, "", None);
    let program = match command.as_slice() {
        [program] if !terminal => program.rsplit('/').next(),
        _ => None,
    };
    let names = [window_class.as_deref(), Some(id.as_str()), program];
    let place = names.into_iter().flatten().filter(|name| !name.is_empty()).find_map(|name| {
        windows.iter().position(|window| window.app.eq_ignore_ascii_case(name))
    })?;
    windows.into_iter().nth(place)
}

pub fn switch_to(id: &str) -> Result<(), String> {
    if desktop() == Some(Desktop::Kde) {
        return kde::switch_to(id);
    }
    let digits = id.strip_prefix("0x").unwrap_or(id);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("That is not a window".to_string());
    }
    match desktop() {
        Some(Desktop::Hyprland) => {
            // Hyprland takes Lua or its older commands, depending on its configuration.
            let lua = format!("hl.dsp.focus({{ window = \"address:{id}\" }})");
            let old = format!("address:{id}");
            if run("hyprctl", &["dispatch", &lua]).is_ok_and(|answer| answer.trim() == "ok") {
                return Ok(());
            }
            let answer = run("hyprctl", &["dispatch", "focuswindow", &old])?;
            if answer.trim() == "ok" {
                Ok(())
            } else {
                Err(format!("Could not switch windows: {}", answer.trim()))
            }
        }
        Some(Desktop::Sway) => run("swaymsg", &[&format!("[con_id={id}] focus")]).map(|_| ()),
        Some(Desktop::X11) => activate_on_x11(digits)
            .map_err(|error| format!("Could not switch windows: {error}")),
        Some(Desktop::Kde) | None => {
            Err("This desktop does not let apps switch windows".to_string())
        }
    }
}

pub fn run(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| format!("Could not run {program}: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!("{program} did not work"))
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn from_hyprland(json: &str) -> Vec<Window> {
    let mut clients: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    clients.retain(|client| client["mapped"] == true);
    clients.sort_by_key(|client| client["focusHistoryID"].as_i64().unwrap_or(i64::MAX));
    clients
        .iter()
        .map(|client| Window {
            id: text(&client["address"]),
            title: text(&client["title"]),
            app: text(&client["class"]),
        })
        .collect()
}

fn pid(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|pid| pid.try_into().ok())
}

fn active_on_hyprland(json: &str) -> Option<ActiveWindow> {
    let window: Value = serde_json::from_str(json).ok()?;
    let app = window["class"].as_str()?.to_string();
    Some(ActiveWindow { app, pid: pid(&window["pid"]) })
}

fn active_on_sway(json: &str) -> Option<ActiveWindow> {
    fn find(node: &Value) -> Option<ActiveWindow> {
        if node["focused"] == true && node["pid"].is_number() {
            return Some(ActiveWindow { app: sway_app(node), pid: pid(&node["pid"]) });
        }
        ["nodes", "floating_nodes"]
            .iter()
            .flat_map(|list| node[*list].as_array().into_iter().flatten())
            .find_map(find)
    }
    find(&serde_json::from_str(json).ok()?)
}

fn sway_app(node: &Value) -> String {
    let app = node["app_id"].as_str();
    app.or(node["window_properties"]["class"].as_str()).unwrap_or_default().to_string()
}

fn from_sway(json: &str) -> Vec<Window> {
    fn collect(node: &Value, windows: &mut Vec<Window>) {
        // Workspaces have a name too, but only windows have a process.
        if let (true, Some(id)) = (node["pid"].is_number(), node["id"].as_u64()) {
            windows.push(Window {
                id: id.to_string(),
                title: text(&node["name"]),
                app: sway_app(node),
            });
        }
        for list in ["nodes", "floating_nodes"] {
            for child in node[list].as_array().into_iter().flatten() {
                collect(child, windows);
            }
        }
    }
    let mut windows = Vec::new();
    collect(&serde_json::from_str(json).unwrap_or_default(), &mut windows);
    windows
}

fn atom(connection: &RustConnection, name: &str) -> Result<u32, Box<dyn Error>> {
    Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn active_on_x11() -> Result<Option<ActiveWindow>, Box<dyn Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let read = |window: XWindow, property: u32| -> Result<_, Box<dyn Error>> {
        Ok(connection.get_property(false, window, property, AtomEnum::ANY, 0, 1024)?.reply()?)
    };
    let first = |window, name| -> Result<Option<u32>, Box<dyn Error>> {
        Ok(read(window, atom(&connection, name)?)?.value32().and_then(|mut all| all.next()))
    };
    let Some(window) = first(root, "_NET_ACTIVE_WINDOW")?.filter(|window| *window != 0) else {
        return Ok(None);
    };
    let class = read(window, AtomEnum::WM_CLASS.into())?.value;
    let app = class.split(|byte| *byte == 0).nth(1).unwrap_or_default();
    Ok(Some(ActiveWindow {
        app: String::from_utf8_lossy(app).into_owned(),
        pid: first(window, "_NET_WM_PID")?,
    }))
}

fn from_x11() -> Result<Vec<Window>, Box<dyn Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let read = |window: XWindow, property: u32| -> Result<Vec<u8>, Box<dyn Error>> {
        let reply = connection.get_property(false, window, property, AtomEnum::ANY, 0, 1024)?;
        Ok(reply.reply()?.value)
    };
    let (name, utf8_name) = (AtomEnum::WM_NAME.into(), atom(&connection, "_NET_WM_NAME")?);
    let stacking = connection
        .get_property(
            false,
            root,
            atom(&connection, "_NET_CLIENT_LIST_STACKING")?,
            AtomEnum::WINDOW,
            0,
            1024,
        )?
        .reply()?;
    let ids: Vec<_> = stacking.value32().into_iter().flatten().collect();
    let mut windows = Vec::new();
    // The list goes from the bottom window to the top one.
    for id in ids.into_iter().rev() {
        // A window may close while this reads the list.
        let Ok(mut title) = read(id, utf8_name) else { continue };
        if title.is_empty() {
            title = read(id, name).unwrap_or_default();
        }
        let class = read(id, AtomEnum::WM_CLASS.into()).unwrap_or_default();
        let app = class.split(|byte| *byte == 0).nth(1).unwrap_or_default();
        windows.push(Window {
            id: format!("{id:#x}"),
            title: String::from_utf8_lossy(&title).into_owned(),
            app: String::from_utf8_lossy(app).into_owned(),
        });
    }
    Ok(windows)
}

fn activate_on_x11(digits: &str) -> Result<(), Box<dyn Error>> {
    let window = u32::from_str_radix(digits, 16)?;
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let kind = atom(&connection, "_NET_ACTIVE_WINDOW")?;
    // 2 says that a person asked for it, which window managers respect.
    let event = ClientMessageEvent::new(32, window, kind, [2, x11rb::CURRENT_TIME, 0, 0, 0]);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, root, mask, event)?.check()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_window_lists() {
        let window = |id: &str, title: &str, app: &str| Window {
            id: id.into(),
            title: title.into(),
            app: app.into(),
        };
        let hyprland = r#"[
            {"address":"0xb","mapped":true,"focusHistoryID":1,"title":"Notes","class":"foot"},
            {"address":"0xc","mapped":false,"focusHistoryID":2,"title":"","class":"x"},
            {"address":"0xa","mapped":true,"focusHistoryID":0,"title":"Page","class":"chrome"}]"#;
        assert_eq!(
            from_hyprland(hyprland),
            [window("0xa", "Page", "chrome"), window("0xb", "Notes", "foot")]
        );
        let sway = r#"{"id":1,"name":"root","nodes":[{"id":2,"name":"1","nodes":[
            {"id":5,"pid":9,"name":"Notes","app_id":"foot"}],"floating_nodes":[
            {"id":6,"pid":8,"name":"Old","app_id":null,"window_properties":{"class":"XTerm"}}]}]}"#;
        assert_eq!(from_sway(sway), [window("5", "Notes", "foot"), window("6", "Old", "XTerm")]);
        let focused = |app: &str, pid| Some(ActiveWindow { app: app.into(), pid: Some(pid) });
        let one = r#"{"address":"0xa","class":"foot","pid":7}"#;
        assert_eq!(active_on_hyprland(one), focused("foot", 7));
        assert_eq!(active_on_hyprland("{}"), None);
        assert_eq!(active_on_sway(sway), None);
        let sway = sway.replace(r#""pid":8,"#, r#""pid":8,"focused":true,"#);
        assert_eq!(active_on_sway(&sway), focused("XTerm", 8));
        assert!(switch_to("0xa\" })").is_err());
    }

    #[test]
    fn finds_the_window_of_an_app() {
        let app = |id: &str, exec: &str, class: Option<&str>| ResultKind::Application {
            exec: exec.into(),
            icon: None,
            terminal: false,
            keywords: Vec::new(),
            id: id.into(),
            actions: Vec::new(),
            window_class: class.map(Into::into),
        };
        let found = |app: &ResultKind| {
            let open = ["foot", "web-chat", "Web", "org.papers", "web"];
            let open = open.iter().enumerate().map(|(at, app)| Window {
                id: at.to_string(),
                title: String::new(),
                app: app.to_string(),
            });
            of_app(open.collect(), app).map(|window| window.id)
        };
        // The one used last, however it is written.
        assert_eq!(found(&app("browser", "/usr/bin/web-stable %U", Some("web"))).as_deref(), Some("2"));
        // A web app has windows of its own, not those of the browser.
        assert_eq!(found(&app("Chat", "web --app=chat", Some("web-chat"))).as_deref(), Some("1"));
        assert_eq!(found(&app("Mail", "web --app=mail", Some("web-mail"))), None);
        assert_eq!(found(&app("org.papers", "papers %U", Some("Old"))).as_deref(), Some("3"));
        assert_eq!(found(&app("terminal", "/usr/bin/foot", None)).as_deref(), Some("0"));
        assert_eq!(found(&app("notes", "foot notes", None)), None);
        assert_eq!(found(&ResultKind::Command { id: "foot".into() }), None);
    }

    /// Needs an X server with a window manager and a window called "one" below
    /// one called "two".
    #[test]
    #[ignore = "needs X11 windows"]
    fn switches_on_x11() {
        let titles = || -> Vec<_> { list().unwrap().into_iter().map(|w| w.title).collect() };
        assert_eq!(titles(), ["two", "one"]);
        switch_to(&list().unwrap()[1].id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(titles(), ["one", "two"]);
    }
}
