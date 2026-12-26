//! The Wallpapers page: a grid of small pictures with search, favourites and colours.

use std::path::PathBuf;

use egui::{Align, Align2, Color32, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use lum_platform::dialogs;
use serde_json::json;

use super::files::{Seen, Shade, Thumbs, Wall};
use super::{Cmd, Step, TITLE, WallpapersModule, theme_from};
use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha, colour};
use crate::widgets::{
    Button, EmptyState, IconButton, IconShape, Switch, TextInput, menu, page_area, page_header,
};
use crate::{Request, UiCx};

const TILE: f32 = 220.0;
const SPACE: f32 = 12.0;
const NAME: f32 = 24.0;

#[derive(Debug, Default)]
pub(super) struct View {
    search: String,
    favourites: bool,
    shade: Option<Shade>,
    /// It was drawn on the last pass, so the folders are read again only when it is opened.
    pass: Option<u64>,
}

enum Act {
    Set(PathBuf, Option<String>),
    Star(PathBuf),
    ForTheme(PathBuf),
    Theme(PathBuf, bool),
    Reveal(PathBuf),
}

impl WallpapersModule {
    pub(super) fn draw_page(&mut self, ui: &mut Ui, rect: Rect, cx: &UiCx<'_>) -> PageFrame {
        let pass = ui.ctx().cumulative_pass_nr();
        let opened = self.view.pass.is_none_or(|before| pass > before + 1);
        if opened || !self.listed {
            self.list();
        }
        self.view.pass = Some(pass);
        self.ask_monitors();
        let cache = self.cache();
        let thumbs = self.thumbs.get_or_insert_with(|| Thumbs::new(ui.ctx(), cache));
        thumbs.arrived(ui.ctx());

        let mut page = ui.new_child(UiBuilder::new().max_rect(page_area(rect)));
        page.spacing_mut().item_spacing.y = 10.0;
        let (mut step, mut add) = (None, false);
        page_header(&mut page, TITLE, "", |ui| {
            if ui.add(Button::ghost("Add a folder\u{2026}")).clicked() {
                add = true;
            }
            for (icon, tip, to) in [
                (IconShape::Shuffle, "Any other one", Step::Random),
                (IconShape::Next, "The next one", Step::Next),
                (IconShape::Previous, "The one before", Step::Previous),
            ] {
                if ui.add(IconButton::shape(icon).tooltip(tip)).clicked() {
                    step = Some(to);
                }
            }
        });
        if let Some(step) = step {
            self.inbox.push(Cmd::Step(step));
        }
        if add {
            let inbox = self.inbox.clone();
            let start = self.options.folders.iter().find(|f| f.is_dir()).cloned();
            let ask = dialogs::Request::new("A folder of wallpapers").folder(start);
            dialogs::pick_folder(ask, move |folder| inbox.push(Cmd::Folder(folder)));
        }
        self.filters(&mut page);
        if self.walls.is_empty() {
            self.empty(&mut page);
            return PageFrame::default();
        }
        let shown = self.shown();
        if let Some(act) = self.grid(&mut page, &shown) {
            self.act(act, cx);
        }
        PageFrame::default()
    }

