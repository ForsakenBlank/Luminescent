//! The theme for the day and the one for the night, each at its time. A theme you pick yourself stays until the next change.

use std::time::Duration;

use lum_core::daylight::{Schedule, place};
use lum_core::settings::Settings;
use lum_platform::power;

use super::App;

/// The longest wait before the clock is looked at again: it can be set, and nothing says so.
const LONGEST: Duration = Duration::from_secs(10 * 60);
/// In themes.json: the change that was made last, so a start does not undo what was picked since.
const DONE: &str = "daylight_done";

fn schedule(settings: &Settings) -> Option<Schedule> {
    let text = |key: &str| settings.get_str(&format!("appearance.{key}")).unwrap_or_default();
    let time = |key: &str| lum_ui::system::settings::clock_time(text(key))?.parse().ok();
    match text("theme_schedule") {
        "times" => Some(Schedule::Times(time("day_from")?, time("night_from")?)),
        "sun" => place(text("sun_place")).map(|(lat, lon)| Schedule::Sun(lat, lon)),
        _ => None,
    }
}

impl App {
    /// The settings or the clock are not what they were: look again with the next frame.
    pub(super) fn daylight_again(&mut self) {
        self.daylight_at = None;
    }

    /// Puts the day or the night theme on when it is time, and wakes up for the next change.
    pub(crate) fn follow_daylight(&mut self, ctx: &egui::Context) {
        let now = power::now();
        if let Some(at) = self.daylight_at
            && now < at
        {
            if let Some(left) = self.daylight_on.then(|| at - now) {
                ctx.request_repaint_after(left);
            }
            return;
        }
        let zoned = jiff::ZonedDateTime::now();
        let turn = schedule(&self.settings).and_then(|s| s.turn(zoned.datetime(), zoned.time_zone()));
        let wait = turn.map_or(LONGEST, |turn| {
            let left = zoned.datetime().duration_until(turn.until).as_secs_f64().max(0.0);
            // a moment after it, so that it is not still the minute before
            Duration::from_secs_f64(left + 0.2).min(LONGEST)
        });
        self.daylight_at = Some(now + wait);
        self.daylight_on = turn.is_some();
        let Some(turn) = turn else { return };
        ctx.request_repaint_after(wait);
        let key = if turn.day { "appearance.day_theme" } else { "appearance.night_theme" };
        let id = self.settings.get_str(key).unwrap_or(if turn.day { "light" } else { "dark" }).to_owned();
        let done = format!("{} {id}", turn.since);
        if self.themes.extra(DONE).and_then(serde_json::Value::as_str) == Some(done.as_str()) {
            return;
        }
        self.themes.set_extra(DONE, serde_json::json!(done));
        if self.themes.active_id() != id && self.themes.get(&id).is_some() {
            tracing::info!("the {} theme's turn", if turn.day { "day" } else { "night" });
            self.apply_theme(&id);
        }
    }
}
