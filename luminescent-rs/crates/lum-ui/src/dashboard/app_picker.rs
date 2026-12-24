//! "Add app…": the installed apps with their icons, to search and tick. The list is read on a thread, there can be
//! hundreds of `.desktop` files.

use std::sync::mpsc::Receiver;

use egui::{Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::icons::Icons;
use crate::dialog::rounded;
use crate::text::{Text, hint};
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, TextInput, virtual_list_at};

const ROW: f32 = 34.0;
/// Rows on show.
const LIST: usize = 9;

/// Name and `.desktop` file.
pub type App = (String, String);

#[derive(Debug)]
pub enum Picked {
    Open,
    Cancelled,
    Apps(Vec<App>),
}

pub struct AppPicker {
    /// Several can be ticked (for a box), or one is chosen (for the item window).
    several: bool,
    query: String,
    apps: Option<Vec<App>>,
    coming: Option<Receiver<Vec<App>>>,
    ticked: Vec<String>,
    at: usize,
    fresh: bool,
    icons: Icons,
}

impl std::fmt::Debug for AppPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppPicker").field("query", &self.query).finish_non_exhaustive()
    }
}

/// There is a list of apps to show on this system.
pub fn available() -> bool {
    cfg!(target_os = "linux")
}

#[cfg(target_os = "linux")]
fn installed() -> Vec<App> {
    let list = lum_platform::apps::apps().into_iter();
    list.map(|(name, path)| (name, path.to_string_lossy().into_owned())).collect()
}

#[cfg(not(target_os = "linux"))]
fn installed() -> Vec<App> {
    Vec::new()
}

/// Apps with every word of `query` in their name, those that start with it first.
fn found<'a>(apps: &'a [App], query: &str) -> Vec<&'a App> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(bool, &App)> = apps
        .iter()
        .map(|app| (app.0.to_lowercase(), app))
        .filter(|(name, _)| words.iter().all(|w| name.contains(w)))
        .map(|(name, app)| (!name.starts_with(&query), app))
        .collect();
    hits.sort_by_key(|(later, _)| *later);
    hits.into_iter().map(|(_, app)| app).collect()
}

impl AppPicker {
    pub fn new(ctx: &Context, several: bool) -> AppPicker {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new().name("installed-apps".into()).spawn(move || {
            if tx.send(installed()).is_ok() {
                ctx.request_repaint();
            }
        });
        if let Err(e) = started {
            tracing::warn!("could not read the installed apps: {e}");
        }
        AppPicker { coming: Some(rx), ..AppPicker::with(None, several) }
    }

