//! Screen Doodle: draw on top of everything.
//!
//! The draw key is a hold key (a press and a release bind on Hyprland, the keyboard hook on Windows). A missed
//! release can not leave the overlay swallowing clicks: while the key is held the system is asked every 100 ms
//! whether it still is (`HotkeyManager`), Esc stops drawing, and there is a panic hotkey and a tray action that
//! resets it. The overlays let every click through and never take the keyboard, except that they take the
//! mouse while drawing is on. The rules for Alt as the draw key are in `lum_screen::doodle::hold`.
//!
//! Undo is one history shared by every screen: Alt+F undoes the last stroke wherever it was drawn. The text
//! tool: click where the text goes, let go of the draw key and type; Enter puts it on the drawing, Esc throws
//! it away. The mouse wheel changes the brush size; the pointer is a circle of the real size.

pub(crate) mod overlay;

use std::time::Duration;

use egui::{Context, ViewportBuilder, ViewportId};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_platform::desktop::{self, APP_ID};
use lum_platform::hotkeys;
use lum_screen::IRect;
use lum_screen::doodle::compose::{self, Layer};
use lum_screen::doodle::{Effect, History, Hold, Mark, Settings, Tool};
use lum_theme::colour::Rgb;

use crate::tools::{frozen, hint_bar};
use crate::window::{self, Keyboard, LayerSpec, Screen};
use crate::{Bind, FixedBind, HoldEvent, Inbox, Request, Services, UiCx, UiModule};
use overlay::{Act, Look, Overlay};

/// The doodle's windows are titled per screen with this, so Hyprland's cover rule opens each full size on its
/// own monitor. Not `NO_ACTIVATE`: Hyprland's no-focus rule would also keep the mouse from reaching it.
pub const COVER_PREFIX: &str = "Luminescent doodle";

const TITLE: &str = "Screen Doodle";

/// How long the blackboard key has to stay down to count as held rather than tapped.
const HOLD_SECS: f64 = 0.35;

/// What one screen's canvas asks of the layer-shell host: the mouse and the keys (for the text tool) while you
/// draw or type, and nothing at all otherwise, so a doodle left on screen never blocks a click. It leaves the bars
/// their room; `cover` (`ui.overlay_over_bars`, or the blackboard key held) goes over them and over full-screen
/// apps, which the top layer is under: a blackboard there could not be seen at all over a game.
pub fn layer_spec(screen: &Screen, taking: bool, cover: bool) -> LayerSpec {
    let spec = LayerSpec::spread(screen, cover);
    if taking { spec.keyboard(Keyboard::OnDemand).input(window::Input::Whole) } else { spec }
}

enum Cmd {
    Toggle,
    Clear,
    Undo,
    Redo,
    Spotlight,
    Blackboard,
    Panic,
    Copy,
    Escape,
    /// The window that had the keyboard when drawing started (to give it back).
    Focused(Option<String>),
    Copied(String),
    SaveDrawing,
    /// The colours picked last, read on a thread.
    Recent(Vec<Rgb>),
    /// The blackboard key was let go (`false`: the system could not tell when).
    BlackboardUp(bool),
    /// One of [`TOOL_KEYS`].
    ToolKey(&'static str),
}

/// The keys that pick a tool, fill shapes and change the size while drawing is on, with the ids of their binds. The
/// first ones are for [`Tool::ALL`] in its order. F for Fill would be Alt+F, which is undo.
const TOOL_KEYS: [(&str, &str); 11] = [
    ("1", "tool 1"),
    ("2", "tool 2"),
    ("3", "tool 3"),
    ("4", "tool 4"),
    ("5", "tool 5"),
    ("6", "tool 6"),
    ("7", "tool 7"),
    ("8", "fill"),
    ("9", "tool 9"),
    ("[", "smaller"),
    ("]", "bigger"),
];

/// What a tool key does, for the list of hotkeys.
fn tool_key_label(at: usize) -> &'static str {
    match TOOL_KEYS[at].1 {
        "fill" => "fill shapes on / off",
        "smaller" => "smaller brush",
        "bigger" => "bigger brush",
        _ => tool_of_key(at + 1).map_or("", |t| t.tooltip()),
    }
}

fn tool_of_key(number: usize) -> Option<Tool> {
    Tool::ALL.into_iter().find(|t| t.number() == number)
}

/// How long the keys are explained after drawing or the blackboard went on: it may stay on for an hour.
const HINT_SECS: f64 = 5.0;

pub struct DoodleModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    settings: Settings,
    hold: Hold,
    /// The system would not take the draw key as a hold key: it toggles instead.
    hold_refused: bool,
    /// The draw key is down, as the hotkeys last said.
    held: bool,
    overlays: Vec<Overlay>,
    history: History,
    tool: Tool,
    fill: bool,
    show_bg: bool,
    /// When the solo delay runs out (seconds on the app's clock).
    solo_at: Option<f64>,
    /// When the brush size changed by the wheel is saved (quietly, a second later).
    size_save_at: Option<f64>,
    masked: bool,
    prev_focus: Option<String>,
    /// Hold key events, taken at the top of the next frame (they need the context).
    pending_hold: Vec<HoldEvent>,
    /// `ui.overlay_over_bars`: the canvas covers the bars like the overlay does.
    over_bars: bool,
    /// `doodle.bg_hold_covers`: holding the blackboard key blacks out everything until it is let go.
    bg_hold_covers: bool,
    /// When the blackboard key went down, while it may still be held.
    bg_down_at: Option<f64>,
    /// The blackboard key is held: the canvas covers everything.
    bg_held: bool,
    /// Everything but a circle around the mouse is dimmed while drawing is on.
    spotlight: bool,
    /// The screen the mouse was on last: the tools are there.
    strip_screen: usize,
    /// A picture of the screen is on its way, and what is drawn meanwhile has to be clean.
    picture: Option<Picture>,
    /// The tool keys are bound, as the app was last asked.
    keys_bound: bool,
    /// Until when the keys are explained.
    hint_until: Option<f64>,
    /// The colours the colour picker found last.
    recent: Vec<Rgb>,
}

