#![allow(clippy::unwrap_used)]

//! `tests/test_atlas_sync.py` ported: a small stand-in for the Atlas app connects over a real socket, like the
//! phone would, and syncs notes, a to-do list and timer time both ways.

use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::tz::TimeZone;
use lum_atlas::records::{self, fingerprint, key_of};
use lum_atlas::store::Store;
use lum_atlas::wire::{self, ERROR, SEALED};
use lum_atlas::{Applied, Change, Host, Local, Snapshot, SyncError};
use lum_core::clock::FixedClock;
use serde_json::{Map, Value, json};

struct Memory {
    notes: Mutex<Vec<Value>>,
    activity: Vec<Value>,
    added: Mutex<Vec<Value>>,
    statuses: Mutex<Vec<String>>,
}

impl Local for Memory {
    fn read(&self) -> Result<Snapshot, SyncError> {
        let activity = self.activity.iter().chain(self.added.lock().unwrap().iter()).cloned().collect();
        Ok(Snapshot { notes: self.notes.lock().unwrap().clone(), activity, theme: None })
    }

    fn write(&self, change: Change) -> Result<(), SyncError> {
        let Applied { lines, .. } = change(&mut self.notes.lock().unwrap());
        self.added.lock().unwrap().extend(lines);
        Ok(())
    }

    fn status(&self, text: &str) {
        self.statuses.lock().unwrap().push(text.to_owned());
    }
}

fn call(port: u16, code: &str, request: &Value) -> Result<Value, String> {
    let key = wire::derive_key(code);
    let mut conn = TcpStream::connect(("127.0.0.1", port)).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let plain = serde_json::to_vec(request).unwrap();
    wire::write_frame(&mut conn, SEALED, &wire::seal(&key, &plain)).unwrap();
    let (kind, body) = wire::read_frame(&mut conn).unwrap();
    if kind == ERROR {
        return Err(String::from_utf8(body).unwrap());
    }
    Ok(serde_json::from_slice(&wire::unseal(&key, &body).expect("the host sealed with the same code"))
        .unwrap())
}

fn by_key(records: &Value) -> Map<String, Value> {
    records["records"].as_array().unwrap().iter().map(|r| (key_of(r), r.clone())).collect()
}

fn prints(records: &Value) -> Map<String, Value> {
    records["records"].as_array().unwrap().iter().map(|r| (key_of(r), json!(fingerprint(r)))).collect()
}

