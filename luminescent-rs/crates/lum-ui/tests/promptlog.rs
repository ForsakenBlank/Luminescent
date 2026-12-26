//! The Prompt Log panel on a temporary home: repeats hidden, the search, deleting every copy of a command,
//! pins, and Save to Dashboard asking which box and what name.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::history::Places;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::promptlog::{DELETE, PIN, PromptLogModule, TO_DASHBOARD};
use lum_ui::{Request, Services, Tokens, UiCx, UiModule};
use serde_json::json;

struct State {
    module: PromptLogModule,
    services: Services,
    settings: Settings,
    requests: Vec<Request>,
    ready: bool,
}

const HISTORY: &str = "#1700000000\nls -la\necho hi\nls -la\ngit status\n";

fn make(dir: &Path) -> State {
    make_with(dir, &[])
}

fn make_with(dir: &Path, set: &[(&str, serde_json::Value)]) -> State {
    let paths = Paths::custom(dir.join("lum"));
    paths.create_dirs().unwrap();
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join(".bash_history"), HISTORY).unwrap();
    let mut settings = Settings::load(&paths);
    for (key, value) in set {
        settings.set(key, value.clone());
    }
    let services = Services::detached(paths.data.clone());
    let places = Places { home, command_log: paths.data.join("command_log.txt"), ..Places::default() };
    let mut module = PromptLogModule::with_places(&services, places);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, services, settings, requests: Vec::new(), ready: false }
}

/// What the app does: two boxes on the board, and every other request kept for the test to look at.
fn answer(state: &mut State) {
    for request in state.services.take() {
        if let Request::DashboardBoxes(reply) = &request {
            reply.send(vec![("b1".into(), "Apps".into()), ("b2".into(), "Work".into())]);
        } else {
            state.requests.push(request);
        }
    }
}

