//! Screenshots: an area, a window or a whole screen. The screens freeze, the area is chosen on them and drawn on where
//! it is, and then it is copied, saved, pinned or read. Everything that takes time runs on threads.

mod film;
mod job;
mod page;
mod pick;
mod pin;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, Rect, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::settings::Settings;
use lum_platform::desktop::{self, Window};
use lum_platform::dialogs;
use lum_screen::doodle::Settings as Pen;
use lum_screen::{Frame, shot};

use crate::overlay::PageFrame;
use crate::themes::pictures::Pictures;
use crate::tools::edit::cursor_screen_rect;
use crate::tools::frozen::{self, FrozenScreens, Grabbed};
use crate::tools::hint_bar;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

use job::{Name, To};
use pick::{Chosen, Do, Picking, Work};
use pin::{Asked, Pin};

const TITLE: &str = "Screenshot";
/// The card that counts down to a delayed one.
const CARD: &str = "screenshot";

/// What a screenshot starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Choose it on the frozen screens.
    Area,
    /// The window that has the keyboard.
    Window,
    /// The screen with the mouse.
    Screen,
    /// The same area as the last time.
    Last,
}

/// What happens to a picture that is done.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    Copy,
    Save,
    SaveAs(PathBuf),
    CopyAndSave,
}

/// The windows on the screen and how round they are.
type Windows = (Vec<Window>, f32);

enum Cmd {
    Take(Way),
    Grabbed(Result<(Grabbed, Windows), String>, Way, Instant),
    /// The picture of a part that is blurred or pixelated.
    Hidden(u64, egui::ColorImage),
    /// A picture to pin, where it was on the desktop.
    Pinned(Arc<Frame>, Option<Rect>),
    /// One of the kept or pinned ones.
    Again(Arc<Frame>, Then),
    /// The area cut out for another tool ("textgrab", "qr").
    For(&'static str, Frame),
    Kept(Vec<PathBuf>),
    Say(String),
    ClosePins,
    /// Starts a film of this, or stops the one that is being made.
    Film(Way),
    StopFilm,
    Filmed(Result<lum_platform::record::Done, String>),
}

#[derive(Debug, Clone, PartialEq)]
struct Options {
    after: String,
    folder: PathBuf,
    name: String,
    delay: u64,
    pointer: bool,
    windows: bool,
    corners: bool,
    dim: f32,
    loupe: bool,
    keep: usize,
}

impl Options {
    fn read(s: &Settings) -> Options {
        let text = |key: &str, default: &str| {
            s.get_str(key).map(str::trim).filter(|t| !t.is_empty()).unwrap_or(default).to_owned()
        };
        let folder = text("screenshot.folder", "~/Pictures/Screenshots");
        Options {
            after: text("screenshot.after", "edit"),
            folder: lum_platform::runner::expand(&folder).into(),
            name: text("screenshot.name", "Screenshot %Y-%m-%d %H-%M-%S"),
            delay: s.get_i64("screenshot.delay_s").unwrap_or(0).clamp(0, 60) as u64,
            pointer: s.get_bool("screenshot.include_cursor", false),
            windows: s.get_bool("screenshot.window_snap", true),
            corners: s.get_bool("screenshot.window_corners", true),
            dim: s.get_f64("screenshot.dim").unwrap_or(0.45).clamp(0.0, 0.9) as f32,
            loupe: s.get_bool("screenshot.loupe", true),
            keep: s.get_i64("screenshot.keep_history").unwrap_or(20).clamp(0, 200) as usize,
        }
    }
}

pub struct ScreenshotModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    settings: Options,
    /// `ui.tools_hide_overlay`.
    clears_screen: bool,
    grabbing: bool,
    /// A delayed one: when, and which.
    waiting: Option<(Instant, Way)>,
    picking: Option<Picking>,
    /// The area of the last time: its monitor, and where on it.
    last: Option<(String, Chosen)>,
    /// The area that is being chosen is for a film.
    to_film: bool,
    films: film::Options,
    film: Option<film::Recording>,
    filmed: u64,
    pins: Vec<Pin>,
    pinned: u64,
    kept: Vec<PathBuf>,
    pictures: Pictures,
}

