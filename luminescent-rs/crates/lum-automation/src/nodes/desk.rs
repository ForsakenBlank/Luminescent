//! The desktop's own nodes: what windows, monitors, players, devices and the lock screen do, and doing something with
//! them. The app does the work; these say what and hear how it went.

use std::collections::BTreeSet;

use jiff::ToSpan;
use serde_json::{Map, Value};

use super::actions::{Waiting, done_or_failed};
use crate::engine::{Answer, Cx, NodeRuntime, Out};
use crate::work::{Playing, Readings, Watch};

const WOULD_LOOP: &str = "\u{26a0} Would loop: this workspace caused it";

/// A trigger the app feeds as things happen ([`crate::Engine::news`]): each value by the name of its output.
#[derive(Default)]
pub struct News {
    last: Map<String, Value>,
}

fn has(text: &str, want: &str) -> bool {
    want.is_empty() || text.to_lowercase().contains(want)
}

fn wanted(cx: &Cx<'_>, key: &str) -> String {
    cx.raw_str(key).trim().to_lowercase()
}

impl NodeRuntime for News {
    fn start(&mut self, cx: &mut Cx<'_>) {
        cx.host().listen(&cx.spec.id, true);
    }

    fn stop(&mut self, cx: &mut Cx<'_>) {
        cx.host().listen(&cx.spec.id, false);
    }

    fn event(&mut self, port: &str, values: &str, cx: &mut Cx<'_>) {
        let Ok(Value::Object(values)) = serde_json::from_str(values) else { return };
        let text = |key: &str| values.get(key).and_then(Value::as_str).unwrap_or_default();
        let want = wanted(cx, "match");
        let any = |keys: &[&str]| keys.iter().any(|k| has(text(k), &want));
        let fits = match cx.spec.id.as_str() {
            "hypr_window" => any(&["title", "app"]),
            "hypr_workspace" => any(&["workspace"]),
            "hypr_submap" => any(&["submap"]),
            "notice" => any(&["title", "text"]) && has(text("app"), &wanted(cx, "app")),
            _ => any(&["monitor"]),
        };
        if !fits {
            return;
        }
        if cx.would_loop(&cx.spec.id) {
            cx.set_status(WOULD_LOOP, None);
            return;
        }
        let first = cx.spec.values.first().map(|v| text(v).to_owned()).unwrap_or_default();
        self.last = values;
        cx.set_status(&first, None);
        cx.fire(port, &first);
    }

    fn value(&self, port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.last.get(port).and_then(Value::as_str).unwrap_or_default().to_owned()
    }
}

/// Track changes: another title, or the player starts or stops.
#[derive(Default)]
pub struct Track {
    now: Option<Playing>,
}

impl NodeRuntime for Track {
    fn start(&mut self, cx: &mut Cx<'_>) {
        cx.watch(Watch::Media);
    }

    fn reading(&mut self, readings: &Readings, cx: &mut Cx<'_>) {
        let Some(now) = &readings.media else { return };
        let want = wanted(cx, "match");
        if !(has(&now.title, &want) || has(&now.artist, &want) || has(&now.player, &want)) {
            return;
        }
        let Some(was) = self.now.replace(now.clone()) else {
            // what plays when the flow starts is not news
            cx.set_status(&now.title, None);
            return;
        };
        if !now.title.is_empty() && (&was.title, &was.artist) != (&now.title, &now.artist) {
            cx.fire("track", &now.title);
        }
        if was.playing != now.playing {
            cx.fire(if now.playing { "playing" } else { "paused" }, &now.title);
        }
        cx.set_status(&now.title, None);
    }

    fn value(&self, port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        let Some(now) = &self.now else { return String::new() };
        match port {
            "artist" => now.artist.clone(),
            "player" => now.player.clone(),
            _ => now.title.clone(),
        }
    }
}

/// USB device plugged in or out.
#[derive(Default)]
pub struct Usb {
    there: Option<BTreeSet<String>>,
    last: String,
}

impl NodeRuntime for Usb {
    fn start(&mut self, cx: &mut Cx<'_>) {
        cx.watch(Watch::Usb);
    }

    fn reading(&mut self, readings: &Readings, cx: &mut Cx<'_>) {
        let Some(now) = &readings.usb else { return };
        let Some(was) = self.there.replace(now.clone()) else { return };
        let want = wanted(cx, "match");
        for (port, from, without) in [("plugged", now, &was), ("unplugged", &was, now)] {
            for device in from.difference(without) {
                // "Kingston DataTraveler" without where it is plugged in
                let name = device.split('\n').next().unwrap_or_default();
                if has(name, &want) {
                    name.clone_into(&mut self.last);
                    cx.set_status(name, None);
                    cx.fire(port, name);
                }
            }
        }
    }

    fn value(&self, _port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.last.clone()
    }
}

