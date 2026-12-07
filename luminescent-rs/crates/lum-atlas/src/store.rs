//! Everything sync remembers, in `data/atlas_sync.json`: this PC's device id, the peers and their baselines,
//! the shadow (every record's exact fields as last synced, sent back unchanged until the note or timer they
//! came from changes here, so fingerprints stay stable), timer trackers, uids both sides agreed on, timer logs
//! deleted in Atlas and the calendar notifications already shown.
//!
//! The device that connects does all the comparing, so this side only lists what it has and writes what it is
//! sent. The state stays raw JSON in the file's order, as Python keeps it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use lum_core::clock::{Clock, SystemClock};
use lum_core::pyjson::{self, Style};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

use crate::records::{
    self, CURRENT_THEME, fields_of, key_of, kind_of, local_signature, note_signature, text, truthy, uid_of,
};

/// Where new ids come from: 32 hex digits, as `uuid.uuid4().hex`. Tests give a fixed list.
pub type Ids = Box<dyn FnMut() -> String + Send>;

fn random_hex() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// What `apply` brought: activity lines for timer time logged in Atlas, and Atlas's own themes.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Applied {
    pub lines: Vec<Value>,
    pub themes: Vec<Value>,
}

pub struct Store {
    path: PathBuf,
    pub state: Map<String, Value>,
    last_out: Map<String, Value>,
    clock: Arc<dyn Clock>,
    tz: TimeZone,
    ids: Ids,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).finish_non_exhaustive()
    }
}

fn object(map: &Map<String, Value>, key: &str) -> Map<String, Value> {
    map.get(key).and_then(Value::as_object).cloned().unwrap_or_default()
}

/// Python's `round()`: halves go to the even neighbour.
fn py_round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

impl Store {
    pub fn open(path: &Path) -> Store {
        Store::with(path, Arc::new(SystemClock), TimeZone::system(), Box::new(random_hex))
    }

    /// A store with its own clock, time zone and ids (tests).
    pub fn with(path: &Path, clock: Arc<dyn Clock>, tz: TimeZone, mut ids: Ids) -> Store {
        // Python starts again from nothing when the file is missing or unreadable
        let mut state = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default();
        state.entry("device_id").or_insert_with(|| Value::String(ids()));
        for key in ["peers", "shadow", "timers", "alias"] {
            state.entry(key).or_insert_with(|| json!({}));
        }
        for key in ["gone", "notified"] {
            state.entry(key).or_insert_with(|| json!([]));
        }
        Store { path: path.to_owned(), state, last_out: Map::new(), clock, tz, ids }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let text = pyjson::to_string(&Value::Object(self.state.clone()), Style::COMPACT);
        lum_core::store::write_atomically(&self.path, text.as_bytes())
    }

    pub fn now_ms(&self) -> i64 {
        (self.clock.timestamp() * 1000.0) as i64
    }

    pub fn device_id(&self) -> String {
        self.state.get("device_id").and_then(Value::as_str).unwrap_or_default().to_owned()
    }

    fn map_mut(&mut self, key: &str) -> &mut Map<String, Value> {
        let slot = self.state.entry(key).or_insert_with(|| json!({}));
        if !slot.is_object() {
            *slot = json!({});
        }
        slot.as_object_mut().expect("just made an object")
    }

    fn list_mut(&mut self, key: &str) -> &mut Vec<Value> {
        let slot = self.state.entry(key).or_insert_with(|| json!([]));
        if !slot.is_array() {
            *slot = json!([]);
        }
        slot.as_array_mut().expect("just made a list")
    }

    pub fn shadow(&self) -> Map<String, Value> {
        object(&self.state, "shadow")
    }

    pub fn peers(&self) -> Map<String, Value> {
        object(&self.state, "peers")
    }

    pub fn baseline(&self, peer: &str) -> Value {
        self.peers().get(peer).and_then(|p| p.get("baseline")).cloned().unwrap_or_else(|| json!({}))
    }

    /// The newest peer's name and when it last synced (ms), for "Last synced with Pixel on 23 Nov, 14:30".
    pub fn last_peer(&self) -> Option<(String, i64)> {
        let peers = self.peers();
        let last = |p: &Value| p.get("last").and_then(Value::as_i64).unwrap_or(0);
        // max() keeps the last of equal ones, Python's max the first
        let newest = peers.values().rev().max_by_key(|p| last(p))?;
        let name = newest.get("name").and_then(Value::as_str).unwrap_or("Atlas").to_owned();
        Some((name, last(newest)))
    }

