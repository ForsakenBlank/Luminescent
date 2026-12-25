//! Media controls: what each player is playing, and play / pause, next and previous on one of them.
//!
//! Linux asks every MPRIS player on the session bus (Spotify, Firefox, mpv, VLC...) directly, so playerctl is no
//! longer needed; Windows asks the media sessions Windows knows about, the ones the volume flyout shows, and falls
//! back to the media keys when a session can not be told. The questions block for a moment, so they run on the
//! "media" thread, which asks once a second while something on screen shows the answer and sleeps otherwise.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

/// How often the players are asked while something shows them, as Python's 1 s timer.
const POLL: Duration = Duration::from_secs(1);
/// After a button press, how long the player gets before it is asked again (300 ms on Linux and 400 ms on
/// Windows in Python, whose Windows control call took longer).
const AFTER_CONTROL: Duration = Duration::from_millis(350);
/// The cover's side in pixels: sharp where it is large, and still a small picture in memory.
pub const COVER_PX: u32 = 360;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    PlayPause,
    Next,
    Previous,
    /// To this place in the track, in microseconds.
    Seek(i64),
    /// The player's own volume, in percent.
    Volume(u8),
    Shuffle(bool),
    Repeat(Repeat),
    /// Brings the player's window to the front.
    Raise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Track,
    /// The playlist or album.
    All,
}

impl Repeat {
    /// The one after it, for a button that goes round.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::Track,
            Repeat::Track => Repeat::Off,
        }
    }
}

/// What a player says it can do. One that says nothing gets its buttons, as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Able {
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
    pub raise: bool,
}

impl Default for Able {
    fn default() -> Able {
        Able { next: true, previous: true, seek: false, raise: false }
    }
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
    pub able: Able,
    /// In percent, for a player that has a volume of its own.
    pub volume: Option<u8>,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
}

impl Player {
    fn plays(&self) -> bool {
        self.status == "Playing"
    }
}

/// Which player the buttons and keys go to, from Settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    /// A player picked by hand stays, whatever starts playing after it.
    pub pinned: bool,
    /// The name (or a part of it) of the player to use when there is a choice.
    pub preferred: String,
}

impl Follow {
    fn prefers(&self, player: &Player) -> bool {
        let wanted = self.preferred.trim().to_lowercase();
        !wanted.is_empty() && player.name.to_lowercase().contains(&wanted)
    }
}

/// What the media thread last heard, and which player is meant.
#[derive(Clone, Debug, Default)]
pub struct Players {
    pub list: Vec<Player>,
    /// Why nothing could be asked (no session bus, no media sessions).
    pub error: Option<String>,
    pub follow: Follow,
    /// The player picked by hand, by id; empty follows whichever plays.
    pub chosen: String,
    /// The one that started playing last, so that play goes back to what pause stopped.
    last: String,
}

impl Players {
    /// The picked player, else the one playing, else the one that played last.
    pub fn current(&self) -> Option<&Player> {
        let find = |wanted: &dyn Fn(&Player) -> bool| self.list.iter().find(|p| wanted(p));
        let preferred = |p: &Player| self.follow.prefers(p);
        find(&|p| p.id == self.chosen)
            .or_else(|| find(&|p| self.follow.pinned && preferred(p)))
            .or_else(|| find(&|p| p.plays() && preferred(p)))
            .or_else(|| find(&|p| p.plays() && p.id == self.last))
            .or_else(|| find(&Player::plays))
            .or_else(|| find(&|p| p.id == self.last))
            .or_else(|| find(&preferred))
            .or(self.list.first())
    }

    /// Takes a new answer. A player that starts playing ends the choice of another one.
    fn hear(&mut self, list: Vec<Player>, error: Option<String>) {
        let played = |id: &str| self.list.iter().any(|p| p.id == id && p.plays());
        let started = list.iter().find(|p| p.plays() && !played(&p.id)).map(|p| p.id.clone());
        // the first answer: which of them started last is not known
        let first_look = self.last.is_empty();
        if let Some(id) = started {
            if !self.follow.pinned && !first_look && id != self.chosen {
                self.chosen.clear();
            }
            self.last = id;
        } else if let Some(p) = list.iter().find(|p| p.plays())
            && !list.iter().any(|p| p.id == self.last && p.plays())
        {
            self.last.clone_from(&p.id);
        }
        self.list = list;
        self.error = error;
    }
}