/// Copy screen + drawing, step by step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picture {
    /// The tools leave the screen first: this many passes until they are gone.
    Waiting(u8),
    Taking,
}

impl std::fmt::Debug for DoodleModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DoodleModule")
            .field("running", &self.running)
            .field("overlays", &self.overlays)
            .finish()
    }
}

impl DoodleModule {
    pub fn new(services: &Services) -> DoodleModule {
        DoodleModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            settings: Settings::default(),
            hold: Hold::default(),
            hold_refused: false,
            held: false,
            overlays: Vec::new(),
            history: History::default(),
            tool: Tool::Pen,
            fill: false,
            show_bg: false,
            solo_at: None,
            size_save_at: None,
            masked: false,
            prev_focus: None,
            pending_hold: Vec::new(),
            over_bars: false,
            bg_hold_covers: true,
            bg_down_at: None,
            bg_held: false,
            spotlight: false,
            strip_screen: 0,
            picture: None,
            keys_bound: false,
            hint_until: None,
            recent: Vec::new(),
        }
    }

    /// What the dot on the strip offers.
    fn colours(&self, accent: egui::Color32) -> Vec<Rgb> {
        let mut out = self.settings.swatches.clone();
        out.push(Rgb::new(accent.r(), accent.g(), accent.b()));
        out.extend(&self.recent);
        let mut seen = Vec::new();
        out.retain(|c| {
            !seen.contains(c) && {
                seen.push(*c);
                true
            }
        });
        out
    }

    /// One more than the highest number on the drawing.
    fn next_step(&self) -> u32 {
        let on = self.overlays.iter().flat_map(|o| {
            let marks = o.canvas.marks();
            let from = marks.iter().rposition(|m| matches!(m, Mark::Clear)).map_or(0, |i| i + 1);
            &marks[from..]
        });
        let highest = on.filter_map(|m| if let Mark::Step { number, .. } = m { Some(*number) } else { None });
        highest.max().map_or(self.settings.step_start, |n| n + 1)
    }

    /// The drawing on a see-through background, one picture for each screen that has some.
    fn save_drawing(&mut self, ctx: &Context) {
        let here = self.mouse_screen(ctx);
        let drawn: Vec<_> = self
            .overlays
            .iter()
            .filter(|o| o.canvas.has_content() && here.as_ref().is_none_or(|name| *name == o.screen.name))
            .map(|o| (o.screen.name.clone(), o.canvas.pixmap().clone()))
            .collect();
        if drawn.is_empty() {
            self.notify("There is nothing drawn to save.", 2500);
            return;
        }
        let (folder, services) = (picture_folder(&self.settings), self.services.clone());
        let spawned = std::thread::Builder::new().name("doodle-save".into()).spawn(move || {
            let several = drawn.len() > 1;
            let mut said = Vec::new();
            for (screen, pixmap) in drawn {
                let name = if several { format!("drawing-{screen}") } else { "drawing".to_owned() };
                said.push(match save_picture(&compose::drawing_only(&pixmap), &folder, &name) {
                    Ok(path) => format!("Saved to {}", path.display()),
                    Err(e) => format!("Could not save it: {e}"),
                });
            }
            services.send(Request::Notify { title: TITLE.into(), text: said.join("\n"), ms: 4000 });
        });
        if let Err(e) = spawned {
            self.notify(&format!("Could not save it: {e}"), 4000);
        }
    }

    /// The screen copies are limited to (`doodle.copy_what`): none for all of them.
    fn mouse_screen(&self, ctx: &Context) -> Option<String> {
        if !self.settings.copy_one_screen {
            return None;
        }
        let screens = window::screens_in(ctx);
        let at = window::cursor_screen(&screens).unwrap_or(self.strip_screen);
        screens.get(at).map(|s| s.name.clone())
    }

    pub fn is_active(&self) -> bool {
        self.hold.is_active()
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn fill(&self) -> bool {
        self.fill
    }

    pub fn blackboard(&self) -> bool {
        self.show_bg
    }

    pub fn brush_size(&self) -> u32 {
        self.settings.effective_size()
    }

    /// How many marks each screen holds (tests).
    pub fn marks(&self) -> Vec<usize> {
        self.overlays.iter().map(|o| o.canvas.marks().len()).collect()
    }

    /// The marks on one screen (tests).
    pub fn marks_on(&self, screen: usize) -> &[Mark] {
        self.overlays.get(screen).map_or(&[], |o| o.canvas.marks())
    }

    pub fn undo_steps(&self) -> usize {
        self.history.len()
    }

    /// Binds the tool keys for as long as drawing is on and no text is typed: they belong to the other apps otherwise.
    fn bind_tool_keys(&mut self) {
        let typing = self.overlays.iter().any(|o| o.text.is_some());
        let wanted = self.running && self.settings.tool_keys && self.hold.is_active() && !typing;
        if wanted == self.keys_bound {
            return;
        }
        self.keys_bound = wanted;
        let hold = hotkeys::normalize(&self.settings.hotkey);
        // a held draw key is part of every combo while it is down
        let with = |key: &str| {
            if self.hold_mode() && hotkeys::keys::is_modifier(&hold) {
                format!("{hold}+{key}")
            } else {
                key.to_owned()
            }
        };
        let binds = if wanted {
            TOOL_KEYS
                .iter()
                .enumerate()
                .map(|(i, (key, id))| FixedBind {
                    combo: with(key),
                    id,
                    label: tool_key_label(i),
                    non_consuming: false,
                })
                .collect()
        } else {
            Vec::new()
        };
        self.services.send(Request::ToolKeys { owner: "doodle", binds });
    }

    fn tool_key(&mut self, ctx: &Context, id: &str) {
        if !self.hold.is_active() {
            return;
        }
        let act = match id {
            "fill" => Act::ToggleFill,
            "smaller" => Act::Size(-1),
            "bigger" => Act::Size(1),
            _ => {
                let n = TOOL_KEYS.iter().position(|(_, i)| *i == id);
                let Some(tool) = n.and_then(|n| tool_of_key(n + 1)) else { return };
                Act::Tool(tool)
            }
        };
        if let Some(o) = self.overlays.get_mut(self.strip_screen)
            && matches!(act, Act::Size(_))
        {
            o.show_size(ctx.input(|i| i.time));
        }
        self.act(ctx, self.strip_screen, act);
        ctx.request_repaint();
    }

    fn explain_keys(&mut self, ctx: &Context) {
        self.hint_until = Some(ctx.input(|i| i.time) + HINT_SECS);
        ctx.request_repaint_after(Duration::from_secs_f64(HINT_SECS));
    }

    /// The keys to explain now, with what they do.
    fn hints(&self, now: f64) -> Vec<(String, String)> {
        if self.hint_until.is_none_or(|until| now >= until) || self.bg_held {
            return Vec::new();
        }
        let pretty = |combo: &str| hotkeys::pretty(&hotkeys::normalize(combo), hotkeys::Os::current());
        let mut out = Vec::new();
        let mut add = |keys: String, does: &str| {
            if !keys.is_empty() {
                out.push((keys, does.to_owned()));
            }
        };
        if self.hold.is_active() {
            if self.settings.tool_keys {
                add("1-9".into(), "tools");
            }
            if self.settings.wheel_size {
                add("Wheel".into(), "size");
            }
            add("Right button".into(), "rubs out");
            add(pretty(&self.settings.undo_hotkey), "undo");
            add("Esc".into(), "stops");
        } else if self.show_bg {
            if self.settings.esc_closes_blackboard {
                add("Esc".into(), "closes the blackboard");
            } else {
                add(pretty(&self.settings.bg_hotkey), "closes the blackboard");
            }
        }
        out
    }

    fn hold_mode(&self) -> bool {
        self.settings.hold_mode && !self.hold_refused
    }

    fn notify(&self, text: &str, ms: u32) {
        self.services.send(Request::Notify { title: TITLE.into(), text: text.into(), ms });
    }

    /// One overlay per screen (a monitor may have come or gone since). A screen that is still there keeps its drawing:
    /// the list starts with the focused one, so its order says nothing.
    fn ensure_overlays(&mut self, ctx: &Context) {
        let screens = window::screens_in(ctx);
        let same = screens.len() == self.overlays.len()
            && screens
                .iter()
                .zip(&self.overlays)
                .all(|(s, o)| s.name == o.screen.name && s.rect == o.screen.rect);
        if same {
            return;
        }
        let mut old: Vec<Option<Overlay>> =
            std::mem::take(&mut self.overlays).into_iter().map(Some).collect();
        let mut new_numbers = vec![None; old.len()];
        for (i, screen) in screens.into_iter().enumerate() {
            let kept = old.iter().position(|o| {
                o.as_ref().is_some_and(|o| {
                    o.screen.name == screen.name
                        && o.screen.rect.size() == screen.rect.size()
                        && o.screen.scale == screen.scale
                })
            });
            let overlay = match kept.and_then(|at| Some((at, old[at].take()?))) {
                Some((at, mut overlay)) => {
                    new_numbers[at] = Some(i);
                    overlay.screen = screen;
                    overlay
                }
                None => Overlay::new(screen),
            };
            self.overlays.push(overlay);
        }
        self.strip_screen = new_numbers.get(self.strip_screen).copied().flatten().unwrap_or(0);
        self.history.renumber(&new_numbers);
    }

    /// Which screens the tools are on now.
    fn place_strip(&mut self) {
        let on = self.settings.strip_on.as_str();
        // a monitor that is not there (any more) leaves them with the mouse
        let named = self.overlays.iter().any(|o| o.screen.name == on);
        for (i, o) in self.overlays.iter_mut().enumerate() {
            o.strip = match on {
                "all" => true,
                _ if named => o.screen.name == on,
                _ => i == self.strip_screen,
            };
        }
    }

    fn look(&self, now: f64, performance: bool, accent: egui::Color32, next_step: u32) -> Look<'_> {
        Look {
            colours: self.colours(accent),
            next_step,
            hints: self.hints(now),
            smoothing: self.settings.smoothing_now(performance),
            active: self.hold.is_active(),
            goes_on: self.held || !self.hold_mode(),
            clean: self.picture.is_some() && self.settings.copy_clean,
            show_bg: self.show_bg,
            settings: &self.settings,
            tool: self.tool,
            fill: self.fill,
            spotlight: self.spotlight,
            now,
        }
    }

    fn apply(&mut self, ctx: &Context, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Activate => self.activated(ctx),
                Effect::Deactivate => self.deactivated(),
                Effect::StartTimer(ms) => {
                    self.solo_at = Some(ctx.input(|i| i.time) + ms as f64 / 1000.0);
                    ctx.request_repaint_after(Duration::from_millis(ms));
                }
                Effect::StopTimer => self.solo_at = None,
                Effect::DiscardText => {
                    for o in &mut self.overlays {
                        o.text = None;
                    }
                }
                Effect::Clear => self.clear(),
            }
        }
        ctx.request_repaint();
    }

    fn activated(&mut self, ctx: &Context) {
        if let Some(tool) = self.settings.start_tool {
            self.tool = tool;
        }
        self.ensure_overlays(ctx);
        self.explain_keys(ctx);
        if crate::overlay::covering() {
            // both are on the overlay layer, where the newest is on top
            for o in &mut self.overlays {
                o.raised += 1;
            }
        }
        // drawing clicks give the overlay the keyboard; remember who had it to hand it back afterwards
        let (inbox, colours) = (self.inbox.clone(), self.services.data_file("colours.json"));
        let spawned = std::thread::Builder::new().name("doodle-focus".into()).spawn(move || {
            inbox.push(Cmd::Focused(desktop::active_window()));
            inbox.push(Cmd::Recent(recent_colours(&colours)));
        });
        if let Err(e) = spawned {
            tracing::warn!("could not ask which window has the keyboard: {e}");
        }
    }

    fn deactivated(&mut self) {
        self.masked = false;
        self.spotlight = false;
        // the key was let go before the mouse button: a shape or highlight that was being drawn counts as it is
        for i in 0..self.overlays.len() {
            if let Some(mark) = self.overlays[i].stop(&self.settings, self.fill) {
                self.add_mark(i, mark);
            }
        }
        if let Some(prev) = self.prev_focus.take() {
            let spawned = std::thread::Builder::new()
                .name("doodle-focus".into())
                .spawn(move || desktop::refocus(&prev));
            if let Err(e) = spawned {
                tracing::warn!("could not give the keyboard back: {e}");
            }
        }
    }

    /// One step of the shared history; the screens of steps that fell off keep their oldest mark for good.
    fn record(&mut self, screens: Vec<usize>) {
        for o in &mut self.overlays {
            o.canvas.forget_undone();
        }
        for i in self.history.record(screens, self.settings.undo_levels) {
            if let Some(o) = self.overlays.get_mut(i) {
                o.canvas.bake_oldest();
            }
        }
    }

    /// Adds a finished mark as one step of the shared undo history.
    fn add_mark(&mut self, screen: usize, mark: Mark) {
        self.record(vec![screen]);
        if let Some(o) = self.overlays.get_mut(screen) {
            o.canvas.add(mark);
        }
    }

    /// Clears the screens that have something on them. With nothing there it is no step to undo either: it threw away
    /// what could be redone.
    fn clear(&mut self) {
        let drawn: Vec<usize> =
            (0..self.overlays.len()).filter(|&i| self.overlays[i].canvas.has_content()).collect();
        if drawn.is_empty() {
            return;
        }
        self.record(drawn.clone());
        for i in drawn {
            self.overlays[i].canvas.add(Mark::Clear);
        }
    }

    fn undo(&mut self) {
        // a shape that is being drawn is not in the history yet: undo means that one
        if self.overlays.iter_mut().any(Overlay::give_up_shape) {
            return;
        }
        if let Some(screens) = self.history.undo() {
            for i in screens {
                if let Some(o) = self.overlays.get_mut(i) {
                    o.canvas.undo();
                }
            }
        }
    }

    fn redo(&mut self) {
        for i in self.history.redo().unwrap_or_default() {
            if let Some(o) = self.overlays.get_mut(i) {
                o.canvas.redo();
            }
        }
    }

    /// The spotlight follows the mouse, so it needs drawing to be on; switching it off ends both.
    fn toggle_spotlight(&mut self, ctx: &Context) {
        self.spotlight = !self.spotlight;
        let effects = if self.spotlight { self.hold.activate() } else { self.hold.deactivate() };
        self.apply(ctx, effects);
    }

    /// Keeps the tool for the next start (`doodle.remember_tool`).
    fn remember_tool(&self) {
        if !self.settings.remember_tool {
            return;
        }
        let set = |key: &str, value| {
            self.services.send(Request::SetSetting { key: format!("doodle.{key}"), value });
        };
        set("last_tool", self.tool.id().into());
        set("last_fill", self.fill.into());
    }

    /// The blackboard key: a tap switches the blackboard on or off; held, it blacks out everything until let go.
    fn blackboard_pressed(&mut self, ctx: &Context) {
        self.ensure_overlays(ctx);
        if self.show_bg {
            self.show_bg = false;
            self.end_blackboard_hold();
            return;
        }
        self.show_bg = true;
        self.explain_keys(ctx);
        if self.bg_hold_covers {
            self.bg_down_at = Some(ctx.input(|i| i.time));
            let combo = Some(self.settings.bg_hotkey.clone());
            self.services.send(Request::WatchRelease { owner: "doodle", combo });
            ctx.request_repaint_after(Duration::from_secs_f64(HOLD_SECS));
        }
    }

    fn blackboard_released(&mut self, now: f64, known: bool) {
        if let Some(at) = self.bg_down_at.take() {
            let held = now - at;
            if known && held >= HOLD_SECS {
                // a hold: the blackboard was only for while the key was down
                self.show_bg = false;
            }
            tracing::info!(
                "doodle: blackboard key up after {held:.2} s{}",
                if known { "" } else { " (can not tell)" }
            );
        }
        self.bg_held = false;
    }

    fn end_blackboard_hold(&mut self) {
        if self.bg_down_at.take().is_some() {
            self.services.send(Request::WatchRelease { owner: "doodle", combo: None });
        }
        self.bg_held = false;
    }

    /// Turns a press of the blackboard key into a hold once it has been down long enough.
    fn check_blackboard_hold(&mut self, ctx: &Context) {
        let Some(at) = self.bg_down_at else { return };
        if self.bg_held {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - at >= HOLD_SECS {
            self.bg_held = true;
            tracing::info!("doodle: blackboard key held, covering everything");
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(HOLD_SECS - (now - at)));
        }
    }

    /// The canvas covers the bars and full-screen apps.
    pub fn covers_everything(&self) -> bool {
        self.over_bars || self.bg_held
    }

    fn panic(&mut self, ctx: &Context) {
        crate::tools::frozen::close_any(ctx);
        self.show_bg = false;
        self.end_blackboard_hold();
        let effects = self.hold.panic(self.held);
        for o in &mut self.overlays {
            o.text = None;
        }
        self.clear();
        self.apply(ctx, effects);
    }

    fn take_commands(&mut self, ctx: &Context) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => {
                    let effects = self.hold.toggle();
                    self.apply(ctx, effects);
                }
                Cmd::Clear => {
                    self.ensure_overlays(ctx);
                    self.clear();
                }
                Cmd::Undo => self.undo(),
                Cmd::Redo => self.redo(),
                Cmd::Spotlight => self.toggle_spotlight(ctx),
                Cmd::Blackboard => self.blackboard_pressed(ctx),
                Cmd::BlackboardUp(known) => self.blackboard_released(ctx.input(|i| i.time), known),
                Cmd::Panic => self.panic(ctx),
                Cmd::Copy if self.picture.is_some() => {}
                Cmd::Copy if cfg!(target_os = "linux") && self.settings.copy_clean => {
                    // the compositor's copy has our windows in it, tools and all
                    self.ensure_overlays(ctx);
                    self.picture = Some(Picture::Waiting(2));
                    ctx.request_repaint();
                }
                Cmd::Copy => self.copy_screen(ctx),
                Cmd::ToolKey(id) => self.tool_key(ctx, id),
                Cmd::SaveDrawing => self.save_drawing(ctx),
                Cmd::Recent(colours) => self.recent = colours,
                Cmd::Escape if !self.hold.is_active() => {
                    // at full strength it hides the windows it lets clicks through to, and Esc is how one gets out
                    if self.show_bg && !self.bg_held && self.settings.esc_closes_blackboard {
                        self.show_bg = false;
                        self.end_blackboard_hold();
                        ctx.request_repaint();
                    }
                    let effects = self.hold.escape();
                    self.apply(ctx, effects);
                }
                Cmd::Escape => {
                    let mut effects = self.hold.escape();
                    if !self.held {
                        // drawing was on without the draw key (the spotlight): there is no release to wait for
                        effects.extend(self.hold.released());
                    }
                    self.apply(ctx, effects);
                }
                Cmd::Focused(addr) => {
                    if self.hold.is_active() {
                        self.prev_focus = addr;
                    }
                }
                Cmd::Copied(text) => {
                    self.picture = None;
                    ctx.request_repaint();
                    self.notify(&text, 2500);
                }
            }
        }
    }

    /// Screenshots every screen and paints the drawings (and the blackboard) on top, on a worker thread. On
    /// Wayland the compositor's copy already has our windows in it, drawing and blackboard included.
    fn copy_screen(&mut self, ctx: &Context) {
        self.ensure_overlays(ctx);
        self.picture = Some(Picture::Taking);
        let with_drawing = !cfg!(target_os = "linux");
        let only = self.mouse_screen(ctx);
        let screens: Vec<Screen> = self
            .overlays
            .iter()
            .map(|o| o.screen.clone())
            .filter(|s| only.as_ref().is_none_or(|name| *name == s.name))
            .collect();
        let all: Vec<String> = self.overlays.iter().map(|o| o.screen.name.clone()).collect();
        let folder = picture_folder(&self.settings);
        let drawings: Vec<_> =
            self.overlays.iter().map(|o| with_drawing.then(|| o.canvas.pixmap().clone())).collect();
        let bg = (self.show_bg && with_drawing).then_some(self.settings.bg_opacity);
        let (capture, inbox, save) = (window::capture(ctx), self.inbox.clone(), self.settings.save_copies);
        let spawned = std::thread::Builder::new().name("doodle-copy".into()).spawn(move || {
            // the last pass without the tools still has to reach the screen
            std::thread::sleep(Duration::from_millis(40));
            let got = match frozen::take(capture, screens, Duration::from_secs(8)) {
                Ok(got) => got,
                Err(e) => {
                    // the clipboard keeps what it has: it got a black picture and "copied"
                    inbox.push(Cmd::Copied(format!("Could not grab the screen: {e}")));
                    return;
                }
            };
            let scale = got
                .shots
                .iter()
                .map(|s| if cfg!(windows) { 1.0 } else { s.screen.scale })
                .fold(1.0, f32::max);
            let layers: Vec<Layer<'_>> = got
                .shots
                .iter()
                .map(|s| Layer {
                    rect: IRect::new(
                        s.screen.rect.min.x as i32,
                        s.screen.rect.min.y as i32,
                        s.screen.rect.width() as i32,
                        s.screen.rect.height() as i32,
                    ),
                    shot: Some(&s.frame),
                    drawing: all.iter().position(|n| *n == s.screen.name).and_then(|i| drawings[i].as_ref()),
                    blackboard: bg,
                })
                .collect();
            let picture = compose::compose(&layers, scale);
            let mut said = put_away(picture, save.then_some(folder.as_path()));
            if let Some(missing) = got.complaint() {
                said.push_str(&format!("\n{missing}"));
            }
            inbox.push(Cmd::Copied(said));
        });
        if let Err(e) = spawned {
            self.picture = None;
            self.notify(&format!("Could not start copying the screen: {e}"), 4000);
        }
    }

    fn draw(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let active = self.hold.is_active();
        let wanted: Vec<bool> = self
            .overlays
            .iter()
            .map(|o| active || self.show_bg || o.canvas.has_content() || o.text.is_some())
            .collect();
        if !wanted.contains(&true) {
            return;
        }
        self.place_strip();
        let mut acts = Vec::new();
        let embedded = ctx.embed_viewports();
        let next_step = self.next_step();
        let mut overlays = std::mem::take(&mut self.overlays);
        {
            let tokens = crate::Tokens::of(ctx);
            let look = self.look(now, tokens.performance, tokens.p.primary, next_step);
            let cover = self.covers_everything();
            for (i, o) in overlays.iter_mut().enumerate() {
                if !wanted[i] {
                    continue;
                }
                let mut mine = Vec::new();
                show_overlay(ctx, o, &look, embedded, cover, &mut mine);
                acts.extend(mine.into_iter().map(|a| (i, a)));
            }
        }
        self.overlays = overlays;
        for (i, act) in acts {
            self.act(ctx, i, act);
        }
        if let Some(at) = self.size_save_at {
            if now >= at {
                self.size_save_at = None;
                let key = format!("doodle.{}", self.settings.size_key());
                self.services.send(Request::SetSetting { key, value: self.settings.effective_size().into() });
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(at - now));
            }
        }
    }

    fn act(&mut self, ctx: &Context, i: usize, act: Act) {
        match act {
            Act::Record => self.record(vec![i]),
            Act::Add(mark) => self.add_mark(i, mark),
            Act::Tool(tool) => {
                self.tool = tool;
                self.remember_tool();
            }
            Act::ToggleFill => {
                self.fill = !self.fill;
                self.remember_tool();
            }
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::Clear => self.clear(),
            Act::Colour(colour) => {
                self.settings.colour = colour;
                if self.settings.remember_colour {
                    let value = colour.hex().into();
                    self.services.send(Request::SetSetting { key: "doodle.colour".into(), value });
                }
            }
            Act::SizeTo(size) => {
                let steps = size as i32 - self.settings.effective_size() as i32;
                self.act(ctx, i, Act::Size(steps));
            }
            Act::Close => {
                let effects = self.hold.deactivate();
                self.apply(ctx, effects);
            }
            Act::Size(steps) => {
                self.settings.change_size(steps);
                self.size_save_at = Some(ctx.input(|inp| inp.time) + 1.0);
            }
            Act::TextOpened => {
                self.hold.text_opened();
                if let Some(o) = self.overlays.get(i) {
                    let title = desktop::cover_title(COVER_PREFIX, &o.screen.name);
                    window::placer(ctx).focus(&title);
                }
            }
            Act::TextClosed(mark) => {
                if let Some(mark) = mark {
                    self.add_mark(i, mark);
                }
                let effects = self.hold.text_closed();
                self.apply(ctx, effects);
            }
            Act::StripHere => {
                if self.strip_screen != i {
                    self.strip_screen = i;
                    ctx.request_repaint();
                }
            }
            Act::MaskMenuKey => {
                if !self.masked
                    && self.hold_mode()
                    && hotkeys::keys::is_modifier(&hotkeys::normalize(&self.settings.hotkey))
                {
                    hotkeys::mask_menu_key();
                }
                self.masked = true;
            }
        }
    }
}

