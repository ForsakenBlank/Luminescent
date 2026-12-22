//! Media controls: what each player is playing, and play / pause, next and previous on one of them.
//!
//! Linux asks every MPRIS player on the session bus (Spotify, Firefox, mpv, VLC...) directly, so playerctl is no
//! longer needed; Windows asks the media sessions Windows knows about, the ones the volume flyout shows, and falls
//! back to the media keys when a session can not be told. The questions block for a moment, so they run on the
//! "media" thread, which asks once a second while something on screen shows the answer and sleeps otherwise.

use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

/// How often the players are asked while something shows them, as Python's 1 s timer.
const POLL: Duration = Duration::from_secs(1);
/// After a button press, how long the player gets before it is asked again (300 ms on Linux and 400 ms on
/// Windows in Python, whose Windows control call took longer).
const AFTER_CONTROL: Duration = Duration::from_millis(350);
/// The cover's side in pixels: the panel shows it at 84 points, so this is sharp at 2x.
pub const COVER_PX: u32 = 168;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    PlayPause,
    Next,
    Previous,
}

/// A cover picture, already cut to a square of `COVER_PX` pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// What it was made from (a file URL, or a session and its track), so the UI can tell a new one apart.
    pub key: String,
    pub side: u32,
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    /// Whatever identifies the player to its backend: the bus name on Linux, the app id on Windows.
    pub id: String,
    /// The name shown in the panel, as playerctl's `playerName` (`spotify`, `firefox`).
    pub name: String,
    /// `Playing`, `Paused` or `Stopped`.
    pub status: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Microseconds, as MPRIS counts.
    pub position: i64,
    pub length: i64,
    pub cover: Option<Cover>,
}

/// What the media thread last heard.
#[derive(Clone, Debug, Default)]
pub struct Players {
    pub list: Vec<Player>,
    /// Why nothing could be asked (no session bus, no media sessions).
    pub error: Option<String>,
}

/// One system's way of reaching its players. Both calls may block for a moment.
pub trait Backend: Send {
    fn query(&mut self) -> Result<Vec<Player>, String>;
    /// Tells the player `id` (or whichever is current when it is gone) to do `what`.
    fn control(&mut self, id: &str, what: Control);
    /// Lets go of connections while nothing is watching.
    fn rest(&mut self) {}
}

/// "1:05", or "1:02:03" from an hour up, from microseconds.
pub fn clock(us: i64) -> String {
    let s = (us / 1_000_000).max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The chosen player, else the one playing, else the first.
pub fn current<'a>(players: &'a [Player], chosen: &str) -> Option<&'a Player> {
    players
        .iter()
        .find(|p| p.id == chosen)
        .or_else(|| players.iter().find(|p| p.status == "Playing"))
        .or(players.first())
}

/// The player after the current one, for a click on the player's name.
pub fn next_player(players: &[Player], chosen: &str) -> Option<String> {
    if players.len() < 2 {
        return None;
    }
    let at = current(players, chosen).and_then(|c| players.iter().position(|p| p.id == c.id))?;
    Some(players[(at + 1) % players.len()].id.clone())
}

/// Cuts a decoded picture to a square cover, filling it and keeping the top-left corner as Python did.
pub fn cover_from(key: String, bytes: &[u8]) -> Option<Cover> {
    let picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = picture.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let scale = f64::from(COVER_PX) / f64::from(w.min(h));
    let (sw, sh) = (
        ((f64::from(w) * scale).round() as u32).max(COVER_PX),
        ((f64::from(h) * scale).round() as u32).max(COVER_PX),
    );
    let scaled = image::imageops::resize(&picture, sw, sh, image::imageops::FilterType::Triangle);
    let square = image::imageops::crop_imm(&scaled, 0, 0, COVER_PX, COVER_PX).to_image();
    Some(Cover { key, side: COVER_PX, rgba: Arc::new(square.into_raw()) })
}

enum Command {
    Watch(bool),
    Refresh,
    Control(String, Control),
}

