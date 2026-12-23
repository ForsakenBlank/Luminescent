//! The hotkey cheat sheet: every hotkey, grouped by module, over a dimmed screen (`ui/cheatsheet.py`).
//!
//! Hold mode (the default): it stays up while the hotkey's keys are held and goes when you let go; the hotkey
//! manager watches the keys, and only while it is up. Toggle mode: press again or Esc. Where the system can not
//! tell whether the keys are held (Hyprland only knows some keys), it works in toggle mode by itself. Modules
//! that are switched off are greyed out.

use egui::{
    Area, Context, Galley, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    ViewportBuilder, ViewportId, pos2, vec2,
};
use lum_platform::desktop::{self, APP_ID, marker};
use std::sync::Arc;

use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone, alpha};
use crate::window::{Edge, Input, Keyboard, LayerSpec, Screen};

pub const COVER_PREFIX: &str = "Luminescent hotkeys";

/// What the cheat sheet asks of the layer-shell host on a screen: all of it, the mouse everywhere (a click closes
/// it in toggle mode), and the keys only on the first screen in toggle mode, where Esc closes it. It holds them
/// for as long as it is open, as the overlay does: Sway takes the keyboard away from a surface that only had it
/// for a moment. In hold mode it never takes the keyboard from the app you are in.
///
/// It leaves the bars their room as the overlay's backdrop does, and goes above the overlay when that covers them.
pub fn layer_spec(screen: &Screen, keys: bool) -> LayerSpec {
    let keyboard = if keys { Keyboard::Exclusive } else { Keyboard::None };
    LayerSpec::spread(screen, crate::overlay::covering()).keyboard(keyboard).input(Input::Whole)
}

/// One card: the module's name, whether it is on, and its hotkeys as (label, keys as they are written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub on: bool,
    pub rows: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct CheatSheet {
    open: bool,
    /// Press again or Esc closes it, instead of letting go of the keys.
    pub toggle_mode: bool,
    groups: Vec<Group>,
    screens: Vec<Screen>,
    focus_pending: bool,
    /// What was typed in toggle mode: only hotkeys with these letters are shown.
    query: String,
    /// How far down it was scrolled where it does not fit on the screen (toggle mode).
    scroll: f32,
}

fn base_id() -> Id {
    Id::unique("lum-cheatsheet")
}

impl CheatSheet {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Shows it on every screen, the cards on the first (primary) one.
    pub fn open(&mut self, groups: Vec<Group>, screens: Vec<Screen>, toggle_mode: bool) {
        self.groups = groups;
        self.screens = screens;
        self.toggle_mode = toggle_mode;
        self.open = true;
        self.query.clear();
        self.scroll = 0.0;
        self.focus_pending = toggle_mode;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.groups.clear();
    }

    /// The keys can not be watched after all: it stays until the hotkey is pressed again or Esc.
    pub fn switch_to_toggle(&mut self) {
        self.toggle_mode = true;
        self.focus_pending = true;
    }

