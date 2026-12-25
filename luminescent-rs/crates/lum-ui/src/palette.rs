//! The command palette: one search box for everything (`ui/palette.py`).
//!
//! The app hands it the index (pages, module actions, dashboard items, themes, settings sections, ...) each time
//! it opens, so it is never stale and costs nothing while closed. Matching is fuzzy, with nucleo-matcher; the
//! haystacks are made once per open, so a keystroke over a couple of thousand entries takes well under a
//! millisecond. What you ran last comes first. The app can add rows for what is typed (a sum, "remind me in
//! 20m to ...") with the `extra` function it passes to [`Palette::show`].

use std::path::PathBuf;

use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Area, Context, Id, Key, Layout, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, TextEdit,
    TextureHandle, Ui, UiBuilder, ViewportBuilder, ViewportId, pos2, vec2,
};
use lum_core::pyjson::{self, Style};
use lum_core::settings::Settings;
use lum_core::store::{self, Writer};
use lum_platform::desktop::APP_ID;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32String};
use serde_json::{Value, json};

use crate::anim::{self, Ease, Kind};
use crate::fonts::Weight;
use crate::paint;
use crate::text::{Text, caps};
use crate::theme::{Role, Tokens, Tone, alpha};
use crate::widgets::{IconShape, key_cap, key_cap_size};

pub const MAX_SHOWN: usize = 60;
const ROW_H: f32 = 40.0;
/// A heading in the list of an empty search.
const TITLE_H: f32 = 28.0;
/// The see-through margin around the box for the painted glow.
const GLOW: f32 = 36.0;
const HEAD_H: f32 = 56.0;
const FOOT_H: f32 = 34.0;
/// Everything of the box but the list.
const AROUND_H: f32 = 1.0 + HEAD_H + 12.0 + FOOT_H + 1.0;
const RECENT_KEPT: usize = 20;
const TITLE: &str = "Luminescent palette";

/// The palette's layer where it is a layer of the desktop (D83): above the overlay and the panels, which are in the
/// top layer. Within one layer the newest surface is not always on top (Sway 1.9 puts it at the bottom).
pub const LAYER: crate::window::Layer = crate::window::Layer::Overlay;

/// What the palette asks of the layer-shell host: its box and glow, the mouse on all of it, and the keys for as
/// long as it is open, as launchers on Wayland do (Esc closes it). Taking them for a moment and then only when
/// clicked is not enough: Sway gives them back to the window you were in, and the first letters typed go there.
pub fn layer_spec(screen: &crate::window::Screen, rect: Rect) -> crate::window::LayerSpec {
    use crate::window::{Input, Keyboard, LayerSpec};
    LayerSpec::at(screen, rect, LAYER).keyboard(Keyboard::Exclusive).input(Input::Whole)
}

/// The palette's surface when a click beside it closes it (`ui.palette_click_outside`): the whole screen, see-through
/// but for the box. It holds the keyboard as a layer, so a click elsewhere never takes that away and it could not
/// tell; and the click went to the overlay behind it, which closed instead.
pub fn cover_spec(screen: &crate::window::Screen, keys: bool) -> crate::window::LayerSpec {
    use crate::window::{Input, Keyboard, LayerSpec};
    let keyboard = if keys { Keyboard::Exclusive } else { Keyboard::None };
    LayerSpec::cover(screen, LAYER, -1).keyboard(keyboard).input(Input::Whole)
}

/// One row of the palette. The app knows what to do with its `id` when it comes back from [`Palette::show`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub kind: String,
}

impl Entry {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        hint: impl Into<String>,
        kind: &str,
    ) -> Entry {
        Entry { id: id.into(), label: label.into(), hint: hint.into(), kind: kind.to_owned() }
    }

    /// The group shown on the left in mono caps, and the keys shown on the right.
    pub fn columns(&self) -> (String, String) {
        let parts: Vec<&str> = self.hint.split(" · ").map(str::trim).collect();
        let second = || parts.get(1).map_or(String::new(), |s| (*s).to_owned());
        match self.kind.as_str() {
            "action" | "item" => (parts[0].to_uppercase(), second()),
            "theme" => ("THEME".into(), if self.hint == "active" { "ACTIVE".into() } else { String::new() }),
            "calc" => ("CALC".into(), "ENTER COPIES".into()),
            "reminder" => ("REMIND".into(), second()),
            kind => {
                let group = match kind {
                    "page" => "OVERLAY",
                    "settings" => "SETTINGS",
                    "luminescent" => "LUMINESCENT",
                    "note" => "NOTES",
                    "colour" => "COLOUR",
                    "pin" => "CALCULATOR",
                    "clip" => "CLIP",
                    "app" => "APP",
                    "window" => "WINDOW",
                    _ => "",
                };
                let group = if group.is_empty() {
                    if parts[0].is_empty() { kind.to_uppercase() } else { parts[0].to_uppercase() }
                } else {
                    group.to_owned()
                };
                (group, second())
            }
        }
    }

    /// Runs leave a trace in the recent list (a sum or a quick reminder does not).
    fn remembered(&self) -> bool {
        !(self.id.starts_with("calc:") || self.id.starts_with("remind:") || self.kind == "window")
    }
}

