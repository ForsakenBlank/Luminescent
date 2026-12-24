#![allow(clippy::unwrap_used)]

//! The calendar notices: an event about to start, a task due today, each once, and when to look next.

use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::TimeZone;
use lum_atlas::notices::{Rules, check};
use lum_atlas::store::Store;
use lum_core::clock::FixedClock;
use serde_json::json;

const RULES: Rules = Rules { lead_minutes: 15, task_hour: 9, catch_up_minutes: 120 };

fn ms(h: i8, m: i8) -> i64 {
    date(2026, 11, 23).at(h, m, 0, 0).to_zoned_datetime(TimeZone::UTC).unwrap().timestamp().as_millisecond()
}

#[test]
fn events_and_tasks_are_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FixedClock::new(date(2026, 11, 23).at(10, 0, 0, 0)));
    let mut store =
        Store::with(&dir.path().join("atlas_sync.json"), clock, TimeZone::UTC, Box::new(|| "id".into()));
    store.state["shadow"] = json!({
        "event/soon": {"kind": "event", "uid": "soon", "fields": {"title": "Dentist", "startsAt": ms(10, 10),
                                                                     "location": "Main Street"}},
        "event/later": {"kind": "event", "uid": "later", "fields": {"title": "Gym", "startsAt": ms(14, 0),
                                                                      "reminderMinutes": 30}},
        "event/quiet": {"kind": "event", "uid": "quiet", "fields": {"startsAt": ms(10, 5), "reminderMinutes": -1}},
        "task/milk": {"kind": "task", "uid": "milk", "fields": {"title": "Buy milk", "due": ms(18, 0)}},
        "task/done": {"kind": "task", "uid": "done", "fields": {"title": "Done", "due": ms(18, 0), "done": true}},
    });

    let first = check(&mut store, ms(10, 0), RULES, &TimeZone::UTC);
    assert_eq!(
        first.notices,
        [
            ("📅 Dentist".to_owned(), "Starts at 10:10 · Main Street".to_owned()),
            ("✓ Buy milk".to_owned(), "Due today (from Atlas)".to_owned()),
        ]
    );
    assert!(first.changed);
    assert_eq!(first.next_ms, Some(ms(13, 30)), "the gym's half-hour reminder is next");

    let again = check(&mut store, ms(10, 1), RULES, &TimeZone::UTC);
    assert!(again.notices.is_empty() && !again.changed);

    let gym = check(&mut store, ms(13, 59), RULES, &TimeZone::UTC);
    assert_eq!(gym.notices, [("📅 Gym".to_owned(), "Starts now".to_owned())]);
    let tomorrow = date(2026, 11, 24).at(0, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).unwrap();
    assert_eq!(gym.next_ms, Some(tomorrow.timestamp().as_millisecond()));
}

#[test]
fn an_event_that_began_while_the_computer_slept_is_told_late() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("atlas_sync.json"));
    store.state["shadow"] = json!({
        "event/a": {"kind": "event", "uid": "a", "fields": {"title": "Dentist", "startsAt": ms(10, 10)}},
        "event/b": {"kind": "event", "uid": "b", "fields": {"title": "Long ago", "startsAt": ms(7, 0)}},
    });
    let woke = check(&mut store, ms(11, 0), RULES, &TimeZone::UTC);
    assert_eq!(woke.notices, [("📅 Dentist".to_owned(), "Started at 10:10".to_owned())]);
    assert!(check(&mut store, ms(11, 1), RULES, &TimeZone::UTC).notices.is_empty(), "once");

    let at_start = Rules { lead_minutes: 0, ..RULES };
    store.state["shadow"]["event/c"] =
        json!({"kind": "event", "uid": "c", "fields": {"title": "Tea", "startsAt": ms(16, 0)}});
    let early = check(&mut store, ms(15, 50), at_start, &TimeZone::UTC);
    assert_eq!((early.notices.len(), early.next_ms), (0, Some(ms(16, 0))));
    let tea = check(&mut store, ms(16, 0), at_start, &TimeZone::UTC);
    assert_eq!(tea.notices, [("📅 Tea".to_owned(), "Starts now".to_owned())]);
}

#[test]
fn a_task_waits_for_its_hour() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FixedClock::new(date(2026, 11, 23).at(7, 0, 0, 0)));
    let mut store =
        Store::with(&dir.path().join("atlas_sync.json"), clock, TimeZone::UTC, Box::new(|| "id".into()));
    store.state["shadow"] =
        json!({"task/t": {"kind": "task", "uid": "t", "fields": {"title": "", "due": ms(18, 0)}}});
    let early = check(&mut store, ms(7, 0), RULES, &TimeZone::UTC);
    assert!(early.notices.is_empty());
    assert_eq!(early.next_ms, Some(ms(9, 0)));
    let on_time = check(&mut store, ms(9, 0), RULES, &TimeZone::UTC);
    assert_eq!(on_time.notices, [("✓ Task".to_owned(), "Due today (from Atlas)".to_owned())]);
}