/// The "media" thread and what it last heard. Dropping it stops the thread.
pub struct Media {
    tx: Sender<Command>,
    players: Arc<Mutex<Players>>,
    thread: Option<JoinHandle<()>>,
}

impl Media {
    /// `changed` runs on the media thread each time the answer changes.
    pub fn start(backend: Box<dyn Backend>, changed: Box<dyn Fn() + Send>) -> std::io::Result<Media> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let players = Arc::new(Mutex::new(Players::default()));
        let worker = Worker { backend, rx, players: players.clone(), changed, watching: false, asked: None };
        let thread = std::thread::Builder::new().name("media".into()).spawn(move || worker.run())?;
        Ok(Media { tx, players, thread: Some(thread) })
    }

    /// Asks once a second while `on` (something shows the players), not at all otherwise.
    pub fn watch(&self, on: bool) {
        let _ = self.tx.send(Command::Watch(on));
    }

    /// Asks once now, unless an answer under a second old is already there.
    pub fn refresh(&self) {
        let _ = self.tx.send(Command::Refresh);
    }

    /// Tells the player `chosen`, or the one that plays now when nothing is chosen or it has gone.
    pub fn control(&self, chosen: &str, what: Control) {
        let _ = self.tx.send(Command::Control(chosen.to_owned(), what));
    }

    pub fn players(&self) -> MutexGuard<'_, Players> {
        self.players.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let (tx, _) = crossbeam_channel::bounded(0);
        // dropping the only sender ends the thread's wait
        drop(std::mem::replace(&mut self.tx, tx));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    backend: Box<dyn Backend>,
    rx: Receiver<Command>,
    players: Arc<Mutex<Players>>,
    changed: Box<dyn Fn() + Send>,
    watching: bool,
    asked: Option<Instant>,
}

impl Worker {
    fn run(mut self) {
        let mut due: Option<Instant> = None;
        loop {
            let command = match due {
                Some(at) => match self.rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match self.rx.recv() {
                    Ok(command) => Some(command),
                    Err(_) => break,
                },
            };
            match command {
                Some(Command::Watch(on)) => {
                    self.watching = on;
                    due = if on {
                        Some(Instant::now())
                    } else {
                        self.backend.rest();
                        None
                    };
                }
                Some(Command::Refresh) => {
                    if self.asked.is_none_or(|at| at.elapsed() >= POLL) {
                        due = Some(Instant::now());
                    }
                }
                Some(Command::Control(id, what)) => {
                    // nothing asks while no player is shown, so what was last heard may be long out of date
                    self.ask();
                    let id = current(&self.players().list, &id).map(|p| p.id.clone()).unwrap_or_default();
                    self.backend.control(&id, what);
                    due = Some(Instant::now() + AFTER_CONTROL);
                }
                None => {
                    self.ask();
                    due = self.watching.then(|| Instant::now() + POLL);
                    if !self.watching {
                        self.backend.rest();
                    }
                }
            }
        }
        self.backend.rest();
    }

    fn players(&self) -> MutexGuard<'_, Players> {
        self.players.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ask(&mut self) {
        self.asked = Some(Instant::now());
        let answer = match self.backend.query() {
            Ok(list) => Players { list, error: None },
            Err(e) => Players { list: Vec::new(), error: Some(e) },
        };
        let mut players = self.players();
        let new = players.list != answer.list || players.error != answer.error;
        *players = answer;
        drop(players);
        if new {
            (self.changed)();
        }
    }
}

/// A system with no media players to ask.
pub struct NoBackend;

impl Backend for NoBackend {
    fn query(&mut self) -> Result<Vec<Player>, String> {
        Ok(Vec::new())
    }

    fn control(&mut self, _id: &str, _what: Control) {}
}

