//! Wallpapers: a page to look through folders of pictures, GIFs and videos, set one, keep favourites, change it every so
//! often, and make a theme from one. What puts it on the desktop is the app's (`lum_desktop::wallpaper`).

mod files;
mod page;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::Rect;
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::settings::Settings;
use lum_core::store::{self, Writer};
use lum_platform::power;
use serde_json::{Value, json};

use crate::module::Reply;
use crate::overlay::PageFrame;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

use files::{Thumbs, Wall};

const TITLE: &str = "Wallpapers";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Next,
    Previous,
    Random,
}

enum Cmd {
    Step(Step),
    /// What is in the folders of these options.
    Listed(Vec<Wall>, Options),
    /// It is not there any more; a step goes on to another one.
    Gone(PathBuf, Option<Step>),
    Folder(Option<PathBuf>),
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Options {
    folders: Vec<PathBuf>,
    deep: bool,
    slideshow: bool,
    minutes: f64,
    shuffle: bool,
    favourites_only: bool,
}

impl Options {
    fn read(s: &Settings) -> Options {
        let typed = s.get_str("wallpapers.folders").unwrap_or("~/Pictures/Wallpapers").to_owned();
        Options {
            folders: folders_of(&typed),
            deep: s.get_bool("wallpapers.subfolders", true),
            slideshow: s.get_bool("wallpapers.slideshow", false),
            minutes: s.get_f64("wallpapers.minutes").unwrap_or(30.0).clamp(1.0, 24.0 * 60.0),
            shuffle: s.get_str("wallpapers.order") != Some("name"),
            favourites_only: s.get_bool("wallpapers.slideshow_favourites", false),
        }
    }
}

/// The folders as they are typed: with a `;` between them.
fn folders_of(typed: &str) -> Vec<PathBuf> {
    let each = typed.split(';').map(str::trim).filter(|t| !t.is_empty());
    each.map(|t| PathBuf::from(lum_platform::runner::expand(t))).collect()
}

pub struct WallpapersModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    options: Options,
    walls: Vec<Wall>,
    listed: bool,
    listing: bool,
    favourites: Vec<PathBuf>,
    /// The one set last, here or by the slideshow.
    current: Option<PathBuf>,
    /// The ones before it, for Previous.
    before: Vec<PathBuf>,
    /// A step asked for before the folders were read.
    waiting: Option<Step>,
    /// When the slideshow goes on, by a clock that also counts sleep.
    due: Option<Instant>,
    writer: Option<Writer>,
    thumbs: Option<Thumbs>,
    /// Whether one monitor can have its own, once the app has said so.
    per_monitor: Option<bool>,
    asked_monitor: Option<std::sync::mpsc::Receiver<bool>>,
    view: page::View,
}

impl std::fmt::Debug for WallpapersModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WallpapersModule").field("walls", &self.walls.len()).finish_non_exhaustive()
    }
}

fn paths(v: &Value) -> Vec<PathBuf> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect()
}

/// The one `step` leads to from `current`: in the order of the list, or any but the current one.
fn pick<'a>(from: &[&'a Wall], current: Option<&Path>, step: Step) -> Option<&'a Wall> {
    if from.is_empty() {
        return None;
    }
    let at = from.iter().position(|w| Some(w.path.as_path()) == current);
    let n = from.len();
    let to = match (step, at) {
        (Step::Random, at) => {
            let others: Vec<usize> = (0..n).filter(|i| Some(*i) != at).collect();
            if others.is_empty() { 0 } else { others[fastrand::usize(..others.len())] }
        }
        (Step::Next, Some(i)) => (i + 1) % n,
        (Step::Previous, Some(i)) => (i + n - 1) % n,
        (_, None) => 0,
    };
    Some(from[to])
}