    /// Draws it for this frame; gives back true when it was closed (Esc or a click in toggle mode).
    pub fn show(&mut self, ctx: &Context) -> bool {
        if !self.open {
            return false;
        }
        let mut close = false;
        if self.screens.is_empty() {
            self.screens.push(crate::window::fallback_screen(ctx));
        }
        if ctx.embed_viewports() {
            let rect = ctx.content_rect();
            Area::new(base_id().with("embedded")).order(Order::Foreground).fixed_pos(rect.min).show(
                ctx,
                |ui| {
                    let rect = Rect::from_min_size(ui.cursor().min, rect.size());
                    ui.allocate_rect(rect, Sense::hover());
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    close |= self.draw(&mut child, &Edge::whole(rect), true);
                },
            );
        } else {
            let focus_now = std::mem::take(&mut self.focus_pending);
            // a monitor came or went
            if let Some(now) = crate::window::other_screens(&self.screens) {
                self.screens = now;
            }
            for i in 0..self.screens.len() {
                let screen = self.screens[i].clone();
                let primary = i == 0;
                let mut title = desktop::cover_title(COVER_PREFIX, &screen.name);
                // in hold mode it never takes the keyboard from the app you are in
                if !(self.toggle_mode && primary) {
                    title.push(marker::NO_ACTIVATE);
                }
                let builder = ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_app_id(APP_ID)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(self.toggle_mode && primary)
                    .with_position(screen.rect.min)
                    .with_inner_size(screen.rect.size());
                let viewport = ViewportId::from_hash_of(("lum-cheatsheet", &screen.name));
                let layered =
                    crate::window::layer(ctx, viewport, layer_spec(&screen, self.toggle_mode && primary));
                ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                    let edge = if layered {
                        Edge::of(&screen, crate::overlay::covering())
                    } else {
                        Edge::whole(ui.max_rect())
                    };
                    let mut child = ui.new_child(UiBuilder::new().max_rect(edge.free));
                    close |= self.draw(&mut child, &edge, primary);
                });
                if layered {
                    continue;
                }
                crate::window::shown(ctx, &title, None, self.toggle_mode && primary);
                if focus_now && primary {
                    crate::window::placer(ctx).focus(&title);
                }
            }
        }
        if close {
            self.close();
            ctx.request_repaint();
        }
        close
    }

    fn draw(&mut self, ui: &mut Ui, edge: &Edge, with_cards: bool) -> bool {
        let tokens = Tokens::of(ui.ctx());
        let rect = ui.max_rect();
        let painter = ui.painter();
        edge.fill(painter, alpha(tokens.scrim(), 0.64));
        edge.fill(painter, alpha(tokens.p.bg_base, 0.55));
        let emptied = self.toggle_mode && with_cards && self.typed(ui);
        let closing = self.toggle_mode && !emptied && {
            let click = ui.interact(rect, base_id().with("dim"), Sense::click()).clicked();
            click || ui.input(|i| i.key_pressed(Key::Escape))
        };
        if with_cards {
            self.cards(ui, rect, &tokens);
        }
        closing
    }

    fn cards(&mut self, ui: &Ui, rect: Rect, tokens: &Tokens) {
        let wide = rect.width() >= 1400.0;
        let side = if wide { 140.0 } else { 60.0 };
        let area = Rect::from_min_max(rect.min + vec2(side, 80.0), rect.max - vec2(side, 60.0));
        let painter = ui.painter();
        let p = &tokens.p;

        // the head: the mark, HOTKEYS, a rule, and how to close it
        let job = |t: Text| painter.layout_job(t.job(tokens));
        let heading = job(Text::new("HOTKEYS").px(13.0).semibold().mono().spacing(0.28));
        let how = match (self.toggle_mode, self.query.is_empty()) {
            (false, _) => "RELEASE TO CLOSE".to_owned(),
            (true, true) => "TYPE TO FIND   ·   PRESS AGAIN OR ESC TO CLOSE".to_owned(),
            (true, false) => format!("“{}”   ·   ESC TO SHOW ALL", self.query),
        };
        let how = job(Text::new(how).px(11.0).mono().spacing(0.06).tone(Tone::Muted));
        let mid = area.min.y + heading.size().y.max(16.0) / 2.0;
        paint::sparkle(painter, pos2(area.min.x + 8.0, mid), 16.0, p.primary);
        let heading_at = pos2(area.min.x + 32.0, mid - heading.size().y / 2.0);
        let rule_from = heading_at.x + heading.size().x + 16.0;
        let how_at = pos2(area.max.x - how.size().x, mid - how.size().y / 2.0);
        painter.galley(heading_at, heading, p.text_primary);
        painter.hline(rule_from..=how_at.x - 16.0, mid, Stroke::new(1.0, p.border));
        painter.galley(how_at, how, p.text_muted);

        let top = mid + heading_height(tokens) / 2.0 + 36.0;
        let room = Rect::from_min_max(pos2(area.min.x, top), area.max);
        let query = self.query.to_lowercase();
        let groups: Vec<Group> = self.groups.iter().filter_map(|g| matching(g, &query)).collect();
        if groups.is_empty() && !query.is_empty() {
            let none = job(Text::new("No hotkey has these letters.").px(13.0).tone(Tone::Muted));
            painter.galley(room.min, none, p.text_muted);
            return;
        }

        // the roomy look first; where that does not fit, one more column, then less air in the cards
        let cols = if wide { 4 } else { 3 };
        let tries = [(cols, 1.0), (cols + 1, 1.0), (cols + 1, 0.6)];
        let mut sheet = lay_out_sheet(ui, tokens, &groups, room.width(), tries[0]);
        for t in &tries[1..] {
            if sheet.height <= room.height() {
                break;
            }
            sheet = lay_out_sheet(ui, tokens, &groups, room.width(), *t);
        }
        let over = (sheet.height - room.height()).max(0.0);
        if over > 0.0 && self.toggle_mode {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.scroll = self.scroll.clamp(0.0, over);
        let shown = ui.painter().with_clip_rect(room.expand2(vec2(2.0, 2.0)));
        let mut hidden = 0;
        for (at, card) in sheet.cards {
            let rect = Rect::from_min_size(room.min + at - vec2(0.0, self.scroll), card.size);
            if rect.min.y > room.max.y - 24.0 {
                hidden += 1;
            }
            if rect.intersects(room) {
                paint_card(&shown, tokens, rect, card);
            }
        }
        if hidden > 0 {
            let s = if hidden == 1 { "" } else { "S" };
            let how = if self.toggle_mode { ": SCROLL" } else { "" };
            let more = job(Text::new(format!("{hidden} MORE SECTION{s}{how}"))
                .px(11.0)
                .mono()
                .spacing(0.06)
                .tone(Tone::Accent));
            let at = pos2(room.center().x - more.size().x / 2.0, room.max.y + 14.0);
            ui.painter().galley(at, more, p.primary_text);
        }
    }

    /// In toggle mode typing narrows the list down, Backspace takes a letter back. True when Esc emptied it, so
    /// that Esc does not close the sheet as well.
    fn typed(&mut self, ui: &Ui) -> bool {
        ui.input(|i| {
            let mut emptied = false;
            for e in &i.events {
                match e {
                    egui::Event::Text(t) if self.query.len() < 40 => {
                        self.query.extend(t.chars().filter(|c| !c.is_control()));
                        self.scroll = 0.0;
                    }
                    egui::Event::Key { key: Key::Backspace, pressed: true, .. } => {
                        self.query.pop();
                    }
                    egui::Event::Key { key: Key::Escape, pressed: true, .. } if !self.query.is_empty() => {
                        self.query.clear();
                        emptied = true;
                    }
                    _ => {}
                }
            }
            emptied
        })
    }
}

