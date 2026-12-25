//! The right-hand column: what the part being edited looks like, drawn live in the theme as it is being
//! edited. On the Colours page a click on the picture finds that colour's row.

use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use lum_theme::Role;

use super::desktop::preview as desk;
use super::desktop::table;
use super::{Page, ThemeEditor};
use crate::fonts::Weight;
use crate::text::caps;
use crate::theme::{Palette, Tokens, Tone};
use crate::themes::Env;
use crate::themes::previews::{
    Canvas, Reg, paint_alert, paint_luminescent, paint_overlay, paint_panel, paint_toast,
};

/// What each colour is used for, shown when the pointer is on it in the picture.
pub(super) fn role_help(role: Role) -> &'static str {
    match role {
        Role::Primary => "Buttons, switches, sliders, the page switcher and accent lines.",
        Role::PrimaryMuted => "Behind selected rows, tags and ticked buttons.",
        Role::PrimaryText => "Links, counts and other accent-coloured text.",
        Role::OnPrimary => "Text on accent-coloured buttons.",
        Role::BgBase => "Panels, pages, menus and dialogs.",
        Role::BgCard => "Cards, buttons and list boxes.",
        Role::BgFrame => "Text fields, the settings sidebar and other insets.",
        Role::BgHeader => "Panel headers and footers.",
        _ => "",
    }
}

fn height_of(page: &Page, w: f32) -> f32 {
    match page {
        Page::Colours => (w * 0.6).min(230.0) + 14.0 + 250.0,
        Page::General | Page::Applied | Page::Style | Page::Bar => (w * 0.6).min(260.0) + 16.0 + 250.0,
        Page::Desktop(_) => 0.0,
        Page::Section(key) if key == "toasts" => 168.0,
        Page::Section(key) if key == "alerts" => 170.0,
        Page::Section(_) => 276.0 + 22.0 + (w * 0.45).min(170.0),
    }
}