#[test]
fn a_phone_syncs_over_a_real_socket() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FixedClock::new(jiff::civil::date(2026, 10, 26).at(12, 0, 0, 0)));
    let store = Store::with(
        &dir.path().join("atlas_sync.json"),
        clock,
        TimeZone::UTC,
        Box::new(|| uuid::Uuid::new_v4().simple().to_string()),
    );
    let store = Arc::new(Mutex::new(store));
    let memory = Arc::new(Memory {
        notes: Mutex::new(vec![
            json!({"id": "n1", "name": "Ideas", "type": "note", "content": "build a boat", "items": [],
                   "colour": "#E5484D", "pinned": true, "tags": ["Work"]}),
            json!({"id": "n2", "name": "Shop", "type": "todo", "content": "", "tags": [], "colour": "",
                   "pinned": false, "items": [{"id": "a", "text": "milk", "checked": true, "due": ""},
                                              {"id": "b", "text": "eggs", "checked": false, "due": ""}]}),
        ]),
        activity: vec![
            json!({"t": "2026-10-26T10:30:00", "kind": "timer", "label": "Coding", "secs": 1800.0}),
            json!({"t": "2026-10-26T11:00:00", "kind": "run", "label": "Firefox"}),
        ],
        added: Mutex::default(),
        statuses: Mutex::default(),
    });
    let mut host = Host::start(store.clone(), "test-pc", memory.clone(), 0).unwrap();
    let port = host.port();
    let code = host.code().to_owned();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));

    let hello =
        call(port, &code, &json!({"action": "hello", "name": "Pixel", "kind": "Phone", "deviceId": "phone"}))
            .unwrap();
    assert_eq!(hello["app"], "luminescent");
    assert_eq!(hello["accepts"]["items"], json!(["NOTE", "TRACKER:TIMER"]));

    let wrong = if code == "000000" { "111111" } else { "000000" };
    assert_eq!(call(port, wrong, &json!({"action": "hello"})).unwrap_err(), "Wrong code");

    let got = call(port, &code, &json!({"action": "records", "peerId": "phone", "name": "Pixel"})).unwrap();
    let recs = by_key(&got);
    let mut kinds: Vec<String> = recs
        .values()
        .map(|r| format!("{}:{}", r["kind"].as_str().unwrap(), r["fields"]["type"].as_str().unwrap_or("")))
        .collect();
    kinds.sort();
    assert_eq!(kinds, ["item:NOTE", "item:NOTE", "item:TRACKER", "log:"]);
    assert_eq!(recs["item/lum-n2"]["fields"]["note"]["text"], "- [x] milk\n- [ ] eggs");
    let log = recs.values().find(|r| r["kind"] == "log").unwrap().clone();
    assert_eq!(log["fields"]["durationSeconds"], 1800);
    assert_eq!(log["fields"]["value"], 1800.0);

    // the phone sends a new note, 20 minutes on the same timer, and an edit to the shopping list
    let tracker_uid = log["fields"]["trackerId"].clone();
    let mut shop_edit = recs["item/lum-n2"].clone();
    shop_edit["fields"]["note"]["text"] = json!("- [x] milk\n- [x] eggs\n- [ ] bread");
    let mut note_fields = records::item_fields("NOTE", "From phone", 1);
    note_fields.insert("note".into(), json!({"text": "hi"}));
    let new_note = json!({"kind": "item", "uid": "atlas-note-1", "fields": note_fields});
    let phone_log = json!({"kind": "log", "uid": "atlas-log-1", "fields": {"trackerId": tracker_uid,
        "timestamp": 1_761_480_000_000_i64, "value": 1200.0, "durationSeconds": 1200, "note": null}});
    let upserts = vec![shop_edit, new_note, phone_log];
    let mut fin: Map<String, Value> = prints(&got);
    for r in &upserts {
        fin.insert(key_of(r), json!(fingerprint(r)));
    }
    let ok = call(
        port,
        &code,
        &json!({"action": "apply", "syncId": "x1", "peerId": "phone", "name": "Pixel",
        "kind": "Phone", "upserts": upserts, "deletes": [], "relinks": [], "baseline": fin}),
    )
    .unwrap();
    assert_eq!(ok, json!({"ok": true}));

    {
        let notes = memory.notes.lock().unwrap();
        let names: Vec<&str> = notes.iter().map(|n| n["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Ideas", "Shop", "From phone"]);
        let items: Vec<(&str, bool)> = notes[1]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["text"].as_str().unwrap(), i["checked"].as_bool().unwrap()))
            .collect();
        assert_eq!(items, [("milk", true), ("eggs", true), ("bread", false)]);
        assert_eq!(notes[1]["items"][0]["id"], "a", "unchanged items keep their ids");
        let added = memory.added.lock().unwrap();
        assert_eq!(added[0]["label"], "Coding");
        assert_eq!(added[0]["secs"], 1200.0);
    }

    // straight after a sync nothing here looks changed, so the next compare is quiet
    let again = call(port, &code, &json!({"action": "records", "peerId": "phone", "name": "Pixel"})).unwrap();
    assert_eq!(prints(&again), fin);
    assert_eq!(again["baseDigest"], records::baseline_digest(&Value::Object(fin.clone())));

    // an edit here shows up as a change, and only that one
    memory.notes.lock().unwrap()[0]["content"] = json!("build a bigger boat");
    let changed = prints(&call(port, &code, &json!({"action": "records", "peerId": "phone"})).unwrap());
    let differ: Vec<&String> = changed.keys().filter(|k| changed.get(*k) != fin.get(*k)).collect();
    assert_eq!(differ, ["item/lum-n1"]);

    // deleted in Atlas: the note goes, a deleted timer log never comes back
    let log_key = key_of(&log);
    let baseline: Map<String, Value> = changed
        .iter()
        .filter(|(k, _)| **k != "item/atlas-note-1" && **k != log_key)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    call(
        port,
        &code,
        &json!({"action": "apply", "syncId": "x2", "peerId": "phone", "name": "Pixel", "upserts": [],
        "deletes": [{"kind": "item", "uid": "atlas-note-1"}, {"kind": "log", "uid": log["uid"]}],
        "relinks": [], "baseline": baseline}),
    )
    .unwrap();
    let names: Vec<String> =
        memory.notes.lock().unwrap().iter().map(|n| n["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["Ideas", "Shop"]);
    let after = by_key(&call(port, &code, &json!({"action": "records", "peerId": "phone"})).unwrap());
    assert!(!after.contains_key(&log_key) && !after.contains_key("item/atlas-note-1"));

    let statuses = memory.statuses.lock().unwrap().clone();
    assert_eq!(statuses.first().map(String::as_str), Some("Waiting for Atlas…"));
    assert!(statuses.contains(&"Synced with Pixel · 3 changes received".to_owned()), "{statuses:?}");
    host.stop();
    assert!(!host.running());
}

#[test]
fn ten_wrong_codes_stop_hosting() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(Store::open(&dir.path().join("atlas_sync.json"))));
    let memory = Arc::new(Memory {
        notes: Mutex::default(),
        activity: Vec::new(),
        added: Mutex::default(),
        statuses: Mutex::default(),
    });
    let host = Host::start_with_code(store, "test-pc", memory.clone(), 0, "123456".into()).unwrap();
    // one that connects and says nothing, and one that announces half a gigabyte
    let silent = TcpStream::connect(("127.0.0.1", host.port())).unwrap();
    let mut huge = TcpStream::connect(("127.0.0.1", host.port())).unwrap();
    std::io::Write::write_all(&mut huge, b"ATLS\0\x1f\xff\xff\xff").unwrap();
    let start = std::time::Instant::now();
    let (kind, _) = wire::read_frame(&mut huge).unwrap();
    assert_eq!(kind, ERROR);
    assert!(start.elapsed() < Duration::from_secs(20), "the silent one held it up for {:?}", start.elapsed());
    drop(silent);
    for _ in 0..10 {
        assert_eq!(call(host.port(), "654321", &json!({"action": "hello"})).unwrap_err(), "Wrong code");
    }
    let mut waited = 0;
    while host.running() && waited < 500 {
        std::thread::sleep(Duration::from_millis(10));
        waited += 1;
    }
    assert!(!host.running());
    let statuses = memory.statuses.lock().unwrap().clone();
    assert!(statuses.contains(&"Too many wrong codes, hosting stopped".to_owned()));
    assert!(statuses.contains(&"Wrong code, 9 tries left".to_owned()));
    assert!(statuses.contains(&"Wrong code, 1 try left".to_owned()));
    // and the port is free again
    assert!(TcpStream::connect(("127.0.0.1", host.port())).is_err());
}