impl WallpapersModule {
    pub fn new(services: &Services) -> WallpapersModule {
        WallpapersModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            options: Options::default(),
            walls: Vec::new(),
            listed: false,
            listing: false,
            favourites: Vec::new(),
            current: None,
            before: Vec::new(),
            waiting: None,
            due: None,
            writer: None,
            thumbs: None,
            per_monitor: None,
            asked_monitor: None,
            view: page::View::default(),
        }
    }

    /// How many were found, for tests.
    pub fn found(&self) -> usize {
        self.walls.len()
    }

    /// How many small pictures are there, and how many files could not be read, for tests.
    pub fn pictures(&self) -> (usize, usize) {
        self.thumbs.as_ref().map_or((0, 0), Thumbs::counts)
    }

    fn file(&self) -> PathBuf {
        self.services.data_file("wallpapers.json")
    }

    fn save(&self) {
        let all = |list: &[PathBuf]| -> Vec<String> {
            list.iter().map(|p| p.to_string_lossy().into_owned()).collect()
        };
        let current = self.current.as_ref().map(|p| p.to_string_lossy().into_owned());
        let doc = json!({"favourites": all(&self.favourites), "current": current});
        if let Some(writer) = &self.writer {
            writer.save(&self.file(), pyjson::to_string(&doc, Style::indented(2)));
        }
    }

    fn say(&self, text: impl Into<String>) {
        self.services.send(Request::Notify { title: TITLE.into(), text: text.into(), ms: 3500 });
    }

    fn list(&mut self) {
        if std::mem::replace(&mut self.listing, true) {
            return;
        }
        let (inbox, options) = (self.inbox.clone(), self.options.clone());
        let cache = self.cache();
        let work = move || {
            let walls = files::list(&options.folders, options.deep);
            files::tidy(&cache, &walls);
            inbox.push(Cmd::Listed(walls, options));
        };
        if let Err(e) = std::thread::Builder::new().name("wallpapers-list".into()).spawn(work) {
            tracing::warn!("could not look for wallpapers: {e}");
        }
    }

    fn cache(&self) -> PathBuf {
        self.services.data_file("wallpaper-thumbs")
    }

    /// The ones the slideshow and the hotkeys go through.
    fn pool(&self) -> Vec<&Wall> {
        if self.options.favourites_only && !self.favourites.is_empty() {
            return self.walls.iter().filter(|w| self.favourites.contains(&w.path)).collect();
        }
        self.walls.iter().collect()
    }

    fn step(&mut self, step: Step) {
        if !self.listed {
            self.waiting = Some(step);
            self.list();
            return;
        }
        if step == Step::Previous
            && let Some(path) = self.before.pop()
        {
            // not a step forward: it does not go on the list again
            self.current = None;
            return self.set(path, None, Some(Step::Previous));
        }
        let pool = self.pool();
        match pick(&pool, self.current.as_deref(), step).map(|w| w.path.clone()) {
            Some(path) => self.set(path, None, Some(step)),
            None => self.say("There is nothing in your wallpaper folders (Settings, Wallpapers)."),
        }
    }

    /// Puts it on the desktop. A file that is gone is dropped from the list, and `step` goes on to another one.
    fn set(&mut self, path: PathBuf, monitor: Option<String>, step: Option<Step>) {
        if let Some(old) = self.current.replace(path.clone()).filter(|old| *old != path) {
            self.before.push(old);
            let extra = self.before.len().saturating_sub(50);
            self.before.drain(..extra);
        }
        self.wind_up();
        self.save();
        let (services, inbox) = (self.services.clone(), self.inbox.clone());
        let work = move || {
            if path.is_file() {
                services.send(Request::Wallpaper { path: path.to_string_lossy().into_owned(), monitor });
            } else {
                inbox.push(Cmd::Gone(path, step));
            }
        };
        if let Err(e) = std::thread::Builder::new().name("wallpaper-set".into()).spawn(work) {
            tracing::warn!("could not set a wallpaper: {e}");
        }
    }

    /// The slideshow counts from now.
    fn wind_up(&mut self) {
        let wait = Duration::from_secs_f64(self.options.minutes * 60.0);
        self.due = self.options.slideshow.then(|| power::now() + wait);
    }

    fn favourite(&mut self, path: &Path) {
        match self.favourites.iter().position(|f| f == path) {
            Some(i) => {
                self.favourites.remove(i);
            }
            None => self.favourites.push(path.to_path_buf()),
        }
        self.save();
    }

    fn add_folder(&mut self, folder: &Path) {
        let mut all = self.options.folders.clone();
        if all.iter().any(|f| f == folder) {
            return;
        }
        // the usual one goes when there is nothing in it and another is chosen
        if self.walls.is_empty() {
            all.retain(|f| f.is_dir());
        }
        all.push(folder.to_path_buf());
        let text = all.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>().join("; ");
        self.services.send(Request::SaveSetting { key: "wallpapers.folders".into(), value: json!(text) });
    }

    fn take_commands(&mut self) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Step(step) => self.step(step),
                // the folders were changed while these were read
                Cmd::Listed(_, of)
                    if (&of.folders, of.deep) != (&self.options.folders, self.options.deep) => {}
                Cmd::Listed(walls, _) => {
                    self.walls = walls;
                    (self.listed, self.listing) = (true, false);
                    if let Some(step) = self.waiting.take() {
                        self.step(step);
                    }
                }
                Cmd::Gone(path, step) => {
                    // on from where it was in the list, so it leaves the list after that
                    if let Some(step) = step {
                        self.step(step);
                    } else {
                        self.say(format!("{} is not there any more.", path.display()));
                        self.current = self.before.pop();
                    }
                    self.walls.retain(|w| w.path != path);
                    self.before.retain(|p| *p != path);
                }
                Cmd::Folder(Some(folder)) => self.add_folder(&folder),
                Cmd::Folder(None) => {}
            }
        }
    }

    /// Asks the app once whether a single monitor can have its own.
    fn ask_monitors(&mut self) {
        if let Some(rx) = &self.asked_monitor {
            if let Ok(can) = rx.try_recv() {
                self.per_monitor = Some(can);
                self.asked_monitor = None;
            }
        } else if self.per_monitor.is_none() {
            let (reply, rx) = Reply::new();
            self.services.send(Request::WallpaperMonitors(reply));
            self.asked_monitor = Some(rx);
        }
    }
}

