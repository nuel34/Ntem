//! Controls music and video players through MPRIS, which nearly all of them
//! have: Spotify, browsers, VLC, mpv and so on.

use gio::{
    glib::{Variant, VariantDict, VariantTy},
    prelude::*,
};
use ntem_core::{PlayerState, ResultItem, ResultKind};
use std::time::Duration;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
/// One that hangs should not hold up the others for long.
const ANSWER_TIME: i32 = 700;
/// Players take a moment to say that something changed.
const SETTLE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq)]
struct Player {
    /// Its name on the bus.
    id: String,
    name: String,
    state: PlayerState,
    title: String,
    artist: String,
}

fn bus() -> Result<gio::DBusConnection, String> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|error| format!("Could not ask the players: {error}"))
}

fn call(
    bus: &gio::DBusConnection,
    player: &str,
    interface: &str,
    method: &str,
    arguments: Option<&Variant>,
) -> Result<Variant, gio::glib::Error> {
    bus.call_sync(
        Some(player),
        PATH,
        interface,
        method,
        arguments,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        ANSWER_TIME,
        gio::Cancellable::NONE,
    )
}

fn is_player(name: &str) -> bool {
    // playerctld repeats what another player says.
    name.strip_prefix(PREFIX)
        .is_some_and(|rest| !rest.is_empty() && rest != "playerctld")
}

/// Nothing for a player that says something else than it should.
fn entries(value: Variant) -> Option<VariantDict> {
    value.is_type(VariantTy::VARDICT).then(|| VariantDict::new(Some(&value)))
}

fn read(bus: &gio::DBusConnection, id: String) -> Option<Player> {
    let properties = |interface: &str| -> Option<VariantDict> {
        let wanted = (interface,).to_variant();
        let answer = call(bus, &id, "org.freedesktop.DBus.Properties", "GetAll", Some(&wanted)).ok()?;
        entries(answer.try_child_value(0)?)
    };
    let about = properties(PLAYER)?;
    let name = properties(ROOT).and_then(|root| text(&root, "Identity"));
    Some(describe(id, name, &about))
}

fn text(properties: &VariantDict, name: &str) -> Option<String> {
    let value = properties.lookup_value(name, None)?;
    // Some players give one artist, others a list.
    let text = value
        .get::<String>()
        .or_else(|| value.get::<Vec<String>>().map(|all| all.join(", ")))?;
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

fn describe(id: String, name: Option<String>, about: &VariantDict) -> Player {
    let track = about
        .lookup_value("Metadata", None)
        .and_then(entries);
    let of_track = |name: &str| track.as_ref().and_then(|track| text(track, name)).unwrap_or_default();
    Player {
        name: name.unwrap_or_else(|| {
            let short = id.strip_prefix(PREFIX).unwrap_or(&id);
            short.split('.').next().unwrap_or(short).to_string()
        }),
        state: match text(about, "PlaybackStatus").as_deref() {
            Some("Playing") => PlayerState::Playing,
            Some("Paused") => PlayerState::Paused,
            _ => PlayerState::Stopped,
        },
        title: of_track("xesam:title"),
        artist: of_track("xesam:artist"),
        id,
    }
}

/// The ones that play come first, then the paused ones.
fn players() -> Result<Vec<Player>, String> {
    let bus = bus()?;
    let answer = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NONE,
            ANSWER_TIME,
            gio::Cancellable::NONE,
        )
        .map_err(|error| format!("Could not ask the players: {error}"))?;
    let (names,): (Vec<String>,) = answer.get().ok_or("Could not read the list of players")?;
    let mut players: Vec<_> = names
        .into_iter()
        .filter(|name| is_player(name))
        .filter_map(|name| read(&bus, name))
        .collect();
    players.sort_by(|left, right| (left.state, &left.name).cmp(&(right.state, &right.name)));
    Ok(players)
}

fn result(player: Player) -> ResultItem {
    let state = match player.state {
        PlayerState::Playing => "Playing",
        PlayerState::Paused => "Paused",
        PlayerState::Stopped => "Stopped",
    };
    // Its name is the title already if it does not say what it plays.
    let name = if player.title.is_empty() { "" } else { player.name.as_str() };
    let about = [player.artist.as_str(), name, state];
    let about: Vec<_> = about.into_iter().filter(|part| !part.is_empty()).collect();
    ResultItem {
        subtitle: Some(about.join("  ·  ")),
        title: if player.title.is_empty() { player.name.clone() } else { player.title },
        kind: ResultKind::Player { id: player.id, name: player.name, state: player.state },
    }
}

