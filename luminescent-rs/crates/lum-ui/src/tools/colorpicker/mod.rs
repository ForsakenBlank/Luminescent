//! Colour Picker (the eyedropper): the hotkey grabs every screen once and shows that frozen picture full
//! screen with a loupe (11 x 11 pixels at 13 times, ringed centre, HEX and RGB) that follows the mouse. Click
//! copies the colour in the chosen format; arrow keys nudge the pointer 1 px; Esc or right-click cancels. The
//! last 10 colours are kept (tray menu and command palette), and each can become the theme's accent or a new
//! theme. The colour dialog borrows it as its eyedropper: the colour then goes back to the dialog instead of
//! the clipboard.

use std::time::Instant;

use egui::{Color32, Context, CornerRadius, CursorIcon, Id, Key, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::store::Writer;
use lum_platform::tray::MenuItem;
use lum_screen::colour::{self, Format, Recent, Writing};
use lum_screen::loupe::{self, Loupe};
use lum_screen::{IRect, Point};
use lum_theme::colour::Rgb;

use crate::fonts::Weight;
use crate::palette::Entry;
use crate::theme::Tokens;
use crate::tools::frozen::{self, FrozenScreens, Grabbed, ScreenCx};
use crate::tools::hint_bar;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

const TITLE: &str = "Colour Picker";
const ICON: &str = "🎯";

enum Cmd {
    /// The hotkey or the action; `for_dialog` is the colour dialog that asked, if one did.
    Pick {
        asked: Instant,
        for_dialog: Option<Id>,
    },
    Grabbed {
        got: Result<Grabbed, String>,
        asked: Instant,
        for_dialog: Option<Id>,
    },
}

/// The screens while a colour is being picked.
struct Picking {
    screens: FrozenScreens,
    /// The screen the mouse is on and where on it, in layout pixels.
    pointer: Option<(usize, Point)>,
    /// Where the mouse was last seen in the window, so a nudge is not undone by a mouse that did not move.
    last_hover: Option<egui::Pos2>,
    for_dialog: Option<Id>,
    /// The last pick with Shift, which this one is compared with.
    previous: Option<Rgb>,
    loupe: Loupe,
    /// The wheel since the last whole step (touchpads send small ones).
    wheel: f32,
}

/// What happened on the frozen screens this frame.
enum Outcome {
    Picked(Rgb),
    /// Shift was held: it is copied, and picking goes on.
    PickedOne(Rgb),
    /// Tab: the next format.
    NextFormat,
    Cancelled,
}

pub struct ColorPickerModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    recent: Recent,
    writing: Writing,
    /// `colorpicker.sample`: how many pixels across the colour is taken from.
    sample: i32,
    /// `colorpicker.loupe_zoom` and `loupe_cells`.
    loupe: Loupe,
    picking: Option<Picking>,
    /// A grab is on its way (a second hotkey press does nothing meanwhile).
    grabbing: bool,
    /// `ui.tools_hide_overlay`.
    clears_screen: bool,
    /// Writes the recent colours off this thread.
    writer: Option<Writer>,
}

