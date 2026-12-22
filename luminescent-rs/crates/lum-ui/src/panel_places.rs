//! Where tool panels go when they open and when they are let go: the choice in Settings → Overlay & Interface →
//! Panels like Notes open, the edges they snap to, and a place per set of monitors, so a laptop's panels are
//! where they belong both at the desk and away from it.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::{Context, Id, Pos2, Rect, pos2, vec2};
use lum_core::store::{self, Writer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::panel::centred_on;
use crate::window::{Screen, cursor_screen};

/// How close to an edge a panel has to be let go to line up with it.
const SNAP: f32 = 14.0;
/// A hotkey press nobody took (no panel had the keyboard) is forgotten after this.
const MOVE_WAITS: Duration = Duration::from_millis(500);
/// Panels that open by themselves right after the start (the ones in "Show on start", timers that were running)
/// stay where they were left, or they would all lie on top of each other in the middle.
const STARTING: Duration = Duration::from_secs(5);

/// `ui.panel_place`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOpen {
    Kept,
    Centre,
    Mouse,
}

impl OnOpen {
    pub fn from_key(key: &str) -> OnOpen {
        match key {
            "kept" => OnOpen::Kept,
            "cursor" => OnOpen::Mouse,
            _ => OnOpen::Centre,
        }
    }
}

/// How panels are placed. Without one (tests, the gallery) they open exactly where their module says.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    pub on_open: OnOpen,
    /// `ui.overlay_screen` is the screen with the mouse, not the primary one.
    pub on_cursor_screen: bool,
}

/// `panel-places.json`: for each set of monitors, each panel's rect; and the set each panel was last used with.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Places {
    #[serde(default)]
    layouts: BTreeMap<String, BTreeMap<String, [f32; 4]>>,
    #[serde(default)]
    last: BTreeMap<String, String>,
    #[serde(flatten)]
    extra: serde_json::Map<String, Value>,
}

struct Kept {
    places: Places,
    file: PathBuf,
    writer: Writer,
}

static RULES: Mutex<Option<Rules>> = Mutex::new(None);
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static SNAPPING: AtomicBool = AtomicBool::new(false);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static MOVE_ASKED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn set_rules(rules: Rules, snapping: bool) {
    if let Ok(mut r) = RULES.lock() {
        *r = Some(rules);
    }
    SNAPPING.store(snapping, Ordering::Relaxed);
}

/// Reads the places kept so far. Call it once at the start.
pub fn load(file: PathBuf) {
    let places = store::load_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    if let Ok(mut kept) = KEPT.lock() {
        *kept = Some(Kept { places, file, writer: Writer::new("panel-places") });
    }
    if let Ok(mut started) = STARTED.lock() {
        *started = Some(Instant::now());
    }
}

/// Waits until the places are on the disk (the app is quitting).
pub fn flush() {
    if let Ok(kept) = KEPT.lock()
        && let Some(kept) = kept.as_ref()
    {
        kept.writer.flush();
    }
}

/// The set of monitors as text: the same screens in the same places give the same text.
fn layout_of(screens: &[Screen]) -> String {
    let mut parts: Vec<String> = screens
        .iter()
        .map(|s| {
            let r = s.rect;
            format!("{}:{},{},{}x{}", s.name, r.min.x, r.min.y, r.width(), r.height())
        })
        .collect();
    parts.sort();
    parts.join(";")
}

impl Kept {
    fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.places) {
            self.writer.save(&self.file, text);
        }
    }
}