/// The colours the colour picker found last.
fn recent_colours(file: &std::path::Path) -> Vec<Rgb> {
    lum_screen::colour::Recent::load(file).colours.iter().filter_map(|c| Rgb::parse(c)).take(4).collect()
}

fn picture_folder(settings: &Settings) -> std::path::PathBuf {
    let typed = settings.copy_folder.trim();
    lum_platform::runner::expand(if typed.is_empty() { "~/Pictures/Luminescent" } else { typed }).into()
}

fn save_picture(
    picture: &lum_screen::Frame,
    folder: &std::path::Path,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S");
    let path = folder.join(format!("{name}-{stamp}.png"));
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    picture.to_image().save(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The picture on the clipboard, and in ~/Pictures/Luminescent too when asked; what the notification says.
fn put_away(picture: lum_screen::Frame, folder: Option<&std::path::Path>) -> String {
    let clip = lum_platform::clipboard::Picture {
        width: picture.width as usize,
        height: picture.height as usize,
        rgba: picture.rgba.clone(),
    };
    if let Err(e) = lum_platform::clipboard::set_picture(&clip) {
        return format!("Could not copy the screen: {e}");
    }
    let mut msg = "Screenshot with your drawing copied to the clipboard.".to_owned();
    if let Some(folder) = folder {
        match save_picture(&picture, folder, "doodle") {
            Ok(path) => msg.push_str(&format!("\nSaved to {}", path.display())),
            Err(e) => msg.push_str(&format!("\nCould not save it: {e}")),
        }
    }
    msg
}

/// One overlay for this frame: a window of its own over its screen, or drawn in place (tests).
fn show_overlay(
    ctx: &Context,
    o: &mut Overlay,
    look: &Look<'_>,
    embedded: bool,
    cover: bool,
    acts: &mut Vec<Act>,
) {
    let rect = o.screen.rect;
    let edge = window::Edge::of(&o.screen, cover);
    o.free = edge.free;
    let id = egui::Id::unique(("lum-doodle", &o.screen.name));
    if embedded {
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(
            ctx,
            |ui| {
                ui.set_clip_rect(rect);
                o.frame(ui, rect, &edge.translate(rect.min.to_vec2()), look, acts);
            },
        );
        return;
    }
    let title = desktop::cover_title(COVER_PREFIX, &o.screen.name);
    // Clicks must reach the desktop the moment drawing ends, or the canvas blocks them until the last doodle goes
    let through =
        window::click_through(ctx, ("lum-doodle", &o.screen.name), !(look.active || o.text.is_some()));
    let id = ViewportId::from_hash_of(("lum-doodle", &o.screen.name, o.raised));
    let spec = layer_spec(&o.screen, !through, cover);
    let layered = window::layer(ctx, id, spec);
    let builder = ViewportBuilder::default()
        .with_title(title.clone())
        .with_app_id(APP_ID)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false)
        .with_mouse_passthrough(through)
        .with_position(rect.min)
        .with_inner_size(rect.size());
    ctx.show_viewport_immediate(id, builder, |ui, _| {
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, ui.ctx().viewport_rect().size());
        // a window is under the bars, a layer has to stop where they begin
        let edge = if layered { edge } else { window::Edge::whole(area) };
        ui.shrink_clip_rect(edge.reach());
        o.frame(ui, area, &edge, look, acts);
    });
    if !layered {
        window::shown(ctx, &title, None, false);
        let r = rect;
        window::placer(ctx)
            .cover(&title, (r.min.x as i32, r.min.y as i32, r.width() as i32, r.height() as i32));
    }
}

