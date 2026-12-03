//! The mouse: what one `wl_pointer` frame scrolled, and which cursor shape stands for egui's cursor icon.
//!
//! The host reads `wl_pointer` itself rather than through smithay-client-toolkit's pointer, which drops the high
//! resolution wheel steps (`axis_value120`) that newer compositors send instead of `axis_discrete`.

use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;

/// The scrolling of one pointer frame, horizontal then vertical.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Scroll {
    /// Wheel steps in 120ths of a notch (`axis_value120`).
    pub v120: [i32; 2],
    /// Whole notches (`axis_discrete`, before value120 existed).
    pub discrete: [i32; 2],
    /// Smooth scrolling in surface pixels (touchpads).
    pub absolute: [f64; 2],
}

impl Scroll {
    /// The egui event: a wheel scrolls by lines, a touchpad by points. Wayland counts down as positive, egui up.
    pub fn event(&self, zoom: f32, modifiers: egui::Modifiers) -> Option<egui::Event> {
        let steps = |i: usize| if self.v120[i] != 0 { self.v120[i] } else { self.discrete[i] * 120 };
        let (unit, delta) = if steps(0) != 0 || steps(1) != 0 {
            (egui::MouseWheelUnit::Line, egui::vec2(-steps(0) as f32 / 120.0, -steps(1) as f32 / 120.0))
        } else if self.absolute != [0.0, 0.0] {
            let to_points = |v: f64| -(v as f32) / zoom;
            (
                egui::MouseWheelUnit::Point,
                egui::vec2(to_points(self.absolute[0]), to_points(self.absolute[1])),
            )
        } else {
            return None;
        };
        Some(egui::Event::MouseWheel {
            unit,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers,
        })
    }
}

/// The cursor-shape protocol's name for egui's cursor; None hides the cursor.
pub fn shape_of(icon: egui::CursorIcon) -> Option<Shape> {
    use egui::CursorIcon as C;
    Some(match icon {
        C::None => return None,
        C::Default => Shape::Default,
        C::ContextMenu => Shape::ContextMenu,
        C::Help => Shape::Help,
        C::PointingHand => Shape::Pointer,
        C::Progress => Shape::Progress,
        C::Wait => Shape::Wait,
        C::Cell => Shape::Cell,
        C::Crosshair => Shape::Crosshair,
        C::Text => Shape::Text,
        C::VerticalText => Shape::VerticalText,
        C::Alias => Shape::Alias,
        C::Copy => Shape::Copy,
        C::Move => Shape::Move,
        C::NoDrop => Shape::NoDrop,
        C::NotAllowed => Shape::NotAllowed,
        C::Grab => Shape::Grab,
        C::Grabbing => Shape::Grabbing,
        C::AllScroll => Shape::AllScroll,
        C::ResizeHorizontal => Shape::EwResize,
        C::ResizeNeSw => Shape::NeswResize,
        C::ResizeNwSe => Shape::NwseResize,
        C::ResizeVertical => Shape::NsResize,
        C::ResizeEast => Shape::EResize,
        C::ResizeSouthEast => Shape::SeResize,
        C::ResizeSouth => Shape::SResize,
        C::ResizeSouthWest => Shape::SwResize,
        C::ResizeWest => Shape::WResize,
        C::ResizeNorthWest => Shape::NwResize,
        C::ResizeNorth => Shape::NResize,
        C::ResizeNorthEast => Shape::NeResize,
        C::ResizeColumn => Shape::ColResize,
        C::ResizeRow => Shape::RowResize,
        C::ZoomIn => Shape::ZoomIn,
        C::ZoomOut => Shape::ZoomOut,
    })
}

/// egui's mouse button for a Linux input code (`BTN_LEFT` and so on).
pub fn button_of(code: u32) -> Option<egui::PointerButton> {
    Some(match code {
        0x110 => egui::PointerButton::Primary,
        0x111 => egui::PointerButton::Secondary,
        0x112 => egui::PointerButton::Middle,
        0x113 | 0x116 => egui::PointerButton::Extra1,
        0x114 | 0x115 => egui::PointerButton::Extra2,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel(event: Option<egui::Event>) -> Option<(egui::MouseWheelUnit, egui::Vec2)> {
        match event? {
            egui::Event::MouseWheel { unit, delta, .. } => Some((unit, delta)),
            _ => None,
        }
    }

    #[test]
    fn a_notch_down_scrolls_one_line_down() {
        let m = egui::Modifiers::default();
        let notch = Scroll { v120: [0, 120], discrete: [0, 1], absolute: [0.0, 15.0] };
        assert_eq!(wheel(notch.event(1.0, m)), Some((egui::MouseWheelUnit::Line, egui::vec2(0.0, -1.0))));
        let half = Scroll { v120: [0, -60], ..Default::default() };
        assert_eq!(wheel(half.event(1.0, m)), Some((egui::MouseWheelUnit::Line, egui::vec2(0.0, 0.5))));
        let old = Scroll { discrete: [2, 0], ..Default::default() };
        assert_eq!(wheel(old.event(1.0, m)), Some((egui::MouseWheelUnit::Line, egui::vec2(-2.0, 0.0))));
    }

    #[test]
    fn a_touchpad_scrolls_by_points() {
        let pad = Scroll { absolute: [0.0, 30.0], ..Default::default() };
        assert_eq!(
            wheel(pad.event(1.5, egui::Modifiers::default())),
            Some((egui::MouseWheelUnit::Point, egui::vec2(0.0, -20.0)))
        );
        assert_eq!(Scroll::default().event(1.0, egui::Modifiers::default()), None);
    }

    #[test]
    fn cursors_and_buttons() {
        assert_eq!(shape_of(egui::CursorIcon::Text), Some(Shape::Text));
        assert_eq!(shape_of(egui::CursorIcon::PointingHand), Some(Shape::Pointer));
        assert_eq!(shape_of(egui::CursorIcon::None), None, "the doodle hides the cursor and paints its own");
        assert_eq!(button_of(0x110), Some(egui::PointerButton::Primary));
        assert_eq!(button_of(0x111), Some(egui::PointerButton::Secondary));
        assert_eq!(button_of(0x999), None);
    }
}
