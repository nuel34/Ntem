//! Lists paired Bluetooth devices and connects them, through BlueZ.

use ntem_core::{ResultItem, ResultKind};
use serde_json::Value;
use std::process::Command;

fn busctl(arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("busctl")
        .args(["--system", "--json=short", "--timeout=30"])
        .args(arguments)
        .env("LC_ALL", "C.UTF-8")
        .output()
        .map_err(|error| format!("Could not run busctl: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(explain(&String::from_utf8_lossy(&output.stderr)))
}

fn explain(message: &str) -> String {
    let has = |text: &str| message.contains(text);
    if has("not provided by any") || has("not activatable") || has("was not found") {
        "Bluetooth is not running on this computer".to_string()
    } else if has("page-timeout") || has("Host is down") || has("timed out") {
        "It did not answer. Is it turned on and close by?".to_string()
    } else if has("profile-unavailable") {
        "This computer has no support for that device".to_string()
    } else {
        let line = message.lines().find(|line| !line.trim().is_empty());
        let line = line.unwrap_or("Bluetooth could not do that").trim();
        line.strip_prefix("Call failed: ").unwrap_or(line).to_string()
    }
}

fn objects() -> Result<Value, String> {
    let answer = busctl(&[
        "call",
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
    ])?;
    serde_json::from_str(&answer).map_err(|error| error.to_string())
}

/// Every object that has `interface`: its path and all its interfaces.
fn with<'a>(objects: &'a Value, interface: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> {
    objects["data"][0]
        .as_object()
        .into_iter()
        .flatten()
        .filter(move |(_, interfaces)| interfaces.get(interface).is_some())
        .map(|(path, interfaces)| (path.as_str(), interfaces))
}

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";

pub fn list() -> Result<Vec<ResultItem>, String> {
    read_devices(&objects()?)
}

fn read_devices(objects: &Value) -> Result<Vec<ResultItem>, String> {
    let mut adapters = with(objects, ADAPTER).peekable();
    if adapters.peek().is_none() {
        return Err("No Bluetooth adapter was found".to_string());
    }
    let is_on = adapters.any(|(_, object)| object[ADAPTER]["Powered"]["data"] == true);
    let switch = ResultItem {
        title: format!("Turn Bluetooth {}", if is_on { "off" } else { "on" }),
        subtitle: (!is_on).then(|| "It is off".to_string()),
        kind: ResultKind::Switch {
            device: "bluetooth".to_string(),
            on: !is_on,
        },
    };
    if !is_on {
        return Ok(vec![switch]);
    }
    let mut devices: Vec<_> = with(objects, DEVICE)
        .filter(|(_, object)| object[DEVICE]["Paired"]["data"] == true)
        .map(|(path, object)| {
            let connected = object[DEVICE]["Connected"]["data"] == true;
            let battery = object["org.bluez.Battery1"]["Percentage"]["data"].as_u64();
            let mut about = if connected { "Connected" } else { "Not connected" }.to_string();
            if let Some(battery) = battery.filter(|_| connected) {
                about += &format!("  ·  {battery}% battery");
            }
            let name = object[DEVICE]["Alias"]["data"].as_str().unwrap_or("Unknown device");
            let item = ResultItem {
                title: name.to_string(),
                subtitle: Some(about),
                kind: ResultKind::Bluetooth {
                    path: path.to_string(),
                    connected,
                },
            };
            (!connected, name.to_lowercase(), item)
        })
        .collect();
    devices.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let devices = devices.into_iter().map(|(.., item)| item);
    Ok(devices.chain([switch]).collect())
}

pub fn connect(path: &str, connect: bool) -> Result<(), String> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_');
    if !path.starts_with("/org/bluez/") || !path.bytes().all(allowed) {
        return Err("That is not a Bluetooth device".to_string());
    }
    let method = if connect { "Connect" } else { "Disconnect" };
    busctl(&["call", "org.bluez", path, DEVICE, method]).map(|_| ())
}

pub fn turn(on: bool) -> Result<(), String> {
    let objects = objects()?;
    let value = if on { "true" } else { "false" };
    for (path, _) in with(&objects, ADAPTER) {
        let change = ["set-property", "org.bluez", path, ADAPTER, "Powered", "b", value];
        if busctl(&change).is_err() {
            // The radio may be blocked, as in flight mode.
            if on {
                let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).status();
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            busctl(&change)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objects(powered: bool) -> Value {
        let is = |value: bool| serde_json::json!({"type": "b", "data": value});
        let device = |name: &str, paired: bool, connected: bool| {
            serde_json::json!({DEVICE: {
                "Alias": {"type": "s", "data": name},
                "Paired": is(paired),
                "Connected": is(connected),
            }})
        };
        let mut headset = device("Headset", true, true);
        headset["org.bluez.Battery1"] = serde_json::json!({"Percentage": {"type": "y", "data": 70}});
        serde_json::json!({"data": [{
            "/org/bluez": {"org.bluez.AgentManager1": {}},
            "/org/bluez/hci0": {ADAPTER: {"Powered": is(powered)}},
            "/org/bluez/hci0/dev_1": device("Keyboard", true, false),
            "/org/bluez/hci0/dev_2": headset,
            "/org/bluez/hci0/dev_3": device("Stranger", false, false),
        }]})
    }

    /// Expects a stand-in BlueZ with one paired device.
    #[test]
    #[ignore = "changes connections, so it needs a stand-in BlueZ"]
    fn connects_and_disconnects() {
        let device = || match list().unwrap().remove(0).kind {
            ResultKind::Bluetooth { path, connected } => (path, connected),
            other => panic!("{other:?}"),
        };
        let (path, connected) = device();
        assert!(!connected);
        super::connect(&path, true).unwrap();
        assert!(device().1);
        super::connect(&path, false).unwrap();
        assert!(!device().1);
        turn(false).unwrap();
        assert_eq!(list().unwrap()[0].title, "Turn Bluetooth on");
    }

    #[test]
    fn lists_paired_devices() {
        let read = |powered| -> Vec<_> {
            read_devices(&objects(powered))
                .unwrap()
                .into_iter()
                .map(|item| (item.title, item.subtitle.unwrap_or_default()))
                .collect()
        };
        let entry = |title: &str, about: &str| (title.to_string(), about.to_string());
        assert_eq!(
            read(true),
            [
                entry("Headset", "Connected  ·  70% battery"),
                entry("Keyboard", "Not connected"),
                entry("Turn Bluetooth off", ""),
            ]
        );
        assert_eq!(read(false), [entry("Turn Bluetooth on", "It is off")]);
        assert!(read_devices(&serde_json::json!({"data": [{}]})).is_err());
        assert!(connect("/org/bluez/../x", true).is_err());
    }
}
