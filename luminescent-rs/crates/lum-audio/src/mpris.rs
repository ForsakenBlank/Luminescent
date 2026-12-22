//! MPRIS players on the session bus, asked directly instead of through playerctl.

use std::collections::HashMap;

use zbus::names::InterfaceName;
use zbus::zvariant::{OwnedValue, Value};

use crate::media::{Backend, Control, Cover, Player, cover_from};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// The session bus connection lives while something watches and goes when nothing does.
#[derive(Default)]
pub struct Mpris {
    bus: Option<(tokio::runtime::Runtime, zbus::Connection)>,
    /// The last cover, so a picture is read and scaled once per track and not every second.
    cover: Option<Cover>,
}

impl Mpris {
    fn bus(&mut self) -> Result<&(tokio::runtime::Runtime, zbus::Connection), String> {
        if self.bus.is_none() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            let connection =
                runtime.block_on(zbus::Connection::session()).map_err(|e| format!("no session bus: {e}"))?;
            self.bus = Some((runtime, connection));
        }
        Ok(self.bus.as_ref().expect("just made"))
    }

    fn cover(&mut self, url: &str) -> Option<Cover> {
        if url.is_empty() {
            return None;
        }
        if let Some(cover) = self.cover.as_ref().filter(|c| c.key == url) {
            return Some(cover.clone());
        }
        // only local files, as Python: an http cover would mean a download every track
        let path = file_path(url)?;
        let bytes = std::fs::read(path).ok().filter(|b| b.len() < 10_000_000)?;
        self.cover = cover_from(url.to_owned(), &bytes);
        self.cover.clone()
    }
}

/// A player that hangs must not hold up the key that pauses another one.
const ANSWERS_WITHIN: std::time::Duration = std::time::Duration::from_millis(700);

impl Backend for Mpris {
    fn query(&mut self) -> Result<Vec<Player>, String> {
        let (runtime, bus) = self.bus()?;
        let answer = runtime.block_on(async {
            let names = zbus::fdo::DBusProxy::new(bus).await?.list_names().await?;
            let mut found = Vec::new();
            for name in names.iter().map(|n| n.as_str()) {
                // playerctld stands in for whichever player was used last, which is listed anyway
                if !name.starts_with(PREFIX) || name == "org.mpris.MediaPlayer2.playerctld" {
                    continue;
                }
                let properties =
                    zbus::fdo::PropertiesProxy::builder(bus).destination(name)?.path(PATH)?.build().await?;
                let all = properties.get_all(InterfaceName::from_static_str_unchecked(PLAYER));
                // a player that is going away or never answers is left out, as playerctl does
                if let Ok(Ok(values)) = tokio::time::timeout(ANSWERS_WITHIN, all).await {
                    found.push((name.to_owned(), values));
                }
            }
            Ok::<_, zbus::Error>(found)
        });
        let found = match answer {
            Ok(found) => found,
            Err(e) => {
                // the bus may have gone (a new login), so the next question connects again
                self.bus = None;
                return Err(e.to_string());
            }
        };
        let mut players = Vec::new();
        for (name, values) in found {
            let mut player = player_from(&name, &values);
            let url = values.get("Metadata").and_then(|m| metadata(m).get("mpris:artUrl").and_then(text));
            player.cover = self.cover(&url.unwrap_or_default());
            players.push(player);
        }
        Ok(players)
    }

    fn control(&mut self, id: &str, what: Control) {
        let method = match what {
            Control::PlayPause => "PlayPause",
            Control::Next => "Next",
            Control::Previous => "Previous",
        };
        let Ok((runtime, bus)) = self.bus() else { return };
        let target = if id.is_empty() { None } else { Some(id.to_owned()) };
        let sent = runtime.block_on(async {
            let target = match target {
                Some(name) => name,
                // nothing chosen: whichever player is first, as `playerctl play-pause` does
                None => zbus::fdo::DBusProxy::new(bus)
                    .await?
                    .list_names()
                    .await?
                    .iter()
                    .map(|n| n.as_str().to_owned())
                    .find(|n| n.starts_with(PREFIX))
                    .unwrap_or_default(),
            };
            if target.is_empty() {
                return Ok(());
            }
            bus.call_method(Some(target.as_str()), PATH, Some(PLAYER), method, &()).await.map(|_| ())
        });
        if let Err(e) = sent {
            tracing::info!("media {method} failed: {e}");
        }
    }

    fn rest(&mut self) {
        self.bus = None;
    }
}