impl DoodleModule {
    /// The settings, and a draw key that starts from "not held".
    fn read_settings(&mut self, cx: &ModuleCx<'_>) {
        let section =
            cx.settings.section("doodle").cloned().map(serde_json::Value::Object).unwrap_or_default();
        self.settings = Settings::from_section(&section);
        let own = self.settings.own_keys(hotkeys::normalize);
        let s = &self.settings;
        self.hold = Hold::new(s.hold_mode, s.solo_only, s.solo_delay_ms, s.clear_on_release, own);
        if s.tool_keys {
            self.hold.drawing_keys = TOOL_KEYS.iter().map(|(key, _)| (*key).to_owned()).collect();
        }
        self.hold_refused = false;
        self.held = false;
    }
}

impl Module for DoodleModule {
    fn key(&self) -> &'static str {
        "doodle"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        if self.settings.remember_tool {
            self.tool = self.settings.last_tool.unwrap_or(self.tool);
            self.fill = self.settings.last_fill;
        }
        self.running = true;
        Ok(())
    }

    /// The pen's colour can only be changed in Settings, so what is on the screen has to outlive that.
    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        if self.hold.is_active() {
            self.deactivated();
        }
        self.solo_at = None;
        self.read_settings(cx);
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.hold.panic(false);
        self.show_bg = false;
        self.end_blackboard_hold();
        self.overlays.clear();
        self.picture = None;
        self.history.clear();
        self.solo_at = None;
        if self.size_save_at.take().is_some() {
            let key = format!("doodle.{}", self.settings.size_key());
            self.services.send(Request::SetSetting { key, value: self.settings.effective_size().into() });
        }
        self.running = false;
        self.bind_tool_keys();
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("panic", "Clear doodles & stop drawing", || Cmd::Panic),
            self.inbox.action("copy", "Copy the screen with the drawing", || Cmd::Copy),
            self.inbox.action("save_drawing", "Save the drawing only", || Cmd::SaveDrawing),
            self.inbox.action("blackboard", "Toggle the doodle blackboard", || Cmd::Blackboard),
            self.inbox.action("spotlight", "Spotlight around the mouse on / off", || Cmd::Spotlight),
        ]
    }
}