impl std::fmt::Debug for ColorPickerModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColorPickerModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl ColorPickerModule {
    pub fn new(services: &Services) -> ColorPickerModule {
        ColorPickerModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            recent: Recent::load(&services.data_file("colours.json")),
            writing: Writing { format: Format::Hex, upper: true, custom: String::new() },
            sample: 1,
            loupe: Loupe::default(),
            picking: None,
            grabbing: false,
            clears_screen: true,
            writer: None,
        }
    }

    /// Whether the frozen screens are up (tests).
    pub fn is_picking(&self) -> bool {
        self.picking.is_some()
    }

    pub fn recent(&self) -> &[String] {
        &self.recent.colours
    }

    fn fmt(&self, c: Rgb) -> String {
        self.writing.text(c)
    }

    fn take_commands(&mut self, ctx: &Context) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Pick { asked, for_dialog } => {
                    if self.grabbing {
                        continue;
                    }
                    if self.picking.is_some() {
                        // the same hotkey again puts it away
                        self.finish(ctx, Outcome::Cancelled);
                        continue;
                    }
                    self.grabbing = true;
                    let inbox = self.inbox.clone();
                    // the dialog that asked is on the overlay, which stays for the answer
                    let clear = (self.clears_screen && for_dialog.is_none()).then_some(&self.services);
                    frozen::grab(ctx, clear, move |got| inbox.push(Cmd::Grabbed { got, asked, for_dialog }));
                }
                Cmd::Grabbed { got, asked, for_dialog } => {
                    self.grabbing = false;
                    match got {
                        Ok(got) => self.open(ctx, &got, asked, for_dialog),
                        Err(e) => {
                            if let Some(who) = for_dialog {
                                eyedropper::answer(ctx, who, None);
                            }
                            self.notify(&format!("Could not grab the screen: {e}"), 4000);
                        }
                    }
                }
            }
        }
    }

    fn open(&mut self, ctx: &Context, got: &Grabbed, asked: Instant, for_dialog: Option<Id>) {
        if let Some(text) = got.complaint() {
            self.notify(&text, 5000);
        }
        let screens = FrozenScreens::new(ctx, frozen::COLOUR_PICKER, got, asked);
        // the loupe starts where the mouse already is, without waiting for it to move
        let pointer = got.cursor.and_then(|(x, y)| screens.at_desktop(x, y));
        self.picking = Some(Picking {
            screens,
            pointer,
            last_hover: None,
            for_dialog,
            previous: None,
            loupe: self.loupe,
            wheel: 0.0,
        });
    }

    fn notify(&self, text: &str, ms: u32) {
        self.services.send(Request::Notify { title: TITLE.into(), text: text.into(), ms });
    }

    fn finish(&mut self, ctx: &Context, outcome: Outcome) {
        let c = match outcome {
            Outcome::NextFormat => {
                self.writing.format = self.writing.format.next();
                if self.writing.format == Format::Custom && self.writing.custom.trim().is_empty() {
                    self.writing.format = Format::Hex;
                }
                let value = self.writing.format.name().into();
                self.services.send(Request::SetSetting { key: "colorpicker.format".into(), value });
                return;
            }
            Outcome::PickedOne(c) => {
                if let Some(picking) = self.picking.as_mut() {
                    picking.previous = Some(c);
                    picking.loupe.compares = true;
                }
                crate::tools::clip::copy(self.fmt(c));
                self.remember(c);
                return;
            }
            Outcome::Picked(c) => Some(c),
            Outcome::Cancelled => None,
        };
        let Some(picking) = self.picking.take() else { return };
        let Some(c) = c else {
            if let Some(who) = picking.for_dialog {
                eyedropper::answer(ctx, who, None);
            }
            return;
        };
        if let Some(who) = picking.for_dialog {
            eyedropper::answer(ctx, who, Some(c));
        } else {
            self.copy(c);
        }
        self.remember(c);
    }

    fn remember(&mut self, c: Rgb) {
        self.recent.push(c);
        let writer = self.writer.get_or_insert_with(|| Writer::new("colours-save"));
        writer.save(self.recent.path(), self.recent.to_json());
        // the tray's Recent colours menu
        self.services.send(Request::StatusChanged);
    }

    fn copy(&self, c: Rgb) {
        let text = self.fmt(c);
        crate::tools::clip::copy(text.clone());
        self.notify(&format!("{text} copied"), 2000);
    }

    fn draw(&mut self, ctx: &Context) {
        let (writing, sample, set) = (&self.writing, self.sample, self.loupe);
        let Some(picking) = self.picking.as_mut() else { return };
        let Picking { screens, pointer, last_hover, for_dialog, previous, loupe, wheel } = picking;
        let one = for_dialog.is_some();
        let mut outcome = None;
        screens.show(ctx, |ui, cx, _response| {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| cx.area.contains(*p));
            if let Some(p) = hover {
                if *last_hover != Some(p) || pointer.is_none_or(|(i, _)| i != cx.index) {
                    *last_hover = Some(p);
                    *pointer = Some((cx.index, cx.local(p)));
                }
            } else if pointer.is_some_and(|(i, _)| i == cx.index) && ui.input(|i| i.pointer.has_pointer()) {
                // the mouse left for the other monitor: no loupe left behind on this one
                *pointer = None;
            }
            let here = pointer.filter(|(i, _)| *i == cx.index).map(|(_, p)| p);
            if cx.hints {
                let click = format!("copies {}", writing.format.name().to_uppercase());
                let mut keys = vec![("Click", if one { "picks" } else { click.as_str() })];
                if !one {
                    keys.extend([("Tab", "format"), ("Shift", "picks more, compares")]);
                }
                keys.extend([("Wheel", "zoom"), ("Arrows", "1 px"), ("Esc", "closes")]);
                hint_bar::show(ui, cx.area, cx.area.min.y + hint_bar::TOP, &keys);
            }
            if let Some(p) = here {
                *wheel += ui.input(|i| i.smooth_scroll_delta.y) / 50.0;
                let steps = wheel.trunc();
                *wheel -= steps;
                *loupe = loupe.zoomed(steps as i32, set);
                paint_loupe(ui, cx, p, &Shown { loupe: *loupe, sample, writing, previous: *previous });
            }
            let taken = here.map(|p| cx.shot.frame.average(p, cx.ratio(), i64::from(sample)));
            if let Some(next) = read_input(ui, cx, taken, one) {
                outcome = Some(next);
            }
            if cx.has_keys
                && let Some(step) = arrow(ui)
                && let Some((i, p)) = *pointer
                && i == cx.index
            {
                let moved = cx.nudged(p, step);
                let (x, y) = cx.desktop(moved);
                frozen::move_cursor(x, y);
                *pointer = Some((i, moved));
            }
        });
        if let Some(outcome) = outcome {
            self.finish(ctx, outcome);
        }
    }

    /// Says how well `c` reads on the colour picked before it, or the other way round.
    fn compare(&self, c: Rgb) {
        let at = self.recent.colours.iter().position(|r| *r == c.hex()).unwrap_or(0);
        let other =
            self.recent.colours.get(at + 1).or_else(|| self.recent.colours.iter().find(|r| **r != c.hex()));
        let Some(other) = other.and_then(|r| Rgb::parse(r)) else {
            self.notify("Pick another colour first, to compare it with.", 3000);
            return;
        };
        let (ratio, passes) = colour::compared(c, other);
        self.notify(&format!("{} on {}: {ratio:.2}:1, {passes}", c.hex(), other.hex()), 6000);
    }

    fn palette_colour(&self, id: &str) -> Option<(&'static str, Rgb)> {
        for prefix in ["colour:", "colour-accent:", "colour-theme:", "colour-light:", "colour-compare:"] {
            if let Some(c) = id.strip_prefix(prefix).and_then(Rgb::parse) {
                return Some((prefix, c));
            }
        }
        None
    }
}