/// Settings → Overlay & Interface: where the palette is and how large it can get.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub width: f32,
    /// How many rows there is room for before it scrolls.
    pub rows: usize,
    /// In the middle of the screen, not in its upper part.
    pub centred: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look { width: 600.0, rows: 9, centred: false }
    }
}

impl Look {
    pub fn from_settings(settings: &Settings) -> Look {
        Look {
            width: settings.get_f64("ui.palette_width").unwrap_or(600.0).clamp(480.0, 800.0) as f32,
            rows: settings.get_f64("ui.palette_rows").unwrap_or(9.0).clamp(4.0, 14.0) as usize,
            centred: settings.get_str("ui.palette_place") == Some("centre"),
        }
    }

    fn list_h(&self) -> f32 {
        ROW_H * self.rows as f32 + 12.0
    }

    fn size(&self) -> egui::Vec2 {
        vec2(self.width, AROUND_H + self.list_h())
    }
}

/// The picture in front of a row: that of the page or the module it belongs to.
pub(crate) fn icon_of(entry: &Entry) -> IconShape {
    let mut parts = entry.id.split(':');
    let _ = parts.next();
    let of = parts.next().unwrap_or_default();
    match entry.kind.as_str() {
        "page" => IconShape::of_page(of),
        "settings" | "action" => IconShape::of_section(of),
        "theme" | "colour" => IconShape::Themes,
        "note" => IconShape::Notes,
        "calc" | "pin" => IconShape::Calculator,
        "reminder" => IconShape::Alarm,
        "item" => IconShape::Dashboard,
        "clip" => IconShape::Clipboard,
        "app" | "window" => IconShape::Window,
        _ => IconShape::Sparkle,
    }
}

struct Indexed {
    entry: Entry,
    haystack: Utf32String,
}

/// The fuzzy matching on its own, so it can be tested and timed without a window.
pub struct Search {
    entries: Vec<Indexed>,
    matcher: Matcher,
}

impl Default for Search {
    fn default() -> Search {
        Search { entries: Vec::new(), matcher: Matcher::new(nucleo_matcher::Config::DEFAULT) }
    }
}