    fn uid(&self, uid: &str) -> String {
        object(&self.state, "alias").get(uid).and_then(Value::as_str).unwrap_or(uid).to_owned()
    }

    pub fn note_uid(&self, note: &Map<String, Value>) -> String {
        match note.get("atlas_uid") {
            Some(uid) if truthy(Some(uid)) => uid.as_str().unwrap_or_default().to_owned(),
            _ => self.uid(&format!("lum-{}", text(note, "id"))),
        }
    }

    pub fn timer_uid(&mut self, label: &str) -> String {
        let known = object(&self.state, "timers").get(label).and_then(Value::as_str).map(str::to_owned);
        let uid = match known {
            Some(uid) => uid,
            None => {
                let lower = label.to_lowercase();
                let mut slug = String::new();
                for c in lower.chars() {
                    if c.is_ascii_lowercase() || c.is_ascii_digit() {
                        slug.push(c);
                    } else if !slug.ends_with('-') {
                        slug.push('-');
                    }
                }
                let slug = slug.trim_matches('-');
                let slug = if slug.is_empty() { "timer" } else { slug };
                let id: String = (self.ids)().chars().take(6).collect();
                let uid = format!("lum-timer-{slug}-{id}");
                self.map_mut("timers").insert(label.to_owned(), json!(uid));
                uid
            }
        };
        self.uid(&uid)
    }

    /// Local time of an activity line's `t` as seconds since 1970.
    fn local_seconds(&self, text: &str) -> Option<f64> {
        if let Ok(at) = text.parse::<Timestamp>() {
            return Some(at.as_millisecond() as f64 / 1000.0);
        }
        let civil: DateTime = text.parse().ok()?;
        let zoned = civil.to_zoned_datetime(self.tz.clone()).ok()?;
        Some(zoned.timestamp().as_microsecond() as f64 / 1e6)
    }