/// Clicks and keys on one screen.
fn read_input(ui: &Ui, cx: &ScreenCx<'_>, here: Option<Rgb>, one: bool) -> Option<Outcome> {
    let more = !one && ui.input(|i| i.modifiers.shift);
    let picked = |c: Rgb| if more { Outcome::PickedOne(c) } else { Outcome::Picked(c) };
    let (primary, secondary) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.secondary_pressed()));
    let on_this = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| cx.area.contains(p));
    if on_this && secondary {
        return Some(Outcome::Cancelled);
    }
    if on_this
        && primary
        && let Some(c) = here
    {
        return Some(picked(c));
    }
    if !cx.has_keys {
        return None;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Some(Outcome::Cancelled);
    }
    if !one && ui.input(|i| i.key_pressed(Key::Tab)) {
        return Some(Outcome::NextFormat);
    }
    if ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))
        && let Some(c) = here
    {
        return Some(picked(c));
    }
    None
}

/// An arrow key pressed this frame: the step and whether Shift was held with it.
pub(crate) fn arrow(ui: &Ui) -> Option<(i32, i32, bool)> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                let (dx, dy) = match key {
                    Key::ArrowLeft => (-1, 0),
                    Key::ArrowRight => (1, 0),
                    Key::ArrowUp => (0, -1),
                    Key::ArrowDown => (0, 1),
                    _ => return None,
                };
                Some((dx, dy, modifiers.shift))
            }
            _ => None,
        })
    })
}