/// Screen locked / unlocked.
#[derive(Default)]
pub struct SessionLock {
    locked: Option<bool>,
}

impl NodeRuntime for SessionLock {
    fn start(&mut self, cx: &mut Cx<'_>) {
        cx.watch(Watch::Lock);
    }

    fn reading(&mut self, readings: &Readings, cx: &mut Cx<'_>) {
        let Some(now) = readings.locked else { return };
        let Some(now) = now else {
            cx.set_status("\u{26a0} not available here", None);
            return;
        };
        if self.locked.is_some_and(|was| was != now) {
            cx.fire(if now { "locked" } else { "unlocked" }, "");
        }
        self.locked = Some(now);
        cx.set_status(if now { "locked" } else { "" }, None);
    }
}

/// Sunrise / sunset at a place.
#[derive(Default)]
pub struct Sun {
    next: String,
    /// When it looked last: what came since then is fired, unless that was a long time (it slept).
    seen: Option<jiff::civil::DateTime>,
}

/// So late a sunrise is not news any more, in seconds.
const STALE: f64 = 300.0;

/// The longest it sleeps before it looks again, so a changed clock or a computer that slept is noticed.
const AT_MOST: f64 = 60.0;

impl Sun {
    /// Fires for what fell in the last moments and sleeps until what comes next.
    fn look(&mut self, cx: &mut Cx<'_>) {
        let number = |text: String| text.trim().replace(',', ".").parse::<f64>().ok();
        let (lat, lon) = (number(cx.raw_str("lat")), number(cx.raw_str("lon")));
        let (Some(lat), Some(lon)) = (lat, lon) else {
            cx.set_status("\u{26a0} the place is not two numbers", None);
            return;
        };
        let offset = cx.num("offset", "", 0.0) as i64;
        let now = cx.local();
        let seen = self.seen.replace(now).unwrap_or(now);
        let zone = jiff::tz::TimeZone::system();
        let mut coming: Option<(f64, &str, String)> = None;
        for day in -1..3_i64 {
            let Ok(date) = now.date().checked_add(day.days()) else { continue };
            let Some((up, down)) = lum_core::sun::times(date, lat, lon, &zone) else { continue };
            for (port, at) in [("sunrise", up), ("sunset", down)] {
                let Ok(at) = at.checked_add(offset.minutes()) else { continue };
                let left = now.duration_until(at).as_secs_f64();
                if at > seen && left <= 0.0 && left > -STALE {
                    cx.fire(port, &at.strftime("%H:%M").to_string());
                } else if left > 0.0 && coming.as_ref().is_none_or(|(l, ..)| left < *l) {
                    coming = Some((left, port, at.strftime("%H:%M").to_string()));
                }
            }
        }
        let wait = match coming {
            Some((left, port, at)) => {
                cx.set_status(format!("{port} at {at}"), None);
                self.next = at;
                left.clamp(0.5, AT_MOST)
            }
            None => {
                cx.set_status("the sun does not rise or set there now", None);
                AT_MOST
            }
        };
        cx.after(wait, 1);
    }
}

impl NodeRuntime for Sun {
    fn start(&mut self, cx: &mut Cx<'_>) {
        self.look(cx);
    }

    fn timer(&mut self, _token: u64, cx: &mut Cx<'_>) {
        self.look(cx);
    }

    fn value(&self, _port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.next.clone()
    }
}

/// Every action here: the app gets the filled-in fields and says how it went.
#[derive(Default)]
pub struct Do {
    waiting: Waiting,
    said: String,
}

/// Fields that are used as they were typed: what a wire or the clipboard brings must not become a command.
fn as_typed(id: &str, key: &str) -> bool {
    matches!((id, key), ("hypr_launch", "command") | ("hypr_dispatch", "call"))
}

impl NodeRuntime for Do {
    fn start(&mut self, cx: &mut Cx<'_>) {
        if let Some(why) = cx.host().missing(&cx.spec.id) {
            cx.set_status(format!("\u{26a0} {why}"), None);
        }
    }

    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let what = cx.spec.id.clone();
        let mut fields = Map::new();
        for f in &cx.spec.fields {
            let value = match f.kind.as_str() {
                "bool" => Value::Bool(cx.flag(&f.key)),
                _ if as_typed(&what, &f.key) => Value::String(cx.raw_str(&f.key)),
                _ => Value::String(cx.f(&f.key, input)),
            };
            fields.insert(f.key.clone(), value);
        }
        cx.set_status("", None);
        let reply = cx.reply(self.waiting.push(input));
        cx.send(Out::Desk { what, fields, reply });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        if let Answer::Done(said) = &answer {
            self.said.clone_from(said);
        }
        done_or_failed(&mut self.waiting, token, answer, cx);
        if !self.said.is_empty() {
            let said = self.said.clone();
            cx.set_status(&said, None);
        }
    }

    fn value(&self, _port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.said.clone()
    }
}
