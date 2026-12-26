//! Desktop notifications for Atlas events about to start and tasks due today, like the phone shows.
//!
//! Python looked every 30 seconds. Here each check also says when the next notice can be due, so the app sleeps
//! until then (or until the next sync changes the calendar).

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};

use crate::records::truthy;
use crate::store::{Store, calendar};

/// How many shown notices are remembered so they are not shown twice.
const REMEMBERED: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Minutes before an event, when the event has no reminder time of its own.
    pub lead_minutes: i64,
    /// Tasks due today are told from this hour on.
    pub task_hour: i8,
    /// An event that began while the computer slept or was off is still told this many minutes later.
    pub catch_up_minutes: i64,
}

/// A notice to show: title and line ("📅 Dentist", "Starts at 14:30 · Main Street").
pub type Notice = (String, String);

#[derive(Debug, Default)]
pub struct Check {
    pub notices: Vec<Notice>,
    /// Some notices were remembered, so the store wants saving.
    pub changed: bool,
    /// When the next notice can be due, in ms since 1970; `None` when nothing is coming.
    pub next_ms: Option<i64>,
}

fn number(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn local(ms: i64, tz: &TimeZone) -> Option<DateTime> {
    Some(tz.to_datetime(Timestamp::from_millisecond(ms).ok()?))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// What is due at `now_ms`, with the shown ones remembered in the store.
pub fn check(store: &mut Store, now_ms: i64, rules: Rules, tz: &TimeZone) -> Check {
    let mut out = Check::default();
    let Some(now) = local(now_ms, tz) else { return out };
    let (events, tasks) = calendar(store);
    let notified: Vec<String> =
        store.notified().iter().filter_map(Value::as_str).map(str::to_owned).collect();
    let mut seen = notified.clone();
    let mut next: Option<i64> = None;
    let mut sooner = |at: i64| next = Some(next.map_or(at, |n| n.min(at)));

    for event in &events {
        let minutes = match event.get("reminderMinutes") {
            None | Some(Value::Null) => rules.lead_minutes,
            other => number(other).unwrap_or(rules.lead_minutes),
        };
        if minutes < 0 {
            continue;
        }
        let lead = minutes * 60_000;
        // a day ahead is far enough to know when to look next
        let since = now_ms - rules.catch_up_minutes.max(1) * 60_000;
        let ahead = lum_calc::calendar::occurrences(event, since, now_ms + lead + 86_400_000, tz);
        for start in ahead {
            let key = format!("{}@{start}", text(event, "uid"));
            if seen.contains(&key) {
                continue;
            }
            if start - lead > now_ms {
                sooner(start - lead);
                break;
            }
            seen.push(key);
            let clock = || local(start, tz).map_or_else(String::new, |at| at.strftime("%H:%M").to_string());
            let line = if truthy(event.get("allDay")) {
                "Starts today".to_owned()
            } else if start < now_ms - 60_000 {
                format!("Started at {}", clock())
            } else if start <= now_ms + 60_000 {
                "Starts now".to_owned()
            } else {
                format!("Starts at {}", clock())
            };
            let title = match text(event, "title") {
                "" => "Event",
                t => t,
            };
            let mut body = line;
            let place = text(event, "location");
            if !place.is_empty() {
                body.push_str(&format!(" · {place}"));
            }
            out.notices.push((format!("📅 {title}"), body));
        }
    }

    let today = now.date();
    for task in &tasks {
        let reminds = task.get("remind").is_none_or(|r| truthy(Some(r)));
        if truthy(task.get("done")) || !reminds {
            continue;
        }
        let Some(due) = number(task.get("due")).and_then(|ms| local(ms, tz)) else { continue };
        let key = format!("{}@{}", text(task, "uid"), due.date().strftime("%Y-%m-%d"));
        if seen.contains(&key) {
            continue;
        }
        let from = today.at(rules.task_hour, 0, 0, 0);
        if due.date() == today && now >= from {
            seen.push(key);
            let title = match text(task, "title") {
                "" => "Task",
                t => t,
            };
            out.notices.push((format!("✓ {title}"), "Due today (from Atlas)".to_owned()));
        } else if due.date() == today {
            if let Ok(at) = from.to_zoned_datetime(tz.clone()) {
                sooner(at.timestamp().as_millisecond());
            }
        } else if due.date() > today
            && let Ok(at) = due.date().at(rules.task_hour, 0, 0, 0).to_zoned_datetime(tz.clone())
        {
            sooner(at.timestamp().as_millisecond());
        }
    }
    // tomorrow brings new days of repeating events past the day looked at
    if let Some(tomorrow) = today.checked_add(1.day()).ok().and_then(|d| d.to_zoned_datetime(tz.clone()).ok())
    {
        sooner(tomorrow.timestamp().as_millisecond());
    }

    out.next_ms = next;
    if seen.len() != notified.len() {
        let keep = seen.len().saturating_sub(REMEMBERED);
        *store.notified() = seen.into_iter().skip(keep).map(|k| json!(k)).collect();
        out.changed = true;
    }
    out
}