/// One system's way of reaching its players. Both calls may block for a moment.
pub trait Backend: Send {
    fn query(&mut self) -> Result<Vec<Player>, String>;
    /// Tells the player `id` (or whichever is current when it is gone) to do `what`.
    fn control(&mut self, id: &str, what: Control);
    /// Lets go of connections while nothing is watching.
    fn rest(&mut self) {}
    /// Where covers from the web are kept, when they may be downloaded.
    fn web_covers(&mut self, _folder: Option<PathBuf>) {}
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

/// Cuts a decoded picture to a square cover: the middle of it, since a video's picture is wide.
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
    let (x, y) = ((sw - COVER_PX) / 2, (sh - COVER_PX) / 2);
    let square = image::imageops::crop_imm(&scaled, x, y, COVER_PX, COVER_PX).to_image();
    Some(Cover { key, side: COVER_PX, rgba: Arc::new(square.into_raw()) })
}

enum Command {
    Watch(bool),
    Refresh,
    Control(Control),
    WebCovers(Option<PathBuf>),
}

/// The "media" thread and what it last heard. Dropping it ends the thread, once it has its last answer: a player
/// that hangs must not hold up quitting.
pub struct Media {
    tx: Sender<Command>,
    players: Arc<Mutex<Players>>,
}

impl Media {
    /// `changed` runs on the media thread each time the answer changes.
    pub fn start(backend: Box<dyn Backend>, changed: Box<dyn Fn() + Send>) -> std::io::Result<Media> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let players = Arc::new(Mutex::new(Players::default()));
        let worker = Worker { backend, rx, players: players.clone(), changed, watching: false, asked: None };
        std::thread::Builder::new().name("media".into()).spawn(move || worker.run())?;
        Ok(Media { tx, players })
    }

    /// Asks once a second while `on` (something shows the players), not at all otherwise.
    pub fn watch(&self, on: bool) {
        let _ = self.tx.send(Command::Watch(on));
    }

    /// Asks once now, unless an answer under a second old is already there.
    pub fn refresh(&self) {
        let _ = self.tx.send(Command::Refresh);
    }

    /// Tells the current player ([`Players::current`]).
    pub fn control(&self, what: Control) {
        let _ = self.tx.send(Command::Control(what));
    }

    /// Picks a player by its id; empty goes back to whichever plays.
    pub fn choose(&self, id: &str) {
        id.clone_into(&mut self.players().chosen);
    }

    pub fn follow(&self, follow: Follow) {
        self.players().follow = follow;
    }

    /// Covers that are on the web are downloaded into `folder`; `None` leaves them out.
    pub fn web_covers(&self, folder: Option<PathBuf>) {
        let _ = self.tx.send(Command::WebCovers(folder));
    }

    pub fn players(&self) -> MutexGuard<'_, Players> {
        self.players.lock().unwrap_or_else(|e| e.into_inner())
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
                Some(Command::WebCovers(folder)) => self.backend.web_covers(folder),
                Some(Command::Control(what)) => {
                    // nothing asks while no player is shown, so what was last heard may be long out of date
                    self.ask();
                    let id = self.players().current().map(|p| p.id.clone()).unwrap_or_default();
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
        let (list, error) = match self.backend.query() {
            Ok(list) => (list, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let mut players = self.players();
        let new = players.list != list || players.error != error;
        players.hear(list, error);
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

/// What the player in charge plays now, for something that asks now and then without the panel.
pub struct NowPlaying {
    backend: Box<dyn Backend>,
    players: Players,
}

impl std::fmt::Debug for NowPlaying {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NowPlaying")
    }
}

impl Default for NowPlaying {
    fn default() -> NowPlaying {
        NowPlaying { backend: system_backend(), players: Players::default() }
    }
}

impl NowPlaying {
    /// Asks every player: not on the UI thread.
    pub fn ask(&mut self) -> Option<&Player> {
        let list = self.backend.query().ok()?;
        self.players.hear(list, None);
        self.players.current()
    }

    pub fn control(&mut self, what: Control) -> Result<(), String> {
        let id = self.ask().map(|p| p.id.clone()).ok_or("no player is open")?;
        self.backend.control(&id, what);
        Ok(())
    }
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

    fn current(players: &Players) -> Option<&str> {
        players.current().map(|p| p.id.as_str())
    }

    #[test]
    fn the_current_player_is_chosen_then_playing_then_first() {
        let mut players = Players::default();
        assert_eq!(current(&players), None);
        players.hear(vec![player("a", "Paused"), player("b", "Playing"), player("c", "Stopped")], None);
        assert_eq!(current(&players), Some("b"));
        players.chosen = "c".into();
        assert_eq!(current(&players), Some("c"));
        players.chosen = "gone".into();
        assert_eq!(current(&players), Some("b"));
        let mut one = Players::default();
        one.hear(vec![player("a", "Paused")], None);
        assert_eq!(current(&one), Some("a"));
    }

    #[test]
    fn play_goes_back_to_what_pause_stopped() {
        let mut players = Players::default();
        players.hear(vec![player("firefox", "Paused"), player("spotify", "Playing")], None);
        players.hear(vec![player("firefox", "Paused"), player("spotify", "Paused")], None);
        assert_eq!(current(&players), Some("spotify"));
        players.follow.preferred = "Fire".into();
        assert_eq!(current(&players), Some("spotify"), "what played last comes before the favourite");
        players.hear(vec![player("firefox", "Playing"), player("spotify", "Playing")], None);
        assert_eq!(current(&players), Some("firefox"));
    }

    #[test]
    fn a_choice_lasts_until_another_player_starts() {
        let paused = || vec![player("firefox", "Paused"), player("spotify", "Paused")];
        let mut players = Players::default();
        players.hear(vec![player("firefox", "Paused"), player("spotify", "Playing")], None);
        players.chosen = "firefox".into();
        players.hear(paused(), None);
        players.hear(vec![player("firefox", "Playing"), player("spotify", "Paused")], None);
        assert_eq!(players.chosen, "firefox", "it is the one that started");
        players.hear(paused(), None);
        players.hear(vec![player("firefox", "Paused"), player("spotify", "Playing")], None);
        assert_eq!(current(&players), Some("spotify"));

        players.follow.pinned = true;
        players.chosen = "firefox".into();
        players.hear(paused(), None);
        players.hear(vec![player("firefox", "Paused"), player("spotify", "Playing")], None);
        assert_eq!(current(&players), Some("firefox"), "pinned");
    }

    #[test]
    fn a_cover_is_cut_square_from_the_middle() {
        let mut picture = image::RgbaImage::new(40, 20);
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            *pixel = image::Rgba([if (10..30).contains(&x) { 255 } else { 0 }, 0, 0, 255]);
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).expect("png in memory");
        let cover = cover_from("k".into(), bytes.get_ref()).expect("a cover");
        assert_eq!(cover.rgba.len(), (COVER_PX * COVER_PX * 4) as usize);
        // the middle of the picture was red and fills the square
        let row = (COVER_PX * 4) as usize;
        assert!(cover.rgba[0] > 100 && cover.rgba[row - 4] > 100 && cover.rgba[row / 2] == 255);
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
        for (i, chosen) in ["", "firefox", "a player that has closed"].into_iter().enumerate() {
            media.choose(chosen);
            media.control(Control::PlayPause);
            let start = Instant::now();
            while log.lock().expect("log").len() <= i && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(*log.lock().expect("log"), ["spotify", "firefox", "spotify"]);
    }

    #[test]
    fn a_player_that_hangs_does_not_hold_up_quitting() {
        struct Stuck;
        impl Backend for Stuck {
            fn query(&mut self) -> Result<Vec<Player>, String> {
                std::thread::sleep(Duration::from_secs(20));
                Ok(Vec::new())
            }

            fn control(&mut self, _id: &str, _what: Control) {}
        }
        let media = Media::start(Box::new(Stuck), Box::new(|| {})).expect("thread");
        media.watch(true);
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        drop(media);
        assert!(start.elapsed() < Duration::from_secs(2));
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
        media.control(Control::Next);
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