/// What the loupe shows besides the pixels.
struct Shown<'a> {
    loupe: Loupe,
    sample: i32,
    writing: &'a Writing,
    previous: Option<Rgb>,
}

/// The loupe for another tool's frozen screens: the pixels and their colour, as big as it comes.
pub(crate) fn plain_loupe(ui: &Ui, cx: &ScreenCx<'_>, p: Point) {
    let writing = Writing { format: Format::Rgb, upper: true, custom: String::new() };
    paint_loupe(ui, cx, p, &Shown { loupe: Loupe::default(), sample: 1, writing: &writing, previous: None });
}

/// The loupe card next to the mouse at `p`.
fn paint_loupe(ui: &Ui, cx: &ScreenCx<'_>, p: Point, shown: &Shown<'_>) {
    let loupe = shown.loupe;
    let tokens = Tokens::of(ui.ctx());
    let pal = &tokens.p;
    let painter = ui.painter();
    let (w, h) = cx.size();
    let place = loupe.card_rect(p, w, h);
    let card = cx.rect(place);
    let rad = tokens.r();
    painter.rect(card, rad, pal.bg_base, pal.line(), StrokeKind::Inside);

    let zoom = loupe.zoom_rect(place);
    let cells = loupe.pixels(&cx.shot.frame, p, cx.ratio());
    let inner = (rad - 5.0).max(0.0) as u8;
    let last = loupe.cells - 1;
    for (n, c) in cells.iter().enumerate() {
        let Some(c) = c else { continue };
        let (col, row) = (n as i32 % loupe.cells, n as i32 / loupe.cells);
        let cell = IRect::new(zoom.x + col * loupe.zoom, zoom.y + row * loupe.zoom, loupe.zoom, loupe.zoom);
        // the corner cells are rounded like the zoom's frame
        let corner =
            |want_col: i32, want_row: i32| if col == want_col && row == want_row { inner } else { 0 };
        let radius = CornerRadius {
            nw: corner(0, 0),
            ne: corner(last, 0),
            sw: corner(0, last),
            se: corner(last, last),
        };
        painter.rect_filled(cx.rect(cell), radius, crate::theme::colour(*c));
    }
    let mid = cx.rect(loupe.centre(zoom, shown.sample));
    painter.rect_stroke(mid.expand(2.5), 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Middle);
    painter.rect_stroke(mid.expand(1.0), 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Middle);

    let c = cx.shot.frame.average(p, cx.ratio(), i64::from(shown.sample));
    let fy = cx.rect(zoom).max.y + loupe::PAD as f32 + 1.0;
    painter.line_segment([pos2(card.min.x + 1.0, fy), pos2(card.max.x - 1.0, fy)], pal.line());
    let swatch = Rect::from_min_size(pos2(card.min.x + 10.0, fy + 8.0), vec2(24.0, 24.0));
    painter.rect_filled(swatch, tokens.p.chip(5.0), crate::theme::colour(c));
    let text_x = card.min.x + 42.0;
    painter.text(
        pos2(text_x, fy + 14.0),
        egui::Align2::LEFT_CENTER,
        c.hex(),
        tokens.font(12.0, Weight::SemiBold, true),
        pal.text_primary,
    );
    let second = match shown.writing.format {
        Format::Hex => format!("RGB {} {} {}", c.r, c.g, c.b),
        _ => shown.writing.text(c),
    };
    let small = |text: String, room: f32, ink: Color32| {
        let laid =
            |px: f32| painter.layout_no_wrap(text.clone(), tokens.font(px, Weight::Regular, true), ink);
        let full = laid(10.0);
        // the long formats are written a little smaller rather than cut
        if full.size().x > room { laid((10.0 * room / full.size().x).max(6.5)) } else { full }
    };
    let galley = small(second, card.max.x - text_x - 6.0, pal.text_muted);
    painter.galley(pos2(text_x, fy + 28.0 - galley.size().y / 2.0), galley, pal.text_muted);
    let mut said = format!("Loupe {}", c.hex());
    if let Some(before) = shown.previous {
        let (ratio, passes) = colour::compared(c, before);
        let y = fy + 41.0;
        let was = Rect::from_min_size(pos2(card.min.x + 10.0, y), vec2(24.0, 16.0));
        painter.rect_filled(
            was,
            crate::theme::Tokens::of(ui.ctx()).p.chip(4.0),
            crate::theme::colour(before),
        );
        let text = format!("{ratio:.2}:1 {passes}");
        said = format!("{said}, {text}");
        let galley = small(text, card.max.x - text_x - 6.0, pal.text_primary);
        painter.galley(pos2(text_x, y + 8.0 - galley.size().y / 2.0), galley, pal.text_primary);
    }
    let info = egui::WidgetInfo::labeled(egui::Role::Image, true, said);
    ui.interact(card, Id::unique(("lum-loupe", cx.index)), egui::Sense::hover()).widget_info(|| info.clone());
}

