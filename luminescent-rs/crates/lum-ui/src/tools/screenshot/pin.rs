//! A screenshot that stays on the screen, above the other windows: drag it, zoom it with the wheel, make it see-through
//! with Ctrl and the wheel. Right-click has the rest.

use std::sync::Arc;

use egui::{
    Color32, ColorImage, Context, Key, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use lum_screen::Frame;

use crate::panel::{FloatingPanel, Geometry};
use crate::theme::Tokens;
use crate::widgets::menu;

const MENU: Vec2 = vec2(200.0, 158.0);
const SMALLEST: f32 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Copy,
    Save,
    Close,
    CloseAll,
}

pub struct Pin {
    panel: FloatingPanel,
    pub frame: Arc<Frame>,
    texture: Option<TextureHandle>,
    /// The size it was taken at, in layout pixels.
    natural: Vec2,
    zoom: f32,
    opacity: f32,
    /// Its menu is open, at this place on it.
    menu: Option<Pos2>,
}

impl std::fmt::Debug for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pin")
            .field("at", &self.panel.geometry)
            .field("zoom", &self.zoom)
            .finish_non_exhaustive()
    }
}

impl Pin {
    /// `at`: where it was on the desktop, which is where it stays.
    pub fn new(number: u64, frame: Arc<Frame>, at: Rect) -> Pin {
        let mut panel = FloatingPanel::new(
            &format!("screenshot-pin-{number}"),
            "Pinned screenshot",
            Geometry::from_rect(at),
        )
        .min_size(Vec2::splat(SMALLEST))
        .activate_on_show(false)
        .drag_needs_edit_mode(false)
        .picture();
        panel.set_title(&format!("Pinned screenshot {number}"), "");
        panel.open();
        Pin { panel, frame, texture: None, natural: at.size(), zoom: 1.0, opacity: 1.0, menu: None }
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn close(&mut self) {
        self.panel.close();
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.panel.geometry.rect().min, self.natural * self.zoom)
    }

    /// Bigger or smaller by `by`, with the point under the mouse staying where it is.
    fn zoomed(&mut self, by: f32, mouse: Pos2) {
        let before = self.zoom;
        let least = SMALLEST / self.natural.max_elem().max(1.0);
        self.zoom = (before * by).clamp(least.min(1.0), 8.0);
        let k = self.zoom / before;
        self.panel.geometry.x += (mouse.x * (1.0 - k)).round();
        self.panel.geometry.y += (mouse.y * (1.0 - k)).round();
    }

    pub fn show(&mut self, ctx: &Context) -> Option<Asked> {
        let picture = self.natural * self.zoom;
        // a menu is bigger than a small picture: it gets the room for as long as it is open
        let room = self.menu.map_or(picture, |_| picture.max(MENU + vec2(8.0, 8.0)));
        (self.panel.geometry.w, self.panel.geometry.h) = (room.x.round(), room.y.round());
        let texture = self
            .texture
            .get_or_insert_with(|| {
                let size = [self.frame.width as usize, self.frame.height as usize];
                let image = ColorImage::from_rgba_unmultiplied(size, &self.frame.rgba);
                ctx.load_texture("screenshot-pin", image, TextureOptions::LINEAR)
            })
            .id();
        let (mut asked, mut zoom, mut opacity, mut menu) = (None, None, self.opacity, self.menu);
        let mut whole = false;
        let response = self.panel.show(ctx, |ui| {
            let corner = ui.max_rect().min;
            let rect = Rect::from_min_size(corner, picture);
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let tint = Color32::from_white_alpha((opacity * 255.0) as u8);
            ui.painter().image(texture, rect, all, tint);
            let tokens = Tokens::of(ui.ctx());
            let line = Stroke::new(1.0, tokens.p.border.gamma_multiply(opacity));
            ui.painter().rect_stroke(rect, 0.0, line, StrokeKind::Inside);
            let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
            let (wheel, pinch, other, down, double) = ui.input(|i| {
                (
                    i.smooth_scroll_delta().y,
                    i.zoom_delta(),
                    i.pointer.secondary_pressed(),
                    i.pointer.primary_pressed(),
                    i.pointer.button_double_clicked(egui::PointerButton::Primary),
                )
            });
            let over_menu = |at: Pos2| {
                ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| menu_rect(corner, room, at).contains(p))
            };
            if let Some(at) = menu.filter(|_| down || other) {
                if !over_menu(at) {
                    menu = None;
                }
            } else if let Some(p) = mouse {
                if other {
                    menu = Some(p - corner.to_vec2());
                } else if double {
                    asked = Some(Asked::Close);
                } else if wheel != 0.0 {
                    zoom = Some(((wheel / 400.0).exp(), p - corner.to_vec2()));
                } else if pinch != 1.0 {
                    // egui makes a zoom of the wheel with Ctrl
                    opacity = (opacity * pinch).clamp(0.15, 1.0);
                }
            }
            if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                asked = Some(Asked::Copy);
            }
            if ui.input(|i| i.key_pressed(Key::Num0)) {
                whole = true;
            }
            if let Some(at) = menu {
                match self::menu(ui, menu_rect(corner, room, at)) {
                    Some(Item::Asked(a)) => asked = Some(a),
                    Some(Item::Whole) => whole = true,
                    None => return,
                }
                menu = None;
            }
        });
        self.opacity = if whole { 1.0 } else { opacity };
        if self.menu != menu {
            self.menu = menu;
            ctx.request_repaint();
        }
        if whole {
            self.zoom = 1.0;
        } else if let Some((by, at)) = zoom {
            self.zoomed(by, at);
        }
        if response.escape {
            asked = Some(Asked::Close);
        }
        asked
    }
}