impl ThemeEditor {
    pub(super) fn preview(&mut self, ui: &mut Ui, env: &Env<'_>) {
        let tokens = Tokens::of(ui.ctx());
        ui.add(caps("PREVIEW").px(10.5).semibold().spacing(0.14).tone(Tone::Muted));
        ui.add_space(8.0);
        let width = ui.available_width();
        let height = match &self.page {
            Page::Desktop(key) => self.desktop_height(key, width),
            page => height_of(page, width),
        };
        if height <= 0.0 {
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("theme-editor-preview").show(
            ui,
            |ui| {
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                let painter = ui.painter().with_clip_rect(rect);
                let base = self.ui_palette();
                let mut reg = Reg::default();
                let at = rect.min;
                match self.page.clone() {
                    Page::Colours => {
                        let lit = self.hover.or(self.flash.map(|f| f.0));
                        paint_luminescent(&Canvas::new(&painter, &base), at, width, lit, &mut reg);
                    }
                    Page::General | Page::Applied | Page::Style | Page::Bar => {
                        let mut canvas = Canvas::new(&painter, &base);
                        canvas.picture = self
                            .pictures
                            .get(ui.ctx(), &base.background_image)
                            .map(|t| (t.id(), t.size_vec2()));
                        let font = base.font_family.trim();
                        if !font.is_empty() && font != crate::widgets::font_picker::DEFAULT {
                            crate::widgets::font_picker::load_previews(ui.ctx(), &[font.to_owned()]);
                            canvas.font = Some(font.to_owned());
                        }
                        let h = (width * 0.6).min(260.0);
                        let bar = crate::themes::previews::bar_of(&self.t);
                        let area = Rect::from_min_size(at, vec2(width, h));
                        paint_overlay(&canvas, area, h / 112.0, bar.as_ref(), &mut reg);
                        let panel = Rect::from_min_size(at + vec2(0.0, h + 18.0), vec2(width, 234.0));
                        // room for the glow, whether it is on or not, so the picture does not jump
                        let panel = panel.shrink2(vec2(14.0, 0.0));
                        if base.glow {
                            crate::paint::glow_rings(
                                &painter,
                                panel,
                                f32::from(base.radius),
                                base.primary,
                                0.3,
                                14.0,
                            );
                        }
                        paint_panel(&canvas, panel, "A PANEL", &mut reg);
                    }
                    Page::Desktop(key) => {
                        let mut keys = desk::KeyReg::default();
                        self.paint_desktop(&painter, rect, key, &base, env, &mut keys);
                        self.point_at_caelestia(ui, &response, &keys);
                    }
                    Page::Section(key) => self.paint_section(&painter, rect, &key, &base, env, &tokens),
                }
                self.point_at_preview(ui, &response, &reg);
                self.reg = reg;
                if env.previews_all {
                    self.rest_of_the_app(ui, width, env);
                }
            },
        );
    }

    /// Under the picture of what is being edited: what else the theme changes, down to the end of the column.
    fn rest_of_the_app(&self, ui: &mut Ui, width: f32, env: &Env<'_>) {
        let base = self.ui_palette();
        let desktop = matches!(self.page, Page::Desktop(_));
        let of = |key: &str| matches!(&self.page, Page::Section(k) if k == key);
        let plain =
            matches!(self.page, Page::Colours | Page::General | Page::Applied | Page::Style | Page::Bar);
        let overlay = (width * 0.6).min(260.0);
        for (wanted, title, height) in [
            (desktop || of("toasts") || of("alerts"), "OVERLAY", overlay),
            (desktop, "PANEL", 234.0),
            (plain || of("alerts"), "NOTIFICATION", 64.0),
            (plain || of("toasts"), "WARNING", 170.0),
        ] {
            if !wanted {
                continue;
            }
            ui.add_space(16.0);
            ui.add(caps(title).px(10.5).semibold().spacing(0.14).tone(Tone::Muted));
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let painter = ui.painter().with_clip_rect(rect.expand(14.0).intersect(ui.clip_rect()));
            let own = |key: &str| Palette::from(&self.palette().with_section(&self.section(key)));
            let mut unused = Reg::default();
            match title {
                "OVERLAY" => {
                    let bar = crate::themes::previews::bar_of(&self.t);
                    let canvas = Canvas::new(&painter, &base);
                    paint_overlay(&canvas, rect, height / 112.0, bar.as_ref(), &mut unused);
                }
                "PANEL" => paint_panel(&Canvas::new(&painter, &base), rect, "A PANEL", &mut unused),
                "NOTIFICATION" => {
                    let text = "Notes copied to the clipboard.";
                    let palette = own("toasts");
                    let canvas = Canvas::new(&painter, &palette);
                    paint_toast(&canvas, rect, "Luminescent", text, env.toast_style.as_str());
                }
                _ => paint_alert(&Canvas::new(&painter, &own("alerts")), rect),
            }
        }
    }

    fn paint_section(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        key: &str,
        base: &Palette,
        env: &Env<'_>,
        tokens: &Tokens,
    ) {
        let section = self.section(key);
        let own = Palette::from(&self.palette().with_section(&section));
        let canvas = Canvas::new(painter, &own);
        let (at, w) = (rect.min, rect.width());
        let mut unused = Reg::default();
        match key {
            "toasts" => {
                let style = env.toast_style.as_str();
                let first = Rect::from_min_size(at, vec2(w, 64.0));
                paint_toast(&canvas, first, "Luminescent", "Notes copied to the clipboard.", style);
                let second = Rect::from_min_size(at + vec2(0.0, 76.0), vec2(w, 92.0));
                let long = "You have used 80 % of today's safe listening allowance. A longer message wraps onto more lines and the card grows with it.";
                paint_toast(&canvas, second, "Hearing Guard", long, style);
            }
            "alerts" => paint_alert(&canvas, Rect::from_min_size(at, vec2(w, 170.0))),
            _ => {
                let panel = Rect::from_min_size(at, vec2(w, 260.0));
                paint_panel(&canvas, panel, &self.section_title(key), &mut unused);
                let y = at.y + 276.0;
                painter.text(
                    pos2(at.x, y + 8.0),
                    Align2::LEFT_CENTER,
                    "THE REST OF THE APP",
                    tokens.font(10.5, Weight::SemiBold, true),
                    base.text_muted,
                );
                let h = (w * 0.45).min(170.0);
                let rest = Canvas::new(painter, base);
                paint_overlay(
                    &rest,
                    Rect::from_min_size(pos2(at.x, y + 22.0), vec2(w, h)),
                    h / 112.0,
                    crate::themes::previews::bar_of(&self.t).as_ref(),
                    &mut unused,
                );
            }
        }
    }

    fn desktop_height(&self, key: &str, w: f32) -> f32 {
        match key {
            "caelestia_colours" | "caelestia_look" => {
                let cols = self.cael_values();
                if cols.is_empty() { 24.0 } else { desk::caelestia_height(w, &cols) }
            }
            "glass" => 374.0,
            "borders" => 230.0,
            "terminal" => {
                let greeting = self.part(&["terminal", "greeting"]);
                if greeting.get("on").and_then(serde_json::Value::as_bool).unwrap_or(false) {
                    300.0 + 14.0 + 18.0 + 260.0
                } else {
                    300.0
                }
            }
            "extras" => 102.0 * 2.0 + 122.0,
            _ => 0.0,
        }
    }

    /// The pictures of the desktop pages (`paint_caelestia`, `paint_terminal`, `paint_glass` and
    /// `paint_borders` in the Python app).
    fn paint_desktop(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        key: &str,
        base: &Palette,
        env: &Env<'_>,
        keys: &mut desk::KeyReg,
    ) {
        let (at, w) = (rect.min, rect.width());
        match key {
            "caelestia_colours" | "caelestia_look" => {
                let cols = self.cael_values();
                if cols.is_empty() {
                    let font = crate::fonts::font(11.5, Weight::Regular, false);
                    painter.text(
                        at,
                        Align2::LEFT_TOP,
                        "Caelestia's colours were not found.",
                        font,
                        base.text_muted,
                    );
                    return;
                }
                let lit = if key == "caelestia_colours" { self.cael_hover.as_deref() } else { None };
                desk::paint_caelestia(painter, at, w, &cols, self.cael_solid(env), keys, lit, base);
            }
            "terminal" => {
                let term = self.part(&["terminal"]);
                let s = self.term_values();
                let h = desk::paint_terminal(painter, Rect::from_min_size(at, vec2(w, 300.0)), &s, &term, "");
                let greeting = self.part(&["terminal", "greeting"]);
                if greeting.get("on").and_then(serde_json::Value::as_bool).unwrap_or(false) {
                    let narrow = self.part(&["terminal", "narrow"]);
                    let below = narrow.get("below").and_then(serde_json::Value::as_i64).unwrap_or(90);
                    let then = narrow.get("then").and_then(serde_json::Value::as_str).unwrap_or("hide");
                    let y = at.y + h + 14.0;
                    painter.text(
                        pos2(at.x, y),
                        Align2::LEFT_TOP,
                        format!("NARROWER THAN {below} COLUMNS"),
                        crate::fonts::font(10.0, Weight::Regular, true),
                        base.text_muted,
                    );
                    let nw = w.min((w * 0.6).max(180.0));
                    desk::paint_terminal(
                        painter,
                        Rect::from_min_size(pos2(at.x, y + 18.0), vec2(nw, 260.0)),
                        &s,
                        &term,
                        then,
                    );
                }
            }
            "glass" => {
                let g = self.part(&["glass"]);
                let num = |key: &str, default: f64| {
                    g.get(key).and_then(serde_json::Value::as_f64).unwrap_or(default) as f32
                };
                let d = &env.desktop;
                let or_solid = |v: f64| if v > 0.0 { v } else { 1.0 };
                let active = num("active", or_solid(d.all_active));
                let inactive = num("inactive", or_solid(d.all_inactive));
                let lum = g.get("luminescent").and_then(serde_json::Value::as_bool).unwrap_or(d.panel_glass);
                let amount = num("amount", d.glass_amount);
                desk::paint_glass(painter, at, w, base, active, inactive, lum, amount);
            }
            "borders" => {
                let b = self.part(&["borders"]);
                let colour = |v: Option<&serde_json::Value>| {
                    v.and_then(serde_json::Value::as_str)
                        .and_then(lum_theme::Rgb::parse)
                        .map(crate::theme::colour)
                };
                let now = env.now;
                let hypr = |list: Option<&Vec<String>>, i: usize| {
                    list.and_then(|l| l.get(i))
                        .and_then(|v| lum_theme::Rgb::parse(v))
                        .map(crate::theme::colour)
                };
                let own = colour(b.get("active"));
                let first = own.or_else(|| hypr(now.map(|n| &n.border_active), 0)).unwrap_or(base.primary);
                let second = if own.is_some() {
                    colour(b.get("active2"))
                } else {
                    hypr(now.map(|n| &n.border_active), 1)
                };
                let angle = if own.is_some() {
                    b.get("angle").and_then(serde_json::Value::as_f64).unwrap_or(45.0) as f32
                } else {
                    45.0
                };
                let other = colour(b.get("inactive"))
                    .or_else(|| hypr(now.map(|n| &n.border_inactive), 0))
                    .unwrap_or(base.border);
                desk::paint_borders(painter, at, w, base, (first, second, angle), other);
            }
            "extras" => {
                let colour_of = |part: &str| {
                    self.part(&[part])
                        .get("colour")
                        .and_then(serde_json::Value::as_str)
                        .and_then(lum_theme::Rgb::parse)
                        .map(crate::theme::colour)
                };
                let palette = self.palette();
                let cava = lum_desktop::cava::wanted(self.t.0.get("cava"), &palette).map(|want| {
                    let parse = |v: &str| {
                        lum_theme::Rgb::parse(v.trim_matches(['\'', '"'])).map(crate::theme::colour)
                    };
                    let steps: Vec<_> = want
                        .iter()
                        .filter(|(k, _)| k.starts_with("gradient_color"))
                        .filter_map(|(_, v)| parse(v))
                        .collect();
                    let fore = want.iter().find(|(k, _)| *k == "foreground").and_then(|(_, v)| parse(v));
                    let back = want.iter().find(|(k, _)| *k == "background").and_then(|(_, v)| parse(v));
                    (if steps.is_empty() { fore.into_iter().collect() } else { steps }, back)
                });
                desk::paint_more(painter, at, w, base, colour_of("cursor"), cava, colour_of("cmatrix"));
            }
            _ => {}
        }
    }

    /// The Caelestia colours page: the pointer on the picture shows which colour it is, and a click finds it
    /// on the left.
    fn point_at_caelestia(&mut self, ui: &Ui, response: &egui::Response, keys: &desk::KeyReg) {
        if self.page != Page::Desktop("caelestia_colours") {
            return;
        }
        let Some(pos) = response.hover_pos() else { return };
        let Some(key) = keys.at(pos) else { return };
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let (_, name, place) = table::info(&key);
        response.clone().on_hover_text(format!("{name}\n{place}\nClick to find it on the left"));
        if response.clicked() {
            self.cael_jump = Some(key.clone());
        }
        self.cael_hover = Some(key);
    }

    /// The colours page: the pointer on something shows what it is, and a click goes to its row.
    fn point_at_preview(&mut self, ui: &Ui, response: &egui::Response, reg: &Reg) {
        if self.page != Page::Colours {
            return;
        }
        let Some(pos) = response.hover_pos() else { return };
        let Some(role) = reg.at(pos) else { return };
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        self.hover = Some(role);
        let text = format!("{}\n{}\nClick to find it on the left", role.label(), role_help(role));
        response.clone().on_hover_text(text);
        if response.clicked() {
            self.jump = Some(role);
        }
    }
}