/// This computer's players: MPRIS on Linux, the media sessions on Windows.
pub fn system_backend() -> Box<dyn Backend> {
    #[cfg(target_os = "linux")]
    return Box::new(crate::mpris::Mpris::default());
    #[cfg(windows)]
    return Box::new(crate::sessions::Sessions::default());
    #[cfg(not(any(target_os = "linux", windows)))]
    return Box::new(NoBackend);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: &str, status: &str) -> Player {
        Player { id: id.into(), name: id.into(), status: status.into(), ..Player::default() }
    }

    #[test]
    fn the_clock_like_python() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(65_000_000), "1:05");
        assert_eq!(clock(3_723_000_000), "1:02:03");
        assert_eq!(clock(-5), "0:00");
    }

    #[test]
    fn the_current_player_is_chosen_then_playing_then_first() {
        let players = [player("a", "Paused"), player("b", "Playing"), player("c", "Stopped")];
        assert_eq!(current(&players, "").map(|p| p.id.as_str()), Some("b"));
        assert_eq!(current(&players, "c").map(|p| p.id.as_str()), Some("c"));
        assert_eq!(current(&players, "gone").map(|p| p.id.as_str()), Some("b"));
        assert_eq!(current(&players[..1], "").map(|p| p.id.as_str()), Some("a"));
        assert!(current(&[], "").is_none());
        assert_eq!(next_player(&players, "").as_deref(), Some("c"));
        assert_eq!(next_player(&players, "c").as_deref(), Some("a"));
        assert_eq!(next_player(&players[..1], ""), None);
    }

    #[test]
    fn a_cover_is_cut_square_from_the_top_left() {
        let mut picture = image::RgbaImage::new(40, 20);
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            *pixel = image::Rgba([if x < 20 { 255 } else { 0 }, 0, 0, 255]);
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).expect("png in memory");
        let cover = cover_from("k".into(), bytes.get_ref()).expect("a cover");
        assert_eq!(cover.rgba.len(), (COVER_PX * COVER_PX * 4) as usize);
        // the left half of the picture was red and fills the square's left side
        assert_eq!(cover.rgba[0], 255);
        assert!(cover_from("k".into(), b"not a picture").is_none());
    }

    struct Counting(Arc<Mutex<Vec<String>>>);

    impl Backend for Counting {
        fn query(&mut self) -> Result<Vec<Player>, String> {
            self.0.lock().expect("log").push("query".into());
            Ok(vec![player("p", "Playing")])
        }

        fn control(&mut self, id: &str, what: Control) {
            self.0.lock().expect("log").push(format!("{id} {what:?}"));
        }
    }

    #[test]
    fn a_key_reaches_the_player_that_plays_with_nothing_shown() {
        struct Two(Arc<Mutex<Vec<String>>>);
        impl Backend for Two {
            fn query(&mut self) -> Result<Vec<Player>, String> {
                Ok(vec![player("firefox", "Paused"), player("spotify", "Playing")])
            }

            fn control(&mut self, id: &str, _what: Control) {
                self.0.lock().expect("log").push(id.to_owned());
            }
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let media = Media::start(Box::new(Two(log.clone())), Box::new(|| {})).expect("thread");
        media.control("", Control::PlayPause);
        media.control("firefox", Control::PlayPause);
        media.control("a player that has closed", Control::PlayPause);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(*log.lock().expect("log"), ["spotify", "firefox", "spotify"]);
    }

    #[test]
    fn the_thread_asks_only_when_asked_or_watched() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let media = Media::start(Box::new(Counting(log.clone())), Box::new(|| {})).expect("thread");
        std::thread::sleep(Duration::from_millis(150));
        assert!(log.lock().expect("log").is_empty(), "nobody watches, so nobody asks");
        media.refresh();
        media.refresh();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(log.lock().expect("log").len(), 1, "two refreshes within a second ask once");
        assert_eq!(media.players().list.len(), 1);
        media.control("p", Control::Next);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(log.lock().expect("log")[1..], ["query", "p Next", "query"]);
        media.watch(true);
        std::thread::sleep(Duration::from_millis(1300));
        media.watch(false);
        let asked = log.lock().expect("log").len();
        assert!(asked >= 4, "watching asks at once and each second: {asked}");
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(log.lock().expect("log").len(), asked, "no more questions after watching stops");
    }
}