/// Where a panel that opens now goes. `stays`: it is never moved to another screen by itself (sticky notes).
pub(crate) fn opening(key: &str, rect: Rect, stays: bool, screens: &[Screen]) -> Rect {
    let Some(rules) = RULES.lock().ok().and_then(|r| *r) else { return rect };
    let Some(first) = screens.first() else { return rect };
    let back = other_layout(key, screens);
    let starting = STARTED.lock().ok().and_then(|s| *s).is_some_and(|at| at.elapsed() < STARTING);
    let stays = stays || starting;
    if stays || rules.on_open == OnOpen::Kept {
        let rect = back.unwrap_or(rect);
        if stays {
            // only a note no monitor shows any more is fetched back
            let seen = screens.iter().any(|s| s.rect.intersects(rect));
            return if seen { rect } else { at(centred_on(rect.size(), first.work), rect) };
        }
        let home = home(rules, screens).unwrap_or(first);
        // "where I left them", but never on another monitor or hanging off the edge of this one
        let inside = home.rect.contains_rect(rect);
        return if inside { rect } else { at(centred_on(rect.size(), home.work), rect) };
    }
    let home = home(rules, screens).unwrap_or(first);
    let mouse = lum_platform::desktop::cursor().filter(|_| rules.on_open == OnOpen::Mouse);
    match mouse {
        Some((x, y)) => at(beside(pos2(x as f32, y as f32), rect, home.work), rect),
        None => at(centred_on(rect.size(), home.work), rect),
    }
}

fn at(min: Pos2, rect: Rect) -> Rect {
    Rect::from_min_size(min, rect.size())
}

/// Next to the mouse, kept inside `area`.
fn beside(mouse: Pos2, rect: Rect, area: Rect) -> Pos2 {
    pos2(
        (mouse.x + 16.0).min(area.max.x - rect.width()).max(area.min.x),
        (mouse.y + 16.0).min(area.max.y - rect.height()).max(area.min.y),
    )
}

/// The screen new panels go to.
fn home(rules: Rules, screens: &[Screen]) -> Option<&Screen> {
    let i = if rules.on_cursor_screen { cursor_screen(screens) } else { None };
    screens.get(i.unwrap_or(0))
}

/// The panel's place with this set of monitors, when it was last used with another set.
fn other_layout(key: &str, screens: &[Screen]) -> Option<Rect> {
    let mut kept = KEPT.lock().ok()?;
    let kept = kept.as_mut()?;
    let layout = layout_of(screens);
    let before = kept.places.last.insert(key.to_owned(), layout.clone());
    if before.as_ref() == Some(&layout) {
        return None;
    }
    let place = kept.places.layouts.get(&layout).and_then(|p| p.get(key)).copied();
    kept.save();
    before?;
    let [x, y, w, h] = place?;
    Some(Rect::from_min_size(pos2(x, y), vec2(w, h)))
}

/// A panel was put somewhere: that is its place with these monitors.
pub(crate) fn moved(key: &str, rect: Rect, screens: &[Screen]) {
    let Ok(mut kept) = KEPT.lock() else { return };
    let Some(kept) = kept.as_mut() else { return };
    let layout = layout_of(screens);
    let place = [rect.min.x, rect.min.y, rect.width(), rect.height()];
    let old = kept.places.layouts.entry(layout.clone()).or_default().insert(key.to_owned(), place);
    let last = kept.places.last.insert(key.to_owned(), layout.clone());
    if old != Some(place) || last != Some(layout) {
        kept.save();
    }
}

/// The hotkey for "Move the panel to the other screen": the panel with the keyboard takes it.
pub fn ask_to_move() {
    if let Ok(mut asked) = MOVE_ASKED.lock() {
        *asked = Some(Instant::now());
    }
}

pub(crate) fn take_move() -> bool {
    MOVE_ASKED.lock().ok().and_then(|mut a| a.take()).is_some_and(|at| at.elapsed() < MOVE_WAITS)
}

pub(crate) fn move_is_asked() -> bool {
    MOVE_ASKED.lock().is_ok_and(|a| a.is_some())
}

/// The panels on screen: where each is, its window's title and the pass it was last drawn in.
#[derive(Debug, Clone, Default)]
struct Shown(HashMap<Id, (Rect, String, u64)>);

fn shown_id() -> Id {
    Id::unique("lum-panels-shown")
}

