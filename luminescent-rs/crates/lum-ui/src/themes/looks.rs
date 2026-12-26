//! The looks at the top of the Themes page: save how everything looks under a name, switch to another one, back to the one
//! before, and `.lumlook` files. A click asks the app, which has the settings and the desktop.

use std::path::{Path, PathBuf};

use egui::{Align, Align2, Id, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lum_core::looks::{self, Look, Looks, Part};
use lum_platform::dialogs::Request;
use lum_theme::{Role, Theme, ThemeStore, shades};
use serde_json::{Map, Value, json};

use crate::dialog::{self, AskDialog, Outcome};
use crate::fonts::Weight;
use crate::overlay::nav;
use crate::text::{Text, caps};
use crate::theme::{Tokens, Tone, alpha, colour};
use crate::themes::page::{FileAsk, FileJob, file_name_of};
use crate::widgets::{self, Button, Checkbox, IconShape, menu};

const CARD: egui::Vec2 = vec2(142.0, 104.0);
/// The ready-made ones have this before their name as their id.
const READY: &str = "ready:";

/// What a look on the page wants done.
#[derive(Debug, Clone, PartialEq)]
pub enum LookAsk {
    /// Keep how it looks now under this name, in the place of the look with this id if there is one.
    Save {
        name: String,
        id: String,
    },
    Apply(Box<Look>, Vec<Part>),
}

#[derive(Debug, Default)]
pub struct Out {
    pub asks: Vec<LookAsk>,
    pub files: Vec<FileAsk>,
    pub notify: Vec<(String, String)>,
}

#[derive(Debug)]
enum Ask {
    Save,
    Rename(String),
    Delete(String),
    Message,
}

#[derive(Debug)]
enum Done {
    Exported(Result<PathBuf, String>),
    Imported(Result<Box<Look>, String>),
}

/// "What should change": a look with a tick for each of its parts.
#[derive(Debug)]
struct Ticks {
    look: Look,
    parts: Vec<(Part, bool)>,
    title: String,
}

#[derive(Debug)]
pub struct Strip {
    looks: Looks,
    ready: Vec<Look>,
    dialog: Option<(Ask, AskDialog)>,
    ticks: Option<Ticks>,
    done: (std::sync::mpsc::Sender<Done>, std::sync::mpsc::Receiver<Done>),
    working: usize,
    out: Out,
    ctx: Option<egui::Context>,
}

fn dialog_id() -> Id {
    Id::unique("looks-dialog")
}

enum Act {
    Apply(Look),
    Choose(Look),
    Replace(Look),
    Rename(Look),
    Export(Look),
    Delete(Look),
}

/// A ready-made look: name, (accent, background, text), corner radius, font, the theme's style, the bar's style and
/// the settings.
type Ready = (&'static str, [&'static str; 3], i64, &'static str, Value, &'static str, Value);