impl std::fmt::Debug for ScreenshotModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenshotModule").field("running", &self.running).finish_non_exhaustive()
    }
}

fn on_thread(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.to_owned()).spawn(work) {
        tracing::warn!("could not start the {name} thread: {e}");
    }
}

impl ScreenshotModule {
    pub fn new(services: &Services) -> ScreenshotModule {
        ScreenshotModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            settings: Options {
                after: "edit".into(),
                folder: PathBuf::new(),
                name: String::new(),
                delay: 0,
                pointer: false,
                windows: true,
                corners: true,
                dim: 0.45,
                loupe: true,
                keep: 20,
            },
            clears_screen: true,
            grabbing: false,
            waiting: None,
            picking: None,
            last: None,
            to_film: false,
            films: film::Options::default(),
            film: None,
            filmed: 0,
            pins: Vec::new(),
            pinned: 0,
            kept: Vec::new(),
            pictures: Pictures::with_largest(420),
        }
    }

    pub fn is_picking(&self) -> bool {
        self.picking.is_some()
    }

    /// The chosen area on its screen, in layout pixels.
    pub fn chosen(&self) -> Option<(usize, lum_screen::IRect)> {
        self.picking.as_ref()?.work.chosen.map(|c| (c.screen, c.area))
    }

    pub fn pins(&self) -> Vec<Rect> {
        self.pins.iter().map(Pin::rect).collect()
    }

    pub fn kept(&self) -> &[PathBuf] {
        &self.kept
    }

    fn history(&self) -> PathBuf {
        self.services.data_file("screenshots")
    }

    fn say(&self, text: impl Into<String>, ms: u32) {
        self.services.send(Request::Notify { title: TITLE.into(), text: text.into(), ms });
    }

    fn take(&mut self, ctx: &Context, way: Way) {
        // the same hotkey again puts it away
        if self.picking.take().is_some() || self.grabbing {
            return;
        }
        if self.waiting.take().is_some() {
            self.services.send(Request::WorkDone(CARD));
            return;
        }
        if way == Way::Last && self.last.is_none() {
            self.say("Take one first: this takes the same area again.", 3500);
            return;
        }
        if self.settings.delay == 0 {
            self.grab(ctx, way);
            return;
        }
        let wait = self.settings.delay;
        self.waiting = Some((Instant::now() + Duration::from_secs(wait), way));
        // gone a moment before, so that it is not in the picture itself
        self.services.send(Request::Working {
            key: CARD,
            title: TITLE.into(),
            text: format!("In {wait} seconds. The same key again stops it."),
            ms: (wait * 1000).saturating_sub(700) as u32,
        });
    }

    /// The same key stops it again. An area is chosen on the frozen screens, as for a picture.
    fn film(&mut self, ctx: &Context, way: Way) {
        if let Some(film) = &self.film {
            film.stop();
            return;
        }
        if !cfg!(target_os = "linux") {
            self.say("Films of the screen can only be made on Linux.", 4000);
            return;
        }
        if !self.can_film() {
            let text = lum_platform::record::MISSING.into();
            self.services.send(Request::Toast { title: TITLE.into(), text, ms: 9000 });
            return;
        }
        if self.picking.take().is_some() || self.grabbing {
            return;
        }
        self.to_film = true;
        self.grab(ctx, way);
    }

    /// Films what is chosen, once the frozen screens are gone.
    fn start_film(&mut self, work: &mut Work) {
        self.to_film = false;
        self.remember(work);
        let (Some(chosen), Some(at)) = (work.chosen, work.on_desktop()) else { return };
        let shots = work.shots();
        let Some(shot) = shots.get(chosen.screen) else { return };
        if !self.can_film() {
            let text = lum_platform::record::MISSING.into();
            self.services.send(Request::Toast { title: TITLE.into(), text, ms: 9000 });
            return;
        }
        let film = self.films.film(&shot.screen, Some(at));
        let screens: Vec<_> = shots.iter().map(|s| s.screen.clone()).collect();
        let inbox = self.inbox.clone();
        self.filmed += 1;
        let over = move |done| inbox.push(Cmd::Filmed(done));
        match film::Recording::start(film, &self.films, &screens, self.filmed, over) {
            Ok(film) => self.film = Some(film),
            Err(e) => self.say(format!("Could not start recording: {e}"), 5000),
        }
        self.services.send(Request::StatusChanged);
    }

    fn film_over(&mut self, done: Result<lum_platform::record::Done, String>) {
        self.film = None;
        self.services.send(Request::StatusChanged);
        match done {
            Ok(done) => {
                let saved = format!("Saved as {}", lum_core::paths::display(&done.path));
                let text = done.note.map_or(saved.clone(), |note| format!("{saved}\n{note}"));
                self.services.send(Request::Notify { title: "Recording".into(), text, ms: 5000 });
            }
            Err(text) => {
                self.services.send(Request::Toast { title: "Recording failed".into(), text, ms: 9000 });
            }
        }
    }

    fn can_film(&self) -> bool {
        self.films.stand_in.is_some() || lum_platform::record::available()
    }

    /// Something that takes wf-recorder's words, for tests.
    pub fn film_with(&mut self, exe: PathBuf) {
        self.films.stand_in = Some(exe);
    }

    pub fn is_filming(&self) -> bool {
        self.film.is_some()
    }

    fn grab(&mut self, ctx: &Context, way: Way) {
        self.grabbing = true;
        let (inbox, asked) = (self.inbox.clone(), Instant::now());
        let clear = self.clears_screen.then_some(&self.services);
        frozen::grab_with(ctx, clear, self.settings.pointer, move |got| {
            // still on the grab's own thread: the windows are a question to the desktop
            inbox.push(Cmd::Grabbed(got.map(|got| (got, desktop::windows())), way, asked));
        });
    }

    fn grabbed(&mut self, cx: &UiCx<'_>, got: Grabbed, windows: Windows, way: Way, asked: Instant) {
        if let Some(text) = got.complaint() {
            self.say(text, 5000);
        }
        let ctx = cx.ctx;
        let section =
            cx.settings.section("doodle").cloned().map(serde_json::Value::Object).unwrap_or_default();
        let pen = Pen { passive_opacity: 0.0, pixel_brush: false, ..Pen::from_section(&section) };
        let on = |key: &str| cx.settings.get_bool(key, true);
        let set = pick::Set {
            dim: self.settings.dim,
            loupe: self.settings.loupe,
            windows: self.settings.windows,
            corners: self.settings.corners,
            reads: on("textgrab.enabled"),
            codes: on("qr.enabled"),
            colours: on("colorpicker.enabled"),
            films: cfg!(target_os = "linux"),
        };
        let mut work = Work::new(got.shots.clone(), windows.0, windows.1, pen, set);
        let mouse = got.cursor.map(|(x, y)| pos2(x as f32, y as f32));
        let here = mouse.and_then(|at| got.shots.iter().position(|s| s.screen.rect.contains(at)));
        let chosen = match way {
            Way::Area => None,
            Way::Screen => work.whole(here.unwrap_or(0)),
            // with no window in use it is the whole screen
            Way::Window => work.active_window().or_else(|| work.whole(here.unwrap_or(0))),
            Way::Last => match self.last_on(&got) {
                Some(last) => Some(last),
                None => {
                    self.say("The screen the last one was taken on is not there.", 3500);
                    return;
                }
            },
        };
        work.choose(chosen);
        if self.to_film && chosen.is_some() {
            self.start_film(&mut work);
            return;
        }
        if chosen.is_some() && self.settings.after != "edit" {
            self.finish_with(&mut work, None);
            return;
        }
        let screens = FrozenScreens::new(ctx, frozen::SCREENSHOT, &got, asked);
        self.picking = Some(Picking { screens, work });
    }

    fn last_on(&self, got: &Grabbed) -> Option<Chosen> {
        let (name, chosen) = self.last.as_ref()?;
        let screen = got.shots.iter().position(|s| s.screen.name == *name)?;
        Some(Chosen { screen, ..*chosen })
    }

    /// Takes the picture away with `then`, or what the settings say comes after choosing.
    fn finish_with(&mut self, work: &mut Work, then: Option<Then>) {
        self.remember(work);
        let Some(parts) = work.parts() else { return };
        let then = then.unwrap_or(if self.settings.after == "copy_and_save" {
            Then::CopyAndSave
        } else {
            Then::Copy
        });
        let to = self.to(&then, true);
        self.put_away(move || parts.build(), to);
    }

    fn remember(&mut self, work: &Work) {
        let Some(chosen) = work.chosen else { return };
        let Some(name) = work.screen_name() else { return };
        self.last = Some((name, chosen));
    }

    fn to(&self, then: &Then, new: bool) -> To {
        let pattern = || Name::Pattern(self.settings.folder.clone(), self.settings.name.clone());
        To {
            clipboard: matches!(then, Then::Copy | Then::CopyAndSave),
            file: match then {
                Then::Copy => None,
                Then::Save | Then::CopyAndSave => Some(pattern()),
                Then::SaveAs(path) => Some(Name::Exact(path.clone())),
            },
            history: (new && self.settings.keep > 0).then(|| (self.history(), self.settings.keep)),
        }
    }

    fn put_away(&self, make: impl FnOnce() -> Frame + Send + 'static, to: To) {
        let (inbox, services) = (self.inbox.clone(), self.services.clone());
        on_thread("screenshot", move || {
            let picture = make();
            let (text, fine) = job::put_away(&picture, &to);
            // what went wrong is said whatever Show notifications says
            services.send(if fine {
                Request::Notify { title: TITLE.into(), text, ms: 2500 }
            } else {
                Request::Toast { title: TITLE.into(), text, ms: 7000 }
            });
            if let Some((folder, _)) = &to.history {
                inbox.push(Cmd::Kept(job::kept(folder)));
            }
        });
    }

    fn save_as(&mut self, work: &mut Work) {
        self.remember(work);
        let Some(parts) = work.parts() else { return };
        let ask = dialogs::Request::new("Save the screenshot")
            .folder(Some(self.settings.folder.clone()))
            .file_name(&format!(
                "{}.png",
                shot::file_name(&self.settings.name, jiff::ZonedDateTime::now().datetime())
            ))
            .filter("PNG pictures", &["png"]);
        let (inbox, keep) = (self.inbox.clone(), self.settings.folder.clone());
        on_thread("screenshot", move || {
            // the dialog starts in it
            let _ = std::fs::create_dir_all(&keep);
            let picture = Arc::new(parts.build());
            dialogs::save_file(ask, move |path| {
                if let Some(path) = path {
                    inbox.push(Cmd::Again(picture, Then::SaveAs(path)));
                }
            });
        });
    }

    fn take_commands(&mut self, cx: &UiCx<'_>) {
        let ctx = cx.ctx;
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Take(way) => {
                    self.to_film = false;
                    self.take(ctx, way);
                }
                Cmd::Film(way) => self.film(ctx, way),
                Cmd::StopFilm => {
                    if let Some(film) = &self.film {
                        film.stop();
                    }
                }
                Cmd::Filmed(done) => self.film_over(done),
                Cmd::Grabbed(got, way, asked) => {
                    self.grabbing = false;
                    match got {
                        Ok((got, windows)) => self.grabbed(cx, got, windows, way, asked),
                        Err(e) => self.say(format!("Could not grab the screen: {e}"), 4000),
                    }
                }
                Cmd::Hidden(id, image) => {
                    if let Some(p) = &mut self.picking {
                        p.work.covered(ctx, id, image);
                    }
                }
                Cmd::Pinned(frame, at) => {
                    self.pinned += 1;
                    let at = at.unwrap_or_else(|| middle(&frame));
                    self.pins.push(Pin::new(self.pinned, frame, at));
                }
                Cmd::Again(frame, then) => {
                    let to = self.to(&then, matches!(then, Then::SaveAs(_)));
                    self.put_away(move || Arc::unwrap_or_clone(frame), to);
                }
                Cmd::For(tool, frame) => crate::tools::hand_over(ctx, tool, frame),
                Cmd::Kept(list) => {
                    let paths: Vec<_> = list.iter().map(|p| p.to_string_lossy()).collect();
                    self.pictures.keep(&paths.iter().map(AsRef::as_ref).collect::<Vec<_>>());
                    self.kept = list;
                }
                Cmd::Say(text) => self.say(text, 4000),
                Cmd::ClosePins => self.pins.iter_mut().for_each(Pin::close),
            }
        }
    }

    fn draw_screens(&mut self, ctx: &Context) {
        let Some(picking) = self.picking.as_mut() else { return };
        let mut asked = Vec::new();
        let Picking { screens, work } = picking;
        screens.show(ctx, |ui, cx, _| work.screen(ui, cx, &mut asked));
        for (id, screen, hidden) in std::mem::take(&mut work.wanted) {
            let (shots, inbox) = (work.shots(), self.inbox.clone());
            on_thread("screenshot-hide", move || {
                let Some(shot) = shots.get(screen) else { return };
                let part = hidden.picture(&shot.frame);
                let size = [part.width as usize, part.height as usize];
                inbox.push(Cmd::Hidden(id, egui::ColorImage::from_rgba_unmultiplied(size, &part.rgba)));
            });
        }
        for what in asked {
            self.asked(what);
        }
    }

    fn asked(&mut self, what: Do) {
        match what {
            Do::Chosen if self.settings.after == "edit" && !self.to_film => return,
            Do::Again => {
                let last = self.last.clone();
                if let (Some(p), Some((name, chosen))) = (&mut self.picking, last)
                    && let Some(screen) = p.screens.shots().iter().position(|s| s.screen.name == name)
                {
                    p.work.choose(Some(Chosen { screen, ..chosen }));
                }
                return;
            }
            // the picker takes the frozen screens over, which closes ours
            Do::Colour => {
                self.services.send(Request::RunAction("colorpicker:pick".into()));
                return;
            }
            _ => {}
        }
        // everything else ends it
        let Some(Picking { mut work, .. }) = self.picking.take() else { return };
        match what {
            Do::Chosen if self.to_film => self.start_film(&mut work),
            Do::Chosen => self.finish_with(&mut work, None),
            Do::Film => self.start_film(&mut work),
            Do::Copy => self.finish_with(&mut work, Some(Then::Copy)),
            Do::Save => self.finish_with(&mut work, Some(Then::Save)),
            Do::SaveAs => self.save_as(&mut work),
            Do::Pin => {
                self.remember(&work);
                let (at, inbox) = (work.on_desktop(), self.inbox.clone());
                let to = To { clipboard: false, file: None, ..self.to(&Then::Copy, true) };
                if let Some(parts) = work.parts() {
                    on_thread("screenshot", move || {
                        let picture = Arc::new(parts.build());
                        inbox.push(Cmd::Pinned(picture.clone(), at));
                        job::put_away(&picture, &to);
                        if let Some((folder, _)) = &to.history {
                            inbox.push(Cmd::Kept(job::kept(folder)));
                        }
                    });
                }
            }
            Do::Read | Do::Codes => {
                let (tool, inbox) = (if what == Do::Read { "textgrab" } else { "qr" }, self.inbox.clone());
                if let Some(parts) = work.parts() {
                    on_thread("screenshot", move || inbox.push(Cmd::For(tool, parts.build())));
                }
            }
            Do::CopyColour(c) => {
                crate::tools::clip::copy(c.hex());
                self.say(format!("{} copied", c.hex()), 2000);
            }
            Do::Close | Do::Again | Do::Colour => {}
        }
    }

    fn draw_pins(&mut self, ctx: &Context) {
        let mut all = false;
        let mut again = Vec::new();
        for pin in &mut self.pins {
            match pin.show(ctx) {
                Some(Asked::Copy) => again.push((pin.frame.clone(), Then::Copy)),
                Some(Asked::Save) => again.push((pin.frame.clone(), Then::Save)),
                Some(Asked::Close) => pin.close(),
                Some(Asked::CloseAll) => all = true,
                None => {}
            }
        }
        for (frame, then) in again {
            self.inbox.push(Cmd::Again(frame, then));
        }
        if all {
            self.pins.iter_mut().for_each(Pin::close);
        }
        self.pins.retain(Pin::is_open);
    }
}

