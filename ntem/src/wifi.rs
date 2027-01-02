//! Lists Wi-Fi networks and joins them, through NetworkManager.

use ntem_core::{ResultItem, ResultKind, WifiState};
use gio::{glib::Variant, prelude::*};
use std::{
    collections::HashMap,
    process::Command,
    time::{Duration, Instant},
};

const MISSING: &str = "Wi-Fi needs NetworkManager, which is not running here";

fn nmcli(arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("nmcli")
        .args(arguments)
        .env("LC_ALL", "C.UTF-8")
        .output()
        .map_err(|_| MISSING.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(explain(&String::from_utf8_lossy(&output.stderr)))
}

fn explain(message: &str) -> String {
    let has = |text: &str| message.contains(text);
    if has("NetworkManager is not running") {
        MISSING.to_string()
    } else if has("Secrets were required") || has("property is invalid") {
        "The password was not accepted".to_string()
    } else if has("No network with SSID") || has("could not be found") {
        "That network is out of reach".to_string()
    } else if has("Timeout") {
        "The network did not answer in time".to_string()
    } else {
        let line = message.lines().find(|line| !line.trim().is_empty());
        line.unwrap_or("NetworkManager could not do that")
            .trim_start_matches("Error: ")
            .to_string()
    }
}

/// Splits a line of terse output, where `\` protects a colon in a name.
fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match letter {
            ':' => fields.push(String::new()),
            '\\' => fields.last_mut().unwrap().extend(letters.next()),
            _ => fields.last_mut().unwrap().push(letter),
        }
    }
    fields
}

/// The saved networks: name to id.
fn saved() -> Result<HashMap<String, String>, String> {
    let all = nmcli(&["-t", "-f", "UUID,TYPE", "connection", "show"])?;
    let ids: Vec<_> = all
        .lines()
        .filter_map(|line| line.strip_suffix(":802-11-wireless"))
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut arguments = vec!["-t", "-f", "connection.uuid,802-11-wireless.ssid"];
    arguments.extend(["connection", "show"]);
    arguments.extend(ids.iter().flat_map(|id| ["uuid", id]));
    Ok(read_saved(&nmcli(&arguments)?))
}

fn read_saved(output: &str) -> HashMap<String, String> {
    let mut saved = HashMap::new();
    let mut id = String::new();
    for line in output.lines() {
        let mut parts = fields(line).into_iter();
        match (parts.next().as_deref(), parts.next()) {
            (Some("connection.uuid"), Some(value)) => id = value,
            (Some("802-11-wireless.ssid"), Some(name)) => {
                saved.entry(name).or_insert_with(|| id.clone());
            }
            _ => {}
        }
    }
    saved
}

pub fn list() -> Result<Vec<ResultItem>, String> {
    if nmcli(&["-t", "radio", "wifi"])?.trim() != "enabled" {
        return Ok(vec![switch(true)]);
    }
    let output = nmcli(
        &["-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", "no"],
    )?;
    let mut items = read_networks(&output, &saved()?);
    items.push(switch(false));
    Ok(items)
}

fn switch(on: bool) -> ResultItem {
    ResultItem {
        title: format!("Turn Wi-Fi {}", if on { "on" } else { "off" }),
        subtitle: on.then(|| "It is off".to_string()),
        kind: ResultKind::Switch {
            device: "wifi".to_string(),
            on,
        },
    }
}

fn kind_of(security: &str) -> WifiState {
    if security.contains("802.1X") {
        WifiState::Enterprise
    } else if security.is_empty() || security == "--" || security == "OWE" {
        WifiState::Open
    } else {
        WifiState::Secured
    }
}

