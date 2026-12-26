//! Window Snapper: hotkeys that put the active window in a half, a third or a corner of its screen.
//!
//! Hyprland tiles windows, so a snapped window is made floating first and then moved and sized to the spot
//! (the screen minus your bars and dock, with a small gap). Pressing the same direction again steps through
//! the sizes: left half, left third, left two thirds, back to the half. "Undo" puts it back into the layout, or
//! where it was when it floated already. After the last size of left or right the window goes on to the screen on that
//! side. On Windows the window is moved inside its screen's work area. Every spot is also in the command palette, and
//! the picker shows them all to click one. The geometry is `lum_screen::snap`; moving the window is `lum_platform::snap`, on a worker thread because it asks the system.

mod picker;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_platform::snap::{self as platform, Area, Before, Found};
use lum_screen::snap::{self, Cycler, Fractions, Gaps, SPOT_KEYS, SPOTS, Step};

use crate::tools::frozen::{self, Grabbed};
use crate::tools::hint_bar;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

const TITLE: &str = "Window Snapper";

#[derive(Debug, Clone)]
enum Cmd {
    /// A direction: the first press snaps, pressing it again steps through the sizes.
    Step(&'static str),
    /// A part of the screen, and what it is called in the log.
    Snap(String, Fractions),
    Tile,
    /// To the next screen as it is.
    OtherScreen,
    /// Above the others and on every workspace, or not any more.
    Pin,
    /// Into the scratchpad, or out of it.
    TuckAway,
    ShowScratchpad,
    /// Shows the picker: first for which window, then the screens it is drawn on.
    Pick,
    PickFor(platform::Window, Gaps),
    PickOn(platform::Window, Gaps, Result<Grabbed, String>),
    /// The place that was clicked in the picker.
    Place(platform::Window, Area),
}

fn snap_to(spot: &str) -> Option<Cmd> {
    Some(Cmd::Snap(spot.to_owned(), snap::fractions(spot)?))
}

/// What the worker threads share: which step each window is on, and how it was before.
#[derive(Debug, Default)]
struct Memory {
    cycler: Cycler,
    before: HashMap<String, Before>,
}

/// Moves windows for the snapper. The real one asks the system; tests hand in their own.
pub trait Mover: Send + Sync {
    fn active(&self) -> Found;
    fn place(&self, window: &platform::Window, rect: Area);
    fn rect(&self, window: &platform::Window) -> Option<Area>;
    fn put_back(&self, window: &platform::Window, before: Before);
    fn send(&self, window: &platform::Window, to: usize);
    fn tiling_gaps(&self) -> Option<(i32, i32)> {
        None
    }
}

struct System;

impl Mover for System {
    fn active(&self) -> Found {
        platform::active()
    }

    fn place(&self, window: &platform::Window, rect: Area) {
        platform::place(window, rect);
    }

    fn rect(&self, window: &platform::Window) -> Option<Area> {
        platform::rect(window)
    }

    fn put_back(&self, window: &platform::Window, before: Before) {
        platform::put_back(window, before);
    }

    fn send(&self, window: &platform::Window, to: usize) {
        platform::send(window, to);
    }

    fn tiling_gaps(&self) -> Option<(i32, i32)> {
        platform::tiling_gaps()
    }
}

pub struct SnapperModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    gap: i32,
    /// `snapper.follow_hypr_gaps`.
    hypr_gaps: bool,
    /// `snapper.cross_monitors`.
    cross: bool,
    /// `snapper.custom_spots`.
    custom: Vec<(String, Fractions)>,
    /// `ui.tools_hide_overlay`.
    clears_screen: bool,
    picker: Option<picker::Picker>,
    memory: Arc<Mutex<Memory>>,
    mover: Arc<dyn Mover>,
}

impl std::fmt::Debug for SnapperModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapperModule").field("running", &self.running).finish_non_exhaustive()
    }
}

/// The undo action's label.
const UNDO_LABEL: &str = "Snap window: undo (back where it was)";