/// Where a kept picture is pinned: in the middle of the screen with the mouse, not bigger than most of it.
fn middle(frame: &Frame) -> Rect {
    let screen = cursor_screen_rect().unwrap_or(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0)));
    let size = vec2(frame.width as f32, frame.height as f32);
    let most = screen.size() * 0.8;
    let k = (most.x / size.x.max(1.0)).min(most.y / size.y.max(1.0)).min(1.0);
    Rect::from_center_size(screen.center(), size * k).round()
}

impl Module for ScreenshotModule {
    fn key(&self) -> &'static str {
        "screenshot"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.settings = Options::read(cx.settings);
        self.films = film::Options::read(cx.settings);
        self.running = true;
        let (folder, keep, inbox) = (self.history(), self.settings.keep, self.inbox.clone());
        on_thread("screenshots", move || {
            job::prune(&folder, keep);
            let kept = job::kept(&folder);
            if !kept.is_empty() {
                inbox.push(Cmd::Kept(kept));
            }
        });
        if self.settings.keep == 0 {
            self.kept.clear();
        }
        Ok(())
    }

    /// Pins stay where they are.
    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.start(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.picking = None;
        self.waiting = None;
        if let Some(film) = self.film.take() {
            film.finish();
        }
        self.pins.clear();
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("area", "Screenshot of an area", || Cmd::Take(Way::Area)),
            self.inbox.action("window", "Screenshot of the window in use", || Cmd::Take(Way::Window)),
            self.inbox.action("screen", "Screenshot of the screen", || Cmd::Take(Way::Screen)),
            self.inbox.action("last", "Screenshot of the same area again", || Cmd::Take(Way::Last)),
            self.inbox.action("record", "Record an area of the screen, or stop", || Cmd::Film(Way::Area)),
            self.inbox
                .action("record_window", "Record the window in use, or stop", || Cmd::Film(Way::Window)),
            self.inbox.action("record_screen", "Record the screen, or stop", || Cmd::Film(Way::Screen)),
            self.inbox.action("close_pins", "Close the pinned screenshots", || Cmd::ClosePins),
        ]
    }
}

