//! The Dashboard page (`ui/dashboard.py`): boxes of items, page boxes and picture boxes on every screen,
//! dragged, resized, folded, selected and tidied like icons on a desktop.
//!
//! Each screen is a window of its own, so the page is drawn once per screen with that screen's slot (see
//! `overlay::PageSlot`). The state that spans screens (the selection, a drag in progress, the undo of a tidy up)
//! lives in [`DashboardUi`]; the boxes' data lives in the `DashboardStore`, which the page changes only through
//! its acts at the end of a pass, never while it is still drawing from it.
//!
//! A drag that leaves its screen carries on: while the mouse button is held the origin window keeps getting
//! the mouse, so its position on the desktop says which screen a box or row is over, and the drop goes there.

pub mod app_picker;
mod boxes;
mod dialogs;
pub(crate) mod icons;
mod look;
mod menus;
mod script;
pub mod tidy;
mod undo;
mod widget;

pub use look::BoxLook;
pub use widget::WidgetData;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align2, Context, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use lum_core::dashboard::{DashboardStore, GAP, HEADER_H, ORIGIN, PAGE_H, PAGE_MIN, PAGE_W, ToolSource};
use serde_json::{Value, json};

use crate::overlay::nav::Side;
use crate::overlay::{PageFrame, PageSlot};
use crate::paint;
use crate::theme::{Tokens, Tone, alpha};
use crate::themes::pictures::Pictures;
use crate::widgets::{Button, EmptyState, IconShape};
use crate::window::Screen;

use dialogs::Ask;
pub use dialogs::ItemDialog;

/// How long Undo stays on the toolbar after a tidy up.
const UNDO_FOR: Duration = Duration::from_secs(12);

/// Draws a page that is a box on the dashboard: its key and the room it has.
pub type SubPage<'a> = dyn FnMut(&mut Ui, &str, Rect) -> PageFrame + 'a;

/// What the page needs from the settings and the rest of the app each frame.
pub struct Env<'a> {
    /// `dashboard.snap`: the grid boxes snap to while moving, 0 for pixel by pixel.
    pub snap: i64,
    pub tidy_style: &'a str,
    pub tidy_order: &'a str,
    pub show_icons: bool,
    pub safe_mode: bool,
    pub is_running: &'a dyn Fn(&str) -> bool,
    /// What already uses a hotkey (the hotkey manager's owner), for the item dialog's warning.
    pub key_owner: &'a dyn Fn(&str) -> Option<String>,
    /// The modules' actions, for the Tools tab of a new dashboard.
    pub tools: &'a [ToolSource],
    /// `dashboard.align_guides`: with the grid off, moved boxes line up with the others (Alt to skip), Shift
    /// keeps them on one axis and the arrow keys nudge the selected ones.
    pub guides: bool,
    /// `dashboard.single_click_run`
    pub single_click: bool,
    /// "Run 12 times, last Tue 14:30" for an item that has been run (`dashboard.run_stats`).
    pub run_stats: &'a dyn Fn(&str) -> Option<String>,
    /// The tips at the end of the toolbar are written out, not behind a "?" (`ui.dock_hints`).
    pub hints: Hints,
    pub toolbar: Toolbar,
    /// `dashboard.undo_steps`, 0 for no undo.
    pub undo_steps: usize,
    /// `dashboard.app_picker`: installed apps can be picked from a list.
    pub app_picker: bool,
    /// How boxes look when they do not say it themselves (Settings → Dashboard & Scripts).
    pub look: BoxLook,
    pub widgets: &'a WidgetData,
    /// Caelestia can lock the screen, and `dashboard.lock_screen_button` wants a button for it on the toolbar.
    pub lock_screen: bool,
}

/// Where the toolbar is (`dashboard.toolbar_position`) and whether it waits at the edge until the mouse comes
/// (`dashboard.toolbar_autohide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toolbar {
    pub side: Side,
    pub hides: bool,
}

impl Default for Toolbar {
    fn default() -> Toolbar {
        Toolbar { side: Side::Bottom, hides: false }
    }
}

/// How a toolbar shows its tips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hints {
    #[default]
    Shown,
    /// Behind a "?".
    Folded,
    Never,
}

/// Between two groups of the toolbar.
fn dock_rule(ui: &mut Ui, tall: bool) {
    if tall {
        ui.add_space(4.0);
    } else {
        crate::widgets::vrule(ui, 18.0);
    }
}

/// The tip at the end of a toolbar, with as much air to its right as the first button has inside it.
pub(crate) fn dock_hint(ui: &mut Ui, text: &str, hints: Hints) {
    match hints {
        Hints::Shown => {
            ui.add(crate::text::Text::new(text).px(12.0).tone(Tone::Muted));
            ui.add_space(3.0);
        }
        Hints::Folded => {
            ui.add(crate::widgets::IconButton::new("?").size(24.0).font_px(12.0).ghost().tooltip(text));
        }
        Hints::Never => {}
    }
}