/// The colour dialog's way to borrow the picker: it asks, the picker answers, the dialog takes the answer.
/// They live in different windows and modules, so they meet in the context's memory.
pub mod eyedropper {
    use egui::{Context, Id};
    use lum_theme::colour::Rgb;

    fn asked_id() -> Id {
        Id::unique("lum-eyedropper-asked")
    }

    fn answer_id() -> Id {
        Id::unique("lum-eyedropper-answer")
    }

    /// The dialog `who` wants a colour from the screen.
    pub fn ask(ctx: &Context, who: Id) {
        ctx.data_mut(|d| d.insert_temp(asked_id(), who));
        ctx.request_repaint();
    }

    pub(super) fn take_ask(ctx: &Context) -> Option<Id> {
        ctx.data_mut(|d| {
            let who = d.get_temp::<Id>(asked_id());
            d.remove::<Id>(asked_id());
            who
        })
    }

    /// The colour for `who`, or `None` when the pick was cancelled.
    pub(super) fn answer(ctx: &Context, who: Id, colour: Option<Rgb>) {
        ctx.data_mut(|d| d.insert_temp(answer_id(), (who, colour)));
        ctx.request_repaint();
    }

    /// The answer for `who`, once: `Some(None)` when the pick was cancelled.
    pub fn take_answer(ctx: &Context, who: Id) -> Option<Option<Rgb>> {
        let (to, colour) = ctx.data(|d| d.get_temp::<(Id, Option<Rgb>)>(answer_id()))?;
        if to != who {
            return None;
        }
        ctx.data_mut(|d| d.remove::<(Id, Option<Rgb>)>(answer_id()));
        Some(colour)
    }

    /// The picker runs, so the dialog's eyedropper button can be used.
    pub fn available(ctx: &Context) -> bool {
        let pass = crate::window::root_pass(ctx);
        ctx.data(|d| d.get_temp::<u64>(super::running_id())).is_some_and(|seen| seen + 2 >= pass)
    }
}

fn running_id() -> Id {
    Id::unique("lum-colour-picker-running")
}

impl Module for ColorPickerModule {
    fn key(&self) -> &'static str {
        "colorpicker"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        let get = |key: &str| cx.settings.get_str(key).unwrap_or_default();
        self.writing = Writing {
            format: Format::from_setting(get("colorpicker.format")),
            upper: cx.settings.get_bool("colorpicker.uppercase", true),
            custom: get("colorpicker.custom_format").to_owned(),
        };
        self.sample = match get("colorpicker.sample") {
            "3x3" => 3,
            "5x5" => 5,
            _ => 1,
        };
        let number = |key: &str, default: i64| cx.settings.get_i64(key).unwrap_or(default);
        self.loupe = Loupe::new(number("colorpicker.loupe_zoom", 13), number("colorpicker.loupe_cells", 11));
        self.recent = Recent::load(self.recent.path());
        self.running = true;
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.picking = None;
        // dropping it waits until the colours are on the disk
        self.writer = None;
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("pick", "Pick a colour from the screen", || Cmd::Pick {
            asked: Instant::now(),
            for_dialog: None,
        })]
    }
}

