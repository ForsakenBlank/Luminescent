//! The welcome tour: three cards in the middle of the overlay, the first time it opens on a fresh setup (or from the
//! command palette). They say how to come back here, how to find things and how to put something on the Dashboard.

use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use lum_core::settings::Settings;
use lum_platform::hotkeys::{self, Os};

use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{Button, key_cap, key_cap_size};

const CARD: Vec2 = vec2(280.0, 208.0);
const GAP: f32 = 16.0;
const PAD: f32 = 20.0;

/// The keys the cards name, as the settings have them ("" for one that is not set).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tour {
    pub overlay: String,
    pub palette: String,
    pub cheat_sheet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourAct {
    AddItem,
    Done,
}

impl Tour {
    pub fn from_settings(settings: &Settings) -> Tour {
        let key = |name: &str| settings.get_str(name).unwrap_or_default().to_owned();
        Tour {
            overlay: key("ui.overlay_hotkey"),
            palette: key("ui.palette_hotkey"),
            cheat_sheet: key("ui.cheatsheet_hotkey"),
        }
    }

    /// The cards in the middle of `area`: beside each other, or under each other where that is too narrow.
    pub(super) fn show(&self, ui: &mut Ui, area: Rect) -> Option<TourAct> {
        let tokens = Tokens::of(ui.ctx());
        let cards = [
            (
                "OPEN IT ANYWHERE",
                "The overlay comes up over whatever you are doing. The same key, Esc or ✕ puts it away again, \
                 and Luminescent waits in the tray.",
                vec![("Open and close", &self.overlay)],
            ),
            (
                "FIND ANYTHING",
                "The command palette opens pages, runs tools and items, and does sums. On the Dashboard you \
                 can start typing straight away.",
                vec![("Command palette", &self.palette), ("All hotkeys", &self.cheat_sheet)],
            ),
            (
                "MAKE IT YOURS",
                "The Dashboard holds what you use: apps, folders, links and commands. Right-click it anywhere \
                 for more.",
                Vec::new(),
            ),
        ];
        let step = CARD + Vec2::splat(GAP);
        let wide = step.x * cards.len() as f32 - GAP <= area.width() - 40.0;
        let (columns, rows) = if wide { (3.0, 1.0) } else { (1.0, 3.0) };
        let size = vec2(step.x * columns - GAP, step.y * rows - GAP);
        let whole = Rect::from_center_size(area.center(), size + vec2(0.0, 52.0)).expand(PAD);
        let whole = Rect::from_min_size(whole.min.round(), whole.size());
        paint::panel_glow(ui.painter(), whole, &tokens);
        paint::fill(ui.painter(), whole, tokens.r(), &tokens, Role::BgBase, 1.0);
        ui.painter().rect_stroke(whole, tokens.r(), Stroke::new(1.0, tokens.p.border), StrokeKind::Inside);
        // what is under it takes no clicks
        ui.interact(whole, Id::unique("lum-tour"), Sense::click_and_drag());
        let mut act = None;
        for (i, (title, words, keys)) in cards.iter().enumerate() {
            let place = if wide { vec2(i as f32, 0.0) } else { vec2(0.0, i as f32) };
            let card = Rect::from_min_size(whole.min + Vec2::splat(PAD) + place * step, CARD);
            paint::fill(ui.painter(), card, tokens.r(), &tokens, Role::BgCard, 1.0);
            let mut inner = ui.new_child(UiBuilder::new().max_rect(card.shrink(PAD)));
            inner.add(Text::new(*title).px(11.0).semibold().mono().spacing(0.14).tone(Tone::Accent));
            inner.add_space(8.0);
            inner.add(Text::new(*words).px(13.0).tone(Tone::Secondary).wrap());
            let foot = card.shrink(PAD);
            for (n, (does, combo)) in keys.iter().rev().enumerate() {
                key_row(ui, &tokens, foot, foot.max.y - 26.0 * n as f32, does, combo);
            }
            if keys.is_empty() {
                let row = Rect::from_min_max(pos2(foot.min.x, foot.max.y - 34.0), foot.max);
                let mut row = ui.new_child(UiBuilder::new().max_rect(row));
                if row.add(Button::primary("Add your first item")).clicked() {
                    act = Some(TourAct::AddItem);
                }
            }
        }
        let foot = Rect::from_min_max(
            pos2(whole.min.x + PAD, whole.max.y - PAD - 36.0),
            pos2(whole.max.x - PAD, whole.max.y - PAD),
        );
        let mut foot = ui.new_child(
            UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if foot.add(Button::ghost("Got it")).clicked() {
            act = Some(TourAct::Done);
        }
        if wide {
            foot.add_space(12.0);
            let again = "“Show the welcome tour” in the command palette brings this back";
            foot.add(Text::new(again).px(12.0).tone(Tone::Muted));
        }
        act
    }
}

/// What a key does on the left and its caps on the right, with its bottom at `bottom`.
fn key_row(ui: &Ui, tokens: &Tokens, card: Rect, bottom: f32, does: &str, combo: &str) {
    let painter = ui.painter();
    let label = painter.layout_job(Text::new(does).px(12.5).tone(Tone::Muted).job(tokens));
    let mid = bottom - 9.0;
    painter.galley(pos2(card.min.x, mid - label.size().y / 2.0), label, tokens.p.text_muted);
    if combo.is_empty() {
        let none = painter.layout_job(Text::new("not set").px(12.5).tone(Tone::Muted).job(tokens));
        let at = pos2(card.max.x - none.size().x, mid - none.size().y / 2.0);
        painter.galley(at, none, tokens.p.text_muted);
        return;
    }
    let mut right = card.max.x;
    let shown = hotkeys::pretty(combo, Os::current());
    for key in shown.split('+').rev() {
        let size = key_cap_size(ui, key);
        key_cap(ui, pos2(right - size.x, mid - size.y / 2.0), key);
        right -= size.x + 4.0;
    }
}