impl SnapperModule {
    pub fn new(services: &Services) -> SnapperModule {
        SnapperModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            gap: 8,
            hypr_gaps: false,
            cross: true,
            custom: Vec::new(),
            clears_screen: true,
            picker: None,
            memory: Arc::default(),
            mover: Arc::new(System),
        }
    }

    /// Moves windows with `mover` instead of the system (tests).
    pub fn set_mover(&mut self, mover: Arc<dyn Mover>) {
        self.mover = mover;
    }

    /// The commands that need the screens: the picker's.
    fn take_commands(&mut self, ctx: &egui::Context) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Pick if self.picker.take().is_some() => {}
                Cmd::PickFor(window, gaps) => {
                    let inbox = self.inbox.clone();
                    let clear = self.clears_screen.then_some(&self.services);
                    frozen::grab(ctx, clear, move |got| inbox.push(Cmd::PickOn(window, gaps, got)));
                }
                Cmd::PickOn(window, gaps, Ok(got)) => {
                    self.picker = Some(picker::Picker::new(ctx, &got, window, gaps, &self.custom));
                }
                Cmd::PickOn(_, _, Err(e)) => {
                    let text = format!("Could not grab the screen: {e}");
                    self.services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
                }
                cmd => self.run(cmd),
            }
        }
    }

    fn draw_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.picker.as_mut() else { return };
        match picker.show(ctx) {
            picker::Outcome::Open => return,
            picker::Outcome::Cancelled => {}
            picker::Outcome::Chosen(rect) => self.inbox.push(Cmd::Place(picker.window().clone(), rect)),
        }
        self.picker = None;
    }

    /// Keeps the window in use on top, or has something to do with the scratchpad: Hyprland's own, so no other backend.
    fn tuck(&self, cmd: Cmd) {
        let services = self.services.clone();
        let work = move || {
            let say = |text: String| {
                services.send(Request::Notify { title: TITLE.into(), text, ms: 3000 });
            };
            #[cfg(target_os = "linux")]
            if let Some(hypr) = lum_hypr::Hypr::from_env() {
                use lum_hypr::act::{Do, show_scratchpad, to_window};
                let done = match cmd {
                    Cmd::ShowScratchpad => show_scratchpad(&hypr),
                    Cmd::TuckAway => to_window(&hypr, None, Do::Scratchpad).map(|_| ()),
                    _ => to_window(&hypr, None, Do::Pin).map(|was| {
                        let what = if was.pinned { "is not on top any more" } else { "stays on top" };
                        say(format!("\u{201c}{}\u{201d} {what}.", was.title));
                    }),
                };
                if let Err(e) = done {
                    say(e);
                }
                return;
            }
            let _ = cmd;
            say("This needs Hyprland.".to_owned());
        };
        if let Err(e) = std::thread::Builder::new().name("snapper".into()).spawn(work) {
            tracing::warn!("could not ask Hyprland: {e}");
        }
    }

    fn run(&self, cmd: Cmd) {
        if matches!(cmd, Cmd::Pin | Cmd::TuckAway | Cmd::ShowScratchpad) {
            return self.tuck(cmd);
        }
        let (memory, mover, services, gap) =
            (self.memory.clone(), self.mover.clone(), self.services.clone(), self.gap);
        let (hypr_gaps, cross, inbox) = (self.hypr_gaps, self.cross, self.inbox.clone());
        let spawned = std::thread::Builder::new().name("snapper".into()).spawn(move || {
            let (cmd, picked) = match cmd {
                Cmd::Place(window, rect) => (Cmd::Pick, Some((window, rect))),
                cmd => (cmd, None),
            };
            let found = picked.as_ref().map_or_else(|| mover.active(), |(w, _)| Found::Window(w.clone()));
            let window = match found {
                Found::Window(w) => w,
                Found::Nothing if matches!(cmd, Cmd::Pick) => {
                    let text = "Click the window first, then choose its place.".to_owned();
                    services.send(Request::Notify { title: TITLE.into(), text, ms: 3000 });
                    return;
                }
                Found::Nothing => return,
                Found::Unsupported => {
                    let text = "Snapping windows needs Hyprland.".to_owned();
                    services.send(Request::Notify { title: TITLE.into(), text, ms: 3000 });
                    return;
                }
            };
            // Windows lists the work area in real pixels, so the gap grows with the screen's scale
            let gap = if cfg!(windows) { (f64::from(gap) * window.scale).round() as i32 } else { gap };
            let followed = if hypr_gaps { mover.tiling_gaps() } else { None };
            let gaps = followed.map_or(Gaps::even(gap), |(edge, inside)| Gaps { edge, inside });
            let Ok(mut memory) = memory.lock() else { return };
            let areas = window.areas();
            let here = |at: Fractions| snap::rect_in(window.area, at, gaps);
            let (name, rect) = match cmd {
                _ if let Some((_, rect)) = picked => ("a chosen place".to_owned(), rect),
                Cmd::Step(direction) => {
                    let right = direction == "right";
                    let sideways = cross && matches!(direction, "left" | "right");
                    let beside = snap::neighbour(&areas, window.on, right).filter(|_| sideways);
                    let step = memory.cycler.step(&window.id, direction, beside.is_some());
                    let (spot, area) = match (step, beside) {
                        (Some(Step::Spot(spot)), _) => (spot, window.area),
                        (Some(Step::Cross(spot)), Some(to)) => (spot, areas[to]),
                        _ => return,
                    };
                    let Some(at) = snap::fractions(spot) else { return };
                    (spot.to_owned(), snap::rect_in(area, at, gaps))
                }
                Cmd::Snap(name, at) => (name, here(at)),
                Cmd::OtherScreen => {
                    let Some(to) = snap::next_screen(&areas, window.on) else { return };
                    match mover.rect(&window).filter(|_| window.floating && !window.fullscreen) {
                        Some(rect) => mover.place(&window, snap::carried(rect, window.area, areas[to])),
                        None => mover.send(&window, to),
                    }
                    return;
                }
                Cmd::Pick => {
                    inbox.push(Cmd::PickFor(window, gaps));
                    return;
                }
                // the UI thread's
                Cmd::PickFor(..) | Cmd::PickOn(..) | Cmd::Place(..) => return,
                Cmd::Pin | Cmd::TuckAway | Cmd::ShowScratchpad => return,
                Cmd::Tile => {
                    memory.cycler.forget(&window.id);
                    // a window that was never snapped is left alone
                    if let Some(before) = memory.before.remove(&window.id) {
                        mover.put_back(&window, before);
                    }
                    return;
                }
            };
            // one that is tiled now was put back by hand since
            if !window.floating || !memory.before.contains_key(&window.id) {
                let before = Before { floating: window.floating, rect: mover.rect(&window) };
                memory.before.insert(window.id.clone(), before);
            }
            mover.place(&window, rect);
            tracing::info!("snapped {} to {name}", window.id);
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start snapping: {e}");
        }
    }
}