impl Search {
    pub fn new(entries: Vec<Entry>) -> Search {
        let entries = entries
            .into_iter()
            .map(|entry| {
                let haystack = Utf32String::from(format!("{} {}", entry.label, entry.hint).as_str());
                Indexed { entry, haystack }
            })
            .collect();
        Search { entries, ..Search::default() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Which letters of `label` the query found, for painting them bold.
    fn letters(&mut self, query: &str, label: &str) -> Vec<u32> {
        if query.trim().is_empty() {
            return Vec::new();
        }
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut found = Vec::new();
        pattern.indices(Utf32String::from(label).slice(..), &mut self.matcher, &mut found);
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The entries for `query`, best first, and how many matched in all. An empty query lists the recent ones
    /// first, then the rest in the order given. Recently run entries also get a lift when they match.
    pub fn results(&mut self, query: &str, recent: &[String]) -> (Vec<Entry>, usize) {
        if query.trim().is_empty() {
            let mut out: Vec<Entry> = recent
                .iter()
                .filter_map(|id| self.entries.iter().find(|e| e.entry.id == *id))
                .map(|e| e.entry.clone())
                .collect();
            let total = self.entries.len();
            // the windows and the pages have headings of their own, so each come together
            let of = |kind: &'static str| self.entries.iter().filter(move |e| e.entry.kind == kind);
            let others = self.entries.iter().filter(|e| !matches!(e.entry.kind.as_str(), "page" | "window"));
            for e in of("window").chain(of("page")).chain(others) {
                if out.len() >= MAX_SHOWN {
                    break;
                }
                if !recent.contains(&e.entry.id) {
                    out.push(e.entry.clone());
                }
            }
            return (out, total);
        }
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut scored: Vec<(u32, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if let Some(score) = pattern.score(e.haystack.slice(..), &mut self.matcher) {
                // newer runs weigh more, like Python's `rank * 0.8`; nucleo's points are about twice as big
                let rank = recent.iter().position(|id| *id == e.entry.id).map_or(0, |at| recent.len() - at);
                scored.push((score + rank as u32 * 2, i));
            }
        }
        // the sort is stable, so equal scores keep the index's order
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let total = scored.len();
        let out = scored.into_iter().take(MAX_SHOWN).map(|(_, i)| self.entries[i].entry.clone()).collect();
        (out, total)
    }
}

pub struct Palette {
    open: bool,
    text: String,
    search: Search,
    recent: Vec<String>,
    results: Vec<Entry>,
    /// The letters found in each of them.
    letters: Vec<Vec<u32>>,
    /// Headings of an empty search, each before the result with this number.
    titles: Vec<(usize, &'static str)>,
    /// How tall the box is now, on its way to fit the results.
    height: f32,
    pub look: Look,
    total: usize,
    selected: usize,
    /// The query the results were made for.
    shown_for: Option<String>,
    /// The screen it opens on, in desktop coordinates (`None`: the one the system reports for the main window).
    screen: Option<Rect>,
    serial: u64,
    fresh: bool,
    /// Where the mouse was first seen after opening, and whether it has moved since.
    mouse_at: Option<egui::Pos2>,
    moved: bool,
    /// Where the mouse last was in the list: the selection follows it only when it moves, not when the rows
    /// scroll under it.
    list_mouse: Option<egui::Pos2>,
    had_focus: bool,
    scroll_to_selected: bool,
    /// The entry to stay on when the list is made again.
    hold: Option<String>,
    closed: Vec<Entry>,
    recent_path: PathBuf,
    writer: Writer,
    /// The icons of the programs in it.
    icons: crate::dashboard::icons::Icons,
    /// `ui.palette_click_outside`
    pub click_outside: bool,
}

impl std::fmt::Debug for Palette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Palette").field("open", &self.open).field("text", &self.text).finish()
    }
}

fn base_id() -> Id {
    Id::unique("lum-palette")
}

impl Palette {
    /// `recent_path` is `palette.json`, which holds `{"recent": [ids]}`.
    pub fn new(recent_path: PathBuf) -> Palette {
        let recent = store::load_json(&recent_path)
            .and_then(|v| v.get("recent").and_then(Value::as_array).cloned())
            .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        Palette {
            open: false,
            text: String::new(),
            search: Search::default(),
            recent,
            results: Vec::new(),
            letters: Vec::new(),
            titles: Vec::new(),
            height: 0.0,
            look: Look::default(),
            total: 0,
            selected: 0,
            shown_for: None,
            screen: None,
            serial: 0,
            fresh: false,
            mouse_at: None,
            moved: false,
            list_mouse: None,
            had_focus: false,
            scroll_to_selected: false,
            hold: None,
            closed: Vec::new(),
            recent_path,
            writer: Writer::new("palette"),
            icons: Default::default(),
            click_outside: true,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn results(&self) -> &[Entry] {
        &self.results
    }

    /// Opens it over `screen` with a fresh index; `text` carries on a search typed on the overlay.
    pub fn open(&mut self, entries: Vec<Entry>, text: &str, screen: Option<Rect>) {
        self.search = Search::new(entries);
        self.text = text.to_owned();
        self.shown_for = None;
        self.selected = 0;
        self.screen = screen;
        self.open = true;
        self.fresh = true;
        self.had_focus = false;
        self.serial += 1;
    }

    /// Entries that took a moment to find (the open windows). What is selected stays selected.
    pub fn add(&mut self, entries: Vec<Entry>) {
        if !self.open || entries.is_empty() {
            return;
        }
        // the first row is only where it starts: that one is not held on to
        self.hold = self.results.get(self.selected).filter(|_| self.selected > 0).map(|e| e.id.clone());
        self.search.entries.extend(Search::new(entries).entries);
        self.shown_for = None;
    }

    /// Takes a window out of the list that was asked to close.
    fn drop_entry(&mut self, id: &str) {
        let at = self.selected;
        self.search.entries.retain(|e| e.entry.id != id);
        self.hold = self.results.get(at + 1).map(|e| e.id.clone());
        self.shown_for = None;
    }

    /// The windows that Delete was pressed on, by their entries.
    pub fn take_closed(&mut self) -> Vec<Entry> {
        std::mem::take(&mut self.closed)
    }

    pub fn close(&mut self) {
        self.open = false;
        self.search = Search::default();
        self.results.clear();
    }

    /// Writes the recent list (at quit; runs save it as they happen).
    pub fn flush(&self) {
        self.writer.flush();
    }

    fn refresh(&mut self, extra: &dyn Fn(&str) -> Vec<Entry>) {
        if self.shown_for.as_deref() == Some(self.text.as_str()) {
            return;
        }
        let (found, total) = self.search.results(&self.text, &self.recent);
        let mut results = extra(&self.text);
        let extra_count = results.len();
        results.extend(found);
        results.truncate(MAX_SHOWN);
        self.letters = results.iter().map(|e| self.search.letters(&self.text, &e.label)).collect();
        self.titles.clear();
        if self.text.trim().is_empty() {
            let mut last = "";
            for (i, entry) in results.iter().enumerate() {
                let title = if self.recent.contains(&entry.id) {
                    "Recent"
                } else if entry.kind == "window" {
                    "Open windows"
                } else if entry.kind == "page" {
                    "Pages"
                } else {
                    "Everything else"
                };
                if title != last {
                    self.titles.push((i, title));
                    last = title;
                }
            }
        }
        self.results = results;
        self.total = total + extra_count;
        let held = self.hold.take().and_then(|id| self.results.iter().position(|e| e.id == id));
        self.selected = held.unwrap_or(0);
        self.scroll_to_selected = true;
        self.shown_for = Some(self.text.clone());
    }

    /// Draws it for this frame (nothing while it is closed). Gives back the entry to run, once it is chosen; the
    /// palette has closed by then.
    pub fn show(&mut self, ctx: &Context, extra: &dyn Fn(&str) -> Vec<Entry>) -> Option<Entry> {
        if !self.open {
            return None;
        }
        self.refresh(extra);
        if self.fresh {
            self.moved = false;
            self.mouse_at = None;
            self.list_mouse = None;
        }
        let size = self.look.size() + vec2(2.0 * GLOW, 2.0 * GLOW);
        let screen = self.screen.unwrap_or_else(|| crate::window::fallback_screen(ctx).rect);
        let at = pos2(
            (screen.center().x - size.x / 2.0).round(),
            if self.look.centred {
                (screen.center().y - size.y / 2.0).round()
            } else {
                (screen.min.y + screen.height() * 0.18 - GLOW).round()
            },
        );
        let mut chosen = None;
        let mut close = false;
        if ctx.embed_viewports() {
            let origin = ctx.content_rect().min + (at - screen.min);
            Area::new(base_id().with("embedded")).order(Order::Foreground).fixed_pos(origin).show(
                ctx,
                |ui| {
                    let rect = Rect::from_min_size(ui.cursor().min, size);
                    ui.allocate_rect(rect, Sense::hover());
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    (chosen, close) = self.draw(&mut child, extra);
                },
            );
        } else {
            let builder = ViewportBuilder::default()
                .with_title(TITLE)
                .with_app_id(APP_ID)
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(true)
                .with_position(at)
                .with_inner_size(size);
            let viewport = ViewportId::from_hash_of(base_id());
            let own = crate::window::layer_screen(screen.center());
            let mut beside = false;
            // where the box is in its surface, when that is the whole screen
            let mut inside = None;
            let layered = crate::window::layer_with(ctx, viewport, || {
                let s = own.as_ref()?;
                if !self.click_outside {
                    return Some(layer_spec(s, Rect::from_min_size(at, size)));
                }
                Some(cover_spec(s, true))
            });
            if layered
                && self.click_outside
                && let Some(own) = &own
            {
                inside = Some(Rect::from_min_size(pos2(0.0, 0.0) + (at - own.rect.min), size));
                beside |= self.catchers(ctx, own);
            }
            // read before the pass, which takes it to put the cursor in the search box
            let fresh = self.fresh;
            ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                // it closes when it loses the keyboard to another window, like a menu
                let focused = ui.input(|i| i.viewport().focused);
                if focused == Some(true) {
                    self.had_focus = true;
                } else if focused == Some(false) && self.had_focus && inside.is_none() {
                    close = true;
                }
                let rect = inside.unwrap_or(ui.max_rect());
                if inside.is_some() {
                    self.watch_mouse(ui);
                    let whole = ui.interact(ui.max_rect(), base_id().with("beside"), Sense::click());
                    // as large as it was drawn last: under a short list there is nothing of it to click
                    let mut drawn = rect.shrink(GLOW);
                    drawn.set_height(self.height.min(drawn.height()));
                    ui.interact(drawn, base_id().with("box"), Sense::click());
                    beside |= whole.clicked();
                }
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                let (c, x) = self.draw(&mut child, extra);
                if c.is_some() {
                    chosen = c;
                }
                close |= x;
            });
            // someone who means it moves the mouse first: clicks that were already going on when it opened (in a
            // game, or from an auto clicker) closed it before it could be read
            close |= beside && self.moved;
            if !layered {
                crate::window::shown(ctx, TITLE, Some(at), true);
                if fresh {
                    crate::window::placer(ctx).focus(TITLE);
                }
            }
        }
        if let Some(entry) = &chosen {
            self.ran(entry);
        }
        if close || chosen.is_some() {
            self.close();
            ctx.request_repaint();
        }
        chosen
    }

    fn watch_mouse(&mut self, ui: &Ui) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        match self.mouse_at {
            None => self.mouse_at = Some(at),
            Some(from) => self.moved |= from.distance(at) > 4.0,
        }
    }

    /// See-through surfaces on the other screens, so a click there closes it too. True when one was clicked.
    fn catchers(&mut self, ctx: &Context, own: &crate::window::Screen) -> bool {
        let mut clicked = false;
        for screen in crate::window::screens().iter().filter(|s| s.name != own.name) {
            let id = ViewportId::from_hash_of((base_id(), "beside", &screen.name));
            if !crate::window::layer(ctx, id, cover_spec(screen, false)) {
                continue;
            }
            let builder = ViewportBuilder::default()
                .with_title(format!("{TITLE} beside {}", screen.name))
                .with_app_id(APP_ID)
                .with_decorations(false)
                .with_transparent(true)
                .with_inner_size(screen.rect.size());
            ctx.show_viewport_immediate(id, builder, |ui, _| {
                if ui.interact(ui.max_rect(), base_id().with("beside"), Sense::click()).clicked() {
                    clicked = true;
                }
                self.watch_mouse(ui);
            });
        }
        clicked
    }

    fn ran(&mut self, entry: &Entry) {
        if !entry.remembered() {
            return;
        }
        self.recent.retain(|id| *id != entry.id);
        self.recent.insert(0, entry.id.clone());
        self.recent.truncate(RECENT_KEPT);
        let text = pyjson::to_string(&json!({"recent": self.recent}), Style::COMPACT);
        self.writer.save(&self.recent_path, text);
    }

    fn draw(&mut self, ui: &mut Ui, extra: &dyn Fn(&str) -> Vec<Entry>) -> (Option<Entry>, bool) {
        let tokens = Tokens::of(ui.ctx());
        let p = &tokens.p;
        let whole = ui.max_rect().shrink(GLOW);
        let list_h = self.content_h().min(self.look.list_h());
        let key = base_id().with(("height", self.serial));
        self.height = anim::value(ui.ctx(), key, AROUND_H + list_h, Kind::Panels, 120.0, Ease::Out).round();
        let bx = Rect::from_min_size(whole.min, vec2(whole.width(), self.height));
        let fade = anim::value_from(
            ui.ctx(),
            base_id().with(("in", self.serial)),
            0.0,
            1.0,
            Kind::Panels,
            140.0,
            Ease::Out,
        );
        ui.multiply_opacity(fade);
        if tokens.glow() {
            let r = tokens.r();
            paint::glow_rings(ui.painter(), bx, r, p.primary, tokens.glow_alpha() * 0.22, GLOW);
            ui.painter().rect_stroke(
                bx.expand(1.5),
                r + 1.5,
                Stroke::new(1.0, alpha(p.primary, 0.16)),
                StrokeKind::Middle,
            );
        }
        paint::fill(ui.painter(), bx, tokens.r(), &tokens, Role::BgBase, 1.0);
        ui.painter().rect_stroke(bx, tokens.r(), p.line(), StrokeKind::Inside);

        let (escape, step, tab, enter) = ui.input_mut(|i| {
            let mut step = 0i64;
            let page = self.look.rows as i64 - 1;
            for (key, by) in
                [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, page), (Key::PageUp, -page)]
            {
                while i.consume_key(Modifiers::NONE, key) {
                    step += by;
                }
            }
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                step,
                i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if escape {
            return (None, true);
        }
        if step != 0 && !self.results.is_empty() {
            let last = self.results.len() as i64 - 1;
            self.selected = (self.selected as i64 + step).clamp(0, last) as usize;
            self.scroll_to_selected = true;
        }
        if tab && let Some(e) = self.results.get(self.selected).filter(|e| !e.id.starts_with("calc:")) {
            self.text = e.label.clone();
            self.fresh_cursor(ui.ctx());
        }
        if enter && let Some(e) = self.results.get(self.selected) {
            return (Some(e.clone()), false);
        }
        if let Some(e) = self.results.get(self.selected).filter(|e| e.kind == "window").cloned() {
            let at_end = self.cursor_at_end(ui.ctx());
            let (bring, shut) = ui.input_mut(|i| {
                let bring = i.consume_key(Modifiers::COMMAND, Key::Enter);
                // with the cursor in the middle of a word Delete is the search box's
                (bring, at_end && i.consume_key(Modifiers::NONE, Key::Delete))
            });
            if bring {
                let id = e.id.replacen("win:", "winhere:", 1);
                return (Some(Entry { id, ..e }), false);
            }
            if shut {
                self.drop_entry(&e.id);
                self.closed.push(e);
            }
        }

        // the head: the mark, the search box and the count, with a short accent tick under its left end
        let head = Rect::from_min_size(bx.min + vec2(1.0, 1.0), vec2(bx.width() - 2.0, HEAD_H));
        ui.painter().hline(head.x_range(), head.max.y - 0.5, p.line());
        paint::fill(
            ui.painter(),
            Rect::from_min_size(pos2(head.min.x, head.max.y - 1.0), vec2(56.0, 1.0)),
            0.0,
            &tokens,
            Role::Primary,
            1.0,
        );
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(head.shrink2(vec2(18.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 12.0;
        let (mark, _) = row.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
        paint::sparkle(row.painter(), mark.center(), 13.0, p.primary);
        let count = format!(
            "{}{} RESULT{}",
            self.total.min(MAX_SHOWN),
            if self.total > MAX_SHOWN { "+" } else { "" },
            if self.total == 1 { "" } else { "S" }
        );
        let count_galley = row
            .painter()
            .layout_job(Text::new(count).px(10.0).mono().spacing(0.06).tone(Tone::Muted).job(&tokens));
        let input_w = row.available_width() - count_galley.size().x - 12.0;
        let input_id = base_id().with("input");
        if std::mem::take(&mut self.fresh) || self.shown_for.is_none() {
            self.fresh_cursor(row.ctx());
        }
        let edit = TextEdit::singleline(&mut self.text)
            .id(input_id)
            .frame(egui::Frame::NONE)
            .font(tokens.font(16.0, Weight::Regular, false))
            .hint_text("Search everything…  type a sum, 5 km to mi, or remind me in 20m to …")
            .desired_width(input_w)
            .margin(egui::Margin::ZERO);
        let line = tokens.fs(16.0) * 1.3;
        let input_rect =
            Rect::from_min_size(pos2(row.cursor().min.x, head.center().y - line / 2.0), vec2(input_w, line));
        let response = row.put(input_rect, edit);
        if !response.has_focus() {
            response.request_focus();
        }
        // the list below already shows what was just typed
        self.refresh(extra);
        let (count_rect, _) = row.allocate_exact_size(count_galley.size(), Sense::hover());
        row.painter().galley(count_rect.min, count_galley, p.text_muted);

        // the list
        let list =
            Rect::from_min_max(pos2(bx.min.x + 7.0, head.max.y + 6.0), bx.max - vec2(7.0, FOOT_H + 7.0));
        let mut chosen = None;
        let mut list_ui = ui.new_child(UiBuilder::new().max_rect(list).layout(Layout::top_down(Align::Min)));
        let mouse = ui.input(|i| i.pointer.latest_pos());
        let mouse_moved = self.list_mouse.is_some() && mouse != self.list_mouse;
        self.list_mouse = mouse;
        if self.results.is_empty() {
            let text = "Nothing matches. Try a page, an action, a theme or a sum.";
            let galley =
                list_ui.painter().layout_job(Text::new(text).px(13.0).tone(Tone::Muted).job(&tokens));
            let said =
                list_ui.allocate_rect(Rect::from_center_size(list.center(), galley.size()), Sense::hover());
            said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
            list_ui.painter().galley(said.rect.min, galley, p.text_muted);
        }
        list_ui.set_clip_rect(list_ui.clip_rect().intersect(list.expand2(vec2(2.0, 0.0))));
        let scroll_to = std::mem::take(&mut self.scroll_to_selected).then_some(self.selected);
        let content_h = self.content_h();
        egui::ScrollArea::vertical()
            .id_salt(base_id().with("list"))
            .auto_shrink([false, false])
            .max_height(list.height())
            .show_viewport(&mut list_ui, |ui, seen| {
                let from = ui.min_rect().min;
                let width = ui.available_width();
                ui.set_min_height(content_h);
                if let Some(at) = scroll_to {
                    let row = Rect::from_min_size(from + vec2(0.0, self.row_y(at)), vec2(1.0, ROW_H));
                    // the heading of the first row comes into view with it
                    let above = if self.titles.iter().any(|(i, _)| *i == at) { TITLE_H } else { 0.0 };
                    ui.scroll_to_rect(row.with_min_y(row.min.y - above), None);
                }
                for (i, title) in &self.titles {
                    let y = self.row_y(*i) - TITLE_H;
                    if y + TITLE_H >= seen.min.y && y <= seen.max.y {
                        let job = caps(title).px(10.0).spacing(0.12).tone(Tone::Muted).job(&tokens);
                        let galley = ui.painter().layout_job(job);
                        let at = from + vec2(14.0, y + TITLE_H - galley.size().y - 4.0);
                        ui.painter().galley(at, galley, tokens.p.text_muted);
                    }
                }
                for i in 0..self.results.len() {
                    let y = self.row_y(i);
                    if y + ROW_H < seen.min.y || y > seen.max.y {
                        continue;
                    }
                    let rect = Rect::from_min_size(from + vec2(0.0, y), vec2(width, ROW_H));
                    let response = ui.interact(rect, base_id().with(("row", i)), Sense::click());
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if mouse_moved && self.selected != i {
                            self.selected = i;
                            ui.ctx().request_repaint();
                        }
                        if self.selected != i {
                            ui.painter().rect_filled(rect, (tokens.r() - 4.0).max(0.0), p.bg_card_hover);
                        }
                    }
                    let letters = self.letters.get(i).map_or(&[][..], Vec::as_slice);
                    let entry = &self.results[i];
                    // only what is on screen is looked up
                    let class;
                    let own = if entry.kind == "window" {
                        class = format!("class:{}", entry.hint.split(" · ").next().unwrap_or_default());
                        Some(class.as_str())
                    } else {
                        entry.id.strip_prefix("app:")
                    };
                    let icon = own.and_then(|target| self.icons.get(ui.ctx(), target)).map(TextureHandle::id);
                    paint_row(ui, &tokens, rect, entry, letters, i == self.selected, icon);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::ListItem, true, &self.results[i].label)
                    });
                    if response.clicked() {
                        chosen = Some(self.results[i].clone());
                    }
                }
            });

        // the foot with the keys
        let foot = Rect::from_min_max(pos2(bx.min.x + 1.0, bx.max.y - 1.0 - FOOT_H), bx.max - vec2(1.0, 1.0));
        let low = egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: (tokens.r() - 1.0).max(0.0) as u8,
            se: (tokens.r() - 1.0).max(0.0) as u8,
        };
        ui.painter().rect_filled(foot, low, p.bg_header);
        ui.painter().hline(foot.x_range(), foot.min.y + 0.5, p.line());
        let mut keys = ui.new_child(
            UiBuilder::new()
                .max_rect(foot.shrink2(vec2(18.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        keys.spacing_mut().item_spacing.x = 18.0;
        let window = self.results.get(self.selected).is_some_and(|e| e.kind == "window");
        let texts: &[&str] = if window {
            &["ENTER GO TO IT", "CTRL+ENTER BRING IT HERE", "DEL CLOSE IT"]
        } else {
            &["↑↓ MOVE", "ENTER RUN", "TAB FILL"]
        };
        for text in texts.iter().copied() {
            keys.add(Text::new(text).px(10.0).mono().spacing(0.04).tone(Tone::Muted));
        }
        keys.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(Text::new("ESC CLOSE").px(10.0).mono().spacing(0.04).tone(Tone::Muted));
        });
        (chosen, false)
    }

    /// Where a result is in the list, below the headings before it.
    fn row_y(&self, i: usize) -> f32 {
        ROW_H * i as f32 + TITLE_H * self.titles.iter().filter(|(at, _)| *at <= i).count() as f32
    }

    /// How tall all the results are; with none, the room for saying so.
    fn content_h(&self) -> f32 {
        if self.results.is_empty() { ROW_H * 2.0 } else { self.row_y(self.results.len() - 1) + ROW_H + 6.0 }
    }

    fn cursor_at_end(&self, ctx: &Context) -> bool {
        let state = egui::text_edit::TextEditState::load(ctx, base_id().with("input"));
        let at = state.and_then(|s| s.cursor.char_range()).map(|r| (r.primary.index, r.secondary.index));
        let end = CCursor::new(self.text.chars().count()).index;
        at.is_none_or(|at| at == (end, end))
    }

    /// Puts the text cursor at the end of what is in the box (it was typed on the overlay, or Tab filled it).
    fn fresh_cursor(&self, ctx: &Context) {
        let id = base_id().with("input");
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let end = CCursor::new(self.text.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::one(end)));
        state.store(ctx, id);
    }
}

fn paint_row(
    ui: &Ui,
    tokens: &Tokens,
    rect: Rect,
    entry: &Entry,
    letters: &[u32],
    selected: bool,
    own_icon: Option<egui::TextureId>,
) {
    let p = &tokens.p;
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, (tokens.r() - 4.0).max(0.0), p.primary_muted);
        let bar = Rect::from_min_size(pos2(rect.min.x, rect.min.y + 10.0), vec2(2.0, rect.height() - 20.0));
        paint::fill(painter, bar, 1.0, tokens, Role::Primary, 1.0);
    }
    let y = rect.center().y;
    let icon = Rect::from_center_size(pos2(rect.min.x + 24.0, y), vec2(18.0, 18.0));
    match own_icon {
        Some(texture) => {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture, icon.expand(1.0), all, egui::Color32::WHITE);
        }
        None => {
            let ink = if selected { p.primary_text } else { p.text_secondary };
            icon_of(entry).paint_line(painter, icon, ink);
        }
    }
    let elided = |mut job: egui::text::LayoutJob, width: f32| {
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        painter.layout_job(job)
    };
    let (group, keys) = entry.columns();
    let mut right = rect.max.x - 12.0;
    let pressed = matches!(entry.kind.as_str(), "action" | "item" | "page" | "settings" | "luminescent");
    if pressed && !keys.is_empty() {
        for key in keys.split('+').rev() {
            right -= key_cap_size(ui, key).x;
            let size = key_cap_size(ui, key);
            key_cap(ui, pos2(right, y - size.y / 2.0), key);
            right -= 4.0;
        }
        right -= 6.0;
    } else if !keys.is_empty() {
        let keys = elided(Text::new(keys).px(11.0).mono().tone(Tone::Muted).job(tokens), 170.0);
        right -= keys.size().x;
        painter.galley(pos2(right, y - keys.size().y / 2.0), keys, p.text_muted);
        right -= 10.0;
    }
    // the name goes first when there is not room for both
    let left = rect.min.x + 46.0;
    let plain = Text::new(&entry.label).px(13.5).format(tokens);
    let mut found = plain.clone();
    found.font_id = tokens.font(13.5, Weight::SemiBold, false);
    found.color = p.primary_text;
    let mut job = egui::text::LayoutJob::default();
    for (i, c) in entry.label.chars().enumerate() {
        let hit = letters.binary_search(&(i as u32)).is_ok();
        job.append(c.encode_utf8(&mut [0; 4]), 0.0, if hit { found.clone() } else { plain.clone() });
    }
    let wanted = painter.layout_job(job.clone()).size().x;
    if !group.is_empty() {
        let text = Text::new(group).px(9.5).medium().mono().spacing(0.06).tone(Tone::Muted);
        let room = (right - left - wanted - 30.0).min(220.0);
        if room > 40.0 {
            let galley = elided(text.job(tokens), room);
            let chip = Rect::from_min_size(
                pos2(right - galley.size().x - 14.0, y - 9.0),
                vec2(galley.size().x + 14.0, 18.0),
            );
            painter.rect_filled(chip, p.chip(5.0), alpha(p.text_primary, 0.06));
            painter.galley(pos2(chip.min.x + 7.0, y - galley.size().y / 2.0), galley, p.text_muted);
            right = chip.min.x - 12.0;
        }
    }
    let label = elided(job, (right - left).max(10.0));
    painter.galley(pos2(left, y - label.size().y / 2.0), label, p.text_primary);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_as_a_layer_takes_the_keys() {
        use crate::window::{Keyboard, Place, Screen};
        let screen = Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(2560.0, 1440.0)));
        let rect =
            Rect::from_min_size(pos2(944.0, 223.0), Look::default().size() + vec2(2.0 * GLOW, 2.0 * GLOW));
        let spec = layer_spec(&screen, rect);
        assert_eq!((spec.layer, spec.zone, spec.keyboard), (LAYER, -1, Keyboard::Exclusive));
        assert_eq!(spec.place, Place::At(rect));
        assert_eq!(LAYER, crate::window::Layer::Overlay, "above the panels and the overlay");
    }

    fn index() -> Vec<Entry> {
        vec![
            Entry::new("page:dashboard", "Open Dashboard", "Luminescent", "page"),
            Entry::new("page:themes", "Open Themes", "Luminescent", "page"),
            Entry::new("act:timer:stopwatch", "New stopwatch", "Timer / Stopwatch · Ctrl+Alt+T", "action"),
            Entry::new("theme:dark", "Theme: Dark", "active", "theme"),
            Entry::new("settings:timer", "Settings › Timer / Stopwatch", "settings", "settings"),
            Entry::new("lum:Restart Luminescent", "Restart Luminescent", "Luminescent", "luminescent"),
        ]
    }

    #[test]
    fn groups_and_keys_like_the_python_rows() {
        let e = index();
        assert_eq!(e[2].columns(), ("TIMER / STOPWATCH".into(), "Ctrl+Alt+T".into()));
        assert_eq!(e[3].columns(), ("THEME".into(), "ACTIVE".into()));
        assert_eq!(e[0].columns(), ("OVERLAY".into(), String::new()));
        assert_eq!(e[4].columns(), ("SETTINGS".into(), String::new()));
        assert_eq!(
            Entry::new("calc:result", "= 4", "2+2 · Enter copies", "calc").columns().1,
            "ENTER COPIES"
        );
    }

    #[test]
    fn an_empty_query_puts_the_recent_first() {
        let mut search = Search::new(index());
        let (found, total) = search.results("", &["theme:dark".into(), "gone:away".into()]);
        assert_eq!(total, 6);
        assert_eq!(found[0].id, "theme:dark");
        assert_eq!(found.len(), 6);
    }

    #[test]
    fn the_found_letters_of_a_name() {
        let mut search = Search::new(index());
        assert_eq!(search.letters("dash", "Open Dashboard"), [5, 6, 7, 8]);
        assert!(search.letters("", "Open Dashboard").is_empty());
        let e = index();
        assert_eq!(icon_of(&e[0]), IconShape::Dashboard);
        assert_eq!(icon_of(&e[2]), IconShape::of_section("timer"));
    }

    #[test]
    fn fuzzy_matches_rank_the_best_first() {
        let mut search = Search::new(index());
        let (found, _) = search.results("stopw", &[]);
        assert_eq!(found[0].id, "act:timer:stopwatch");
        let (found, total) = search.results("zzqx", &[]);
        assert!(found.is_empty() && total == 0);
        let (found, _) = search.results("open th", &[]);
        assert_eq!(found[0].id, "page:themes");
    }

    #[test]
    fn two_thousand_entries_search_within_the_budget() {
        let entries: Vec<Entry> = (0..2000)
            .map(|i| {
                Entry::new(
                    format!("item:{i}"),
                    format!("Item number {i} of the dashboard"),
                    "Work · Alt+1",
                    "item",
                )
            })
            .collect();
        let mut search = Search::new(entries);
        let started = std::time::Instant::now();
        let (found, _) = search.results("num 19", &[]);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        assert!(!found.is_empty());
        // PERFORMANCE.md: 5 ms a keystroke; a debug build is several times slower
        let budget = if cfg!(debug_assertions) { 60.0 } else { 5.0 };
        assert!(ms < budget, "{ms:.2} ms");
    }
}