impl UiModule for DoodleModule {
    fn binds(&self) -> Vec<Bind> {
        let mut binds = Vec::new();
        if !self.hold_mode() {
            binds.push(Bind { setting: "hotkey", id: "toggle", label: "toggle drawing" });
        }
        binds.extend([
            Bind { setting: "clear_hotkey", id: "clear", label: "clear" },
            Bind { setting: "undo_hotkey", id: "undo", label: "undo" },
            Bind { setting: "redo_hotkey", id: "redo", label: "redo" },
            Bind { setting: "spotlight_hotkey", id: "spotlight", label: "spotlight" },
            Bind { setting: "bg_hotkey", id: "blackboard", label: "blackboard" },
            Bind { setting: "exit_hotkey", id: "panic", label: "panic" },
            Bind { setting: "copy_hotkey", id: "copy", label: "copy screen + drawing" },
        ]);
        binds
    }

    fn fixed_binds(&self) -> Vec<FixedBind> {
        // Esc is bound for as long as the module runs, without taking it from the app you are in. Holding the
        // draw key adds itself to the combo, so bind that too.
        let esc =
            |combo: String| FixedBind { combo, id: "escape", label: "stop drawing", non_consuming: true };
        let mut out = vec![esc("esc".to_owned())];
        let hold = hotkeys::normalize(&self.settings.hotkey);
        if self.hold_mode() && hotkeys::keys::is_modifier(&hold) {
            out.push(esc(format!("{hold}+esc")));
        }
        out
    }

