//! The History panel: what ran and what went wrong, also while the overlay was closed.

use std::sync::Arc;

use egui::{Context, Rect, Sense, Ui, pos2, vec2};
use lum_automation::history::{Entry, History};

use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, IconButton, TextInput, virtual_list};

const WIDTH: f32 = 380.0;
const ROW: f32 = 44.0;

#[derive(Default)]
pub struct Log {
    entries: Vec<Arc<Entry>>,
    newest: u64,
    /// Only this node: workspace, id and name.
    node: Option<(String, String, String)>,
    text: String,
    failures: bool,
    picked: Option<u64>,
}

pub enum LogDid {
    Nothing,
    Closed,
    Clear,
    /// Show the node: its workspace and id.
    Jump(String, String),
    Copy(String),
    Again(u64),
}

impl Log {
    pub fn of_node(workspace: &str, node: &str, name: &str) -> Log {
        Log { node: Some((workspace.to_owned(), node.to_owned(), name.to_owned())), ..Log::default() }
    }

    /// Takes over what was added since the last look.
    pub fn follow(&mut self, history: &History) {
        if history.newest() != self.newest || history.entries().len() < self.entries.len() {
            self.newest = history.newest();
            self.entries = history.entries().rev().cloned().collect();
        }
    }

    fn shown(&self) -> Vec<Arc<Entry>> {
        let q = self.text.trim().to_lowercase();
        let fits = |e: &Entry| {
            let node = self.node.as_ref().is_none_or(|(ws, id, _)| *ws == e.workspace && *id == e.node);
            let said = [&e.label, &e.text, &e.input, &e.status, &e.workspace_name];
            node && (!self.failures || e.failed)
                && (q.is_empty() || said.iter().any(|t| t.to_lowercase().contains(&q)))
        };
        self.entries.iter().filter(|e| fits(e)).cloned().collect()
    }

    pub fn show(&mut self, ctx: &Context, page: Rect) -> (LogDid, Rect) {
        let tokens = Tokens::of(ctx);
        let size = vec2(tokens.fs(WIDTH).min(page.width() - 32.0), (page.height() - 176.0).max(240.0));
        let at = pos2(page.max.x - size.x - 16.0, page.min.y + 80.0);
        let mut did = LogDid::Nothing;
        let area = egui::Area::new(egui::Id::unique("automation-history"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(tokens.p.bg_card)
                    .stroke(egui::Stroke::new(1.0, tokens.p.border))
                    .corner_radius(tokens.rb())
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_min_size(size - vec2(24.0, 24.0));
                        ui.set_max_size(size - vec2(24.0, 24.0));
                        did = self.contents(ui, &tokens);
                    });
            });
        (did, area.response.rect)
    }

    fn contents(&mut self, ui: &mut Ui, tokens: &Tokens) -> LogDid {
        let mut did = LogDid::Nothing;
        ui.horizontal(|ui| {
            ui.add(Text::new("History").px(16.0).semibold());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(IconButton::close()).clicked() {
                    did = LogDid::Closed;
                }
                if !self.entries.is_empty() && ui.add(Button::ghost("Clear")).clicked() {
                    did = LogDid::Clear;
                }
            });
        });
        ui.add_space(6.0);
        ui.add(
            TextInput::new(&mut self.text)
                .search()
                .hint("Filter by name or text…")
                .width(ui.available_width()),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(Checkbox::new(&mut self.failures, "Only failures"));
            if let Some((_, _, name)) = &self.node {
                let only = Button::ghost(format!("Only {name}  ✕"));
                if ui.add(only).on_hover_text("Show every node again").clicked() {
                    self.node = None;
                }
            }
        });
        ui.add_space(6.0);
        let shown = self.shown();
        let picked = self.picked.and_then(|seq| shown.iter().find(|e| e.seq == seq)).cloned();
        let detail = if picked.is_some() { 176.0 } else { 0.0 };
        let room = (ui.available_height() - detail).max(ROW);
        if shown.is_empty() {
            let text = if self.entries.is_empty() {
                "Nothing has run yet. What runs from now on is listed here, with what went in and what came out."
            } else {
                "Nothing here fits the filter."
            };
            ui.add(Text::new(text).px(12.5).tone(Tone::Muted).wrap());
            return did;
        }
        let list = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), room));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let clicked = virtual_list(
            &mut child,
            egui::Id::unique("automation-history-rows"),
            shown.len(),
            ROW,
            room,
            |ui, i| row(ui, tokens, &shown[i], self.picked == Some(shown[i].seq)),
        );
        ui.advance_cursor_after_rect(list);
        if let Some(e) = clicked.map(|i| &shown[i]) {
            self.picked = Some(e.seq);
            did = LogDid::Jump(e.workspace.clone(), e.node.clone());
        }
        if let Some(e) = picked
            && let Some(asked) = detail_of(ui, tokens, &e)
        {
            did = asked;
        }
        did
    }
}