fn menu_rect(corner: Pos2, room: Vec2, at: Pos2) -> Rect {
    let at = pos2(at.x.min(room.x - MENU.x - 2.0).max(0.0), at.y.min(room.y - MENU.y - 2.0).max(0.0));
    Rect::from_min_size(corner + at.to_vec2(), MENU)
}

enum Item {
    Asked(Asked),
    Whole,
}

fn menu(ui: &mut Ui, rect: Rect) -> Option<Item> {
    let tokens = Tokens::of(ui.ctx());
    ui.painter().rect(rect, tokens.r(), tokens.p.bg_base, tokens.p.line(), StrokeKind::Inside);
    // over the picture, which takes the mouse to be dragged
    ui.interact(rect, ui.scope_id().with("pin-menu"), egui::Sense::click());
    let mut list = ui.new_child(UiBuilder::new().max_rect(rect.shrink(6.0)));
    list.spacing_mut().item_spacing.y = 2.0;
    let mut out = None;
    let rows = [
        ("Copy", "Ctrl+C", Item::Asked(Asked::Copy)),
        ("Save", "", Item::Asked(Asked::Save)),
        ("As it was", "0", Item::Whole),
        ("Close", "Esc", Item::Asked(Asked::Close)),
        ("Close all of them", "", Item::Asked(Asked::CloseAll)),
    ];
    for (text, hint, does) in rows {
        if menu::item_with_hint(&mut list, text, hint).clicked() {
            out = Some(does);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_theme::colour::Rgb;

    #[test]
    fn zooming_keeps_the_point_under_the_mouse() {
        let at = Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 100.0));
        let mut pin = Pin::new(1, Arc::new(Frame::filled(2, 1, Rgb::BLACK)), at);
        pin.zoomed(2.0, pos2(50.0, 20.0));
        assert_eq!(pin.rect(), Rect::from_min_size(pos2(50.0, 30.0), vec2(400.0, 200.0)));
        pin.zoomed(100.0, pos2(0.0, 0.0));
        assert_eq!(pin.zoom, 8.0);
        pin.zoomed(0.000_1, pos2(0.0, 0.0));
        assert!(pin.rect().width() >= SMALLEST);
    }

    #[test]
    fn the_menu_stays_inside_its_room() {
        let r = menu_rect(pos2(0.0, 0.0), vec2(208.0, 204.0), pos2(190.0, 190.0));
        assert!(r.min.x >= 0.0 && r.max.x <= 208.0 && r.max.y <= 204.0);
    }
}