impl Module for SnapperModule {
    fn key(&self) -> &'static str {
        "snapper"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.gap = cx.settings.get_i64("snapper.gap").unwrap_or(8).clamp(0, 100) as i32;
        self.hypr_gaps = cx.settings.get_bool("snapper.follow_hypr_gaps", false);
        self.cross = cx.settings.get_bool("snapper.cross_monitors", true);
        self.custom = snap::custom_spots(cx.settings.get_str("snapper.custom_spots").unwrap_or_default());
        self.running = true;
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.running = false;
        self.picker = None;
    }

    fn actions(&self) -> Vec<Action> {
        let mut out: Vec<Action> = SPOTS
            .iter()
            .map(|&(id, label, at)| {
                self.inbox.action(&format!("snap_{id}"), &format!("Snap window: {label}"), move || {
                    Cmd::Snap(id.to_owned(), at)
                })
            })
            .collect();
        for (name, at) in &self.custom {
            let (spot, at) = (name.clone(), *at);
            let id = format!("snap_own_{}", name.to_lowercase().replace(' ', "_"));
            out.push(
                self.inbox.action(&id, &format!("Snap window: {name}"), move || Cmd::Snap(spot.clone(), at)),
            );
        }
        out.push(self.inbox.action("other_screen", "Move window to the other screen", || Cmd::OtherScreen));
        if cfg!(unix) {
            out.push(self.inbox.action("pin", "Keep this window on top, or not any more", || Cmd::Pin));
            out.push(
                self.inbox
                    .action("tuck_away", "Send this window to the scratchpad, or back", || Cmd::TuckAway),
            );
            out.push(self.inbox.action("scratchpad", "Show or hide the scratchpad", || Cmd::ShowScratchpad));
        }
        out.push(self.inbox.action("picker", "Snap window: choose a place…", || Cmd::Pick));
        out.push(self.inbox.action("tile", UNDO_LABEL, || Cmd::Tile));
        out
    }
}

