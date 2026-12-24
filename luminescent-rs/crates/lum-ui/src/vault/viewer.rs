//! A picture or a text of the vault shown in its window, over the files. It was decrypted in memory and nothing of it is
//! ever written to the disk.

use std::sync::Arc;

use egui::{
    Align, Align2, Color32, Key, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui,
    pos2, vec2,
};
use lum_vault::service::View;
use lum_vault::thumbs::Look;

use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::IconButton;

pub struct Viewer {
    pub view: Arc<View>,
    texture: Option<TextureHandle>,
}

/// What the viewer wants done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Close,
    /// The next file that can be shown, or the one before.
    Step(isize),
}

impl Viewer {
    pub fn new(ctx: &egui::Context, view: Arc<View>) -> Viewer {
        let texture = match &view.what {
            Look::Picture { size, rgba } => {
                let image = egui::ColorImage::from_rgba_unmultiplied(*size, rgba);
                Some(ctx.load_texture("vault-view", image, egui::TextureOptions::LINEAR))
            }
            _ => None,
        };
        Viewer { view, texture }
    }

    pub fn show(&self, ui: &mut Ui, area: Rect, tokens: &Tokens) -> Option<Act> {
        let keys = [
            (Key::Escape, Act::Close),
            (Key::Space, Act::Close),
            (Key::ArrowRight, Act::Step(1)),
            (Key::ArrowLeft, Act::Step(-1)),
        ];
        let none = egui::Modifiers::NONE;
        let mut act = ui.input_mut(|i| keys.iter().find(|(k, _)| i.consume_key(none, *k)).map(|(_, a)| *a));
        let p = &tokens.p;
        // it takes the clicks that would go to the files behind it
        ui.interact(area, ui.scope_id().with("vault-viewer"), Sense::click_and_drag());
        ui.painter().rect_filled(area, 0.0, p.bg_base);
        let head = Rect::from_min_size(area.min + vec2(14.0, 8.0), vec2(area.width() - 28.0, 28.0));
        let mut bar =
            ui.new_child(egui::UiBuilder::new().max_rect(head).layout(Layout::right_to_left(Align::Center)));
        for (glyph, tip, does) in [
            ("✕", "Back to the files", Act::Close),
            ("›", "Next", Act::Step(1)),
            ("‹", "Previous", Act::Step(-1)),
        ] {
            if bar.add(IconButton::new(glyph).size(26.0).ghost().tooltip(tip)).clicked() {
                act = Some(does);
            }
        }
        bar.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Text::new(self.view.name.as_str()).px(13.0).semibold().elide());
        });
        let room = Rect::from_min_max(pos2(area.min.x + 14.0, head.max.y + 8.0), area.max - vec2(14.0, 14.0));
        match (&self.view.what, &self.texture) {
            (Look::Text(text, whole), _) => {
                ui.painter().rect(
                    room,
                    tokens.r(),
                    p.bg_frame,
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room.shrink(10.0)));
                ScrollArea::vertical().id_salt(&self.view.name).auto_shrink([false, false]).show(
                    &mut inner,
                    |ui| {
                        let job = Text::new(text.as_str()).px(12.5).job(tokens);
                        ui.add(egui::Label::new(job).wrap().selectable(true));
                        if !whole {
                            ui.add_space(8.0);
                            ui.add(Text::new("Only the start is shown.").px(11.0).tone(Tone::Muted));
                        }
                    },
                );
            }
            (_, Some(texture)) => {
                let size = texture.size_vec2();
                let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
                let at = Rect::from_center_size(room.center(), size * scale);
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(texture.id(), at, whole, Color32::WHITE);
                let info = egui::WidgetInfo::labeled(egui::Role::Image, true, &self.view.name);
                ui.interact(at, ui.scope_id().with("vault-picture"), Sense::hover())
                    .widget_info(|| info.clone());
            }
            _ => {
                let font = tokens.font(13.0, Weight::Regular, false);
                let said = "This is neither a picture nor a text. Open it with its own app instead.";
                ui.painter().text(room.center(), Align2::CENTER_CENTER, said, font, p.text_muted);
            }
        }
        act
    }
}
