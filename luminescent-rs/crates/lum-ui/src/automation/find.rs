//! Ctrl+F: finds a node by its name, its type or what is written in it, and brings it to the middle.

use egui::{Align2, Context, Key, Modifiers, Rect, pos2, vec2};
use lum_automation::doc;
use serde_json::Value;

use crate::theme::{Tokens, Tone};
use crate::widgets::{IconButton, TextInput};

#[derive(Default)]
pub struct Find {
    text: String,
    at: usize,
    shown: bool,
}

pub enum Found {
    Nothing,
    /// This node goes to the middle.
    Node(String),
    Closed,
}

/// The nodes that match, in the order they were added.
pub fn matches(nodes: &[Value], text: &str) -> Vec<String> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let has = |n: &Value| {
        let spec = lum_automation::spec::spec(doc::str_of(n, "type"));
        doc::str_of(n, "title").to_lowercase().contains(&q)
            || spec.is_some_and(|s| s.title.to_lowercase().contains(&q))
            || n["fields"]
                .as_object()
                .into_iter()
                .flat_map(|f| f.values())
                .any(|v| v.as_str().is_some_and(|s| s.to_lowercase().contains(&q)))
    };
    nodes.iter().filter(|n| has(n)).map(|n| doc::str_of(n, "id").to_owned()).collect()
}

impl Find {
    pub fn show(&mut self, ctx: &Context, rect: Rect, nodes: &[Value]) -> Found {
        let (escape, back, next) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::SHIFT, Key::Enter) || i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::ArrowDown),
            )
        });
        let mut closed = escape;
        let mut changed = false;
        let tokens = Tokens::of(ctx);
        egui::Area::new(egui::Id::unique("automation-find"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(rect.center().x, rect.min.y + 84.0))
            .pivot(Align2::CENTER_TOP)
            .constrain_to(rect)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(tokens.p.bg_card)
                    .stroke(egui::Stroke::new(1.0, tokens.p.border))
                    .corner_radius(tokens.r())
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let edit = ui.add(
                                TextInput::new(&mut self.text)
                                    .search()
                                    .hint("Find a node…")
                                    .width(260.0)
                                    .id(egui::Id::unique("automation-find-text")),
                            );
                            if !std::mem::replace(&mut self.shown, true) {
                                edit.request_focus();
                            }
                            changed = edit.changed();
                            let found = matches(nodes, &self.text);
                            if changed {
                                self.at = 0;
                            } else if !found.is_empty() && next {
                                self.at = (self.at + 1) % found.len();
                            } else if !found.is_empty() && back {
                                self.at = (self.at + found.len() - 1) % found.len();
                            }
                            let count = match found.len() {
                                0 if self.text.trim().is_empty() => String::new(),
                                0 => "None".to_owned(),
                                n => format!("{} of {n}", self.at.min(n - 1) + 1),
                            };
                            ui.allocate_ui(vec2(64.0, 20.0), |ui| {
                                ui.set_min_width(64.0);
                                ui.add(crate::text::label(count).px(12.0).tone(Tone::Muted))
                            });
                            closed |= ui.add(IconButton::close().ghost().tooltip("Close (Esc)")).clicked();
                        });
                    });
            });
        if closed {
            return Found::Closed;
        }
        if changed || next || back {
            let found = matches(nodes, &self.text);
            if let Some(id) = found.get(self.at) {
                return Found::Node(id.clone());
            }
        }
        Found::Nothing
    }
}