impl UiModule for ScreenshotModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "area_hotkey", id: "area", label: "screenshot of an area" },
            Bind { setting: "window_hotkey", id: "window", label: "screenshot of the window in use" },
            Bind { setting: "screen_hotkey", id: "screen", label: "screenshot of the screen" },
            Bind { setting: "last_hotkey", id: "last", label: "screenshot of the same area again" },
            Bind { setting: "record_hotkey", id: "record", label: "record an area, or stop" },
            Bind {
                setting: "record_screen_hotkey",
                id: "record_screen",
                label: "record the screen, or stop",
            },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        let way = match id {
            "area" => Way::Area,
            "window" => Way::Window,
            "screen" => Way::Screen,
            "last" => Way::Last,
            "record" => return self.inbox.push(Cmd::Film(Way::Area)),
            "record_screen" => return self.inbox.push(Cmd::Film(Way::Screen)),
            "stop_film" => return self.inbox.push(Cmd::StopFilm),
            _ => return,
        };
        self.inbox.push(Cmd::Take(way));
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        let ctx = cx.ctx.clone();
        self.clears_screen = cx.settings.get_bool("ui.tools_hide_overlay", true);
        hint_bar::read(&ctx, cx.settings);
        self.take_commands(cx);
        if let Some((at, way)) = self.waiting {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.waiting = None;
                self.grab(&ctx, way);
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if self.picking.as_ref().is_some_and(|p| p.screens.superseded(&ctx)) {
            self.picking = None;
        }
        self.draw_screens(&ctx);
        self.draw_pins(&ctx);
        if self.film.as_ref().is_some_and(|f| f.show(&ctx)) {
            self.inbox.push(Cmd::StopFilm);
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        if self.film.is_none() { Vec::new() } else { vec![("record".into(), "Stop recording".into())] }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("screenshots")
    }

    fn page(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.draw_page(ui, rect, cx)
    }
}
