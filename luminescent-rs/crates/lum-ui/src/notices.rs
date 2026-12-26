//! The Notifications page: the last ones by day, to read again, copy or delete, and the switch for Do not disturb.

use egui::{Align, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder, vec2};
use lum_core::notices::Notices;

use crate::text::{Text, caps};
use crate::theme::{Tokens, Tone};
use crate::toast::{self, Level};
use crate::widgets::{Button, EmptyState, IconButton, IconShape, Surface, Switch, page_area, page_header};

/// What was asked for on the page.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Out {
    pub copy: Option<String>,
    /// Do not disturb on or off.
    pub quiet: Option<bool>,
}

fn day_name(day: jiff::civil::Date, today: jiff::civil::Date) -> String {
    if day == today {
        "Today".to_owned()
    } else if today.yesterday().is_ok_and(|y| y == day) {
        "Yesterday".to_owned()
    } else {
        day.strftime("%A %-d %B").to_string()
    }
}

/// `kept`: they are written down at all.
pub fn page(
    ui: &mut Ui,
    rect: Rect,
    notices: &mut Notices,
    quiet: bool,
    kept: bool,
    today: jiff::civil::Date,
) -> Out {
    let mut out = Out::default();
    let mut page = ui.new_child(UiBuilder::new().max_rect(page_area(rect)));
    page.spacing_mut().item_spacing.y = 8.0;
    let empty = notices.list().is_empty();
    let clear = page_header(&mut page, "Notifications", "", |ui| {
        let clear = ui.add_enabled(!empty, Button::ghost("Clear all")).clicked();
        let mut on = quiet;
        if ui.add(Switch::new(&mut on, "").name("Do not disturb")).changed() {
            out.quiet = Some(on);
        }
        ui.add(Text::new("Do not disturb").px(12.5).tone(Tone::Secondary));
        clear
    });
    if clear {
        notices.clear();
    }
    if notices.list().is_empty() {
        let mut room = page.new_child(UiBuilder::new().max_rect(page.available_rect_before_wrap()));
        let text = if kept {
            "What Luminescent tells you is kept here, also what no card was shown for."
        } else {
            "They are not kept: Settings, General, Keep the last notifications."
        };
        EmptyState::new(IconShape::Bell, "No notifications").text(text).show(&mut room);
        return out;
    }
    let mut delete = None;
    ScrollArea::vertical().id_salt("notices-page").auto_shrink([false, false]).show(&mut page, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut day = None;
        for (i, n) in notices.list().iter().enumerate() {
            let when = n.when().map(|w| w.datetime());
            let date = when.map(|w| w.date());
            if date != day {
                day = date;
                ui.add_space(4.0);
                let name = date.map_or_else(|| "Some time ago".to_owned(), |d| day_name(d, today));
                ui.add(caps(&name).px(10.5).spacing(0.14).tone(Tone::Muted));
            }
            let time = when.map(|w| w.strftime("%H:%M").to_string()).unwrap_or_default();
            let mut notes = Vec::new();
            if n.times > 1 {
                notes.push(format!("{} times", n.times));
            }
            if n.quiet {
                notes.push("no card was shown".to_owned());
            }
            match row(ui, n, &time, &notes.join(" \u{b7} ")) {
                Some(Act::Copy) => out.copy = Some(format!("{}\n{}", n.title, n.text).trim().to_owned()),
                Some(Act::Delete) => delete = Some(i),
                None => {}
            }
        }
        ui.add_space(16.0);
    });
    if let Some(i) = delete {
        notices.remove(i);
    }
    out
}

enum Act {
    Copy,
    Delete,
}

fn row(ui: &mut Ui, n: &lum_core::notices::Notice, time: &str, notes: &str) -> Option<Act> {
    let tokens = Tokens::of(ui.ctx());
    let mut act = None;
    let shown = Surface::card(&tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
            let ink = match toast::level_of(&n.title) {
                Level::Error => Some(tokens.p.danger),
                Level::Warning => Some(tokens.p.warning),
                Level::Info => n.new.then_some(tokens.p.primary),
            };
            if let Some(ink) = ink {
                ui.painter().circle_filled(dot.center(), 3.5, ink);
            }
            let width = (ui.available_width() - 130.0).max(80.0);
            ui.allocate_ui(vec2(width, 0.0), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(Text::new(crate::text::without_sign(&n.title)).px(13.0).semibold().wrap());
                    if !n.text.is_empty() {
                        ui.add(Text::new(&n.text).px(12.0).tone(Tone::Secondary).wrap());
                    }
                    if !notes.is_empty() {
                        ui.add(Text::new(notes).px(11.0).tone(Tone::Muted));
                    }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let delete = IconButton::shape(IconShape::Bin).size(24.0).ghost().tooltip("Delete");
                if ui.add(delete).clicked() {
                    act = Some(Act::Delete);
                }
                let copy = IconButton::shape(IconShape::Copy).size(24.0).ghost().tooltip("Copy the text");
                if ui.add(copy).clicked() {
                    act = Some(Act::Copy);
                }
                ui.add(Text::new(time).px(11.5).mono().tone(Tone::Muted));
            });
        });
    });
    let said = format!("{} {}", n.title, n.text);
    shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said.trim()));
    act
}