/// One entry for each name: the one in use first, then saved ones, then the strongest.
fn read_networks(output: &str, saved: &HashMap<String, String>) -> Vec<ResultItem> {
    let mut networks: HashMap<String, (WifiState, u8)> = HashMap::new();
    for line in output.lines() {
        let parts = fields(line);
        let [in_use, signal, security, name] = parts.as_slice() else {
            continue;
        };
        // Hidden networks have no name.
        if name.is_empty() {
            continue;
        }
        let state = if in_use == "*" {
            WifiState::Connected
        } else if saved.contains_key(name) {
            WifiState::Saved
        } else {
            kind_of(security)
        };
        let signal = signal.parse().unwrap_or(0);
        let known = networks.entry(name.clone()).or_insert((state, signal));
        // Anyone can give an open network the name of another. So of two that are
        // not saved, this tells of the one that asks for more.
        known.0 = match known.0.min(state) {
            own @ (WifiState::Connected | WifiState::Saved) => own,
            _ => known.0.max(state),
        };
        known.1 = known.1.max(signal);
    }
    let mut networks: Vec<_> = networks.into_iter().collect();
    networks.sort_by(|(left_name, left), (right_name, right)| {
        let group = |state: WifiState| state.min(WifiState::Open);
        (group(left.0), right.1, left_name).cmp(&(group(right.0), left.1, right_name))
    });
    networks
        .into_iter()
        .map(|(name, (state, signal))| {
            let about = match state {
                WifiState::Connected => "Connected",
                WifiState::Saved => "Saved",
                WifiState::Open => "Open, no password",
                WifiState::Secured => "Needs a password",
                WifiState::Enterprise => "Needs an account",
            };
            ResultItem {
                subtitle: Some(format!("{about}  ·  {signal}%")),
                kind: ResultKind::Wifi {
                    id: saved.get(&name).cloned(),
                    state,
                },
                title: name,
            }
        })
        .collect()
}

/// Looks for networks again, which takes a few seconds.
pub fn rescan() -> Result<(), String> {
    nmcli(&["-t", "-f", "SSID", "device", "wifi", "list", "--rescan", "yes"]).map(|_| ())
}

fn check_id(id: &str) -> Result<&str, String> {
    let is_id = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    is_id.then_some(id).ok_or_else(|| "That is not a saved network".to_string())
}

pub fn connect(name: &str, id: Option<&str>, password: Option<&str>) -> Result<(), String> {
    match (id, password) {
        (Some(id), _) => nmcli(&["--wait", "30", "connection", "up", "uuid", check_id(id)?]),
        (None, None) => nmcli(&["--wait", "30", "device", "wifi", "connect", name]),
        (None, Some(password)) => return join(name, password),
    }
    .map(|_| ())
}

const MANAGER: &str = "org.freedesktop.NetworkManager";

fn call(path: &str, method: &str, arguments: Variant) -> Result<Variant, String> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|error| error.to_string())?;
    let (interface, method) = method.rsplit_once('.').expect("interface.method");
    bus.call_sync(
        Some(MANAGER),
        path,
        interface,
        method,
        Some(&arguments),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        30_000,
        gio::Cancellable::NONE,
    )
    .map_err(|error| explain(error.message()))
}

/// Joins a new network. This does not go through nmcli: it only takes a
/// password as an argument, where every other program can read it.
fn join(name: &str, password: &str) -> Result<(), String> {
    let output = nmcli(&[
        "-t",
        "-f",
        "SIGNAL,DEVICE,DBUS-PATH,SECURITY,SSID",
        "device",
        "wifi",
        "list",
        "--rescan",
        "no",
    ])?;
    let nearest = output
        .lines()
        .map(fields)
        .filter(|parts| parts.len() == 5 && parts[4] == name && kind_of(&parts[3]) == WifiState::Secured)
        .max_by_key(|parts| parts[0].parse::<u8>().unwrap_or(0))
        .ok_or("That network is out of reach")?;
    let device = nmcli(&["-g", "GENERAL.DBUS-PATH", "device", "show", &nearest[1]])?;

    // NetworkManager fills in the rest from what the network says about itself.
    let secret = HashMap::from([("psk", password.to_variant())]);
    let settings = HashMap::from([("802-11-wireless-security", secret)]);
    let path = |path: &str| {
        gio::glib::variant::ObjectPath::try_from(path.trim().to_string())
            .map_err(|_| "NetworkManager gave an answer that makes no sense".to_string())
    };
    let answer = call(
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager.AddAndActivateConnection",
        (settings, path(&device)?, path(&nearest[2])?).to_variant(),
    )?;
    let (saved, active) = (answer.child_value(0), answer.child_value(1));
    if is_joined(active.str().unwrap_or_default()) {
        return Ok(());
    }
    // Do not keep a network that never worked, with its wrong password.
    let delete = "org.freedesktop.NetworkManager.Settings.Connection.Delete";
    if let Err(error) = call(saved.str().unwrap_or_default(), delete, ().to_variant()) {
        tracing::warn!(%error, "Could not remove a network that did not work");
    }
    Err("Could not join. Check the password and try again.".to_string())
}