/// The rows of a card with these letters in their name or keys, or all of them when the card's own name has them.
fn matching(group: &Group, query: &str) -> Option<Group> {
    if query.is_empty() || group.name.to_lowercase().contains(query) {
        return Some(group.clone());
    }
    let os = lum_platform::hotkeys::Os::current();
    let rows: Vec<_> = group
        .rows
        .iter()
        .filter(|(label, combo)| {
            label.to_lowercase().contains(query)
                || lum_platform::hotkeys::pretty(combo, os).to_lowercase().contains(query)
        })
        .cloned()
        .collect();
    (!rows.is_empty()).then(|| Group { rows, ..group.clone() })
}

fn heading_height(tokens: &Tokens) -> f32 {
    tokens.fs(13.0) * 1.3
}

struct LaidCard {
    on: bool,
    title: Arc<Galley>,
    rows: Vec<(Arc<Galley>, Vec<Arc<Galley>>)>,
    size: Vec2,
    air: f32,
}

struct Sheet {
    /// Each card and where its corner goes, from the corner of the sheet.
    cards: Vec<(Vec2, LaidCard)>,
    height: f32,
}

/// Every card goes into the column that is the shortest so far. In rows, a long card pushed everything after it
/// down and off the screen.
fn lay_out_sheet(ui: &Ui, tokens: &Tokens, groups: &[Group], width: f32, (cols, air): (usize, f32)) -> Sheet {
    let gap = (14.0 * air).round();
    let card_w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
    let mut columns = vec![0.0_f32; cols];
    let mut cards = Vec::new();
    for g in groups {
        let card = lay_out_card(ui, tokens, g, card_w, air);
        let shortest =
            (0..cols).min_by(|a, b| columns[*a].total_cmp(&columns[*b])).expect("there is a column");
        cards.push((vec2(shortest as f32 * (card_w + gap), columns[shortest]), card));
        columns[shortest] += cards.last().map_or(0.0, |(_, c)| c.size.y) + gap;
    }
    let height = columns.iter().fold(0.0_f32, |a, b| a.max(*b)) - gap;
    Sheet { cards, height: height.max(0.0) }
}

const CARD_PAD: (f32, f32) = (18.0, 16.0);
/// The room around the letters on a key, and between two keys.
const CAP_PAD: (f32, f32) = (5.0, 2.0);
const CAP_GAP: f32 = 4.0;

fn caps_width(caps: &[Arc<Galley>]) -> f32 {
    caps.iter().map(|c| c.size().x + 2.0 * CAP_PAD.0 + CAP_GAP).sum::<f32>() - CAP_GAP
}