/// `org.mpris.MediaPlayer2.firefox.instance_1_74` is shown as `firefox`, as playerctl's `playerName`.
fn player_name(bus_name: &str) -> String {
    let name = bus_name.strip_prefix(PREFIX).unwrap_or(bus_name);
    name.split(".instance").next().unwrap_or(name).to_owned()
}

fn player_from(bus_name: &str, values: &HashMap<String, OwnedValue>) -> Player {
    let meta = values.get("Metadata").map(metadata).unwrap_or_default();
    let field = |key: &str| meta.get(key).and_then(text).unwrap_or_default();
    Player {
        id: bus_name.to_owned(),
        name: player_name(bus_name),
        status: values.get("PlaybackStatus").and_then(text).unwrap_or_else(|| "Stopped".into()),
        title: field("xesam:title"),
        artist: field("xesam:artist"),
        album: field("xesam:album"),
        position: values.get("Position").and_then(number).unwrap_or(0),
        length: meta.get("mpris:length").and_then(number).unwrap_or(0),
        cover: None,
    }
}

fn metadata(value: &OwnedValue) -> HashMap<String, OwnedValue> {
    value.try_clone().ok().and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok()).unwrap_or_default()
}

/// A string, or a list of them joined as playerctl joins artists.
fn text(value: &OwnedValue) -> Option<String> {
    fn of(value: &Value<'_>) -> Option<String> {
        match value {
            Value::Str(s) => Some(s.to_string()),
            Value::ObjectPath(p) => Some(p.to_string()),
            Value::Value(inner) => of(inner),
            Value::Array(items) => {
                let parts: Vec<String> = items.iter().filter_map(of).collect();
                Some(parts.join(", "))
            }
            _ => None,
        }
    }
    of(value)
}

/// Players disagree on the type of lengths and positions (x, t, i, u and even d are all out there).
fn number(value: &OwnedValue) -> Option<i64> {
    fn of(value: &Value<'_>) -> Option<i64> {
        match value {
            Value::I64(n) => Some(*n),
            Value::U64(n) => i64::try_from(*n).ok(),
            Value::I32(n) => Some(i64::from(*n)),
            Value::U32(n) => Some(i64::from(*n)),
            Value::F64(n) if n.is_finite() => Some(*n as i64),
            Value::Value(inner) => of(inner),
            _ => None,
        }
    }
    of(value)
}

/// `file:///home/me/a%20b.png` to a path; anything that is not a local file gives `None`.
fn file_path(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(rest.len());
    let mut chars = rest.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let hex = [chars.next()?, chars.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_like_playerctl() {
        assert_eq!(player_name("org.mpris.MediaPlayer2.spotify"), "spotify");
        assert_eq!(player_name("org.mpris.MediaPlayer2.firefox.instance_1_74"), "firefox");
        assert_eq!(player_name("org.mpris.MediaPlayer2.chromium.instance12345"), "chromium");
    }

    #[test]
    fn file_urls_become_paths() {
        assert_eq!(file_path("file:///tmp/a%20b.png"), Some("/tmp/a b.png".into()));
        assert_eq!(file_path("https://i.scdn.co/image/x"), None);
        assert_eq!(file_path("file:///bad%2"), None);
    }

    #[test]
    fn a_player_from_its_properties() {
        let meta: HashMap<String, Value<'_>> = HashMap::from([
            ("xesam:title".to_owned(), Value::from("Song")),
            ("xesam:artist".to_owned(), Value::from(vec!["A", "B"])),
            ("xesam:album".to_owned(), Value::from("Album")),
            ("mpris:length".to_owned(), Value::from(200_000_000u64)),
        ]);
        let values: HashMap<String, OwnedValue> = HashMap::from([
            ("Metadata".to_owned(), OwnedValue::try_from(Value::from(meta)).expect("owned")),
            ("PlaybackStatus".to_owned(), OwnedValue::from(zbus::zvariant::Str::from("Playing"))),
            ("Position".to_owned(), OwnedValue::from(5_000_000i64)),
        ]);
        let player = player_from("org.mpris.MediaPlayer2.mpv", &values);
        assert_eq!(
            (player.name.as_str(), player.status.as_str(), player.title.as_str()),
            ("mpv", "Playing", "Song")
        );
        assert_eq!((player.artist.as_str(), player.album.as_str()), ("A, B", "Album"));
        assert_eq!((player.position, player.length), (5_000_000, 200_000_000));
        let empty = player_from("org.mpris.MediaPlayer2.vlc", &HashMap::new());
        assert_eq!((empty.status.as_str(), empty.length), ("Stopped", 0));
    }
}