/// What the app has to do after a frame of the page.
#[derive(Debug, Default)]
pub struct Out {
    /// Something the toolbar's tips are about was done: a box moved, a menu opened.
    pub hint_used: bool,
    /// Items to run, with arguments that replace their own ("Run with arguments…").
    pub run: Vec<(String, Option<String>)>,
    /// Items to run at once, without hiding the overlay: the arguments an item asked for.
    pub run_now: Vec<(String, Option<String>)>,
    pub stop: Vec<String>,
    /// Folders to open a terminal in.
    pub terminal_here: Vec<String>,
    pub reveal: Vec<String>,
    /// Desktop notices: title and text.
    pub notify: Vec<(String, String)>,
    /// Settings the page changed (the snap grid, how to tidy up).
    pub settings: Vec<(String, Value)>,
    pub hide_overlay: bool,
    /// Lock the screen once the overlay is gone.
    pub lock_screen: bool,
    /// Lock, sleep, restart or shut down, once the overlay is gone.
    pub power: Option<&'static str>,
    pub open_page: Option<String>,
    /// Hotkeys must not fire while a key is being recorded.
    pub suspend_keys: Option<bool>,
    /// The name of the board that was switched to, for the `dashboard.switched` event.
    pub switched: Option<String>,
}

/// A change to the store, made after the pass.
#[derive(Debug)]
enum Act {
    Geometry(String, Vec<(&'static str, Value)>),
    Fold(Vec<String>, bool),
    Run(String, Option<String>),
    DeleteItem(String),
    MoveItem { id: String, to_tab: String, delta: i64, index: i64 },
    SortTab(String),
    MoveToBoard(Vec<String>, String),
    PlaceBoxes { boxes: Vec<(String, i64, i64)>, screen: String },
    SwitchBoard(String),
    MoveBoard(String, i64),
    SetPin(String, String),
    SetLocked(bool),
    SetSetting(&'static str, Value),
    RestoreTools { x: i64, y: i64, board: String, screen: String },
    AddPaths { tab: String, paths: Vec<String>, index: i64 },
    AddWidgets { kinds: Vec<&'static str>, at: Pos2, screen: String, board: String },
    AddPage { key: String, at: Pos2, screen: String, board: String, size: Vec2 },
    Ask(Ask),
    EditItem { id: String, focus: dialogs::Focus },
    NewItem { tab: String, kind: &'static str, index: i64 },
    NewHeading { tab: String, index: i64 },
    AddSeparator { tab: String, index: i64 },
    AddFiles(String),
    ChoosePicture { at: Pos2, screen: String, board: String },
    ChangePicture(String),
    Tidy(Option<String>),
    Undo,
    Redo,
    AddApps { tab: String, index: i64 },
    ExportBoard(String),
    ImportBoard,
    SelectAll,
    Remove(Vec<String>),
}

/// Where a box was when a drag of it began.
#[derive(Debug, Clone)]
struct Origin {
    id: String,
    x: i64,
    y: i64,
    w: i64,
}

#[derive(Debug, Clone)]
struct BoxDrag {
    lead: String,
    boxes: Vec<Origin>,
    /// The mouse on the desktop when it started, and where it grabbed the lead box.
    start: Pos2,
    grab: Vec2,
    /// The screen it began on, which keeps getting the mouse until the button is let go.
    screen: String,
    moved: bool,
}

#[derive(Debug, Clone)]
struct RowDrag {
    id: String,
    name: String,
    screen: String,
}

/// Something drawn on a screen last frame: where drags, drops, selection and tidy up look for boxes.
#[derive(Debug, Clone)]
struct Drawn {
    id: String,
    screen: String,
    rect: Rect,
    desktop: Rect,
    /// A tab of items, which takes rows and files.
    items: bool,
    collapsed: bool,
    /// Each row or tile on the desktop, for where a drop lands.
    rows: Vec<Rect>,
}

#[derive(Debug, Default)]
pub struct DashboardUi {
    selected: Vec<String>,
    drag: Option<BoxDrag>,
    row_drag: Option<RowDrag>,
    /// Where each box being dragged is now, and where it glides from after a tidy up.
    drag_pos: HashMap<String, (i64, i64)>,
    /// The other screen a drag has carried the boxes to: they are drawn there, not where they came from.
    drag_on: Option<String>,
    /// How far the alignment guides have pulled the dragged box, eased so it never jumps.
    guide_pull: Vec2,
    /// The alignment guides of this frame's drag, in the `Ui`'s coordinates.
    guide_lines: Vec<[Pos2; 2]>,
    band: Option<(String, Pos2, Vec<String>)>,
    /// Until when the toolbar offers to undo the last change.
    offer: Option<Instant>,
    app_picker: Option<(String, i64, app_picker::AppPicker)>,
    search: String,
    /// Which of the items the search found Enter runs (the arrow keys pick it).
    match_at: usize,
    pointer: Option<Pos2>,
    frame: u64,
    drawn: Vec<Drawn>,
    drawn_now: Vec<Drawn>,
    sizes: HashMap<String, (f32, f32)>,
    dock: Option<Rect>,
    dock_side: Option<Side>,
    /// Where it was drawn last, in the window's coordinates, and whether it is out.
    dock_at: Option<Rect>,
    dock_open: bool,
    /// The search box on it has the keyboard.
    search_used: bool,
    chrome_bottom: f32,
    host: String,
    /// The box last pressed, drawn above the rest.
    top: Option<String>,
    ask: Option<(Ask, crate::dialog::AskDialog)>,
    item_dialog: Option<ItemDialog>,
    /// The screen dialogs and menus open on: the last one clicked.
    ctx_screen: String,
    pictures: Option<Pictures>,
    gifs: crate::gif::Gifs,
    icons: icons::Icons,
    glides: HashMap<String, (Vec2, f64)>,
    /// The screen each box was on last, and since when a box that came later has been there: those fade in.
    known: HashMap<String, String>,
    appeared: HashMap<String, f64>,
    /// Frames drawn since the overlay opened.
    frames: u64,
    /// The item whose menu was opened from the keyboard, beside its row and not at the mouse.
    key_menu: Option<String>,
    /// The item to give the focus on this frame.
    focus_row: Option<String>,
    resize: Option<boxes::Resize>,
    scripts: script::Scripts,
    script_dialog: Option<script::ScriptDialog>,
    volume: widget::Volume,
    /// Where the volume slider was dragged to, until the sound server is asked for it.
    volume_wanted: Option<f64>,
    /// A power button that was clicked once, and when.
    power_asked: Option<(&'static str, f64)>,
    /// Screen name to the board pinned to it, for boxes added there.
    pins: HashMap<String, String>,
    /// A page box has a dialog of its own open.
    page_busy: bool,
    /// Where the canvas menu was asked for.
    menu_at: Option<Pos2>,
    picked: Arc<std::sync::Mutex<Vec<(dialogs::Pick, String)>>>,
    out: Out,
    acts: Vec<Act>,
}

fn base_id() -> Id {
    Id::unique("lum-dashboard")
}

impl DashboardUi {
    /// What the app has to do now; take it after every frame of the page.
    pub fn take_out(&mut self) -> Out {
        std::mem::take(&mut self.out)
    }

    /// A dialog of the page has the keyboard.
    pub fn busy(&self) -> bool {
        self.ask.is_some()
            || self.script_dialog.is_some()
            || self.item_dialog.is_some()
            || self.app_picker.is_some()
    }

    /// Opens the window for a new item, in the first box of items there is, or asks for a box to put it in.
    pub fn add_first_item(&mut self, store: &DashboardStore) {
        let tab = store.active_board().tabs().find(|t| t.kind() == "items").map(|t| t.id().to_owned());
        self.acts.push(match tab {
            Some(tab) => Act::NewItem { tab, kind: "item", index: -1 },
            None => Act::Ask(Ask::NewTab {
                at: pos2(ORIGIN.0 as f32, ORIGIN.1 as f32),
                screen: self.host.clone(),
                board: String::new(),
            }),
        });
    }

    /// The overlay hid: the search clears, the selection and any half-made drag go. Gives back whether keys were
    /// suspended for a recording, which ends here.
    pub fn hidden(&mut self) -> bool {
        self.search.clear();
        self.drag = None;
        self.row_drag = None;
        self.band = None;
        self.selected.clear();
        self.resize = None;
        self.known.clear();
        self.appeared.clear();
        self.frames = 0;
        self.scripts.opened();
        self.key_menu = None;
        self.forget_drag_place();
        self.icons.forget_facts();
        self.item_dialog.as_mut().is_some_and(|d| std::mem::take(&mut d.recording))
    }

    /// Forgets everything (the overlay was rebuilt after a failure).
    pub fn reset(&mut self) {
        *self = DashboardUi::default();
    }

    /// Draws the page on one screen. Call it for every screen the overlay is on; the first call of a pass for
    /// the switcher's screen sets up the pass.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        slot: &PageSlot<'_>,
        store: &mut DashboardStore,
        env: &Env<'_>,
        sub: &mut SubPage<'_>,
    ) -> PageFrame {
        let ctx = ui.ctx().clone();
        let host = slot.extra_screen.is_none();
        self.begin_pass(&ctx, slot, host);
        let tokens = Tokens::of(&ctx);
        let mut cx = Cx {
            env,
            slot,
            tokens,
            host,
            q: self.search.trim().to_lowercase(),
            locked: store.locked(),
            pick: None,
        };
        if !cx.q.is_empty() {
            let found = self.matches(store, &cx.q);
            self.match_at = self.match_at.min(found.len().saturating_sub(1));
            cx.pick = found.into_iter().nth(self.match_at);
        }
        // dialogs open where the last click was
        if ui.input(|i| i.pointer.any_pressed()) {
            self.ctx_screen = slot.screen.to_owned();
        }

        self.pins = slot
            .screens
            .iter()
            .filter(|s| s.name != self.host)
            .filter_map(|s| store.screen_board(&s.name).map(|b| (s.name.clone(), b.id().to_owned())))
            .collect();
        self.track_pointer(ui, slot);
        let bg = ui.interact(slot.canvas, base_id().with(("canvas", slot.screen)), Sense::click_and_drag());
        self.select_band(ui, &bg, slot);
        self.drag_boxes(ui, &cx);
        let ids = self.tabs_here(store, slot);
        for id in &ids {
            self.draw_box(ui, store, &mut cx, sub, id);
        }
        self.paint_guides(ui, &cx);
        self.paint_band(ui, slot);
        if ids.is_empty() && host {
            self.empty_notice(ui, store, &cx);
        }
        self.drop_files(ui, &cx);
        self.row_ghost(ui, &cx);
        if bg.secondary_clicked() {
            self.menu_at = bg.interact_pointer_pos();
        }
        bg.context_menu(|ui| {
            let mut acts = Vec::new();
            self.out.hint_used |= bg.secondary_clicked();
            self.canvas_menu(ui, store, &cx, &mut acts);
            self.acts.extend(acts);
        });
        if host {
            self.dock(ui, store, &cx);
        }
        self.keys(ui, store, env.guides && !cx.locked, env.snap, slot);
        self.dialogs(ui.ctx(), slot, store, env);
        self.apply(ui.ctx(), store, env, slot);
        if self.drag.is_none() {
            // Only now that the store has the new place. Letting go used to forget it before the boxes were
            // drawn, so for one frame a dropped box was back where it came from.
            self.forget_drag_place();
        }
        PageFrame { busy: self.busy() || self.page_busy }
    }

    fn begin_pass(&mut self, ctx: &Context, slot: &PageSlot<'_>, host: bool) {
        // the main window's count: each screen's overlay has one of its own, and with two screens the boxes of
        // the other one were forgotten halfway through a frame
        let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
        if frame != self.frame {
            self.frame = frame;
            self.frames += 1;
            self.drawn = std::mem::take(&mut self.drawn_now);
            let drawn = &self.drawn;
            self.known.retain(|id, _| drawn.iter().any(|d| d.id == *id));
        }
        if host {
            self.page_busy = false;
            self.chrome_bottom = slot.chrome_bottom;
            self.host = slot.screen.to_owned();
        }
        if self.ctx_screen.is_empty() {
            self.ctx_screen = slot.screen.to_owned();
        }
        if self.offer.is_some_and(|until| until <= Instant::now()) {
            self.offer = None;
        }
        if let Some(until) = self.offer {
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
        }
    }

    /// Where a drag has the box `id` right now (canvas coordinates), while one is going on.
    pub fn dragged_to(&self, id: &str) -> Option<(i64, i64)> {
        self.drag_pos.get(id).copied()
    }

    /// Where the box `id` was last drawn, on the desktop, and on which screen.
    pub fn drawn_at(&self, id: &str) -> Option<(&str, Rect)> {
        let last = self.drawn_now.iter().rev().chain(self.drawn.iter().rev()).find(|d| d.id == id)?;
        Some((&last.screen, last.desktop))
    }

    fn forget_drag_place(&mut self) {
        self.drag_pos.clear();
        self.drag_on = None;
        self.guide_pull = Vec2::ZERO;
    }

    /// The mouse on the desktop while something is being dragged. It comes from egui alone, the same source the
    /// drag's start came from: asking Hyprland as well cost a socket round trip per frame, and on any frame the
    /// answer was late the two disagreed and the box jumped for a frame. The screen a drag began on keeps getting
    /// the mouse until the button is let go (the compositor's implicit grab), even over another monitor, so its
    /// window's pointer, moved to the desktop, is enough.
    fn track_pointer(&mut self, ui: &Ui, slot: &PageSlot<'_>) {
        if self.drag.is_none() && self.row_drag.is_none() {
            self.pointer = None;
            return;
        }
        let owner = self.drag.as_ref().map(|d| d.screen.as_str());
        if owner.is_some_and(|screen| screen != slot.screen) {
            return;
        }
        if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
            self.pointer = Some(at + slot.to_desktop);
        }
        ui.ctx().request_repaint();
    }

    fn screen_at<'s>(&self, slot: &'s PageSlot<'_>, desktop: Pos2) -> Option<&'s Screen> {
        slot.screens.iter().find(|s| s.rect.contains(desktop) && (!slot.alone || s.name == slot.screen))
    }

    /// The boxes this screen shows. The switcher's screen always shows the active board, with the boxes put on
    /// other screens left out; another screen shows the board pinned to it, else the active board's boxes that
    /// are on it. Boxes a drag has carried to another screen are shown there.
    fn tabs_here(&self, store: &DashboardStore, slot: &PageSlot<'_>) -> Vec<String> {
        let mut ids = self.saved_here(store, slot);
        if let Some(on) = &self.drag_on {
            ids.retain(|id| !self.drag_pos.contains_key(id));
            if on == slot.screen {
                let mut carried: Vec<String> = self.drag_pos.keys().cloned().collect();
                carried.sort();
                ids.extend(carried);
            }
        }
        ids
    }

    fn saved_here(&self, store: &DashboardStore, slot: &PageSlot<'_>) -> Vec<String> {
        let host = slot.extra_screen.is_none();
        let all = |board: lum_core::dashboard::BoardView<'_>| {
            board.tabs().map(|t| t.id().to_owned()).collect::<Vec<_>>()
        };
        if !host && let Some(board) = store.screen_board(slot.screen) {
            return all(board);
        }
        let names: Vec<&str> = slot.screens.iter().map(|s| s.name.as_str()).collect();
        let active = store.active_board();
        // the active board pinned to another screen lives there entirely
        if store.pinned_screens(active.id()).iter().any(|s| names.contains(&s.as_str()) && *s != self.host) {
            return Vec::new();
        }
        let mut ids: Vec<String> = active
            .tabs()
            .filter(|t| {
                let on = t.screen();
                if host {
                    let pinned_away = on != self.host && store.screen_board(on).is_some();
                    on.is_empty() || on == slot.screen || !names.contains(&on) || pinned_away
                } else {
                    on == slot.screen
                }
            })
            .map(|t| t.id().to_owned())
            .collect();
        // the box last pressed goes on top, and boxes being dragged above that
        if let Some(top) = &self.top
            && let Some(i) = ids.iter().position(|id| id == top)
        {
            let id = ids.remove(i);
            ids.push(id);
        }
        ids.sort_by_key(|id| self.drag.as_ref().is_some_and(|d| d.boxes.iter().any(|b| &b.id == id)));
        ids
    }

    fn empty_notice(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &Cx<'_>) {
        let tokens = Tokens::of(ui.ctx());
        let active = store.active_board();
        let away = store.pinned_screens(active.id());
        if away.is_empty() && !cx.locked {
            self.first_steps(ui, cx);
            return;
        }
        let slot = cx.slot;
        let text = if away.is_empty() {
            "This dashboard is empty, and its layout is locked.".to_owned()
        } else {
            format!(
                "“{}” is shown on {}. Switch to another dashboard for this screen.",
                active.name(),
                away.join(", ")
            )
        };
        let galley = ui.painter().layout_no_wrap(
            text,
            tokens.font(13.0, crate::fonts::Weight::Regular, false),
            tokens.p.text_primary,
        );
        let at = pos2(
            slot.area.center().x - galley.size().x / 2.0,
            slot.canvas.min.y + slot.canvas.height() / 3.0,
        );
        crate::overlay::backing::words(ui, at, galley, &tokens);
    }

    /// A new dashboard offers what people put on one first.
    fn first_steps(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let area = cx.slot.area;
        let size = vec2(430.0, 230.0).min(area.size() - vec2(24.0, 24.0));
        let at = pos2(area.center().x, area.min.y + area.height() * 0.42);
        let card = Rect::from_center_size(at, size);
        paint::fill(ui.painter(), card, cx.tokens.r(), &cx.tokens, crate::theme::Role::BgCard, 1.0);
        ui.painter().rect_stroke(card, cx.tokens.r(), cx.tokens.p.line(), egui::StrokeKind::Inside);
        let empty = EmptyState::new(IconShape::Dashboard, "This dashboard is empty")
            .text("Start with one of these, or right-click anywhere for more.")
            .button(Button::primary("Tab of items"))
            .button(Button::new("Picture"))
            .button(Button::new("Widgets"));
        let mut room = ui.new_child(egui::UiBuilder::new().max_rect(card.shrink(8.0)));
        let Some(chosen) = empty.show(&mut room) else { return };
        let (at, screen) = (self.free_spot(cx.slot), cx.slot.screen.to_owned());
        let board = self.board_for(&screen);
        self.acts.push(match chosen {
            0 => Act::Ask(Ask::NewTab { at, screen, board }),
            1 => Act::ChoosePicture { at, screen, board },
            _ => {
                let kinds = vec!["clock", "month", "upcoming", "media", "system"];
                Act::AddWidgets { kinds, at, screen, board }
            }
        });
    }

    // ── selection ───────────────────────────────────────────────────────

    fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id)
    }

    fn toggle_selected(&mut self, id: &str) {
        if let Some(i) = self.selected.iter().position(|s| s == id) {
            self.selected.remove(i);
        } else {
            self.selected.push(id.to_owned());
        }
    }

    /// A drag on empty space draws a band and selects what it touches, like a desktop.
    fn select_band(&mut self, ui: &mut Ui, bg: &egui::Response, slot: &PageSlot<'_>) {
        let add = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        if bg.clicked() && !add {
            self.selected.clear();
        }
        if bg.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            if !add {
                self.selected.clear();
            }
            self.band = Some((slot.screen.to_owned(), from, self.selected.clone()));
        }
        let Some((screen, from, base)) = self.band.clone() else { return };
        if screen != slot.screen {
            return;
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.band = None;
            return;
        }
        let Some(to) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let band = Rect::from_two_pos(from, to);
        let mut picked = base;
        for d in self.drawn.iter().filter(|d| d.screen == slot.screen && d.rect.intersects(band)) {
            if !picked.contains(&d.id) {
                picked.push(d.id.clone());
            }
        }
        self.selected = picked;
    }

