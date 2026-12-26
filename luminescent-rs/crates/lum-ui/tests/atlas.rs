//! The Atlas Sync panel: Let Atlas connect shows the address and code, a phone that connects is told about in
//! the status line, a sync asks the app for the notes and hands it the changes, and Stop stops listening.
//! The host listens on a free port here, never Atlas's own.

#![allow(clippy::unwrap_used)]

use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_atlas::wire::{self, ERROR, SEALED};
use lum_atlas::{Snapshot, records};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::atlas::{AtlasModule, CONNECT, STOP};
use lum_ui::module::AtlasJob;
use lum_ui::{Request, Services, Tokens, UiCx, UiModule};
use serde_json::{Value, json};

struct State {
    module: AtlasModule,
    services: Services,
    settings: Settings,
    notes: Vec<Value>,
    requests: Vec<Request>,
    ready: bool,
}

fn make(dir: &Path) -> State {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    let services = Services::detached(paths.data.clone());
    let mut module = AtlasModule::on_port(&services, 0);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    let notes =
        vec![json!({"id": "n1", "name": "Ideas", "type": "note", "content": "build a boat", "items": [],
                            "colour": "", "pinned": false, "tags": []})];
    State { module, services, settings, notes, requests: Vec::new(), ready: false }
}

/// What the app does with Atlas's requests, done by the test with a list of notes.
fn answer(state: &mut State) {
    for request in state.services.take() {
        if let Request::Atlas(call) = &request {
            match call.take() {
                Some(AtlasJob::Read(tx)) => {
                    let _ =
                        tx.send(Snapshot { notes: state.notes.clone(), activity: Vec::new(), theme: None });
                }
                Some(AtlasJob::Write(change, tx)) => {
                    change(&mut state.notes);
                    let _ = tx.send(());
                }
                None => {}
            }
        } else {
            state.requests.push(request);
        }
    }
}

fn harness(state: State) -> Harness<'static, State> {
    Harness::builder().with_size([800.0, 700.0]).with_pixels_per_point(1.0).build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
            answer(state);
        },
        state,
    )
}

fn call(port: u16, code: &str, request: &Value) -> Result<Value, String> {
    let key = wire::derive_key(code);
    let mut conn = TcpStream::connect(("127.0.0.1", port)).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    wire::write_frame(&mut conn, SEALED, &wire::seal(&key, request.to_string().as_bytes())).unwrap();
    let (kind, body) = wire::read_frame(&mut conn).unwrap();
    if kind == ERROR {
        return Err(String::from_utf8(body).unwrap());
    }
    Ok(serde_json::from_slice(&wire::unseal(&key, &body).unwrap()).unwrap())
}

/// The host waits on the UI thread for the notes, so the harness keeps stepping while the phone asks.
fn call_stepping(h: &mut Harness<'_, State>, port: u16, code: &str, request: Value) -> Result<Value, String> {
    let code = code.to_owned();
    let phone = std::thread::spawn(move || call(port, &code, &request));
    let start = Instant::now();
    while !phone.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(60), "the host never answered");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.step();
    phone.join().unwrap()
}

#[test]
fn a_phone_connects_syncs_and_hosting_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()));
    h.state_mut().module.bind_pressed("open");
    h.step();
    h.step();
    assert!(h.state().module.is_open());
    assert!(h.query_by_label("Not synced yet").is_some());

    h.get_by_label(CONNECT).click();
    h.step();
    h.step();
    let code = h.state().module.code().unwrap().to_owned();
    let port = h.state().module.port().unwrap();
    assert!(
        h.query_by_label(&format!("{} {}", &code[..3], &code[3..])).is_some(),
        "the code shows as 123 456"
    );
    assert!(h.query_by_label("ADDRESS").is_some());
    assert_eq!(h.state().module.status(), "Waiting for Atlas…");

    let wrong = if code == "000000" { "111111" } else { "000000" };
    call_stepping(&mut h, port, wrong, json!({"action": "hello"})).unwrap_err();
    assert_eq!(h.state().module.status(), "Wrong code, 9 tries left");
    assert_eq!(h.state().module.chips().len(), 1);
    let error = call_stepping(&mut h, port, &code, json!({"action": "dance"})).unwrap_err();
    assert_eq!(h.state().module.status(), format!("The sync did not work: {error}"));

    let hello = call_stepping(&mut h, port, &code, json!({"action": "hello", "name": "Pixel"})).unwrap();
    assert_eq!(hello["app"], "luminescent");
    assert_eq!(h.state().module.status(), "Pixel connected");

    let got =
        call_stepping(&mut h, port, &code, json!({"action": "records", "peerId": "phone", "name": "Pixel"}))
            .unwrap();
    let record = got["records"][0].clone();
    assert_eq!(record["fields"]["note"]["text"], "build a boat");
    let mut edit = record.clone();
    edit["fields"]["note"]["text"] = json!("build a bigger boat");
    let baseline = json!({"item/lum-n1": records::fingerprint(&edit)});
    let ok = call_stepping(&mut h, port, &code, json!({"action": "apply", "syncId": "s1", "peerId": "phone",
        "name": "Pixel", "kind": "Phone", "upserts": [edit], "deletes": [], "relinks": [], "baseline": baseline}))
    .unwrap();
    assert_eq!(ok, json!({"ok": true}));
    assert_eq!(h.state().notes[0]["content"], "build a bigger boat");
    assert_eq!(h.state().module.status(), "Synced with Pixel · 1 change received");
    assert!(
        h.state()
            .requests
            .iter()
            .any(|r| matches!(r, Request::Notify { text, .. } if text.starts_with("Synced"))),
        "a sync that brought something is told"
    );
    h.step();
    assert!(h.query_by_label_contains("Last synced with Pixel on ").is_some());
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("data/atlas_sync.json")).unwrap())
            .unwrap();
    assert_eq!(saved["peers"]["phone"]["name"], "Pixel");

    h.get_by_label(STOP).click();
    h.step();
    h.step();
    assert!(!h.state().module.hosting());
    assert!(h.query_by_label(CONNECT).is_some());
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "the port is still open after Stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}