fn ready_made() -> Vec<Look> {
    // every one of them says something about each of these, or what one brought would stay with the next
    let usual = json!({
        "ui.backdrop_pattern": "theme", "ui.backdrop_halo": true, "ui.backdrop_vignette": false,
        "ui.backdrop_tint": 0.0, "ui.panel_glass": false, "ui.chrome_backing": "shadow",
        "dashboard.header_style": "bar", "dashboard.box_opacity": 1.0, "appearance.contrast": "normal",
    });
    let list: Vec<Ready> = vec![
        (
            "Caelestia",
            ["#D0BCFF", "#141218", "#E6E0E9"],
            20,
            "",
            json!({"border_width": 0, "control_radius": 16, "card": "filled", "dots": {"style": "none"},
                "shadow": {"offset": 8, "blur": 32, "opacity": 0.4}, "motion": {"style": "caelestia"}}),
            "caelestia",
            json!({"ui.backdrop_halo": false, "dashboard.header_style": "plain", "ui.chrome_backing": "pill"}),
        ),
        (
            "Glass",
            ["#7CC4FF", "#0E1420", "#EAF2FB"],
            16,
            "",
            json!({"control_radius": 12, "shadow": {"offset": 12, "blur": 40, "opacity": 0.45},
                "dots": {"style": "none"}}),
            "floating",
            json!({"ui.panel_glass": true, "dashboard.box_opacity": 0.7, "ui.chrome_backing": "pill"}),
        ),
        (
            "Flat",
            ["#4C8DFF", "#16181D", "#E8EAEE"],
            8,
            "",
            json!({"border_width": 0, "card": "filled", "glow_strength": 0, "dots": {"style": "none"},
                "shadow": {"offset": 0, "blur": 0, "opacity": 0}}),
            "segmented",
            json!({"ui.backdrop_halo": false, "dashboard.header_style": "plain", "ui.chrome_backing": "none"}),
        ),
        (
            "Neon",
            ["#FF2BD6", "#0A0612", "#F6EAFB"],
            12,
            "",
            json!({"glow_strength": 2, "dots": {"style": "grid", "step": 36, "opacity": 0.8}, "toast_style": "glow"}),
            "glow",
            json!({"ui.backdrop_vignette": true, "ui.backdrop_tint": 0.08}),
        ),
        (
            "Terminal",
            ["#3BE477", "#050805", "#C8F7D4"],
            2,
            "Geist Mono",
            json!({"control_radius": 2, "pill_radius": 2, "card": "flat", "glow_strength": 0.4,
                "dots": {"style": "cross", "step": 40}, "motion": {"style": "snappy"}, "toast_style": "outline"}),
            "terminal",
            json!({"ui.backdrop_halo": false, "dashboard.header_style": "plain", "ui.chrome_backing": "none"}),
        ),
        (
            "Paper",
            ["#B4562E", "#F7F2E8", "#2C2620"],
            6,
            "",
            json!({"control_radius": 4, "glow_strength": 0, "dots": {"style": "lines", "step": 28, "opacity": 0.6},
                "shadow": {"offset": 2, "blur": 10, "opacity": 0.12}}),
            "underline",
            json!({"ui.backdrop_halo": false, "dashboard.header_style": "plain"}),
        ),
        (
            "High contrast",
            ["#FFE600", "#000000", "#FFFFFF"],
            4,
            "",
            json!({"border_width": 2, "glow_strength": 0, "dots": {"style": "none"}, "card": "outline"}),
            "solid",
            json!({"ui.backdrop_pattern": "none", "ui.backdrop_halo": false, "appearance.contrast": "strong",
                "dashboard.header_style": "filled", "ui.chrome_backing": "pill"}),
        ),
    ];
    list.into_iter()
        .map(|(name, [accent, bg, text], radius, font, style, bar, more)| {
            let roles = [("primary", accent), ("bg", bg), ("text", text)];
            let roles: Map<String, Value> =
                roles.into_iter().map(|(k, v)| (k.to_owned(), json!(v))).collect();
            let colours: Map<String, Value> =
                shades::colours_from_roles(&roles).into_iter().map(|(k, v)| (k, json!(v))).collect();
            let mut theme = Theme::new(String::new(), &format!("{name} look"), None);
            theme.set("colours", Value::Object(colours));
            theme.0.shift_remove("gradients");
            theme.set("radius", json!(radius));
            theme.set("style", style);
            if !font.is_empty() {
                theme.set("font_family", json!(font));
            }
            let mut settings: Map<String, Value> = Map::new();
            let bar = nav::preset(bar).unwrap_or_default().to_map();
            settings.extend(bar.into_iter().map(|(k, v)| (format!("nav.{k}"), v)));
            for values in [&usual, &more] {
                settings.extend(values.as_object().cloned().unwrap_or_default());
            }
            let id = format!("{READY}{name}");
            let whole = Look { id, name: name.to_owned(), theme: theme.0, settings, ..Look::default() };
            // the same sieve as for a shared one, which takes out what is no look (what is at the ends of the bar)
            Look::read(&whole.write()).unwrap_or(whole)
        })
        .collect()
}

impl Strip {
    pub fn new(file: &Path) -> Strip {
        Strip {
            looks: Looks::load(file),
            ready: ready_made(),
            dialog: None,
            ticks: None,
            done: std::sync::mpsc::channel(),
            working: 0,
            out: Out::default(),
            ctx: None,
        }
    }

    pub fn looks(&mut self) -> &mut Looks {
        &mut self.looks
    }

    /// The ready-made ones, for tests.
    pub fn ready(&self) -> &[Look] {
        &self.ready
    }

    pub fn has_dialog(&self) -> bool {
        self.dialog.is_some() || self.ticks.is_some()
    }

    pub fn is_working(&self) -> bool {
        self.working > 0
    }

