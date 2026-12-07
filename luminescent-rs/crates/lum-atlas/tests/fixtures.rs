#![allow(clippy::unwrap_used)]

//! Atlas Sync against `fixtures/atlas_cases.json`, made by the Python app with fixed nonces, ids and clock: the
//! same keys, the same frames byte for byte, the same fingerprints Atlas must agree with, and a whole hello /
//! records / apply conversation answered exactly as Python answered it.

use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use lum_atlas::records::{self, CURRENT_THEME};
use lum_atlas::store::Store;
use lum_atlas::wire::{self, ERROR, SEALED};
use lum_atlas::{Answerer, Applied, Change, Local, Snapshot, SyncError};
use lum_core::clock::FixedClock;
use lum_core::pyjson::{self, Style};
use lum_fixtures::{hex_bytes, read_json};
use serde_json::{Value, json};

fn cases() -> Value {
    read_json("atlas_cases.json")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Order matters to Atlas's eyes only through the text, so replies are compared as Python would write them.
fn text(value: &Value) -> String {
    pyjson::to_string(value, Style { indent: None, ensure_ascii: false })
}

#[test]
fn constants_match() {
    let c = &cases()["constants"];
    assert_eq!(c["port"], wire::PORT);
    assert_eq!(c["magic"], std::str::from_utf8(wire::MAGIC).unwrap());
    assert_eq!(c["salt"], std::str::from_utf8(wire::SALT).unwrap());
    assert_eq!(c["rounds"], wire::ROUNDS);
    assert_eq!(c["max_frame"], wire::MAX_FRAME);
    assert_eq!(c["protocol"], records::PROTOCOL);
    assert_eq!(c["accepts"], records::accepts());
    assert_eq!(c["sealed"], SEALED);
    assert_eq!(c["error"], ERROR);
    assert_eq!(c["current_theme"], CURRENT_THEME);
}

#[test]
fn keys_and_frames_match_byte_for_byte() {
    let cases = cases();
    for case in cases["derive_key"].as_array().unwrap() {
        let key = wire::derive_key(case["code"].as_str().unwrap());
        assert_eq!(hex(key.as_ref()), case["key"]);
    }
    for case in cases["seal"].as_array().unwrap() {
        let key = wire::derive_key(case["code"].as_str().unwrap());
        let sealed = hex_bytes(case["sealed"].as_str().unwrap());
        let nonce: [u8; 12] = sealed[..12].try_into().unwrap();
        let plain = case["plain"].as_str().unwrap().as_bytes();
        let mine = wire::seal_with_nonce(&key, &nonce, plain);
        assert_eq!(mine, sealed);
        let framed = wire::frame(SEALED, &mine);
        assert_eq!(hex(&framed), case["frame"]);
        let (kind, body) = wire::read_frame(&mut framed.as_slice()).unwrap();
        assert_eq!(kind, SEALED);
        assert_eq!(wire::unseal(&key, &body).unwrap(), case["read_back"].as_str().unwrap().as_bytes());
        assert!(wire::unseal(&wire::derive_key("000000"), &body).is_none(), "a wrong code opened a frame");
    }
    assert_eq!(hex(&wire::frame(ERROR, b"Wrong code")), cases["error_frame"]);
    for case in cases["bad_frames"].as_array().unwrap() {
        let bytes = hex_bytes(case["bytes"].as_str().unwrap());
        let err = wire::read_frame(&mut bytes.as_slice()).unwrap_err();
        assert_eq!(err.to_string(), case["message"], "{}", case["name"]);
    }
}

#[test]
fn fingerprints_and_colours_match() {
    let cases = cases();
    for case in cases["fingerprints"].as_array().unwrap() {
        let record = &case["record"];
        assert_eq!(records::canonical(&record["fields"]), case["canonical"]);
        assert_eq!(records::fingerprint(record), case["fingerprint"], "{record}");
    }
    for case in cases["colour_to_int"].as_array().unwrap() {
        let got = records::colour_to_int(case["colour"].as_str().unwrap());
        assert_eq!(got.map_or(Value::Null, Value::from), case["int"], "{case}");
    }
    for case in cases["int_to_colour"].as_array().unwrap() {
        assert_eq!(records::int_to_colour(Some(&case["int"])), case["colour"], "{case}");
    }
    assert_eq!(
        records::int_to_colour(records::colour_to_int("#E5484D").map(Value::from).as_ref()),
        "#E5484D"
    );
    let digest = &cases["baseline_digest"];
    assert_eq!(records::baseline_digest(&digest["baseline"]), digest["digest"]);
}

#[test]
fn notes_become_checklists_and_back() {
    let cases = cases();
    for case in cases["note_text"].as_array().unwrap() {
        let note = case["note"].as_object().unwrap();
        assert_eq!(records::note_text(note), case["text"]);
        let sig = records::local_signature(note);
        let want = case["signature"].as_array().unwrap();
        assert_eq!(sig.name, want[0]);
        assert_eq!(sig.text, want[1]);
        assert_eq!(sig.colour, want[2]);
        assert_eq!(sig.pinned, want[3]);
        assert_eq!(json!(sig.tags), want[4]);
    }
    let old = cases["note_text"][1]["note"]["items"].as_array().unwrap().clone();
    let old_ids: Vec<&str> = old.iter().map(|i| i["id"].as_str().unwrap()).collect();
    for case in cases["checklists"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        assert_eq!(records::is_checklist(text), case["is_checklist"], "{text:?}");
        let mut n = 0;
        let mut new_id = || {
            n += 1;
            format!("new{n:07}")
        };
        let items = records::checklist_items(text, &old, &mut new_id);
        let want = case["items"].as_array().unwrap();
        assert_eq!(items.len(), want.len(), "{text:?}");
        for (got, want) in items.iter().zip(want) {
            let want_id = want["id"].as_str().unwrap();
            if old_ids.contains(&want_id) {
                assert_eq!(got["id"], want_id);
            } else {
                assert!(got["id"].as_str().unwrap().starts_with("new"));
            }
            for key in ["text", "checked", "due"] {
                assert_eq!(got[key], want[key], "{text:?}");
            }
        }
    }
}

fn dark_colours() -> serde_json::Map<String, Value> {
    read_json("theme_presets.json")["presets"]["dark"].as_object().unwrap().clone()
}

#[test]
fn themes_match() {
    let cases = cases();
    let theme = records::atlas_theme("Dark", &dark_colours(), true);
    assert_eq!(text(&theme), text(&cases["atlas_theme"]));
    assert_eq!(text(&json!(records::theme_roles(theme.as_object().unwrap()))), text(&cases["theme_roles"]));
}

/// Notes and the activity log in memory, as the app would hand them over.
struct Memory {
    notes: Mutex<Vec<Value>>,
    activity: Vec<Value>,
    theme: Option<Value>,
    added: Mutex<Applied>,
}

impl Local for Memory {
    fn read(&self) -> Result<Snapshot, SyncError> {
        let added = self.added.lock().unwrap();
        let activity = self.activity.iter().chain(added.lines.iter()).cloned().collect();
        Ok(Snapshot { notes: self.notes.lock().unwrap().clone(), activity, theme: self.theme.clone() })
    }

    fn write(&self, change: Change) -> Result<(), SyncError> {
        let applied = change(&mut self.notes.lock().unwrap());
        let mut added = self.added.lock().unwrap();
        added.lines.extend(applied.lines);
        added.themes.extend(applied.themes);
        Ok(())
    }

    fn status(&self, _text: &str) {}
}

/// The ids Python's seeded uuid4 gave, in the order the store asks for them.
fn python_ids() -> lum_atlas::store::Ids {
    let mut ids = vec![
        "c10e1cf9c3d14c51819903b9a557eb57".to_owned(),
        format!("cc4948{}", "0".repeat(26)),
        format!("778c9a3380{}", "0".repeat(22)),
        format!("3d2b1cbd5a{}", "0".repeat(22)),
    ]
    .into_iter();
    Box::new(move || ids.next().expect("the conversation asks for four ids"))
}

#[test]
fn conversation_matches_python() {
    let cases = cases();
    let convo = &cases["conversation"];
    let now = Timestamp::from_millisecond(cases["now_ms"].as_i64().unwrap()).unwrap();
    let clock = Arc::new(FixedClock::new(TimeZone::UTC.to_datetime(now)));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("atlas_sync.json");
    let store = Arc::new(Mutex::new(Store::with(&path, clock, TimeZone::UTC, python_ids())));
    let theme = records::atlas_theme("Dark", &dark_colours(), true);
    assert_eq!(text(&theme), text(&convo["theme"]));
    let memory = Arc::new(Memory {
        notes: Mutex::new(convo["notes_before"].as_array().unwrap().clone()),
        activity: convo["activity"].as_array().unwrap().clone(),
        theme: Some(theme),
        added: Mutex::default(),
    });
    let mut answerer = Answerer::new(store.clone(), convo["device_name"].as_str().unwrap(), memory.clone());
    for (i, exchange) in convo["exchanges"].as_array().unwrap().iter().enumerate() {
        let reply = answerer.answer(&exchange["request"]).unwrap();
        assert_eq!(text(&reply), text(&exchange["reply"]), "exchange {i}");
    }
    let err = answerer.answer(&json!({"action": "dance"})).unwrap_err();
    assert_eq!(err.to_string(), convo["unknown_action"]["message"]);

    assert_eq!(text(&json!(*memory.notes.lock().unwrap())), text(&convo["notes_after"]));
    let added = memory.added.lock().unwrap();
    assert_eq!(text(&json!(added.lines)), text(&convo["activity_added"]));
    assert_eq!(text(&json!(added.themes)), text(&convo["incoming_themes"]));

    let store = store.lock().unwrap();
    assert_eq!(text(&Value::Object(store.state.clone())), text(&convo["store_after"]));
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, pyjson::to_string(&convo["store_after"], Style::COMPACT));
    let (events, tasks) = lum_atlas::calendar(&store);
    assert_eq!(text(&json!(events)), text(&convo["calendar"]["events"]));
    assert_eq!(text(&json!(tasks)), text(&convo["calendar"]["tasks"]));
}