/// Waits until the connection works or has failed.
fn is_joined(active: &str) -> bool {
    const ACTIVATING: u32 = 1;
    const ACTIVATED: u32 = 2;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(40) {
        let question = ("org.freedesktop.NetworkManager.Connection.Active", "State");
        let answer = call(active, "org.freedesktop.DBus.Properties.Get", question.to_variant());
        // It disappears once it has failed.
        let state = answer
            .ok()
            .and_then(|answer| answer.child_value(0).as_variant()?.get::<u32>());
        match state {
            Some(ACTIVATED) => return true,
            Some(0 | ACTIVATING) => std::thread::sleep(Duration::from_millis(250)),
            _ => return false,
        }
    }
    false
}

pub fn disconnect(id: &str) -> Result<(), String> {
    nmcli(&["connection", "down", "uuid", check_id(id)?]).map(|_| ())
}

pub fn forget(id: &str) -> Result<(), String> {
    nmcli(&["connection", "delete", "uuid", check_id(id)?]).map(|_| ())
}

pub fn turn(on: bool) -> Result<(), String> {
    nmcli(&["radio", "wifi", if on { "on" } else { "off" }]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_sorts_networks() {
        let saved = read_saved(
            "connection.uuid:aa-1\n802-11-wireless.ssid:Home\n\nconnection.uuid:bb-2\n802-11-wireless.ssid:Caf\\:e\n",
        );
        let output = " :90:WPA2:Next door\n :40:WPA2:Home\n*:70:WPA2 WPA3:Home\n :95::Free\n \
                      :30:WPA2:Caf\\:e\n :99:WPA2:\n :60:WPA2 802.1X:Campus\n";
        let found: Vec<_> = read_networks(output, &saved)
            .into_iter()
            .map(|item| match item.kind {
                ResultKind::Wifi { id, state } => (item.title, state, id),
                _ => unreachable!(),
            })
            .collect();
        let entry = |name: &str, state, id: Option<&str>| {
            (name.to_string(), state, id.map(str::to_string))
        };
        assert_eq!(
            found,
            [
                entry("Home", WifiState::Connected, Some("aa-1")),
                entry("Caf:e", WifiState::Saved, Some("bb-2")),
                entry("Free", WifiState::Open, None),
                entry("Next door", WifiState::Secured, None),
                entry("Campus", WifiState::Enterprise, None),
            ]
        );
    }

    /// A stronger open network with the name of a secured one is a common trap.
    #[test]
    fn an_open_copy_does_not_hide_the_password() {
        let state = |output: &str| {
            let items = read_networks(output, &HashMap::new());
            assert_eq!(items.len(), 1);
            match items[0].kind {
                ResultKind::Wifi { state, .. } => state,
                _ => unreachable!(),
            }
        };
        assert_eq!(state(" :99::Shop\n :40:WPA2:Shop\n"), WifiState::Secured);
        assert_eq!(state(" :40:WPA2:Shop\n :99::Shop\n"), WifiState::Secured);
        assert_eq!(state(" :99::Shop\n :40:WPA2 802.1X:Shop\n"), WifiState::Enterprise);
        assert_eq!(state(" :99::Shop\n :40::Shop\n"), WifiState::Open);
        assert_eq!(state(" :40:WPA2:Shop\n*:99::Shop\n"), WifiState::Connected);
    }

    /// Expects a stand-in NetworkManager with "Home" saved and "Next door" in reach.
    #[test]
    #[ignore = "changes connections, so it needs a stand-in NetworkManager"]
    fn joins_and_forgets_networks() {
        let state = |name: &str| {
            let item = list().unwrap().into_iter().find(|item| item.title == name);
            match item.map(|item| item.kind) {
                Some(ResultKind::Wifi { id, state }) => (state, id),
                other => panic!("{name}: {other:?}"),
            }
        };
        let (saved_state, id) = state("Home");
        assert_eq!(saved_state, WifiState::Saved);
        connect("Home", id.as_deref(), None).unwrap();
        assert_eq!(state("Next door"), (WifiState::Secured, None));
        connect("Next door", None, Some("correct horse")).unwrap();
        let (_, id) = state("Next door");
        forget(&id.expect("it is saved now")).unwrap();
        assert_eq!(state("Next door").1, None);
        let refused = connect("Nowhere", None, Some("correct horse"));
        assert_eq!(refused.unwrap_err(), "That network is out of reach");
        turn(false).unwrap();
        assert_eq!(list().unwrap()[0].title, "Turn Wi-Fi on");
    }

    #[test]
    fn explains_problems_in_plain_words() {
        let wrong = "Error: Connection activation failed: (7) Secrets were required, but not provided.";
        assert_eq!(explain(wrong), "The password was not accepted");
        assert_eq!(explain("Error: Something else.\n"), "Something else.");
        assert!(check_id("--help").is_err());
    }
}
