//! The Screenshots page: the last ones, to copy, pin, save or delete, and buttons to take a new one.

use std::path::{Path, PathBuf};

use egui::{Rect, Sense, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::{Cmd, ScreenshotModule, Way, job};
use crate::overlay::PageFrame;
use crate::text::Text;
use crate::theme::Tokens;
use crate::theme::Tone;
use crate::widgets::{Button, EmptyState, IconButton, IconShape, menu, page_area, page_header};
use crate::{Request, UiCx};

const TILE: f32 = 210.0;
const PICTURE: f32 = 128.0;
const LINE: f32 = 24.0;
const SPACE: f32 = 12.0;

enum Act {
    Copy(PathBuf),
    Pin(PathBuf),
    Save(PathBuf),
    Delete(PathBuf),
}

impl ScreenshotModule {
    pub(super) fn draw_page(&mut self, ui: &mut Ui, rect: Rect, _cx: &UiCx<'_>) -> PageFrame {
        let mut page = ui.new_child(UiBuilder::new().max_rect(page_area(rect)));
        page.spacing_mut().item_spacing.y = 10.0;
        let sub = if self.settings.keep == 0 {
            "The last ones are not kept: Settings, Screenshot, Keep the last ones."
        } else {
            "Click one to copy it again. They are kept on this computer only."
        };
        let folder = self.settings.folder.clone();
        let way = page_header(&mut page, "Screenshots", sub, |ui| {
            let open = IconButton::shape(IconShape::Folder).tooltip("Open the folder of the saved ones");
            if ui.add(open).clicked() {
                open_folder(&self.services, folder);
            }
            let mut way = None;
            for (name, to) in [("Screen", Way::Screen), ("Window", Way::Window)] {
                if ui.add(Button::new(name)).clicked() {
                    way = Some(to);
                }
            }
            if ui.add(Button::primary("Choose an area")).clicked() {
                way = Some(Way::Area);
            }
            way
        });
        if let Some(way) = way {
            self.inbox.push(Cmd::Take(way));
        }
        if self.kept.is_empty() {
            let mut room = page.new_child(UiBuilder::new().max_rect(page.available_rect_before_wrap()));
            EmptyState::new(IconShape::Camera, "No screenshots yet")
                .text("Drag an area, click a window or take the whole screen, then draw on it, copy it or save it.")
                .show(&mut room);
            return PageFrame::default();
        }
        let mut act = None;
        let wide = page.available_width();
        let across = (((wide + SPACE) / (TILE + SPACE)).floor() as usize).max(1);
        let side = (wide - SPACE * (across - 1) as f32) / across as f32;
        let high = PICTURE + LINE + SPACE;
        let rows = self.kept.len().div_ceil(across);
        let list = egui::ScrollArea::vertical().id_salt("screenshots-page").auto_shrink([false, false]);
        list.show_rows(&mut page, high - 10.0, rows, |ui, shown| {
            for row in shown {
                let (line, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), high - 10.0), Sense::hover());
                for i in 0..across {
                    let Some(path) = self.kept.get(row * across + i) else { break };
                    let at = pos2(line.min.x + i as f32 * (side + SPACE), line.min.y);
                    let tile = Rect::from_min_size(at, vec2(side.min(TILE * 1.5), PICTURE + LINE));
                    let picture = self.pictures.get(ui.ctx(), &path.to_string_lossy()).cloned();
                    if let Some(what) = draw_tile(ui, tile, path, picture) {
                        act = Some(what);
                    }
                }
            }
        });
        if let Some(act) = act {
            self.act(act);
        }
        PageFrame::default()
    }

    fn act(&mut self, act: Act) {
        let inbox = self.inbox.clone();
        let read = |path: PathBuf, then: fn(lum_screen::Frame) -> Cmd| {
            let inbox = inbox.clone();
            super::on_thread("screenshot-read", move || match job::read(&path) {
                Ok(frame) => inbox.push(then(frame)),
                Err(e) => inbox.push(Cmd::Say(format!("Could not read it: {e}"))),
            });
        };
        match act {
            Act::Copy(path) => read(path, |f| Cmd::Again(f.into(), super::Then::Copy)),
            Act::Save(path) => read(path, |f| Cmd::Again(f.into(), super::Then::Save)),
            Act::Pin(path) => read(path, |f| Cmd::Pinned(f.into(), None)),
            Act::Delete(path) => {
                self.kept.retain(|p| *p != path);
                super::on_thread("screenshot-delete", move || {
                    if let Err(e) = std::fs::remove_file(&path) {
                        inbox.push(Cmd::Say(format!("Could not delete it: {e}")));
                    }
                });
            }
        }
    }
}