    /// With this list of apps.
    pub fn with(apps: Option<Vec<App>>, several: bool) -> AppPicker {
        AppPicker {
            several,
            query: String::new(),
            apps,
            coming: None,
            ticked: Vec::new(),
            at: 0,
            fresh: true,
            icons: Icons::default(),
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Picked {
        if let Some(apps) = self.coming.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.apps = Some(apps);
            self.coming = None;
        }
        let mut done = None;
        let title = if self.several { "Add apps" } else { "Choose an app" };
        let (_, closed) = rounded(ctx, Id::unique("lum-app-picker"), title, 460.0, |ui| {
            done = self.body(ui);
        });
        match done {
            _ if closed => Picked::Cancelled,
            Some(apps) if apps.is_empty() => Picked::Cancelled,
            Some(apps) => Picked::Apps(apps),
            None => Picked::Open,
        }
    }

    /// What was picked, or an empty list for Cancel.
    fn body(&mut self, ui: &mut Ui) -> Option<Vec<App>> {
        let tokens = Tokens::of(ui.ctx());
        let step = ui.input_mut(|i| {
            i64::from(i.consume_key(Modifiers::NONE, Key::ArrowDown))
                - i64::from(i.consume_key(Modifiers::NONE, Key::ArrowUp))
        });
        let search = ui
            .add(TextInput::new(&mut self.query).search().hint("Search your apps…").name("Search your apps"));
        if std::mem::take(&mut self.fresh) {
            search.request_focus();
        }
        if search.changed() {
            self.at = 0;
        }
        let Some(apps) = &self.apps else {
            ui.add(hint("Reading your apps…").px(12.0));
            ui.add_space(ROW * LIST as f32);
            return None;
        };
        let hits = found(apps, &self.query);
        self.at = self.at.saturating_add_signed(step as isize).min(hits.len().saturating_sub(1));
        if hits.is_empty() {
            ui.add(hint("No app has that name.").px(12.0));
        }
        let (icons, ticked, at) = (&mut self.icons, &self.ticked, self.at);
        let several = self.several;
        let clicked = virtual_list_at(
            ui,
            Id::unique("lum-app-picker-list"),
            hits.len(),
            ROW,
            ROW * LIST as f32,
            (step != 0).then_some(at),
            |ui, i| {
                let (name, path) = hits[i];
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                let on = ticked.contains(path);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::ListItem, true, on || i == at, name.clone())
                });
                let fill = if i == at {
                    tokens.p.primary_muted
                } else if response.hovered() {
                    tokens.p.bg_card_hover
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect, tokens.rs(), fill);
                let mut x = rect.min.x + 10.0;
                if several {
                    paint_tick(ui, &tokens, pos2(x, rect.center().y - 8.0), on);
                    x += 28.0;
                }
                if let Some(icon) = icons.get(ui.ctx(), path) {
                    let at = Rect::from_min_size(pos2(x, rect.center().y - 9.0), vec2(18.0, 18.0));
                    egui::Image::new(icon).paint_at(ui, at);
                }
                let words = ui.painter().layout_job(Text::new(name).px(13.0).elide().job(&tokens));
                let y = rect.center().y - words.size().y / 2.0;
                ui.painter().galley(pos2(x + 28.0, y), words, tokens.p.text_primary);
                response
            },
        );
        let now = hits.get(self.at).map(|a| (*a).clone());
        let mut picked = None;
        if let Some(i) = clicked {
            self.at = i;
            let app = hits[i].clone();
            if !self.several {
                picked = Some(vec![app]);
            } else if let Some(there) = self.ticked.iter().position(|p| *p == app.1) {
                self.ticked.remove(there);
            } else {
                self.ticked.push(app.1);
            }
        }
        let ready = if self.ticked.is_empty() { usize::from(now.is_some()) } else { self.ticked.len() };
        // the window keeps its size while what is found gets less
        let shown = hits.len().clamp(1, LIST);
        ui.add_space(8.0 + ROW * (LIST - shown) as f32);
        let mut add = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let line = vec2(ui.available_width(), 32.0);
        ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if !self.several {
                "Choose".to_owned()
            } else if ready > 1 {
                format!("Add {ready} apps")
            } else {
                "Add".to_owned()
            };
            ui.add_enabled_ui(ready > 0, |ui| add |= ui.add(Button::primary(label)).clicked());
            if ui.add(Button::ghost("Cancel")).clicked() {
                picked = Some(Vec::new());
            }
            if self.several {
                ui.add(Text::new("Click to tick more than one").px(11.5).tone(Tone::Muted));
            }
        });
        if add && ready > 0 {
            let chosen = |path: &String| apps.iter().find(|(_, p)| p == path).cloned();
            picked = Some(if self.ticked.is_empty() {
                now.into_iter().collect()
            } else {
                self.ticked.iter().filter_map(chosen).collect()
            });
        }
        picked
    }
}

fn paint_tick(ui: &Ui, tokens: &Tokens, at: egui::Pos2, on: bool) {
    let rect = Rect::from_min_size(at, vec2(16.0, 16.0));
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, tokens.p.chip(4.0), tokens.p.primary);
        let line = vec![rect.min + vec2(4.0, 8.0), rect.min + vec2(7.0, 11.0), rect.min + vec2(12.0, 5.0)];
        painter.add(egui::Shape::line(line, Stroke::new(2.0, tokens.p.on_primary)));
    } else {
        painter.rect_stroke(
            rect,
            tokens.p.chip(4.0),
            Stroke::new(1.5, tokens.p.text_muted),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_finds_apps_by_any_word_and_the_start_first() {
        let apps: Vec<App> = ["Campfire", "Files", "Firefox", "Firefox Private Window"]
            .map(|n| (n.to_owned(), format!("/apps/{n}.desktop")))
            .to_vec();
        let names = |q: &str| found(&apps, q).into_iter().map(|a| a.0.as_str()).collect::<Vec<_>>();
        assert_eq!(names("fire"), ["Firefox", "Firefox Private Window", "Campfire"]);
        assert_eq!(names("window fire"), ["Firefox Private Window"]);
        assert_eq!(names("").len(), 4);
        assert!(names("gimp").is_empty());
    }
}
