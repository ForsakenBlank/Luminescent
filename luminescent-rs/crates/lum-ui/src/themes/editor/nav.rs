//! A theme's own navigation bar: the same options, styles and preview as Settings → Navigation bar, kept in the
//! theme's `nav`.

use egui::{Id, Ui};
use lum_core::settings::{Field, FieldType, Schema};
use serde_json::{Map, Value, json};

use super::pages::{card, head};
use super::{EditorOut, ThemeEditor};
use crate::overlay::nav::{KEYS, NavStyle};
use crate::overlay::pages::NAV_SECTIONS;
use crate::settings::nav::{extras, gallery, heading_above, preview};
use crate::text::{hint, label};
use crate::theme::Tokens;
use crate::widgets::{Checkbox, Combo, OpacitySlider, SpinBox};

impl ThemeEditor {
    pub(super) fn bar_page(&mut self, ui: &mut Ui, _out: &mut EditorOut) {
        head(
            ui,
            "Navigation bar",
            "The bar with the overlay's pages. A theme can bring its own; which pages are on it stays yours.",
        );
        let own = self.part(&["nav"]);
        let mut on = !own.is_empty();
        if ui.add(Checkbox::new(&mut on, "This theme has its own navigation bar")).changed() {
            if on {
                self.set_bar(NavStyle::default().to_map());
            } else {
                self.set_bar(Map::new());
            }
            return;
        }
        if !on {
            ui.add(hint("It is shown with your own bar from Settings → Navigation bar.").px(12.0).wrap());
            return;
        }
        let style = NavStyle::from_map(&own);
        // the preview is the theme being edited, not the one that is on
        let mine = Tokens { p: self.ui_palette(), nav: None, ..(*Tokens::of(ui.ctx())).clone() };
        let pages: Vec<String> = NAV_SECTIONS.iter().map(|(key, _)| (*key).to_owned()).collect();
        preview(ui, &mine, &style, &pages);
        let (picked, _) = card(ui, "STYLE", "", |ui| gallery(ui, &mine, &style, &[]));
        if let Some(style) = picked {
            self.set_bar(style.to_map());
            return;
        }

        let Some(section) = Schema::get().section("nav") else { return };
        let fields: Vec<&Field> = section.fields.iter().filter(|f| KEYS.contains(&f.key.as_str())).collect();
        let values = style.to_map();
        let mut changed: Option<(String, Value)> = None;
        // one card for each heading of the settings page
        let mut at = 0;
        while at < fields.len() {
            let title = heading_above(&fields[at].key).unwrap_or("MORE");
            let more = fields[at + 1..].iter().take_while(|f| heading_above(&f.key).is_none()).count();
            card(ui, title, "", |ui| {
                for field in &fields[at..=at + more] {
                    let now = values.get(&field.key).cloned().unwrap_or(Value::Null);
                    if let Some(value) = option_row(ui, field, &now) {
                        changed = Some((field.key.clone(), value));
                    }
                }
            });
            at += more + 1;
        }
        if let Some((key, value)) = changed {
            let mut options = values;
            options.insert(key, value);
            self.set_bar(options);
        }
    }

    fn set_bar(&mut self, options: Map<String, Value>) {
        if options.is_empty() {
            self.t.0.shift_remove("nav");
        } else {
            // options of a newer version stay in the theme
            let mut kept = self.part(&["nav"]);
            kept.extend(options);
            self.t.0.insert("nav".into(), Value::Object(kept));
        }
        self.change();
    }
}

/// One option by its kind; its new value when it was changed.
fn option_row(ui: &mut Ui, field: &Field, now: &Value) -> Option<Value> {
    let mut out = None;
    if field.kind == FieldType::Bool {
        let mut on = now.as_bool().unwrap_or(false);
        if ui.add(Checkbox::new(&mut on, &field.label)).on_hover_text(&field.help).changed() {
            out = Some(json!(on));
        }
        return out;
    }
    if field.kind == FieldType::Custom {
        ui.add(label(&field.label).px(12.5));
        let chosen: Vec<String> =
            now.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        return extras(ui, &chosen).map(|list| json!(list));
    }
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(180.0, 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(180.0);
                ui.add(label(&field.label).px(12.5).wrap()).on_hover_text(&field.help);
            },
        );
        match field.kind {
            FieldType::Choice => {
                let names: Vec<&str> = field.choices.iter().map(|(_, name)| name.as_str()).collect();
                let mut at = field.choices.iter().position(|(v, _)| v == now).unwrap_or(0);
                let width = ui.available_width().min(240.0);
                let id = Id::unique(("theme-editor-nav", field.key.as_str()));
                if ui.add(Combo::new(id, &mut at, &names).width(width)).changed() {
                    out = field.choices.get(at).map(|(v, _)| v.clone());
                }
            }
            FieldType::Opacity => {
                let mut value = now.as_f64().unwrap_or(1.0) as f32;
                ui.set_max_width(260.0);
                if ui.add(OpacitySlider::new(&mut value)).changed() {
                    out = Some(json!(f64::from((value * 100.0).round()) / 100.0));
                }
            }
            _ => {
                let mut n = now.as_f64().unwrap_or(0.0);
                let spin = SpinBox::new(&mut n, field.min..=field.max).step(field.step.max(1.0));
                if ui.add(spin.width(110.0).name(&field.label)).changed() {
                    out = Some(json!(n.round() as i64));
                }
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use lum_theme::Theme;

    use super::*;

    #[test]
    fn a_theme_keeps_what_it_does_not_know_and_can_give_its_bar_up() {
        let mut theme = Theme::builtin("dark", "Dark");
        theme.0.insert("nav".into(), json!({"shape": "pill", "from_the_future": 7}));
        let near = Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 900.0));
        let mut e = ThemeEditor::new(&theme, Vec::new(), near);
        e.set_bar(Map::from_iter([("shape".to_owned(), json!("flow"))]));
        assert_eq!(e.result().0["nav"], json!({"shape": "flow", "from_the_future": 7}));
        e.set_bar(Map::new());
        assert!(e.result().0.get("nav").is_none());
    }
}