    fn hold_setting(&self) -> Option<&'static str> {
        self.settings.hold_mode.then_some("hotkey")
    }

    fn hold_event(&mut self, event: HoldEvent) {
        match event {
            HoldEvent::Down => self.held = true,
            HoldEvent::Up => self.held = false,
            HoldEvent::Refused(_) => {
                self.hold_refused = true;
                self.hold.hold_mode = false;
                return;
            }
            HoldEvent::Interrupted(_) => {}
        }
        self.pending_hold.push(event);
        self.services.wake();
    }

    fn keys_released(&mut self, _combo: &str, known: bool) {
        self.inbox.push(Cmd::BlackboardUp(known));
    }

    fn bind_pressed(&mut self, id: &str) {
        let cmd = match id {
            "toggle" => Cmd::Toggle,
            "clear" => Cmd::Clear,
            "undo" => Cmd::Undo,
            "redo" => Cmd::Redo,
            "spotlight" => Cmd::Spotlight,
            "blackboard" => Cmd::Blackboard,
            "panic" => Cmd::Panic,
            "copy" => Cmd::Copy,
            "escape" => Cmd::Escape,
            _ => match TOOL_KEYS.iter().find(|(_, i)| *i == id) {
                Some((_, id)) => Cmd::ToolKey(id),
                None => return,
            },
        };
        self.inbox.push(cmd);
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("panic".to_owned(), "Clear doodles & stop drawing".to_owned())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        let ctx = cx.ctx.clone();
        self.over_bars = cx.settings.get_bool("ui.overlay_over_bars", false);
        self.bg_hold_covers = cx.settings.get_bool("doodle.bg_hold_covers", true);
        hint_bar::read(&ctx, cx.settings);
        for event in std::mem::take(&mut self.pending_hold) {
            let effects = match event {
                HoldEvent::Down => self.hold.pressed(),
                HoldEvent::Up => self.hold.released(),
                HoldEvent::Interrupted(name) => {
                    let drawing = self.overlays.iter().any(Overlay::is_drawing);
                    self.hold.interrupted(&name, drawing)
                }
                HoldEvent::Refused(_) => Vec::new(),
            };
            self.apply(&ctx, effects);
        }
        self.take_commands(&ctx);
        self.check_blackboard_hold(&ctx);
        if let Some(at) = self.solo_at {
            let now = ctx.input(|i| i.time);
            if now >= at {
                self.solo_at = None;
                let other = hotkeys::other_modifiers_down(&self.settings.hotkey);
                let effects = self.hold.solo_elapsed(self.held, other);
                self.apply(&ctx, effects);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(at - now));
            }
        }
        self.draw(&ctx);
        self.bind_tool_keys();
        match self.picture {
            Some(Picture::Waiting(0)) => self.copy_screen(&ctx),
            Some(Picture::Waiting(n)) => {
                self.picture = Some(Picture::Waiting(n - 1));
                ctx.request_repaint();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    #[test]
    fn the_canvas_as_a_layer_never_blocks_clicks_while_idle() {
        let mut screen = Screen::new("DP-2", Rect::from_min_size(pos2(1920.0, 0.0), vec2(2560.0, 1440.0)));
        screen.work.min.y = 36.0;
        let drawing = layer_spec(&screen, true, false);
        assert_eq!((drawing.layer, drawing.zone), (window::Layer::Top, -1));
        let free = Rect::from_min_max(pos2(0.0, 36.0), pos2(2560.0, 1440.0));
        assert_eq!(
            (drawing.keyboard, &drawing.input),
            (Keyboard::OnDemand, &window::Input::Rects(vec![free])),
            "the bar keeps its clicks"
        );
        let idle = layer_spec(&screen, false, false);
        assert_eq!((idle.keyboard, &idle.input), (Keyboard::None, &window::Input::Through));
    }

    #[test]
    fn covering_everything_is_the_whole_monitor_above_the_bars_and_full_screen_apps() {
        let mut screen =
            Screen::new("HDMI-A-2", Rect::from_min_size(pos2(1920.0, 0.0), vec2(1920.0, 1080.0)));
        screen.work = Rect::from_min_max(pos2(1980.0, 10.0), pos2(3830.0, 1070.0));
        let cover = layer_spec(&screen, false, true);
        assert_eq!((cover.layer, cover.zone), (window::Layer::Overlay, -1));
        assert_eq!(
            layer_spec(&screen, true, true).input,
            window::Input::Whole,
            "still takes the mouse to draw"
        );
    }
}