fn row(ui: &mut Ui, tokens: &Tokens, e: &Entry, picked: bool) -> egui::Response {
    let p = &tokens.p;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let what = if e.port.is_empty() { "failed".to_owned() } else { e.port.replace('_', " ") };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {what}: {}", e.label, e.text))
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter_at(rect);
    if picked || response.hovered() {
        painter.rect_filled(
            rect.shrink2(vec2(0.0, 1.0)),
            6.0,
            if picked { p.primary_muted } else { p.bg_card_hover },
        );
    }
    let tone = if e.failed { p.danger } else { p.text_muted };
    let small = tokens.font(11.0, Weight::Regular, true);
    let time = painter.layout_no_wrap(e.at.strftime("%H:%M:%S").to_string(), small.clone(), p.text_muted);
    let port = painter.layout_no_wrap(what, small.clone(), tone);
    let inner = rect.shrink2(vec2(8.0, 5.0));
    painter.galley(pos2(inner.max.x - time.size().x, inner.min.y + 1.0), time.clone(), p.text_muted);
    let name_font = tokens.font(12.5, Weight::Medium, false);
    let room = inner.width() - time.size().x - port.size().x - 24.0;
    let name = super::node::elide(&painter, &e.label, &name_font, room.max(20.0));
    let name = painter.layout_no_wrap(name, name_font, p.text_primary);
    painter.galley(inner.min, name.clone(), p.text_primary);
    painter.galley(pos2(inner.min.x + name.size().x + 8.0, inner.min.y + 1.0), port, tone);
    let line = if e.failed && !e.status.is_empty() { &e.status } else { &e.text };
    let line = if line.is_empty() { "(empty)".to_owned() } else { line.replace('\n', " ⏎ ") };
    let line = super::node::elide(&painter, &line, &small, inner.width());
    let line = painter.layout_no_wrap(line, small, tone);
    painter.galley(pos2(inner.min.x, inner.max.y - line.size().y), line, tone);
    response
}

/// What went in and out of the picked step, and what can be done with it.
fn detail_of(ui: &mut Ui, tokens: &Tokens, e: &Entry) -> Option<LogDid> {
    let mut did = None;
    ui.add_space(8.0);
    crate::widgets::rule(ui);
    ui.add_space(4.0);
    let mut lines = Vec::new();
    for (name, text) in [("In", &e.input), ("Out", &e.text), ("Status", &e.status)] {
        if !text.is_empty() {
            lines.push(format!("{name}: {text}"));
        }
    }
    let about = lines.join("\n");
    egui::ScrollArea::vertical()
        .id_salt("automation-history-detail")
        .max_height(104.0)
        .min_scrolled_height(104.0)
        .show(ui, |ui| {
            ui.set_min_height(104.0);
            let workspace =
                Text::new(format!("In the workspace “{}”", e.workspace_name)).px(11.5).tone(Tone::Muted);
            ui.add(workspace);
            ui.add(
                egui::Label::new(egui::RichText::new(&about).font(tokens.font(11.5, Weight::Regular, true)))
                    .wrap(),
            );
        });
    ui.horizontal(|ui| {
        if ui.add(Button::new("Copy")).clicked() {
            did = Some(LogDid::Copy(format!("{}\n{about}", e.label)));
        }
        let again =
            ui.add_enabled_ui(e.again.is_some(), |ui| ui.add(Button::new("Send this input again"))).inner;
        let again = if e.again.is_some() {
            again.on_hover_text("The node gets the same again, as if it came down the wire")
        } else {
            again.on_disabled_hover_text("What it got was too long to keep")
        };
        if again.clicked() {
            did = Some(LogDid::Again(e.seq));
        }
    });
    did
}
