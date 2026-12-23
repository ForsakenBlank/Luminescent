//! The Variables panel: every variable with its value, to add, change or delete before Save.

use egui::{Context, Ui, vec2};
use serde_json::{Map, Value};

use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, IconButton, TextInput};

struct Row {
    /// The variable it came from, name and value; none for one added here.
    was: Option<(String, String)>,
    name: String,
    value: String,
}

pub struct VarsPanel {
    rows: Vec<Row>,
    /// Variables whose row was deleted.
    gone: Vec<String>,
    /// Something was typed: the panel no longer follows the engine.
    edited: bool,
    fresh: bool,
}

pub enum VarsDone {
    Open,
    Cancelled,
    /// What was changed, and nothing else: a counter may have gone on since.
    Saved {
        set: Vec<(String, String)>,
        gone: Vec<String>,
    },
}

impl VarsPanel {
    pub fn new(vars: &Map<String, Value>) -> VarsPanel {
        let mut rows: Vec<Row> = vars
            .iter()
            .map(|(name, v)| {
                let value = lum_automation::text::py_str(v);
                Row { was: Some((name.clone(), value.clone())), name: name.clone(), value }
            })
            .collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        VarsPanel { rows, gone: Vec::new(), edited: false, fresh: true }
    }

    /// A node changed a variable while the panel is open: show it, unless something was typed already.
    pub fn engine_changed(&mut self) {
        self.fresh = true;
    }

    pub fn needs_reload(&self) -> bool {
        self.fresh && !self.edited
    }

    pub fn reload(&mut self, vars: &Map<String, Value>) {
        *self = VarsPanel { fresh: false, ..VarsPanel::new(vars) };
    }

    fn add(&mut self) {
        let taken = |name: &str| self.rows.iter().any(|r| r.name.trim() == name);
        let mut name = "name".to_owned();
        let mut n = 2;
        while taken(&name) {
            name = format!("name{n}");
            n += 1;
        }
        self.rows.push(Row { was: None, name, value: String::new() });
        self.edited = true;
    }

    fn remove(&mut self, i: usize) {
        if let Some((name, _)) = self.rows.remove(i).was {
            self.gone.push(name);
        }
        self.edited = true;
    }

    /// Whether another row has this one's name too.
    fn twice(&self, i: usize) -> bool {
        let name = self.rows[i].name.trim();
        !name.is_empty() && self.rows.iter().enumerate().any(|(j, r)| j != i && r.name.trim() == name)
    }

    fn can_save(&self) -> bool {
        (0..self.rows.len()).all(|i| !self.twice(i))
    }

    fn saved(&self) -> VarsDone {
        let mut gone = self.gone.clone();
        let mut set = Vec::new();
        for r in &self.rows {
            let name = r.name.trim();
            let renamed = r.was.as_ref().filter(|(was, _)| was != name);
            gone.extend(renamed.map(|(was, _)| was.clone()));
            let same = r.was.as_ref().is_some_and(|(was, value)| was == name && *value == r.value);
            if !name.is_empty() && !same {
                set.push((name.to_owned(), r.value.clone()));
            }
        }
        VarsDone::Saved { set, gone }
    }

    pub fn show(&mut self, ctx: &Context) -> VarsDone {
        self.fresh = false;
        let tokens = Tokens::of(ctx);
        let mut done = VarsDone::Open;
        let modal = egui::Modal::new(egui::Id::unique("automation-vars")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.add(Text::new("Variables").px(16.0).semibold());
            ui.add_space(4.0);
            ui.add(
                Text::new("Kept between restarts. Use them with a Variable node, Set variable, or {var:name} in any field.")
                    .px(12.0)
                    .tone(Tone::Muted)
                    .wrap(),
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| self.table(ui, &tokens));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(Button::new("+ Add")).clicked() {
                    self.add();
                }
                if !self.can_save() {
                    ui.add(Text::new("Two variables have the same name.").px(12.0).tone(Tone::Danger));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = ui.add_enabled_ui(self.can_save(), |ui| ui.add(Button::primary("Save"))).inner;
                    if save.clicked() {
                        done = self.saved();
                    }
                    if ui.add(Button::ghost("Cancel")).clicked() {
                        done = VarsDone::Cancelled;
                    }
                });
            });
            if matches!(done, VarsDone::Open) && self.can_save() && crate::dialog::enter_saves(ui.ctx()) {
                done = self.saved();
            }
        });
        // a click beside it must not throw away what was typed; Esc and Cancel still do
        let missed = self.edited && modal.backdrop_response.clicked();
        if matches!(done, VarsDone::Open) && !missed && modal.should_close() {
            done = VarsDone::Cancelled;
        }
        done
    }

    fn table(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let mut gone = None;
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2(180.0, 18.0),
                egui::Label::new(egui::RichText::new("Name").color(tokens.p.text_muted)),
            );
            ui.add(egui::Label::new(egui::RichText::new("Value").color(tokens.p.text_muted)));
        });
        for i in 0..self.rows.len() {
            let twice = self.twice(i);
            let Row { name, value, .. } = &mut self.rows[i];
            ui.horizontal(|ui| {
                let a = ui.add(TextInput::new(name).width(180.0).name(format!("Variable {} name", i + 1)));
                let b = ui.add(TextInput::new(value).width(270.0).name(format!("Variable {} value", i + 1)));
                if twice {
                    ui.painter().rect_stroke(
                        a.rect,
                        tokens.rs(),
                        egui::Stroke::new(1.0, crate::theme::DANGER),
                        egui::StrokeKind::Inside,
                    );
                }
                if a.changed() || b.changed() {
                    self.edited = true;
                }
                if ui.add(IconButton::close().tooltip("Delete")).clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            self.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_writes_only_what_was_changed() {
        let vars = serde_json::json!({"count": "1", "who": "Ada", "old": "x"});
        let mut panel = VarsPanel::new(vars.as_object().expect("a map"));
        let row = |p: &VarsPanel, name: &str| p.rows.iter().position(|r| r.name == name).expect("there");
        let who = row(&panel, "who");
        panel.rows[who].value = "Grace".into();
        let old = row(&panel, "old");
        panel.rows[old].name = "new".into();
        panel.add();
        panel.add();
        assert_eq!(panel.rows.last().map(|r| r.name.as_str()), Some("name2"));
        let last = panel.rows.len() - 1;
        panel.remove(last);
        let VarsDone::Saved { set, gone } = panel.saved() else { panic!("not saved") };
        let set: Vec<_> = set.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(set, [("new", "x"), ("who", "Grace"), ("name", "")], "count is left to the nodes");
        assert_eq!(gone, ["old"]);
        assert!(panel.can_save());
        panel.rows[who].name = "count".into();
        assert!(!panel.can_save(), "two with one name");
    }
}