    /// After the boxes, or it went under them.
    fn paint_band(&self, ui: &Ui, slot: &PageSlot<'_>) {
        let Some((_, from, _)) = self.band.as_ref().filter(|(screen, _, _)| screen == slot.screen) else {
            return;
        };
        let Some(to) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let band = Rect::from_two_pos(*from, to);
        let tokens = Tokens::of(ui.ctx());
        ui.painter().rect_filled(band, tokens.p.chip(4.0), alpha(tokens.p.primary, 0.14));
        ui.painter().rect_stroke(
            band,
            tokens.p.chip(4.0),
            Stroke::new(1.0, tokens.p.primary),
            StrokeKind::Inside,
        );
    }

    /// An arrow with nothing chosen goes to the first item; from there the arrows go from row to row.
    fn first_row(&mut self, ui: &mut Ui, store: &DashboardStore, slot: &PageSlot<'_>) {
        let arrows = [Key::ArrowDown, Key::ArrowRight, Key::ArrowUp, Key::ArrowLeft];
        if let Some(id) = self.focus_row.take() {
            ui.memory_mut(|m| m.request_focus(boxes::row_id(&id)));
            return;
        }
        if !self.selected.is_empty() || !ui.input(|i| arrows.iter().any(|k| i.key_pressed(*k))) {
            return;
        }
        let mut boxes: Vec<&Drawn> =
            self.drawn_now.iter().filter(|d| d.items && !d.collapsed && d.screen == slot.screen).collect();
        boxes.sort_by_key(|d| (d.rect.min.y as i64 / 40, d.rect.min.x as i64));
        let mut items = boxes
            .iter()
            .filter_map(|d| store.tab(&d.id))
            .flat_map(|t| t.items().filter(|i| i.runnable()).map(|i| i.id().to_owned()).collect::<Vec<_>>());
        if let Some(id) = items.next() {
            ui.input_mut(|i| {
                for key in arrows {
                    i.consume_key(Modifiers::NONE, key);
                }
            });
            // on the next frame: egui moves the focus on by this same key press at the end of this one
            self.focus_row = Some(id);
            ui.ctx().request_repaint();
        }
    }