/// A theme's colours from a picture: on a thread, since a big one takes a moment to read.
fn theme_from(services: &Services, path: PathBuf, light: bool) {
    let services = services.clone();
    let work = move || {
        let small = if lum_core::wallpaper::is_video(&path) {
            lum_platform::frame::video_frame(&path).and_then(|png| image::load_from_memory(&png).ok())
        } else {
            image::open(&path).ok()
        };
        let main = small.and_then(|image| {
            let image = image.thumbnail(200, 200).to_rgba8();
            let pixels: Vec<[u8; 4]> = image.pixels().map(|p| p.0).collect();
            lum_theme::tones::main_from_picture(&pixels, light)
        });
        let Some(main) = main else {
            let text = format!("Could not read {}.", path.display());
            services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
            return;
        };
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let roles = [("primary", main.accent), ("bg", main.background), ("text", main.text)];
        let roles = roles.into_iter().map(|(k, v)| (k.to_owned(), json!(v))).collect();
        let wallpaper = path.to_string_lossy().into_owned();
        services.send(Request::ThemeFromPicture { name, roles, wallpaper });
    };
    if let Err(e) = std::thread::Builder::new().name("wallpaper-theme".into()).spawn(work) {
        tracing::warn!("could not make a theme from a picture: {e}");
    }
}

impl Module for WallpapersModule {
    fn key(&self) -> &'static str {
        "wallpapers"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.writer.get_or_insert_with(|| Writer::new("wallpapers-save"));
        if !self.running {
            let saved = store::load_json(&self.file()).unwrap_or_default();
            self.favourites = paths(&saved["favourites"]);
            self.current = saved["current"].as_str().map(PathBuf::from);
        }
        let options = Options::read(cx.settings);
        if (&options.folders, options.deep) != (&self.options.folders, self.options.deep) {
            (self.listed, self.listing) = (false, false);
        }
        let shows = |o: &Options| (o.slideshow, o.minutes.to_bits());
        let same = self.running && shows(&options) == shows(&self.options);
        self.options = options;
        if !same {
            self.wind_up();
        }
        self.running = true;
        Ok(())
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        // another program may draw the wallpaper now
        self.per_monitor = None;
        self.start(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if let Some(writer) = self.writer.take() {
            writer.flush();
        }
        self.thumbs = None;
        self.walls.clear();
        (self.listed, self.listing) = (false, false);
        self.due = None;
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("next", "Next wallpaper", || Cmd::Step(Step::Next)),
            self.inbox.action("previous", "Previous wallpaper", || Cmd::Step(Step::Previous)),
            self.inbox.action("random", "Random wallpaper", || Cmd::Step(Step::Random)),
        ]
    }
}

impl UiModule for WallpapersModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "next_hotkey", id: "next", label: "next wallpaper" },
            Bind { setting: "previous_hotkey", id: "previous", label: "previous wallpaper" },
            Bind { setting: "random_hotkey", id: "random", label: "random wallpaper" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        let step = match id {
            "next" => Step::Next,
            "previous" => Step::Previous,
            "random" => Step::Random,
            _ => return,
        };
        self.inbox.push(Cmd::Step(step));
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        self.take_commands();
        if let Some(due) = self.due {
            let left = due.saturating_duration_since(power::now());
            if left.is_zero() {
                self.wind_up();
                self.step(if self.options.shuffle { Step::Random } else { Step::Next });
            } else {
                cx.ctx.request_repaint_after(left);
            }
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("wallpapers")
    }

    fn page(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.take_commands();
        self.draw_page(ui, rect, cx)
    }

    fn reset_page(&mut self) {
        self.view = page::View::default();
        self.thumbs = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_round_and_random_is_another_one() {
        let walls: Vec<Wall> = ["a", "b", "c"]
            .iter()
            .map(|n| Wall { path: PathBuf::from(format!("/{n}.png")), name: (*n).to_owned() })
            .collect();
        let all: Vec<&Wall> = walls.iter().collect();
        let to = |from: &str, step| pick(&all, Some(Path::new(from)), step).map(|w| w.name.clone());
        assert_eq!(to("/c.png", Step::Next).as_deref(), Some("a"));
        assert_eq!(to("/a.png", Step::Previous).as_deref(), Some("c"));
        assert_eq!(to("/gone.png", Step::Next).as_deref(), Some("a"));
        for _ in 0..20 {
            assert_ne!(to("/b.png", Step::Random).as_deref(), Some("b"));
        }
        assert_eq!(
            pick(&all[..1], Some(Path::new("/a.png")), Step::Random).map(|w| w.name.as_str()),
            Some("a")
        );
        assert!(pick(&[], None, Step::Next).is_none());
        assert_eq!(folders_of(" /a ; ;/b/c"), [PathBuf::from("/a"), PathBuf::from("/b/c")]);
    }
}