pub fn list() -> Result<Vec<ResultItem>, String> {
    Ok(players()?.into_iter().map(result).collect())
}

/// What the commands without a player are about, in a few words.
pub fn now_playing() -> Option<String> {
    let player = players().ok()?.into_iter().next()?;
    if player.title.is_empty() {
        return None;
    }
    let parts = [player.title, player.artist, player.name];
    Some(parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("  ·  "))
}

/// `what` is "toggle", "next", "previous" or "show". Without a player it goes to
/// the one that plays, or else to a paused one.
pub fn control(player: Option<&str>, what: &str) -> Result<(), String> {
    let (interface, method) = match what {
        "toggle" => (PLAYER, "PlayPause"),
        "next" => (PLAYER, "Next"),
        "previous" => (PLAYER, "Previous"),
        "show" => (ROOT, "Raise"),
        _ => return Err(format!("Players can't do \"{what}\"")),
    };
    let player = match player {
        Some(player) if is_player(player) => player.to_string(),
        Some(_) => return Err("That is not a player".to_string()),
        None => players()?.into_iter().next().map(|player| player.id).ok_or("No music or video player is open")?,
    };
    call(&bus()?, &player, interface, method, None)
        .map_err(|error| format!("The player did not do that: {}", error.message()))?;
    std::thread::sleep(SETTLE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_what_players_say() {
        let track = VariantDict::new(None);
        track.insert_value("xesam:title", &"Low Tide".to_variant());
        track.insert_value("xesam:artist", &vec!["Ama", "Kofi"].to_variant());
        let about = VariantDict::new(None);
        about.insert_value("PlaybackStatus", &"Paused".to_variant());
        about.insert_value("Metadata", &track.end());
        let about = VariantDict::new(Some(&about.end()));
        let player = describe(format!("{PREFIX}chromium.instance7"), None, &about);
        assert_eq!(player.name, "chromium");
        let item = result(player);
        assert_eq!(item.title, "Low Tide");
        assert_eq!(item.subtitle.as_deref(), Some("Ama, Kofi  ·  chromium  ·  Paused"));

        let silent = describe(format!("{PREFIX}vlc"), Some("VLC".into()), &VariantDict::new(None));
        assert_eq!(silent.state, PlayerState::Stopped);
        let item = result(silent);
        assert_eq!((item.title.as_str(), item.subtitle.as_deref()), ("VLC", Some("Stopped")));
    }

    #[test]
    fn talks_to_players_only() {
        assert!(is_player("org.mpris.MediaPlayer2.spotify"));
        assert!(!is_player("org.mpris.MediaPlayer2.playerctld"));
        assert!(!is_player("org.mpris.MediaPlayer2."));
        assert!(control(Some("org.freedesktop.systemd1"), "toggle").is_err());
        assert!(control(Some("org.mpris.MediaPlayer2.spotify"), "Quit").is_err());
    }

    /// `ntem/tests/players.sh` runs this with two stand-in players.
    #[test]
    #[ignore = "needs players on a bus of its own"]
    fn finds_and_controls_players() {
        let titles = || -> Vec<String> { list().unwrap().into_iter().map(|item| item.title).collect() };
        // The one that hangs is left out, and the one that plays comes first.
        assert_eq!(titles(), ["First song", "Film"]);
        assert_eq!(now_playing().unwrap(), "First song  ·  Ama  ·  Songs");
        control(None, "next").unwrap();
        assert_eq!(titles(), ["Second song", "Film"]);
        control(None, "previous").unwrap();
        assert_eq!(titles(), ["First song", "Film"]);
        control(Some("org.mpris.MediaPlayer2.film"), "toggle").unwrap();
        control(None, "toggle").unwrap();
        control(None, "toggle").unwrap();
        let states: Vec<_> = players().unwrap().into_iter().map(|one| (one.name, one.state)).collect();
        assert!(states.contains(&("Film".into(), PlayerState::Paused)), "{states:?}");
        assert!(control(Some("org.mpris.MediaPlayer2.film"), "show").is_err());
    }
}