impl UiModule for SnapperModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "left_hotkey", id: "left", label: "snap left" },
            Bind { setting: "right_hotkey", id: "right", label: "snap right" },
            Bind { setting: "up_hotkey", id: "up", label: "snap up" },
            Bind { setting: "down_hotkey", id: "down", label: "snap down" },
            Bind { setting: "top_left_hotkey", id: "top_left", label: "snap top-left quarter" },
            Bind { setting: "top_right_hotkey", id: "top_right", label: "snap top-right quarter" },
            Bind { setting: "bottom_left_hotkey", id: "bottom_left", label: "snap bottom-left quarter" },
            Bind { setting: "bottom_right_hotkey", id: "bottom_right", label: "snap bottom-right quarter" },
            Bind { setting: "centre_third_hotkey", id: "centre_third", label: "snap centre third" },
            Bind { setting: "tile_hotkey", id: "tile", label: "undo the snap" },
            Bind { setting: "other_screen_hotkey", id: "other_screen", label: "move to the other screen" },
            Bind { setting: "picker_hotkey", id: "picker", label: "choose a place for the window" },
            Bind { setting: "pin_hotkey", id: "pin", label: "keep the window on top" },
            Bind { setting: "tuck_away_hotkey", id: "tuck_away", label: "window to the scratchpad" },
            Bind { setting: "scratchpad_hotkey", id: "scratchpad", label: "show the scratchpad" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        let cmd = if id == "tile" {
            Some(Cmd::Tile)
        } else if let Some((direction, _)) = snap::CYCLES.iter().find(|(d, _)| *d == id) {
            Some(Cmd::Step(direction))
        } else {
            match id {
                "other_screen" => Some(Cmd::OtherScreen),
                "picker" => Some(Cmd::Pick),
                "pin" => Some(Cmd::Pin),
                "tuck_away" => Some(Cmd::TuckAway),
                "scratchpad" => Some(Cmd::ShowScratchpad),
                _ => SPOT_KEYS.iter().find(|s| **s == id).and_then(|spot| snap_to(spot)),
            }
        };
        if let Some(cmd) = cmd {
            self.inbox.push(cmd);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        self.clears_screen = cx.settings.get_bool("ui.tools_hide_overlay", true);
        hint_bar::read(cx.ctx, cx.settings);
        self.take_commands(cx.ctx);
        self.draw_picker(cx.ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[derive(Default)]
    struct Fake {
        placed: Mutex<Vec<(String, Area)>>,
        back: Mutex<Vec<(String, Before)>>,
        unsupported: bool,
        sent: Mutex<Vec<usize>>,
        /// The screen it is on, of two side by side.
        on: std::sync::atomic::AtomicUsize,
        floating: std::sync::atomic::AtomicBool,
    }

    impl Mover for Fake {
        fn active(&self) -> Found {
            if self.unsupported {
                return Found::Unsupported;
            }
            let screens = [(0, 30, 1920, 1050), (1920, 0, 1920, 1080)];
            let on = self.on.load(std::sync::atomic::Ordering::Relaxed);
            Found::Window(platform::Window {
                id: "0xabc".into(),
                floating: self.floating.load(std::sync::atomic::Ordering::Relaxed),
                fullscreen: false,
                rect: None,
                area: screens[on],
                scale: 1.0,
                screens: screens.map(|area| platform::OnScreen { area, workspace: "1".into() }).to_vec(),
                on,
            })
        }

        fn place(&self, window: &platform::Window, rect: Area) {
            self.placed.lock().expect("lock").push((window.id.clone(), rect));
            self.floating.store(true, std::sync::atomic::Ordering::Relaxed);
            self.on.store(usize::from(rect.0 >= 1920), std::sync::atomic::Ordering::Relaxed);
        }

        fn send(&self, _window: &platform::Window, to: usize) {
            self.sent.lock().expect("lock").push(to);
        }

        fn tiling_gaps(&self) -> Option<(i32, i32)> {
            Some((20, 5))
        }

        fn rect(&self, _window: &platform::Window) -> Option<Area> {
            Some((100, 100, 800, 600))
        }

        fn put_back(&self, window: &platform::Window, before: Before) {
            self.back.lock().expect("lock").push((window.id.clone(), before));
        }
    }

    fn module(fake: Arc<Fake>) -> SnapperModule {
        let dir = std::env::temp_dir();
        let mut m = SnapperModule::new(&Services::detached(dir));
        m.set_mover(fake);
        m.running = true;
        m
    }

    /// Runs one command and waits for its worker.
    fn press(m: &mut SnapperModule, id: &str) {
        m.bind_pressed(id);
        for cmd in m.inbox.take() {
            m.run(cmd);
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    #[test]
    fn a_direction_pressed_again_steps_through_the_sizes() {
        let fake = Arc::new(Fake::default());
        let mut m = module(fake.clone());
        for _ in 0..4 {
            press(&mut m, "left");
        }
        let widths: Vec<i32> = fake.placed.lock().expect("lock").iter().map(|(_, r)| r.2).collect();
        // half, third, two thirds, half again (8 px gaps, 4 between windows)
        assert_eq!(widths, [948, 628, 1268, 948]);
    }

    #[test]
    fn right_goes_on_to_the_other_screen_and_undo_comes_back() {
        let fake = Arc::new(Fake::default());
        let mut m = module(fake.clone());
        for _ in 0..5 {
            press(&mut m, "right");
        }
        let xs: Vec<i32> = fake.placed.lock().expect("lock").iter().map(|(_, r)| r.0).collect();
        // half, third, two thirds, then the left half of the other one and its right half
        assert_eq!(xs, [964, 1284, 644, 1928, 2884]);
        m.cross = false;
        for _ in 0..3 {
            press(&mut m, "right");
        }
        assert_eq!(fake.placed.lock().expect("lock").last().map(|(_, r)| r.0), Some(2884));
    }

    #[test]
    fn a_window_goes_to_the_other_screen_as_it_is() {
        let fake = Arc::new(Fake::default());
        let mut m = module(fake.clone());
        press(&mut m, "other_screen");
        assert_eq!(*fake.sent.lock().expect("lock"), [1], "a tiled one stays tiled");
        fake.floating.store(true, std::sync::atomic::Ordering::Relaxed);
        press(&mut m, "other_screen");
        assert_eq!(fake.placed.lock().expect("lock")[0].1, (2020, 72, 800, 617));
    }

    #[test]
    fn places_of_ones_own_and_hyprland_s_gaps() {
        let fake = Arc::new(Fake::default());
        let mut m = module(fake.clone());
        m.custom = snap::custom_spots("My chat 0.75 0 0.25 1");
        m.hypr_gaps = true;
        let actions = m.actions();
        let own = actions.iter().find(|a| a.id == "snap_own_my_chat").expect("an action");
        assert_eq!(own.label, "Snap window: My chat");
        own.run();
        press(&mut m, "nothing");
        assert_eq!(fake.placed.lock().expect("lock")[0].1, (1445, 50, 455, 1010));
    }

    #[test]
    fn spots_and_back_into_tiling() {
        let fake = Arc::new(Fake::default());
        let mut m = module(fake.clone());
        press(&mut m, "tile");
        assert!(fake.back.lock().expect("lock").is_empty(), "it was never snapped");
        press(&mut m, "top_left");
        press(&mut m, "top_right");
        assert_eq!(fake.placed.lock().expect("lock")[0].1, (8, 38, 948, 513));
        press(&mut m, "tile");
        let back = fake.back.lock().expect("lock").clone();
        let before = Before { floating: false, rect: Some((100, 100, 800, 600)) };
        assert_eq!(back, [("0xabc".to_owned(), before)]);
    }

    #[test]
    fn every_spot_is_an_action_and_other_desktops_are_told() {
        let fake = Arc::new(Fake { unsupported: true, ..Fake::default() });
        let mut m = module(fake.clone());
        let labels: Vec<String> = m.actions().iter().map(|a| a.label.clone()).collect();
        assert_eq!(labels.len(), if cfg!(unix) { 21 } else { 18 });
        assert_eq!(labels[0], "Snap window: Left half");
        assert_eq!(labels[14], "Snap window: Centre, large");
        press(&mut m, "right");
        assert!(fake.placed.lock().expect("lock").is_empty());
        let said: Vec<_> = m.services.take();
        assert_eq!(
            said,
            [Request::Notify {
                title: TITLE.into(),
                text: "Snapping windows needs Hyprland.".into(),
                ms: 3000
            }]
        );
    }
}