fn lay_out_card(ui: &Ui, tokens: &Tokens, group: &Group, width: f32, air: f32) -> LaidCard {
    let painter = ui.painter();
    let on = group.on;
    let name = if on { group.name.to_uppercase() } else { format!("{}  (OFF)", group.name.to_uppercase()) };
    let title = painter.layout_job(
        Text::new(name)
            .px(10.5)
            .semibold()
            .mono()
            .spacing(0.14)
            .tone(if on { Tone::Primary } else { Tone::Muted })
            .job(tokens),
    );
    let os = lum_platform::hotkeys::Os::current();
    let inner = width - 2.0 * CARD_PAD.0;
    let mut height = CARD_PAD.1 * air + title.size().y + 12.0 * air;
    let mut rows = Vec::new();
    for (label, combo) in &group.rows {
        let tone = if on { Tone::Primary } else { Tone::Muted };
        let mut caps: Vec<Arc<Galley>> = lum_platform::hotkeys::pretty(combo, os)
            .split('+')
            .map(|key| if key.is_empty() { "+" } else { key })
            .map(|key| painter.layout_job(Text::new(key).px(10.5).medium().mono().tone(tone).job(tokens)))
            .collect();
        // "Ctrl++" is Ctrl and the plus key
        if combo.ends_with("++") {
            caps.pop();
        }
        let mut job =
            Text::new(label).px(13.0).tone(if on { Tone::Secondary } else { Tone::Muted }).job(tokens);
        job.wrap.max_width = (inner - caps_width(&caps) - 10.0).max(40.0);
        let label = painter.layout_job(job);
        height += row_height(&label, &caps) + (8.0 * air).round();
        rows.push((label, caps));
    }
    height += (CARD_PAD.1 - 8.0) * air;
    LaidCard { on, title, rows, size: vec2(width, height.ceil()), air }
}

fn row_height(label: &Galley, caps: &[Arc<Galley>]) -> f32 {
    caps.iter().map(|c| c.size().y + 2.0 * CAP_PAD.1).fold(label.size().y, f32::max)
}

fn paint_card(painter: &egui::Painter, tokens: &Tokens, rect: Rect, card: LaidCard) {
    let p = &tokens.p;
    paint::fill(painter, rect, tokens.r(), tokens, Role::BgCard, 1.0);
    painter.rect_stroke(rect, tokens.r(), Stroke::new(1.0, p.border), StrokeKind::Inside);
    let mut at = rect.min + vec2(CARD_PAD.0, CARD_PAD.1 * card.air);
    let tick_mid = at.y + card.title.size().y / 2.0;
    let tick = Rect::from_min_size(pos2(at.x, tick_mid - 5.5), vec2(3.0, 11.0));
    painter.rect_filled(tick, 1.0, if card.on { p.primary } else { p.text_muted });
    painter.galley(pos2(at.x + 11.0, at.y), card.title.clone(), p.text_primary);
    at.y += card.title.size().y + 12.0 * card.air;
    let right = rect.max.x - CARD_PAD.0;
    for (label, caps) in card.rows {
        let h = row_height(&label, &caps);
        let one_line = label.rows.len() == 1;
        let mut x = right - caps_width(&caps);
        let cap_h = caps.iter().map(|c| c.size().y + 2.0 * CAP_PAD.1).fold(0.0, f32::max);
        // beside one line the keys are in its middle, beside more they are at the first
        let label_y = if one_line { at.y + (h - label.size().y) / 2.0 } else { at.y };
        let caps_y = if one_line { at.y + (h - cap_h) / 2.0 } else { at.y };
        painter.galley(pos2(at.x, label_y), label, p.text_secondary);
        for cap in caps {
            let key = Rect::from_min_size(pos2(x, caps_y), vec2(cap.size().x + 2.0 * CAP_PAD.0, cap_h));
            painter.rect_filled(key, 4.0, p.bg_base);
            painter.rect_stroke(key, 4.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
            x = key.max.x + CAP_GAP;
            painter.galley(key.min + vec2(CAP_PAD.0, CAP_PAD.1), cap, p.text_primary);
        }
        at.y += h + (8.0 * card.air).round();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheat_sheet_as_a_layer_only_takes_the_keys_in_toggle_mode() {
        let screen = Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(2560.0, 1440.0)));
        let spec = layer_spec(&screen, true);
        assert_eq!(
            (spec.layer, spec.zone, spec.place),
            (crate::window::Layer::Top, -1, crate::window::Place::Cover)
        );
        assert_eq!((spec.keyboard, spec.input), (Keyboard::Exclusive, Input::Whole));
        assert_eq!(layer_spec(&screen, false).keyboard, Keyboard::None, "hold mode, and the other screens");
    }

    #[test]
    fn toggle_mode_takes_the_keyboard_and_hold_mode_does_not() {
        let mut sheet = CheatSheet::default();
        sheet.open(Vec::new(), Vec::new(), false);
        assert!(sheet.is_open() && !sheet.focus_pending);
        sheet.switch_to_toggle();
        assert!(sheet.toggle_mode && sheet.focus_pending);
        sheet.close();
        assert!(!sheet.is_open());
    }
}