    fn filters(&mut self, page: &mut Ui) {
        page.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let field =
                TextInput::new(&mut self.view.search).search().hint("Find a wallpaper\u{2026}").width(220.0);
            ui.add(field.name("Find a wallpaper"));
            let star = Button::ghost("\u{2605}  Favourites").checked(self.view.favourites);
            if ui.add(star).clicked() {
                self.view.favourites = !self.view.favourites;
            }
            let tokens = Tokens::of(ui.ctx());
            for shade in Shade::ALL {
                let (rect, response) = ui.allocate_exact_size(vec2(20.0, 24.0), Sense::click());
                let on = self.view.shade == Some(shade);
                let ring = if on { Stroke::new(2.0, tokens.p.text_primary) } else { tokens.p.line() };
                ui.painter().circle(rect.center(), if on { 7.5 } else { 6.5 }, colour(shade.dot()), ring);
                response
                    .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, shade.name()));
                if response.on_hover_text(shade.name()).clicked() {
                    self.view.shade = if on { None } else { Some(shade) };
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut on = self.options.slideshow;
                if ui.add(Switch::new(&mut on, "").name("Slideshow")).changed() {
                    let key = "wallpapers.slideshow".to_owned();
                    self.services.send(Request::SaveSetting { key, value: json!(on) });
                }
                let every = self.options.minutes;
                let words = if self.options.slideshow {
                    format!("Another one every {every:.0} min")
                } else {
                    "Slideshow".to_owned()
                };
                ui.add(Text::new(words).px(12.5).tone(Tone::Secondary));
            });
        });
    }

    fn empty(&self, page: &mut Ui) {
        let mut room = page.new_child(UiBuilder::new().max_rect(page.available_rect_before_wrap()));
        if self.listing || !self.listed {
            room.add(Text::new("Looking through your folders\u{2026}").px(12.5).tone(Tone::Muted));
            return;
        }
        let folders: Vec<String> = self.options.folders.iter().map(|f| lum_core::paths::display(f)).collect();
        let text =
            format!("There are no pictures or videos in {}. Add a folder that has some.", folders.join(", "));
        EmptyState::new(IconShape::Picture, "No wallpapers here").text(text).show(&mut room);
    }

    /// What the search, the star and the colour leave.
    fn shown(&mut self) -> Vec<Wall> {
        let query = self.view.search.trim().to_lowercase();
        let mut shown: Vec<Wall> = self
            .walls
            .iter()
            .filter(|w| query.is_empty() || w.path.to_string_lossy().to_lowercase().contains(&query))
            .filter(|w| !self.view.favourites || self.favourites.contains(&w.path))
            .cloned()
            .collect();
        if let (Some(shade), Some(thumbs)) = (self.view.shade, &mut self.thumbs) {
            thumbs.learn(&shown);
            shown.retain(|w| thumbs.colours.get(&w.path).is_some_and(|c| Shade::of(*c) == shade));
        }
        shown
    }

    fn grid(&mut self, page: &mut Ui, shown: &[Wall]) -> Option<Act> {
        if shown.is_empty() {
            page.add(Text::new("Nothing fits that.").px(12.5).tone(Tone::Muted));
            return None;
        }
        let wide = page.available_width() - 10.0;
        let across = (((wide + SPACE) / (TILE + SPACE)).floor() as usize).max(1);
        let side = ((wide - SPACE * (across - 1) as f32) / across as f32).min(TILE * 1.6);
        let high = side * 9.0 / 16.0 + NAME;
        let mut act = None;
        let screens = crate::window::screens();
        let monitors: Vec<String> = if self.per_monitor == Some(true) && screens.len() > 1 {
            screens.iter().map(|s| s.name.clone()).collect()
        } else {
            Vec::new()
        };
        page.spacing_mut().item_spacing.y = SPACE;
        let area = egui::ScrollArea::vertical().id_salt("wallpapers").auto_shrink([false, false]);
        area.show_rows(page, high, shown.len().div_ceil(across), |ui, rows| {
            for row in rows {
                let (line, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
                for (i, wall) in shown.iter().skip(row * across).take(across).enumerate() {
                    let at = pos2(line.min.x + i as f32 * (side + SPACE), line.min.y);
                    let tile = Rect::from_min_size(at, vec2(side, high));
                    if let Some(a) = self.tile(ui, tile, wall, &monitors) {
                        act = Some(a);
                    }
                }
            }
        });
        act
    }

    fn tile(&mut self, ui: &mut Ui, tile: Rect, wall: &Wall, monitors: &[String]) -> Option<Act> {
        let tokens = Tokens::of(ui.ctx());
        let p = &tokens.p;
        let frame = Rect::from_min_max(tile.min, pos2(tile.max.x, tile.max.y - NAME));
        let response = ui.interact(tile, ui.scope_id().with(&wall.path), Sense::click());
        let over = ui.rect_contains_pointer(tile);
        let round = tokens.r().min(10.0);
        ui.painter().rect_filled(frame, round, p.bg_card);
        let painter = ui.painter();
        match self.thumbs.as_mut().map(|t| t.get(&wall.path)) {
            Some(Seen::Picture(texture)) => {
                // cut to the frame's shape, which is nearly the picture's own
                let have = texture.size_vec2();
                let want = frame.width() / frame.height();
                let uv = if have.x / have.y > want {
                    let part = want * have.y / have.x;
                    Rect::from_min_max(pos2((1.0 - part) / 2.0, 0.0), pos2((1.0 + part) / 2.0, 1.0))
                } else {
                    let part = have.x / want / have.y;
                    Rect::from_min_max(pos2(0.0, (1.0 - part) / 2.0), pos2(1.0, (1.0 + part) / 2.0))
                };
                let image = egui::Image::new((texture.id(), have)).uv(uv).corner_radius(round as u8);
                image.paint_at(ui, frame);
            }
            Some(Seen::Broken) => {
                let icon = Rect::from_center_size(frame.center(), vec2(26.0, 26.0));
                IconShape::Picture.paint_line(painter, icon, p.text_muted);
                let below = frame.center() + vec2(0.0, 24.0);
                let font = tokens.font(11.0, Weight::Regular, false);
                painter.text(below, Align2::CENTER_CENTER, "Can not be shown", font, p.text_muted);
            }
            _ => {}
        }
        let current = self.current.as_ref() == Some(&wall.path);
        let line = if current {
            Stroke::new(2.0, p.primary)
        } else if over {
            Stroke::new(1.0, p.primary)
        } else {
            p.line()
        };
        ui.painter().rect_stroke(frame, round, line, StrokeKind::Inside);
        if wall.is_gif() || wall.is_video() {
            let words = if wall.is_gif() { "GIF" } else { "VIDEO" };
            let font = tokens.font(10.0, Weight::Medium, true);
            let galley = ui.painter().layout_no_wrap(words.to_owned(), font, Color32::WHITE);
            let at = pos2(frame.min.x + 8.0, frame.max.y - 8.0 - galley.size().y - 4.0);
            let chip = Rect::from_min_size(at, galley.size() + vec2(12.0, 4.0));
            ui.painter().rect_filled(chip, 5.0, alpha(Color32::BLACK, 0.6));
            ui.painter().galley(chip.min + vec2(6.0, 2.0), galley, Color32::WHITE);
        }
        let mut act = None;
        let star = self.favourites.contains(&wall.path);
        if star || over {
            let at = Rect::from_min_size(pos2(frame.max.x - 34.0, frame.min.y + 6.0), vec2(28.0, 28.0));
            ui.painter().circle_filled(at.center(), 13.0, alpha(Color32::BLACK, 0.45));
            let icon = if star { IconShape::StarFull } else { IconShape::Star };
            let hit = ui.interact(at, ui.scope_id().with((&wall.path, "star")), Sense::click());
            icon.paint_line(ui.painter(), at.shrink(6.0), Color32::WHITE);
            let tip = if star { "Not a favourite any more" } else { "Favourite" };
            hit.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, star, format!("{tip}: {}", wall.name))
            });
            if hit.on_hover_text(tip).clicked() {
                act = Some(Act::Star(wall.path.clone()));
            }
        }
        let name = Rect::from_min_max(pos2(tile.min.x + 2.0, frame.max.y + 4.0), tile.max);
        let mut words = ui.new_child(UiBuilder::new().max_rect(name));
        words.add(
            Text::new(&wall.name).px(12.0).tone(if current { Tone::Primary } else { Tone::Muted }).elide(),
        );
        let said = if current { format!("{}, on the desktop now", wall.name) } else { wall.name.clone() };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
        if act.is_none() && response.clicked() {
            act = Some(Act::Set(wall.path.clone(), None));
        }
        response.context_menu(|ui| {
            if menu::item(ui, "Set as wallpaper").clicked() {
                act = Some(Act::Set(wall.path.clone(), None));
            }
            for name in monitors {
                if menu::item(ui, &format!("Only on {name}")).clicked() {
                    act = Some(Act::Set(wall.path.clone(), Some(name.clone())));
                }
            }
            if menu::item(ui, if star { "Not a favourite any more" } else { "Favourite" }).clicked() {
                act = Some(Act::Star(wall.path.clone()));
            }
            menu::separator(ui);
            if menu::item(ui, "Use it for this theme").clicked() {
                act = Some(Act::ForTheme(wall.path.clone()));
            }
            if menu::item(ui, "Make a dark theme from it").clicked() {
                act = Some(Act::Theme(wall.path.clone(), false));
            }
            if menu::item(ui, "Make a light theme from it").clicked() {
                act = Some(Act::Theme(wall.path.clone(), true));
            }
            menu::separator(ui);
            if menu::item(ui, "Show in the file manager").clicked() {
                act = Some(Act::Reveal(wall.path.clone()));
            }
        });
        act
    }

    fn act(&mut self, act: Act, _cx: &UiCx<'_>) {
        match act {
            Act::Set(path, monitor) => self.set(path, monitor, None),
            Act::Star(path) => self.favourite(&path),
            Act::ForTheme(path) => {
                let path = path.to_string_lossy().into_owned();
                self.services.send(Request::ThemeWallpaper(path));
            }
            Act::Theme(path, light) => theme_from(&self.services, path, light),
            Act::Reveal(path) => {
                let services = self.services.clone();
                lum_platform::apps::reveal_soon(path.to_string_lossy().into_owned(), move |text| {
                    services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
                });
            }
        }
    }
}