fn harness(state: State) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([900.0, 700.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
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

/// Steps until the file has been read (or written and read again).
fn settle(h: &mut Harness<'_, State>) {
    let start = Instant::now();
    h.step();
    while h.state().module.busy() {
        assert!(start.elapsed() < Duration::from_secs(10), "the history never loaded");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.step();
    h.step();
}

#[test]
fn browse_delete_pin_and_save_to_dashboard() {
    let dir = tempfile::tempdir().unwrap();
    let history = dir.path().join("home").join(".bash_history");
    let mut h = harness(make(dir.path()));
    h.state_mut().module.bind_pressed("open");
    settle(&mut h);
    assert!(h.state().module.is_open());
    assert_eq!(h.state().module.path(), history);
    // newest first, the older "ls -la" hidden as a repeat
    assert_eq!(h.state().module.rows(), ["git status", "ls -la", "echo hi"]);
    assert_eq!(h.state().module.count(), "3 shown · 4 in .bash_history");

    h.get_by_role(egui::Role::TextInput).type_text("LS");
    h.step();
    h.step();
    assert_eq!(h.state().module.rows(), ["ls -la"]);

    // with repeats hidden, deleting a command deletes every copy of it (and its time line)
    h.get_by_label("ls -la").click();
    h.step();
    assert_eq!(h.state().module.selected(), ["ls -la"]);
    h.get_by_label(DELETE).click();
    for _ in 0..4 {
        h.step();
    }
    assert!(h.query_by_label_contains("Delete 2 entries from .bash_history?").is_some());
    h.get_by_label("Delete").click();
    settle(&mut h);
    assert_eq!(fs::read_to_string(&history).unwrap(), "echo hi\ngit status\n");
    let files: Vec<_> = fs::read_dir(dir.path().join("home")).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "the history was rewritten in place, no temporary file left");

    h.get_by_role(egui::Role::TextInput).focus();
    h.step();
    h.key_press(egui::Key::Backspace);
    h.key_press(egui::Key::Backspace);
    h.step();
    h.step();
    assert_eq!(h.state().module.rows(), ["git status", "echo hi"]);

    h.get_by_label("git status").click();
    h.step();
    h.get_by_label(PIN).click();
    h.step();
    h.step();
    assert_eq!(h.state().module.rows(), ["📌  git status", "echo hi"]);
    let start = Instant::now();
    let pins = dir.path().join("lum").join("data").join("promptlog.json");
    while !pins.exists() {
        assert!(start.elapsed() < Duration::from_secs(10), "the pins were never saved");
        std::thread::sleep(Duration::from_millis(5));
    }

    h.get_by_label("echo hi").click();
    h.step();
    h.get_by_label(TO_DASHBOARD).click();
    for _ in 0..4 {
        h.step();
    }
    assert!(h.query_by_label("Which box?").is_some());
    h.get_by_label("OK").click();
    for _ in 0..3 {
        h.step();
    }
    assert!(h.query_all_by_label("Name:").next().is_some());
    h.get_by_label("OK").click();
    for _ in 0..3 {
        h.step();
    }
    let requests = &h.state().requests;
    let item = json!({"kind": "item", "name": "echo hi", "path": "echo hi", "terminal": true});
    assert!(
        requests.iter().any(|r| matches!(r, Request::DashboardAdd { tab, item: added }
            if tab.as_deref() == Some("b1") && serde_json::Value::Object(added.clone()) == item)),
        "{requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::Notify { text, .. } if text == "Added “echo hi” to Apps."))
    );

    // a pinned row stands for its hidden copies in the file
    h.get_by_label("📌  git status").click();
    h.step();
    h.get_by_label(DELETE).click();
    for _ in 0..4 {
        h.step();
    }
    h.get_by_label("Delete and unpin").click();
    settle(&mut h);
    assert_eq!(h.state().module.rows(), ["echo hi"]);
    assert_eq!(fs::read_to_string(&history).unwrap(), "echo hi\n");
    assert!(!fs::read_to_string(&pins).unwrap().contains("git"));

    h.state_mut().module.bind_pressed("open");
    h.step();
    h.step();
    assert!(!h.state().module.is_open());
}

fn press(h: &mut Harness<'_, State>, modifiers: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    for _ in 0..3 {
        h.step();
    }
}

#[test]
fn find_and_copy_a_command_without_the_mouse() {
    use egui::{Key, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()));
    h.state_mut().module.bind_pressed("open");
    settle(&mut h);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.state().module.count().contains("shown"), "nothing is chosen yet");
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(h.state().module.selected(), ["git status"]);
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(h.state().module.selected(), ["ls -la", "echo hi"]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().module.count(), "Copied 2 commands.");
    if cfg!(target_os = "linux") {
        let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("promptlog_dark", &options);
    }

    // typing goes on in the search box, and what it finds is ready
    h.event(egui::Event::Text("LS".into()));
    h.step();
    h.step();
    assert_eq!(h.state().module.selected(), ["ls -la"]);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().module.count(), "Copied.");

    // pinned and unpinned, it stays chosen
    press(&mut h, Modifiers::COMMAND, Key::P);
    assert_eq!(h.state().module.rows(), ["📌  ls -la"]);
    assert_eq!(h.state().module.selected(), ["ls -la"]);
    press(&mut h, Modifiers::COMMAND, Key::P);
    assert_eq!(h.state().module.rows(), ["ls -la"]);

    // Ctrl+Enter asks before it runs, Esc goes back to the list and the keys
    press(&mut h, Modifiers::COMMAND, Key::Enter);
    assert!(h.query_by_label_contains("Run this in a terminal?").is_some());
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().module.is_open());

    // Del in the middle of the search is the box's own
    press(&mut h, Modifiers::NONE, Key::Home);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert!(h.query_by_label_contains("Delete ").is_none_or(|n| n.rect().height() < 60.0));
    assert_eq!(h.state().module.rows(), ["git status", "ls -la"], "only the S is left");
    press(&mut h, Modifiers::NONE, Key::End);
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert!(h.query_by_label_contains("Delete 2 entries from .bash_history?").is_some());
    h.get_by_label("Delete").click();
    settle(&mut h);
    let history = dir.path().join("home").join(".bash_history");
    assert_eq!(fs::read_to_string(history).unwrap(), "echo hi\ngit status\n");
}

#[test]
fn enter_can_copy_and_close_or_run() {
    use egui::{Key, Modifiers};
    for (choice, open) in [("copy_close", false), ("run", true)] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(make_with(dir.path(), &[("promptlog.enter_action", json!(choice))]));
        h.state_mut().module.bind_pressed("open");
        settle(&mut h);
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(h.state().module.is_open(), open, "{choice}");
        assert_eq!(h.query_by_label_contains("Run this in a terminal?").is_some(), open);
    }
}