impl UiModule for ColorPickerModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "pick", label: "pick a colour" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "pick" {
            self.inbox.push(Cmd::Pick { asked: Instant::now(), for_dialog: None });
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        let ctx = cx.ctx.clone();
        let pass = crate::window::root_pass(&ctx);
        ctx.data_mut(|d| d.insert_temp(running_id(), pass));
        if let Some(who) = eyedropper::take_ask(&ctx) {
            self.inbox.push(Cmd::Pick { asked: Instant::now(), for_dialog: Some(who) });
        }
        self.clears_screen = cx.settings.get_bool("ui.tools_hide_overlay", true);
        hint_bar::read(&ctx, cx.settings);
        self.take_commands(&ctx);
        if self.picking.as_ref().is_some_and(|p| p.screens.superseded(&ctx)) {
            self.finish(&ctx, Outcome::Cancelled);
        }
        if self.picking.is_some() {
            self.draw(&ctx);
        }
    }

    fn tray_menu(&self) -> Vec<MenuItem> {
        if self.recent.colours.is_empty() {
            return Vec::new();
        }
        let items = self
            .recent
            .colours
            .iter()
            .filter_map(|c| Some((c, Rgb::parse(c)?)))
            .map(|(c, rgb)| MenuItem::Sub {
                text: self.fmt(rgb),
                items: vec![
                    MenuItem::action(&format!("row:colour:{c}"), "Copy"),
                    MenuItem::action(&format!("row:colour-compare:{c}"), "Compare with the one before"),
                    MenuItem::Separator,
                    MenuItem::action(&format!("row:colour-accent:{c}"), "Use as the theme's accent"),
                    MenuItem::action(&format!("row:colour-theme:{c}"), "New dark theme from it"),
                    MenuItem::action(&format!("row:colour-light:{c}"), "New light theme from it"),
                ],
            })
            .collect();
        vec![MenuItem::Sub { text: format!("{ICON}  Recent colours"), items }]
    }

    fn palette_entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        if let [newest, before, ..] = self.recent.colours.as_slice() {
            out.push(Entry::new(
                format!("colour-compare:{newest}"),
                format!("Compare {newest} with {before}"),
                "how well one reads on the other",
                "colour",
            ));
        }
        for c in &self.recent.colours {
            let Some(rgb) = Rgb::parse(c) else { continue };
            out.push(Entry::new(
                format!("colour:{c}"),
                format!("Colour {}", self.fmt(rgb)),
                "copy",
                "colour",
            ));
            out.push(Entry::new(
                format!("colour-accent:{c}"),
                format!("Accent colour {c}"),
                "use as the theme's accent",
                "colour",
            ));
            out.push(Entry::new(
                format!("colour-theme:{c}"),
                format!("New theme from {c}"),
                "a dark theme around this colour",
                "colour",
            ));
            out.push(Entry::new(
                format!("colour-light:{c}"),
                format!("New light theme from {c}"),
                "a light theme around this colour",
                "colour",
            ));
        }
        out
    }

    fn run_palette(&mut self, id: &str, services: &Services) -> bool {
        let Some((prefix, c)) = self.palette_colour(id) else { return false };
        match prefix {
            "colour:" => self.copy(c),
            "colour-compare:" => self.compare(c),
            "colour-accent:" => services.send(Request::ThemeAccent(c.hex())),
            "colour-theme:" => services.send(Request::ThemeFromColour { colour: c.hex(), light: false }),
            _ => services.send(Request::ThemeFromColour { colour: c.hex(), light: true }),
        }
        true
    }
}