    pub fn ui(&mut self, ui: &mut Ui, active_theme: &str) {
        let tokens = Tokens::of(ui.ctx());
        self.ctx = Some(ui.ctx().clone());
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add(caps("Looks"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = ui.add(Button::ghost("Save the current look\u{2026}"));
                let tip = "The theme, the bar, the overlay, the boxes, the animations, and what Hyprland and Caelestia look like";
                if widgets::tip(save, tip).clicked() {
                    let ask = AskDialog::ask_text(dialog_id(), "Save the current look", "Name:", active_theme);
                    self.dialog = Some((Ask::Save, ask));
                }
                let import = ui.add(Button::ghost("Import a look\u{2026}"));
                if widgets::tip(import, "A look someone shared (.lumlook)").clicked() {
                    let request = Request::new("Import a look")
                        .folder(Some(lum_core::paths::user_home()))
                        .filter("Luminescent looks", &["lumlook"]);
                    self.out.files.push(FileAsk { job: FileJob::ImportLook, save: false, request });
                }
                if let Some(before) = self.looks.before() {
                    let back = ui.add(Button::ghost("Back to the look before"));
                    if back.clicked() {
                        let (look, parts) = (before.clone(), before.parts());
                        self.out.asks.push(LookAsk::Apply(Box::new(look), parts));
                    }
                }
            });
        });
        let mut act = None;
        let cards = self.looks.all().iter().map(|l| (l, false)).chain(self.ready.iter().map(|l| (l, true)));
        egui::ScrollArea::horizontal().id_salt("looks").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (look, ready) in cards {
                    if let Some(a) = card(ui, look, ready, &tokens) {
                        act = Some(a);
                    }
                }
            });
            ui.add_space(4.0);
        });
        if let Some(act) = act {
            self.act(act);
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Apply(look) => {
                let parts = look.parts();
                self.out.asks.push(LookAsk::Apply(Box::new(look), parts));
            }
            Act::Choose(look) => {
                let title = format!("Use {}", look.name);
                self.choose(look, title);
            }
            Act::Replace(look) => self.out.asks.push(LookAsk::Save { name: look.name, id: look.id }),
            Act::Rename(look) => {
                let ask = AskDialog::ask_text(dialog_id(), "Rename look", "New name:", &look.name);
                self.dialog = Some((Ask::Rename(look.id), ask));
            }
            Act::Export(look) => {
                let request = Request::new("Export a look")
                    .folder(Some(lum_core::paths::user_home()))
                    .file_name(&format!("{}.lumlook", file_name_of(&look.name)))
                    .filter("Luminescent looks", &["lumlook"]);
                self.out.files.push(FileAsk { job: FileJob::ExportLook(look.id), save: true, request });
            }
            Act::Delete(look) => {
                let text = format!("Delete the look \u{201c}{}\u{201d}? Its theme stays.", look.name);
                let ask = AskDialog::confirm(dialog_id(), "Delete look", &text, "Delete", "Cancel", true);
                self.dialog = Some((Ask::Delete(look.id), ask));
            }
        }
    }

    fn choose(&mut self, look: Look, title: String) {
        let parts = look.parts().into_iter().map(|p| (p, true)).collect();
        self.ticks = Some(Ticks { look, parts, title });
    }

    pub fn file_chosen(&mut self, job: &FileJob, path: PathBuf, store: &mut ThemeStore) {
        let (tx, ctx) = (self.done.0.clone(), self.ctx.clone());
        let work: Box<dyn FnOnce() -> Done + Send> = match job {
            FileJob::ImportLook => {
                let importer = store.importer();
                Box::new(move || Done::Imported(read(&path, importer).map(Box::new)))
            }
            FileJob::ExportLook(id) => {
                let Some(look) = self.looks.get(id).cloned() else { return };
                let named = path.extension().is_some_and(|e| e == "lumlook");
                let path = if named { path } else { path.with_extension("lumlook") };
                Box::new(move || Done::Exported(write(&look, &path).map(|()| path)))
            }
            _ => return,
        };
        self.working += 1;
        std::thread::spawn(move || {
            let _ = tx.send(work());
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    pub fn files_done(&mut self) {
        while let Ok(done) = self.done.1.try_recv() {
            self.working -= 1;
            match done {
                Done::Exported(Ok(path)) => {
                    self.out.notify.push(("Themes".into(), format!("Saved {}", path.display())));
                }
                Done::Imported(Ok(mut look)) => {
                    look.id = lum_core::dashboard::new_id();
                    self.looks.put((*look).clone());
                    let title = format!("\u{201c}{}\u{201d} was added. Use it now?", look.name);
                    self.choose(*look, title);
                }
                Done::Exported(Err(e)) => self.message("Export a look", &e),
                Done::Imported(Err(e)) => self.message("Import a look", &e),
            }
        }
    }

    fn message(&mut self, title: &str, text: &str) {
        self.dialog = Some((Ask::Message, AskDialog::error(dialog_id(), title, text)));
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some((kind, mut dialog)) = self.dialog.take() {
            match dialog.show(ctx) {
                Outcome::Open => self.dialog = Some((kind, dialog)),
                Outcome::Cancelled => {}
                Outcome::Accepted(_) => {
                    let text = dialog.text().trim().to_owned();
                    match kind {
                        Ask::Save if !text.is_empty() => {
                            // the same name again is the same look, as it is now
                            let same = self.looks.all().iter().find(|l| l.name == text);
                            let id = same.map(|l| l.id.clone()).unwrap_or_default();
                            self.out.asks.push(LookAsk::Save { name: text, id });
                        }
                        Ask::Rename(id) if !text.is_empty() => self.looks.rename(&id, &text),
                        Ask::Delete(id) => self.looks.remove(&id),
                        _ => {}
                    }
                }
            }
        }
        if let Some(mut ticks) = self.ticks.take() {
            match ticks.show(ctx) {
                Outcome::Open => self.ticks = Some(ticks),
                Outcome::Cancelled => {}
                Outcome::Accepted(_) => {
                    let parts = ticks.parts.iter().filter(|(_, on)| *on).map(|(p, _)| *p).collect();
                    self.out.asks.push(LookAsk::Apply(Box::new(ticks.look), parts));
                }
            }
        }
    }

    pub fn take_out(&mut self) -> Out {
        std::mem::take(&mut self.out)
    }
}

impl Ticks {
    fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::Open;
        let (_, closed) = dialog::rounded(ctx, Id::unique("looks-ticks"), &self.title, 460.0, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.add(Text::new("What should change:").px(12.5).tone(Tone::Secondary));
            for (part, on) in &mut self.parts {
                ui.add(Checkbox::new(on, part.label()));
            }
            let help = "Commands, hotkeys and what is in your boxes are never part of a look. How it is now is kept: Back to the look before brings it back.";
            ui.add(Text::new(help).px(11.5).tone(Tone::Help).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let any = self.parts.iter().any(|(_, on)| *on);
                    if ui.add_enabled(any, Button::primary("Use it").min_width(84.0)).clicked() {
                        outcome = Outcome::Accepted(String::new());
                    }
                    if ui.add(Button::ghost("Not now").min_width(84.0)).clicked() {
                        outcome = Outcome::Cancelled;
                    }
                });
            });
        });
        if closed { Outcome::Cancelled } else { outcome }
    }
}