pub(crate) fn note_shown(ctx: &Context, id: Id, rect: Rect, title: &str) {
    let pass = crate::window::root_pass(ctx);
    ctx.data_mut(|d| {
        let shown = d.get_temp_mut_or_default::<Shown>(shown_id());
        shown.0.retain(|_, s| s.2 + 2 >= pass);
        shown.0.insert(id, (rect, title.to_owned(), pass));
    });
}

fn others(ctx: &Context, id: Id) -> Vec<(Rect, String)> {
    ctx.data(|d| d.get_temp::<Shown>(shown_id()))
        .map(|s| s.0.into_iter().filter(|(i, _)| *i != id).map(|(_, (r, t, _))| (r, t)).collect())
        .unwrap_or_default()
}

/// Whether another open panel has the same title: the desktop can then not say which of them is where.
pub(crate) fn title_is_shared(ctx: &Context, id: Id, title: &str) -> bool {
    others(ctx, id).iter().any(|(_, t)| t == title)
}

/// `rect` lined up with the edges near it, when snapping is on.
pub(crate) fn snapped(ctx: &Context, id: Id, rect: Rect, screens: &[Screen]) -> Rect {
    if !SNAPPING.load(Ordering::Relaxed) {
        return rect;
    }
    let others: Vec<Rect> = others(ctx, id).into_iter().map(|(r, _)| r).collect();
    snap_to(rect, screens, &others)
}

fn snap_to(rect: Rect, screens: &[Screen], others: &[Rect]) -> Rect {
    let (w, h) = (rect.width(), rect.height());
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    if let Some(s) = screens.iter().find(|s| s.rect.contains(rect.center())) {
        for r in [s.work, s.rect] {
            xs.extend([r.min.x, r.max.x - w]);
            ys.extend([r.min.y, r.max.y - h]);
        }
    }
    let near = |a0: f32, a1: f32, b0: f32, b1: f32| a0 <= b1 + SNAP && b0 <= a1 + SNAP;
    for o in others {
        if near(rect.min.y, rect.max.y, o.min.y, o.max.y) {
            xs.extend([o.min.x, o.max.x - w, o.max.x, o.min.x - w]);
        }
        if near(rect.min.x, rect.max.x, o.min.x, o.max.x) {
            ys.extend([o.min.y, o.max.y - h, o.max.y, o.min.y - h]);
        }
    }
    let nearest = |at: f32, edges: &[f32]| {
        edges
            .iter()
            .copied()
            .filter(|e| (e - at).abs() <= SNAP)
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
            .unwrap_or(at)
    };
    Rect::from_min_size(pos2(nearest(rect.min.x, &xs), nearest(rect.min.y, &ys)), rect.size())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    #[test]
    fn a_panel_lines_up_with_the_bar_and_its_neighbours() {
        let mut screen = Screen::new("HDMI-A-2", rect(1920.0, 0.0, 1920.0, 1080.0));
        screen.work = Rect::from_min_max(pos2(1980.0, 10.0), pos2(3830.0, 1070.0));
        let screens = [screen];
        let near_bar = snap_to(rect(1988.0, 300.0, 200.0, 100.0), &screens, &[]);
        assert_eq!(near_bar.min, pos2(1980.0, 300.0));
        let other = rect(2400.0, 300.0, 200.0, 200.0);
        let beside = snap_to(rect(2609.0, 306.0, 200.0, 100.0), &screens, &[other]);
        assert_eq!(beside.min, pos2(2600.0, 300.0));
        let free = rect(2900.0, 700.0, 200.0, 100.0);
        assert_eq!(snap_to(free, &screens, &[other]), free);
    }

    #[test]
    fn next_to_the_mouse_but_on_the_screen() {
        let area = rect(0.0, 0.0, 1920.0, 1080.0);
        let panel = rect(0.0, 0.0, 400.0, 300.0);
        assert_eq!(beside(pos2(100.0, 100.0), panel, area), pos2(116.0, 116.0));
        assert_eq!(beside(pos2(1900.0, 1070.0), panel, area), pos2(1520.0, 780.0));
    }
}
