//! MPRIS players on the session bus, asked directly instead of through playerctl.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::zvariant::{OwnedValue, Value};

use crate::media::{Backend, Control, Cover, Player, cover_from};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// The session bus connection lives while something watches and goes when nothing does.
#[derive(Default)]
pub struct Mpris {
    bus: Option<(tokio::runtime::Runtime, zbus::Connection)>,
    /// The covers of the last few tracks, the newest last, so a picture is read and scaled once per track and not
    /// every second. `None` for one that is no picture.
    covers: Vec<(String, Option<Cover>)>,
    /// Where covers from the web go, when they may be downloaded.
    web: Option<PathBuf>,
    /// The addresses being downloaded, or that did not work.
    asked: Arc<Mutex<HashSet<String>>>,
}

/// More than there are players open at once.
const COVERS: usize = 8;
const COVER_BYTES: u64 = 10_000_000;
/// This many downloaded covers stay on the disk.
const COVERS_KEPT: usize = 200;

impl Mpris {
    fn bus(&mut self) -> Result<&(tokio::runtime::Runtime, zbus::Connection), String> {
        if self.bus.is_none() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            let connect =
                async { zbus::connection::Builder::session()?.method_timeout(CALLS_WITHIN).build().await };
            let connection = runtime.block_on(connect).map_err(|e| format!("no session bus: {e}"))?;
            self.bus = Some((runtime, connection));
        }
        Ok(self.bus.as_ref().expect("just made"))
    }

    fn cover(&mut self, url: &str) -> Option<Cover> {
        if url.is_empty() {
            return None;
        }
        if let Some(at) = self.covers.iter().position(|(key, _)| key == url) {
            let known = self.covers.remove(at);
            self.covers.push(known);
            return self.covers.last().and_then(|(_, cover)| cover.clone());
        }
        let path = match file_path(url) {
            Some(path) => path,
            None => self.downloaded(url)?,
        };
        if std::fs::metadata(&path).ok()?.len() > COVER_BYTES {
            return None;
        }
        let cover = cover_from(url.to_owned(), &std::fs::read(path).ok()?);
        if self.covers.len() >= COVERS {
            self.covers.remove(0);
        }
        self.covers.push((url.to_owned(), cover.clone()));
        cover
    }

    /// The file a cover from the web was saved as. When it is not there yet it is fetched on a thread of its own,
    /// and a later question finds it.
    fn downloaded(&self, url: &str) -> Option<PathBuf> {
        let folder = self.web.as_ref().filter(|_| url.starts_with("https://"))?;
        let file = folder.join(cover_file(url));
        if file.exists() {
            return Some(file);
        }
        let new = self.asked.lock().is_ok_and(|mut asked| asked.insert(url.to_owned()));
        if new {
            let (url, folder, saved, asked) = (url.to_owned(), folder.clone(), file, self.asked.clone());
            let fetching =
                std::thread::Builder::new().name("media-cover".into()).spawn(move || {
                    match fetch(&url, &saved) {
                        Ok(()) => {
                            if let Ok(mut asked) = asked.lock() {
                                asked.remove(&url);
                            }
                            keep_newest(&folder, COVERS_KEPT);
                        }
                        Err(e) => tracing::info!("could not download a cover: {e}"),
                    }
                });
            if let Err(e) = fetching {
                tracing::warn!("could not start downloading a cover: {e}");
            }
        }
        None
    }
}

/// A name for the file of a cover: the same every run, and nothing of the address itself.
fn cover_file(url: &str) -> String {
    // FNV-1a
    let hash =
        url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

fn fetch(url: &str, to: &Path) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .https_only(true)
        .build()
        .into();
    let bytes = agent
        .get(url)
        .header("User-Agent", "Luminescent")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(COVER_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    lum_core::store::write_atomically(to, &bytes).map_err(|e| e.to_string())
}

/// Deletes the oldest files in `folder` until `keep` are left.
fn keep_newest(folder: &Path, keep: usize) {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for (_, file) in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(file);
    }
}

/// A player that hangs must not hold up the key that pauses another one.
const ANSWERS_WITHIN: Duration = Duration::from_millis(700);
/// Every other question and order: without a limit a stopped player held the thread for good.
const CALLS_WITHIN: Duration = Duration::from_secs(2);

/// All the properties of one player, `None` when it is going away or never answers.
async fn properties(bus: zbus::Connection, name: String) -> Option<(String, HashMap<String, OwnedValue>)> {
    let ask = bus.call_method(
        Some(name.as_str()),
        PATH,
        Some("org.freedesktop.DBus.Properties"),
        "GetAll",
        &(PLAYER,),
    );
    let reply = tokio::time::timeout(ANSWERS_WITHIN, ask).await.ok()?.ok()?;
    let values = reply.body().deserialize().ok()?;
    Some((name, values))
}

impl Backend for Mpris {
    fn query(&mut self) -> Result<Vec<Player>, String> {
        let (runtime, bus) = self.bus()?;
        let answer = runtime.block_on(async {
            let names = zbus::fdo::DBusProxy::new(bus).await?.list_names().await?;
            // all at once, so that several stuck players take no longer than one
            let asked: Vec<_> = names
                .iter()
                .map(|n| n.as_str())
                // playerctld stands in for whichever player was used last, which is listed anyway
                .filter(|n| n.starts_with(PREFIX) && *n != "org.mpris.MediaPlayer2.playerctld")
                .map(|n| tokio::spawn(properties(bus.clone(), n.to_owned())))
                .collect();
            let mut found = Vec::new();
            for answer in asked {
                found.extend(answer.await.ok().flatten());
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

    fn web_covers(&mut self, folder: Option<PathBuf>) {
        self.web = folder;
        if let Ok(mut asked) = self.asked.lock() {
            asked.clear();
        }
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
    fn covers_are_read_once_and_only_from_the_web_when_allowed() {
        let dir = tempfile::tempdir().expect("a folder");
        let mut mpris = Mpris::default();
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 4).write_to(&mut bytes, image::ImageFormat::Png).expect("png");
        for name in ["a.png", "b.png"] {
            std::fs::write(dir.path().join(name), bytes.get_ref()).expect("written");
        }
        let url = |name: &str| format!("file://{}/{name}", dir.path().display());
        assert!(mpris.cover(&url("a.png")).is_some() && mpris.cover(&url("b.png")).is_some());
        std::fs::remove_file(dir.path().join("a.png")).expect("removed");
        assert!(mpris.cover(&url("a.png")).is_some(), "two players' covers are both remembered");

        let web = "https://i.scdn.co/image/x";
        assert!(mpris.cover(web).is_none());
        assert!(mpris.asked.lock().expect("asked").is_empty(), "nothing is downloaded unless it may be");
        // one that was downloaded before
        std::fs::write(dir.path().join(cover_file(web)), bytes.get_ref()).expect("written");
        mpris.web_covers(Some(dir.path().to_path_buf()));
        assert!(mpris.cover(web).is_some());
        keep_newest(dir.path(), 1);
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);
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