fn read(path: &Path, importer: lum_theme::store::Importer) -> Result<Look, String> {
    let (mut look, theme) = looks::import(path).map_err(|e| e.to_string())?;
    if let Some(theme) = theme {
        look.theme = importer.read_text(&theme).map_err(|e| e.to_string())?.0;
    }
    Ok(look)
}

fn write(look: &Look, path: &Path) -> Result<(), String> {
    let theme = (!look.theme.is_empty())
        .then(|| lum_theme::store::theme_file(&Theme(look.theme.clone())).to_string());
    looks::export(look, theme.as_deref(), path).map_err(|e| e.to_string())
}

fn card(ui: &mut Ui, look: &Look, ready: bool, tokens: &Tokens) -> Option<Act> {
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    let picture = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 24.0));
    if ui.is_rect_visible(rect) {
        miniature(ui, picture, look, tokens);
        let line = if response.hovered() { Stroke::new(1.5, tokens.p.primary) } else { tokens.p.line() };
        ui.painter().rect_stroke(picture, tokens.rs(), line, StrokeKind::Inside);
        let font = tokens.font(12.0, Weight::Medium, false);
        let tone = if response.hovered() { tokens.p.text_primary } else { tokens.p.text_secondary };
        let name = pos2(rect.min.x + 2.0, rect.max.y - 9.0);
        let words = ui.painter().with_clip_rect(rect);
        words.text(name, Align2::LEFT_CENTER, &look.name, font, tone);
    }
    let said = format!("Look: {}", look.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
    widgets::focus::ring(ui, &response, picture, tokens.rs(), tokens);
    let mut act = response.clicked().then(|| Act::Apply(look.clone()));
    response.context_menu(|ui| {
        if menu::item(ui, "Use it").clicked() {
            act = Some(Act::Apply(look.clone()));
        }
        if menu::item(ui, "Use a part of it\u{2026}").clicked() {
            act = Some(Act::Choose(look.clone()));
        }
        if ready {
            return;
        }
        menu::separator(ui);
        if menu::item(ui, "Save how it looks now here").clicked() {
            act = Some(Act::Replace(look.clone()));
        }
        if menu::item(ui, "Rename\u{2026}").clicked() {
            act = Some(Act::Rename(look.clone()));
        }
        if menu::item(ui, "Export\u{2026}").clicked() {
            act = Some(Act::Export(look.clone()));
        }
        menu::separator(ui);
        if menu::danger(ui, "Delete").clicked() {
            act = Some(Act::Delete(look.clone()));
        }
    });
    let parts: Vec<&str> = look.parts().iter().map(|p| p.label()).collect();
    response.on_hover_text(parts.join("\n"));
    act
}