    fn keys(&mut self, ui: &mut Ui, store: &DashboardStore, nudge_on: bool, grid: i64, slot: &PageSlot<'_>) {
        if self.busy() || ui.ctx().memory(|m| m.focused().is_some()) {
            return;
        }
        let (delete, all, redo, undo, escape) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::CTRL, Key::A),
                // before the plain one, which would take it as well
                i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::CTRL, Key::Y),
                i.consume_key(Modifiers::CTRL, Key::Z),
                !self.selected.is_empty() && i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if slot.extra_screen.is_none() {
            self.first_row(ui, store, slot);
        }
        if nudge_on && !self.selected.is_empty() && self.drag.is_none() {
            self.nudge(ui, store, grid, slot);
        }
        if delete && !self.selected.is_empty() {
            self.acts.push(Act::Remove(self.selected.clone()));
        }
        if all {
            self.acts.push(Act::SelectAll);
        }
        if undo {
            self.acts.push(Act::Undo);
        }
        if redo {
            self.acts.push(Act::Redo);
        }
        if escape {
            self.selected.clear();
        }
    }

    /// The arrow keys move the selected boxes by a pixel, or by the grid with Shift.
    fn nudge(&mut self, ui: &mut Ui, store: &DashboardStore, grid: i64, slot: &PageSlot<'_>) {
        let step = |shift: bool| if shift { grid.max(1) } else { 1 };
        let (dx, dy) = ui.input_mut(|i| {
            let mut d = (0, 0);
            for shift in [false, true] {
                let mods = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
                let s = step(shift);
                if i.consume_key(mods, Key::ArrowLeft) {
                    d.0 -= s;
                }
                if i.consume_key(mods, Key::ArrowRight) {
                    d.0 += s;
                }
                if i.consume_key(mods, Key::ArrowUp) {
                    d.1 -= s;
                }
                if i.consume_key(mods, Key::ArrowDown) {
                    d.1 += s;
                }
            }
            d
        });
        if (dx, dy) == (0, 0) {
            return;
        }
        for id in self.selected.clone() {
            let Some(tab) = store.tab(&id) else { continue };
            // from where it is drawn, and no further than it can be drawn: past the edge the arrow the other way
            // did nothing for as many presses
            let own = self.drawn.iter().find(|d| d.id == id);
            let canvas = own
                .filter(|d| d.screen != slot.screen)
                .and_then(|d| slot.screens.iter().find(|s| s.name == d.screen))
                .map_or(slot.canvas, |s| {
                    crate::overlay::layout_rect(Rect::from_min_size(Pos2::ZERO, s.rect.size()), s)
                });
            let w = own.map_or(tab.w(), |d| d.rect.width() as i64);
            let (x, y) = Self::clamp(canvas, tab.x(), tab.y(), w);
            let (x, y) = Self::clamp(canvas, x + dx, y + dy, w);
            self.acts.push(Act::Geometry(id, vec![("x", json!(x)), ("y", json!(y))]));
        }
    }

    // ── the toolbar ────────────────────────────────────────────────────

    /// The pill in the middle of an edge of the switcher's screen: dashboards, add, tidy up, lock, search.
    fn dock(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &Cx<'_>) {
        let tokens = cx.tokens.clone();
        let (canvas, slot, side) = (cx.slot.canvas, cx.slot, cx.env.toolbar.side);
        let (at, pivot, away) = match side {
            Side::Bottom => {
                let at = pos2(slot.area.center().x, canvas.max.y - 28.0 - slot.bar_below);
                (at, Align2::CENTER_BOTTOM, vec2(0.0, 1.0))
            }
            Side::Top => {
                let at = pos2(slot.area.center().x, slot.area.min.y + slot.bar_above + 14.0);
                (at, Align2::CENTER_TOP, vec2(0.0, -1.0))
            }
            Side::Left => {
                (pos2(slot.area.min.x + 14.0, slot.area.center().y), Align2::LEFT_CENTER, vec2(-1.0, 0.0))
            }
            Side::Right => {
                (pos2(slot.area.max.x - 14.0, slot.area.center().y), Align2::RIGHT_CENTER, vec2(1.0, 0.0))
            }
        };
        let shown = self.dock_shown(ui, cx, at, away);
        if shown <= 0.0 {
            self.dock = None;
            return;
        }
        let tall = matches!(side, Side::Left | Side::Right);
        let mut acts: Vec<Act> = Vec::new();
        let frame = egui::Frame::new()
            .fill(alpha(tokens.p.bg_card, 0.96))
            .stroke(tokens.p.line())
            .corner_radius(tokens.rb() + 4.0)
            .inner_margin(egui::Margin::same(5));
        let area = egui::Area::new(base_id().with("dock"))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(at + away * 18.0 * (1.0 - shown))
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(shown);
                frame.show(ui, |ui| {
                    if tall {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.vertical(|ui| self.dock_items(ui, store, cx, &mut acts));
                    } else {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.horizontal(|ui| self.dock_items(ui, store, cx, &mut acts));
                    }
                });
            });
        if self.dock_side != Some(side) {
            // it is centred with the size it had on the frame before
            ui.ctx().request_repaint();
        }
        self.dock_at = Some(area.response.rect);
        self.dock_side = Some(side);
        // one that hides lies on the boxes for a moment and takes no room from them
        self.dock = (!cx.env.toolbar.hides).then(|| area.response.rect.translate(-canvas.min.to_vec2()));
        self.acts.extend(acts);
    }

    /// How far the toolbar has come out, 0 to 1. One that hides comes when the mouse touches its edge, and stays while
    /// it is used. `at` is its place and `away` the way to the edge.
    fn dock_shown(&mut self, ui: &mut Ui, cx: &Cx<'_>, at: Pos2, away: Vec2) -> f32 {
        let id = base_id().with("dock-shown");
        if !cx.env.toolbar.hides {
            self.dock_open = true;
            return crate::anim::small(ui.ctx(), id, 1.0);
        }
        // up to the edge, where a mouse that is thrown there ends
        let along = vec2(away.y.abs(), away.x.abs());
        let edge = Rect::from_two_pos(at + away * 60.0 - along * 260.0, at + away * 2.0 + along * 260.0);
        let used = self.dock_at.filter(|_| self.dock_open).map(|r| r.expand(18.0));
        let there = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| edge.contains(p) || used.is_some_and(|r| r.contains(p)));
        let busy = self.offer.is_some()
            || !self.search.is_empty()
            || self.search_used
            || (self.dock_open && egui::Popup::is_any_open(ui.ctx()));
        self.dock_open = there || busy;
        let shown = crate::anim::small(ui.ctx(), id, f32::from(self.dock_open));
        if shown < 1.0 {
            // so it can be found
            let mark = Rect::from_center_size(at + away * 8.0, vec2(4.0, 4.0) + along * 52.0);
            let colour = crate::theme::alpha(cx.tokens.p.text_muted, 0.7 * (1.0 - shown));
            ui.painter().rect_filled(mark, 2.0, colour);
        }
        shown
    }

    /// Where the first box goes on a screen: below the clock, and beside or below the toolbar.
    fn start_of(&self, on_host: bool) -> (i64, i64) {
        let dock = self.dock.filter(|_| on_host);
        let below = match dock {
            Some(d) if self.dock_side == Some(Side::Top) => self.chrome_bottom.max(d.max.y),
            _ => self.chrome_bottom,
        };
        let (x, y) = tidy::start_of(on_host, below);
        match dock {
            Some(d) if self.dock_side == Some(Side::Left) => {
                (x.max(lum_core::dashboard::snap_to(f64::from(d.max.x) + 24.0, 8)), y)
            }
            _ => (x, y),
        }
    }

    /// What the toolbar takes at the right edge.
    fn dock_on_the_right(&self, on_host: bool) -> i64 {
        match self.dock {
            Some(d) if on_host && self.dock_side == Some(Side::Right) => (d.width() + 48.0) as i64,
            _ => 0,
        }
    }

    fn dock_items(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &Cx<'_>, acts: &mut Vec<Act>) {
        use crate::widgets::{Button, SplitButton, TextInput, tip};
        let tall = matches!(cx.env.toolbar.side, Side::Left | Side::Right);
        let locked = cx.locked;
        self.boards_bar(ui, store, cx, acts);
        let add = ui.add(Button::new("+ Add"));
        tip(add.clone(), "A new tab of items, or a page (Themes, Settings, Clipboard…) as a box");
        egui::Popup::menu(&add).show(|ui| self.add_menu(ui, store, cx, None, acts));
        let (tidy, more) = SplitButton::new("Tidy up", "How Tidy up arranges the boxes")
            .variant(crate::widgets::Variant::Ghost)
            .show(ui);
        tip(
            tidy.clone(),
            "Line the boxes up (only the selected ones if any are selected). The arrow next to it picks how; Ctrl+Z puts them back.",
        );
        if tidy.clicked() {
            acts.push(Act::Tidy(None));
        }
        tip(more.clone(), "How Tidy up arranges the boxes");
        egui::Popup::menu(&more).show(|ui| self.tidy_menu(ui, store, cx, acts));
        if let Some(done) = store.undo_label().filter(|_| self.offer.is_some()) {
            let undo = ui.add(Button::ghost("↶ Undo"));
            tip(undo.clone(), format!("{done}. Ctrl+Z takes it back, Ctrl+Shift+Z does it again."));
            if undo.clicked() {
                acts.push(Act::Undo);
            }
        }
        let lock =
            ui.add(Button::ghost(if locked { "🔒 Layout locked" } else { "🔓 Lock layout" }).checked(locked));
        tip(
            lock.clone(),
            if locked {
                "Unlock to move boxes and items again"
            } else {
                "Lock the layout: no moving boxes or dragging items"
            },
        );
        if lock.clicked() {
            acts.push(Act::SetLocked(!locked));
        }
        dock_rule(ui, tall);
        let search = ui.add(
            TextInput::new(&mut self.search)
                .search()
                .hint("Find an item…")
                .width(if tall { 170.0 } else { 190.0 })
                .name("Find an item"),
        );
        self.search_used = search.has_focus();
        if search.changed() {
            self.search = self.search.trim_start().to_owned();
            self.match_at = 0;
        }
        if search.has_focus() {
            let step = ui.input_mut(|i| {
                i64::from(i.consume_key(Modifiers::NONE, Key::ArrowDown))
                    - i64::from(i.consume_key(Modifiers::NONE, Key::ArrowUp))
            });
            self.match_at = self.match_at.saturating_add_signed(step as isize);
        }
        if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.run_match(store, acts);
        }
        let q = self.search.trim().to_lowercase();
        let hint = if !q.is_empty() {
            let n = self.matches(store, &q).len();
            let how = if n > 1 { " · ↑↓ pick · Enter runs it" } else { " · Enter runs it" };
            format!("{n} match{}{}", if n == 1 { "" } else { "es" }, if n == 0 { "" } else { how })
        } else if locked {
            "Layout locked".to_owned()
        } else if crate::window::layers_on(ui.ctx()) {
            // a layer of the desktop is given no files, and it covers the file manager
            "Drag headers and items · right-click for more".to_owned()
        } else {
            "Drag headers and items · drop files on a box".to_owned()
        };
        // what the search found is an answer, not a tip
        let hints = match cx.env.hints {
            _ if !q.is_empty() => Hints::Shown,
            // a sentence would make a tall one wide
            Hints::Shown if tall => Hints::Folded,
            other => other,
        };
        dock_hint(ui, &hint, hints);
        if cx.env.lock_screen {
            dock_rule(ui, tall);
            let button = ui.add(Button::ghost("Lock screen"));
            tip(button.clone(), "Caelestia's lock screen");
            if button.clicked() {
                self.out.hide_overlay = true;
                self.out.lock_screen = true;
            }
        }
    }

    /// The items the search finds, in the order the boxes stand on the screens.
    fn matches(&self, store: &DashboardStore, q: &str) -> Vec<String> {
        let mut boxes: Vec<&Drawn> = self.drawn.iter().collect();
        boxes.sort_by_key(|d| (d.desktop.min.y as i64 / 40, d.desktop.min.x as i64));
        boxes
            .into_iter()
            .filter_map(|d| store.tab(&d.id))
            .flat_map(|t| {
                t.items()
                    .filter(|i| i.runnable() && i.search_text().contains(q))
                    .map(|i| i.id().to_owned())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Enter in the search box: the overlay goes, as it does for Run in an item's menu.
    fn run_match(&mut self, store: &DashboardStore, acts: &mut Vec<Act>) {
        let q = self.search.trim().to_lowercase();
        if q.is_empty() {
            return;
        }
        let found = self.matches(store, &q);
        if let Some(id) = found.get(self.match_at.min(found.len().saturating_sub(1))) {
            acts.push(Act::Run(id.clone(), None));
            self.out.hide_overlay = true;
            self.search.clear();
            self.match_at = 0;
        }
    }

    // ── placing boxes ─────────────────────────────────────────────────────

    /// Keeps a box on its screen: the header always stays reachable.
    fn clamp(canvas: Rect, x: i64, y: i64, w: i64) -> (i64, i64) {
        let max_x = (canvas.width() as i64 - w).max(0);
        let max_y = (canvas.height() as i64 - HEADER_H - 2).max(0);
        (x.min(max_x).max(0), y.min(max_y).max(0))
    }

    /// The next free spot for a new box on a screen.
    fn free_spot(&self, slot: &PageSlot<'_>) -> Pos2 {
        let cols = (((slot.canvas.width() as i64 - ORIGIN.0 * 2 + GAP) / (lum_core::dashboard::BOX_W + GAP))
            .max(1)) as usize;
        let n = self.drawn.iter().filter(|d| d.screen == slot.screen).count();
        let (x0, y0) = self.start_of(slot.screen == self.host);
        // the highest place in one of the columns where a box of a few items touches no other
        let size = vec2(lum_core::dashboard::BOX_W as f32, 180.0);
        let taken: Vec<Rect> = self
            .drawn
            .iter()
            .filter(|d| d.screen == slot.screen)
            .map(|d| d.rect.translate(-slot.canvas.min.to_vec2()).expand(GAP as f32 - 1.0))
            .collect();
        let lowest = slot.canvas.height() - 90.0 - size.y;
        let mut y = y0 as f32;
        while y <= lowest {
            for col in 0..cols {
                let at = pos2((x0 + col as i64 * (lum_core::dashboard::BOX_W + GAP)) as f32, y);
                let there = Rect::from_min_size(at, size);
                if there.max.x <= slot.canvas.width() && !taken.iter().any(|t| t.intersects(there)) {
                    return at;
                }
            }
            y += lum_core::dashboard::GRID as f32;
        }
        // no room anywhere: on top of the others, each a little further
        pos2(
            (x0 + (n % cols) as i64 * (lum_core::dashboard::BOX_W + GAP)) as f32,
            (y0 + (n / cols) as i64 * 56) as f32,
        )
    }

    fn pictures(&mut self) -> &mut Pictures {
        self.pictures.get_or_insert_with(|| Pictures::with_largest(2048))
    }

    fn page_size(slot: &PageSlot<'_>, at: Pos2) -> Vec2 {
        let w = (PAGE_W as f32).min((slot.canvas.width() - at.x - 24.0).max(PAGE_MIN.0 as f32));
        let h = (PAGE_H as f32)
            .min((slot.canvas.height() - at.y - HEADER_H as f32 - 96.0).max(PAGE_MIN.1 as f32));
        vec2(w, h)
    }
}

/// What every box of one pass shares.
struct Cx<'a> {
    env: &'a Env<'a>,
    slot: &'a PageSlot<'a>,
    tokens: Arc<Tokens>,
    host: bool,
    /// What the search box holds, lower case.
    q: String,
    locked: bool,
    /// The item Enter in the search box would run.
    pick: Option<String>,
}