fn open_folder(services: &crate::Services, folder: PathBuf) {
    let services = services.clone();
    super::on_thread("screenshot-folder", move || {
        let opened = std::fs::create_dir_all(&folder)
            .map_err(|e| e.to_string())
            .and_then(|()| lum_platform::runner::open_path(&folder.to_string_lossy()));
        if let Err(e) = opened {
            let text = format!("Could not open {}: {e}", folder.display());
            services.send(Request::Notify { title: super::TITLE.into(), text, ms: 4000 });
        }
    });
}

fn draw_tile(ui: &mut Ui, tile: Rect, path: &Path, picture: Option<egui::TextureHandle>) -> Option<Act> {
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    let response = ui.interact(tile, ui.scope_id().with(path), Sense::click());
    let frame = Rect::from_min_size(tile.min, vec2(tile.width(), PICTURE));
    let over =
        ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| tile.contains(m)) && response.contains_pointer();
    let line = if over { egui::Stroke::new(1.0, p.primary) } else { p.line() };
    ui.painter().rect(frame, tokens.r().min(10.0), p.bg_card, line, StrokeKind::Inside);
    if let Some(picture) = picture {
        let size = picture.size_vec2();
        let k = ((frame.width() - 12.0) / size.x).min((frame.height() - 12.0) / size.y).min(1.0);
        let r = Rect::from_center_size(frame.center(), size * k);
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(picture.id(), r, all, egui::Color32::WHITE);
    }
    let when = job::taken(path).map(|t| t.strftime("%-d %b %H:%M").to_string()).unwrap_or_default();
    let mut words = ui.new_child(
        UiBuilder::new().max_rect(Rect::from_min_max(pos2(tile.min.x + 2.0, frame.max.y + 5.0), tile.max)),
    );
    words.add(Text::new(when.clone()).px(12.0).tone(Tone::Muted));
    let mut act = None;
    let own = || path.to_owned();
    if over {
        let bar = Rect::from_min_size(pos2(frame.max.x - 94.0, frame.min.y + 6.0), vec2(88.0, 28.0));
        ui.painter().rect(bar, p.pill(14.0), p.bg_base, p.line(), StrokeKind::Inside);
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink(2.0))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 6.0;
        for (icon, tip, does) in [
            (IconShape::Pin, "Pin it on the screen", Act::Pin(own())),
            (IconShape::Save, "Save it", Act::Save(own())),
            (IconShape::Bin, "Delete it", Act::Delete(own())),
        ] {
            if row.add(IconButton::shape(icon).size(24.0).ghost().tooltip(tip)).clicked() {
                act = Some(does);
            }
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Copy the screenshot of {when}"))
    });
    if act.is_none() && response.clicked() {
        act = Some(Act::Copy(own()));
    }
    response.context_menu(|ui| {
        for (name, does) in
            [("Copy", Act::Copy(own())), ("Pin on the screen", Act::Pin(own())), ("Save", Act::Save(own()))]
        {
            if menu::item(ui, name).clicked() {
                act = Some(does);
            }
        }
        menu::separator(ui);
        if menu::danger(ui, "Delete").clicked() {
            act = Some(Act::Delete(own()));
        }
    });
    act
}