    /// What this side has: the shadow as it is, with every note, timer log and the theme that changed here on
    /// top. `theme` is `None` when Send my theme to Atlas is off.
    pub fn records(&mut self, notes: &[Value], activity: &[Value], theme: Option<&Value>) -> Vec<Value> {
        let shadow = self.shadow();
        let mut out = shadow.clone();
        let theme_key = format!("theme/{CURRENT_THEME}");
        match theme {
            Some(theme) => {
                let base = shadow.get(&theme_key);
                if base.and_then(|b| b.get("fields")) != Some(theme) {
                    out.insert(theme_key, json!({"kind": "theme", "uid": CURRENT_THEME, "fields": theme}));
                }
            }
            None => {
                out.shift_remove(&theme_key);
            }
        }
        let gone: Vec<String> = self
            .state
            .get("gone")
            .and_then(Value::as_array)
            .map(|g| g.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();

        let now = self.now_ms();
        let mut seen = std::collections::HashSet::new();
        for note in notes.iter().filter_map(Value::as_object) {
            let uid = self.note_uid(note);
            let key = format!("item/{uid}");
            seen.insert(key.clone());
            let base = shadow.get(&key).and_then(fields_of);
            if base.is_some_and(|b| note_signature(b) == local_signature(note)) {
                continue; // unchanged here, the shadow copy goes as it is
            }
            let fields = records::note_fields(note, base, now);
            out.insert(key, json!({"kind": "item", "uid": uid, "fields": fields}));
        }
        // a note that was synced and is now gone here was deleted here, unless Atlas only put it in its trash
        for (key, record) in &shadow {
            let Some(fields) = fields_of(record) else { continue };
            if kind_of(record) == "item"
                && text(fields, "type") == "NOTE"
                && !seen.contains(key)
                && fields.get("deletedAt").is_none_or(Value::is_null)
            {
                out.shift_remove(key);
            }
        }

        for line in activity.iter().filter_map(Value::as_object) {
            let secs = number(line.get("secs"));
            if text(line, "kind") != "timer" || !truthy(line.get("secs")) || !truthy(line.get("label")) {
                continue;
            }
            let Some(secs) = secs else { continue };
            let uid = match line.get("atlas").filter(|a| truthy(Some(a))) {
                Some(atlas) => atlas.as_str().unwrap_or_default().to_owned(),
                None => self.uid(&format!("lum-act-{}", activity_hash(line))),
            };
            let key = format!("log/{uid}");
            if gone.contains(&uid) || out.contains_key(&key) {
                continue;
            }
            let label = text(line, "label").to_owned();
            let tracker = self.timer_uid(&label);
            let tracker_key = format!("item/{tracker}");
            if !out.contains_key(&tracker_key) {
                let mut fields = records::item_fields("TRACKER", &label, now);
                fields.insert(
                    "tracker".into(),
                    json!({"kind": "TIMER", "unit": null, "dailyGoal": null, "showOnHome": true,
                           "aggregate": null, "showOnCalendar": true}),
                );
                out.insert(tracker_key, json!({"kind": "item", "uid": tracker, "fields": fields}));
            }
            let secs = py_round(secs);
            let Some(ended) = line.get("t").and_then(Value::as_str).and_then(|t| self.local_seconds(t))
            else {
                continue;
            };
            out.insert(
                key,
                json!({"kind": "log", "uid": uid, "fields": {
                    "trackerId": tracker, "timestamp": ((ended - secs as f64) * 1000.0) as i64,
                    "value": secs as f64, "durationSeconds": secs, "note": null}}),
            );
        }

        self.last_out = out.clone();
        out.into_iter().map(|(_, v)| v).collect()
    }

    /// Writes what Atlas sent: relinked uids, deletes and new or changed records. Changes `notes` in place.
    pub fn apply(
        &mut self,
        notes: &mut Vec<Value>,
        upserts: &[Value],
        deletes: &[Value],
        relinks: &[Value],
    ) -> Applied {
        for relink in relinks {
            let from = relink.get("from").and_then(Value::as_str).unwrap_or_default().to_owned();
            let to = relink.get("to").and_then(Value::as_str).unwrap_or_default().to_owned();
            let kind = kind_of(relink).to_owned();
            self.map_mut("alias").insert(from.clone(), json!(to));
            for uid in self.map_mut("timers").values_mut() {
                if uid.as_str() == Some(from.as_str()) {
                    *uid = json!(to);
                }
            }
            let shadow = self.map_mut("shadow");
            if let Some(mut old) = shadow.shift_remove(&format!("{kind}/{from}")) {
                if let Some(map) = old.as_object_mut() {
                    map.insert("uid".into(), json!(to));
                }
                shadow.insert(format!("{kind}/{to}"), old);
            }
        }

        for delete in deletes {
            let uid = uid_of(delete).to_owned();
            self.map_mut("shadow").shift_remove(&key_of(delete));
            match kind_of(delete) {
                "item" => {
                    if let Some(i) = self.note_index(notes, &uid) {
                        notes.remove(i);
                    }
                }
                "log" => self.list_mut("gone").push(json!(uid)),
                _ => {}
            }
        }

        let mut applied = Applied {
            themes: upserts
                .iter()
                .filter(|r| kind_of(r) == "theme" && uid_of(r) != CURRENT_THEME)
                .cloned()
                .collect(),
            ..Applied::default()
        };
        let mut names = std::collections::HashMap::new();
        for record in self.last_out.values().chain(self.shadow().values()).chain(upserts.iter()) {
            if kind_of(record) == "item" {
                let name = fields_of(record).map_or("", |f| text(f, "name")).to_owned();
                names.insert(uid_of(record).to_owned(), name);
            }
        }
        for record in upserts {
            let fields = fields_of(record).cloned().unwrap_or_default();
            let uid = uid_of(record).to_owned();
            match (kind_of(record), text(&fields, "type")) {
                ("item", "NOTE") => self.upsert_note(notes, &uid, &fields),
                ("item", "TRACKER") => {
                    let name = text(&fields, "name").to_owned();
                    self.map_mut("timers").entry(name).or_insert_with(|| json!(uid));
                }
                ("log", _) if !uid.starts_with("lum-act-") => {
                    let secs = number(fields.get("durationSeconds")).map_or(0, |s| s as i64);
                    let tracker = text(&fields, "trackerId");
                    let label = names.get(tracker).cloned().unwrap_or_default();
                    let started = number(fields.get("timestamp")).map(|t| t as i64);
                    if secs > 0
                        && !label.is_empty()
                        && let Some(started) = started
                    {
                        let ended = Timestamp::from_millisecond(started)
                            .ok()
                            .and_then(|t| t.checked_add(jiff::SignedDuration::from_secs(secs)).ok());
                        if let Some(ended) = ended {
                            let local = self.tz.to_datetime(ended);
                            applied
                                .lines
                                .push(json!({"t": lum_core::usage::iso_seconds(local), "kind": "timer",
                                "label": label, "secs": secs as f64, "atlas": uid}));
                        }
                    }
                }
                _ => {}
            }
            self.map_mut("shadow").insert(key_of(record), record.clone());
        }
        applied
    }

    fn note_index(&self, notes: &[Value], uid: &str) -> Option<usize> {
        notes.iter().position(|n| n.as_object().is_some_and(|n| self.note_uid(n) == uid))
    }

    fn upsert_note(&mut self, notes: &mut Vec<Value>, uid: &str, fields: &Map<String, Value>) {
        let index = self.note_index(notes, uid);
        if fields.get("deletedAt").is_some_and(|d| !d.is_null()) {
            if let Some(i) = index {
                notes.remove(i);
            }
            return;
        }
        let index = match index {
            Some(i) => i,
            None => {
                let id: String = (self.ids)().chars().take(10).collect();
                notes.push(json!({"id": id, "atlas_uid": uid, "items": [], "content": "", "type": "note", "tags": []}));
                notes.len() - 1
            }
        };
        let Some(note) = notes[index].as_object_mut() else { return };
        let note_text =
            fields.get("note").and_then(|n| n.get("text")).and_then(Value::as_str).unwrap_or_default();
        let name = text(fields, "name");
        note.insert("name".into(), json!(if name.is_empty() { "Note" } else { name }));
        note.insert("colour".into(), json!(records::int_to_colour(fields.get("color"))));
        note.insert("pinned".into(), json!(truthy(fields.get("pinned"))));
        let tags = fields.get("tags").filter(|t| truthy(Some(t))).cloned().unwrap_or_else(|| json!([]));
        note.insert("tags".into(), tags);
        let was_todo = text(note, "type") == "todo";
        if was_todo || (!truthy(note.get("content")) && records::is_checklist(note_text)) {
            note.insert("type".into(), json!("todo"));
            let old = note.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
            let ids = &mut self.ids;
            let mut new_id = || ids().chars().take(10).collect::<String>();
            note.insert("items".into(), Value::Array(records::checklist_items(note_text, &old, &mut new_id)));
        } else {
            note.insert("content".into(), json!(note_text));
        }
    }

    /// After a sync both sides keep the same picture: the shadow becomes exactly that.
    pub fn remember(&mut self, peer: &str, name: &str, kind: &str, baseline: &Value, upserts: &[Value]) {
        let sent: Map<String, Value> = upserts.iter().map(|r| (key_of(r), r.clone())).collect();
        let old = self.shadow();
        let mut shadow = Map::new();
        if let Some(baseline) = baseline.as_object() {
            for key in baseline.keys() {
                let record = sent.get(key).or_else(|| self.last_out.get(key)).or_else(|| old.get(key));
                if let Some(record) = record {
                    shadow.insert(key.clone(), record.clone());
                }
            }
        }
        self.state.insert("shadow".into(), Value::Object(shadow));
        let now = self.now_ms();
        self.map_mut("peers")
            .insert(peer.to_owned(), json!({"name": name, "kind": kind, "last": now, "baseline": baseline}));
        if let Err(e) = self.save() {
            tracing::warn!("could not save atlas_sync.json: {e}");
        }
    }

    /// Atlas events and tasks a notification was already shown for ("uid@start").
    pub fn notified(&mut self) -> &mut Vec<Value> {
        self.list_mut("notified")
    }
}

/// `sha1(json.dumps(line, sort_keys=True, ensure_ascii=False))[:16]`: the uid of a timer line made here.
fn activity_hash(line: &Map<String, Value>) -> String {
    let mut sorted: Vec<(&String, &Value)> = line.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let sorted: Map<String, Value> = sorted.into_iter().map(|(k, v)| (k.clone(), sort_keys(v))).collect();
    let text = pyjson::to_string(&Value::Object(sorted), Style { indent: None, ensure_ascii: false });
    let digest = Sha1::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn sort_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
            pairs.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(pairs.into_iter().map(|(k, v)| (k.clone(), sort_keys(v))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(sort_keys).collect()),
        other => other.clone(),
    }
}

/// Atlas's events and tasks as of the last sync, as plain objects with their uid.
pub fn calendar(store: &Store) -> (Vec<Value>, Vec<Value>) {
    let mut events = Vec::new();
    let mut tasks = Vec::new();
    for record in store.shadow().values() {
        let mut fields = fields_of(record).cloned().unwrap_or_default();
        fields.insert("uid".into(), json!(uid_of(record)));
        match kind_of(record) {
            "event" => events.push(Value::Object(fields)),
            "task" => tasks.push(Value::Object(fields)),
            _ => {}
        }
    }
    let int = |v: Option<&Value>| number(v).map_or(0, |f| f as i64);
    events.sort_by_key(|e| int(e.get("startsAt")));
    tasks.sort_by_key(|t| (t.get("due").is_none_or(Value::is_null), int(t.get("due"))));
    (events, tasks)
}