/// The look in small: its background, its bar at its edge and two boxes.
fn miniature(ui: &Ui, rect: Rect, look: &Look, tokens: &Tokens) {
    let theme = Theme(look.theme.clone());
    let (palette, radius) = if look.theme.is_empty() {
        (None, tokens.r())
    } else {
        (Some(theme.palette()), theme.radius() as f32)
    };
    let of = |role: Role, own: egui::Color32| palette.as_ref().map_or(own, |p| colour(p.get(role)));
    let (bg, box_bg) = (of(Role::BgBase, tokens.p.bg_base), of(Role::BgCard, tokens.p.bg_card));
    let (accent, text) = (of(Role::Primary, tokens.p.primary), of(Role::TextPrimary, tokens.p.text_primary));
    let line = Stroke::new(1.0, of(Role::Border, tokens.p.border));
    let painter = ui.painter();
    painter.rect_filled(rect, tokens.rs(), bg);
    let word = |key: &str| look.settings.get(key).and_then(Value::as_str).unwrap_or_default();
    let bar = match word("nav.edge") {
        "bottom" => Rect::from_center_size(pos2(rect.center().x, rect.max.y - 10.0), vec2(64.0, 9.0)),
        "left" => Rect::from_center_size(pos2(rect.min.x + 10.0, rect.center().y), vec2(9.0, 40.0)),
        "right" => Rect::from_center_size(pos2(rect.max.x - 10.0, rect.center().y), vec2(9.0, 40.0)),
        _ => Rect::from_center_size(pos2(rect.center().x, rect.min.y + 10.0), vec2(64.0, 9.0)),
    };
    let round = if matches!(word("nav.shape"), "square" | "full") { 0.0 } else { 4.5 };
    if word("nav.background") != "none" {
        painter.rect(bar, round, box_bg, line, StrokeKind::Inside);
    }
    let along = if bar.width() > bar.height() { vec2(18.0, 5.0) } else { vec2(5.0, 12.0) };
    let start = if bar.width() > bar.height() { vec2(12.0, 4.5) } else { vec2(4.5, 9.0) };
    painter.rect_filled(Rect::from_center_size(bar.min + start, along), round.min(2.5), accent);
    let boxes = Rect::from_min_max(rect.min + vec2(20.0, 22.0), rect.max - vec2(20.0, 18.0));
    let half = (boxes.width() - 8.0) / 2.0;
    let small = (radius * 0.4).min(8.0);
    for i in 0..2 {
        let at =
            Rect::from_min_size(boxes.min + vec2(i as f32 * (half + 8.0), 0.0), vec2(half, boxes.height()));
        painter.rect(at, small, box_bg, line, StrokeKind::Inside);
        for (n, w) in [(0, 0.7), (1, 0.5)] {
            let y = at.min.y + 11.0 + n as f32 * 9.0;
            let ink = if n == 0 && i == 0 { accent } else { alpha(text, 0.55) };
            painter.hline(at.min.x + 7.0..=at.min.x + 7.0 + (half - 14.0) * w, y, Stroke::new(3.0, ink));
        }
    }
    if look.has(Part::Hyprland) || look.has(Part::Caelestia) {
        let icon = Rect::from_center_size(rect.right_bottom() - vec2(11.0, 11.0), vec2(11.0, 11.0));
        IconShape::Display.paint_line(painter, icon, alpha(text, 0.7));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_looks_say_the_same_things_so_none_leaves_something_behind() {
        let all = ready_made();
        assert_eq!(all.len(), 7);
        let keys = |l: &Look| l.settings.keys().cloned().collect::<std::collections::BTreeSet<_>>();
        for look in &all {
            assert_eq!(keys(look), keys(&all[0]), "{}", look.name);
            assert_eq!(
                look.parts(),
                [Part::Theme, Part::Bar, Part::Overlay, Part::Dashboard],
                "{}",
                look.name
            );
            assert_eq!(look.settings.len(), 30 + 9, "{}: something does not fit its setting", look.name);
        }
    }
}
