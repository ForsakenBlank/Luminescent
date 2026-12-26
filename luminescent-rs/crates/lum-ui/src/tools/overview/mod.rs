//! The Today, Usage and Calendar pages: what you did today, what you use most, and Atlas's calendar with your
//! reminders. They are not tools with panels, only pages in the overlay and boxes on the dashboard, drawn from
//! the activity log, the usage counts and the calendar Atlas last sent (`lum_core::overview`,
//! `lum_calc::calendar`).

mod calendar;
mod today;
mod usage;

use egui::{Rect, Ui};
use jiff::civil::{Date, DateTime};
use lum_core::usage::Usage;

use crate::overlay::PageFrame;
use calendar::CalendarPage;
use today::TodayPage;
use usage::UsagePage;

/// What the pages need from the app.
pub struct Env<'a> {
    pub usage: &'a mut Usage,
    pub today: Date,
    pub now: DateTime,
    /// The reminders in Settings, when Reminders is on (the Calendar shows them next to Atlas's events).
    pub reminders: Option<&'a [serde_json::Value]>,
    /// Atlas Sync is turned on, so its stored calendar is shown.
    pub atlas_on: bool,
    /// `ui.calendar_daily_dots`: a dot too for a reminder that comes every day.
    pub daily_dots: bool,
    /// `atlas_sync.json`.
    pub atlas_file: std::path::PathBuf,
    /// The Calendar opens again on the day it showed last, not on today.
    pub remember_day: bool,
    /// `ui.calendar_view` is a week.
    pub week_view: bool,
    /// `ui.calendar_week_numbers`.
    pub week_numbers: bool,
    /// `ui.usage_range`: how many days the chart goes back.
    pub range: i64,
}

/// What a page asks the app for.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Out {
    /// A Settings section to open ("atlas_sync").
    pub open_settings: Option<String>,
    /// The Today page, on the day it was given.
    pub open_today: bool,
    /// Make a reminder for this day.
    pub new_reminder: Option<jiff::civil::Date>,
    /// Something chosen on a page that is kept in Settings.
    pub save: Option<(&'static str, String)>,
}

pub const KEYS: [&str; 3] = ["today", "stats", "calendar"];

#[derive(Debug, Default)]
pub struct Overview {
    today: TodayPage,
    usage: UsagePage,
    calendar: CalendarPage,
    out: Out,
}

impl Overview {
    pub fn new() -> Overview {
        Overview::default()
    }

    pub fn handles(key: &str) -> bool {
        KEYS.contains(&key)
    }

    /// Draws page `key` into `rect`. Gives `busy` while a question is open.
    pub fn show(&mut self, key: &str, ui: &mut Ui, rect: Rect, env: &mut Env<'_>) -> PageFrame {
        match key {
            "today" => self.today.show(ui, rect, env),
            "stats" => {
                let (frame, day) = self.usage.show(ui, rect, env, &mut self.out);
                if let Some(day) = day {
                    self.today.show_day(day);
                    self.out.open_today = true;
                }
                frame
            }
            "calendar" => self.calendar.show(ui, rect, env, &mut self.out),
            _ => PageFrame::default(),
        }
    }

    /// Whether page `key` still waits for what its thread reads.
    pub fn is_reading(&self, key: &str) -> bool {
        match key {
            "today" => self.today.is_reading(),
            "calendar" => self.calendar.is_reading(),
            _ => false,
        }
    }

    /// A page that panicked starts again from scratch.
    pub fn reset(&mut self, key: &str) {
        match key {
            "today" => self.today = TodayPage::default(),
            "stats" => self.usage = UsagePage::default(),
            "calendar" => self.calendar = CalendarPage::default(),
            _ => {}
        }
    }

    pub fn take_out(&mut self) -> Out {
        std::mem::take(&mut self.out)
    }
}

/// The keys pressed for a page, when no text box or button has the keyboard. Never in a box on the dashboard, which
/// has keys of its own.
pub(crate) fn page_key(ui: &Ui, keys: &[egui::Key]) -> Option<egui::Key> {
    if crate::panel::is_named(ui) || ui.memory(|m| m.focused().is_some()) {
        return None;
    }
    let key = ui.input_mut(|i| keys.iter().copied().find(|k| i.consume_key(egui::Modifiers::NONE, *k)))?;
    // a letter would go on into the command palette
    ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
    Some(key)
}

/// Whether the page has come back after being away: it was not drawn in the pass before this one.
pub(crate) fn returning(ctx: &egui::Context, last: &mut Option<u64>) -> bool {
    let pass = crate::window::root_pass(ctx);
    let back = last.is_none_or(|l| l + 1 < pass);
    *last = Some(pass);
    back
}
