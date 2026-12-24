//! Ghost Vault from the hotkey to the window and back: create a vault, add a dropped file, search, lock, a wrong
//! password, unlock. The module runs with `live` off, so its vault is a stand-in folder in the test's temp data
//! folder. Pictures are compared on Linux only, like `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::vault::VaultModule;
use lum_ui::{Services, Tokens, UiCx, UiModule};

struct State {
    module: VaultModule,
    settings: Settings,
    ready: bool,
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn make(dir: &Path) -> State {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    // the real folders are never touched with live off; these make sure of it if that ever changed
    settings.set("vault.storage_path", serde_json::json!(dir.join("never").to_string_lossy()));
    settings.set("vault.thumbnails", serde_json::json!(false));
    let services = Services::detached(paths.data.clone());
    let mut module = VaultModule::new(&services, false);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, settings, ready: false }
}

fn harness(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder()
        .with_size([1000.0, 720.0])
        .with_pixels_per_point(1.0)
        // every event is a pass of its own, and two clicks have to be a double click
        .with_step_dt(1.0 / 60.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            ui.painter().rect_filled(ui.max_rect(), 0.0, Tokens::of(&ctx).p.bg_base);
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
        },
        state,
    )
}

/// Steps until `label` shows: the vault thread answers in its own time.
fn wait_for(h: &mut Harness<'_, State>, label: &str) {
    let start = Instant::now();
    while h.query_by_label(label).is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "{label:?} never showed");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn type_into(h: &mut Harness<'_, State>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.step();
    h.get_by_label(label).type_text(text);
    h.step();
}

fn click(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.step();
}

fn create_with_a_file(dir: &Path, h: &mut Harness<'_, State>) {
    h.state_mut().module.bind_pressed("open");
    wait_for(h, "Confirm");
    type_into(h, "Password", "pw");
    type_into(h, "Confirm", "pw");
    click(h, "OK");
    // the decoy is optional: OK with nothing typed skips it
    wait_for(
        h,
        "Optional: a second password that opens a separate, innocent-looking vault.\nLeave empty to skip.",
    );
    click(h, "OK");
    wait_for(h, "I have saved it");
    assert!(!dir.join("data/smoke-vault-out/vault_recovery.key").exists(), "the key is only shown");
    click(h, "I have saved it");
    wait_for(h, "Empty. Drop files below to encrypt them.");
    assert!(h.state().module.window_open());

    let file = dir.join("notes.txt");
    std::fs::write(&file, "secret").unwrap();
    h.input_mut().dropped_files.push(Arc::new(Dropped(file.clone())));
    h.step();
    wait_for(h, "Copy");
    click(h, "Copy");
    wait_for(h, "notes.txt");
    assert!(file.exists(), "copying leaves the original alone");
}

#[test]
fn create_add_lock_and_unlock() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), false);
    create_with_a_file(dir.path(), &mut h);
    assert!(!dir.path().join("never").exists(), "the configured folder is never used with live off");

    type_into(&mut h, "Search the vault", "NOTE");
    h.step();
    assert!(h.query_by_label("notes.txt").is_some(), "found by a part of its name, any case");
    assert!(
        h.query_by_label("Drop files or folders here, or click to browse").is_none(),
        "no drop zone in results"
    );
    type_into(&mut h, "Search the vault", "zzz");
    wait_for(&mut h, "Nothing in the vault is called anything like \"NOTEzzz\".");

    // Esc empties the search first, and the next one locks and closes
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert!(h.state().module.is_open(), "still open");
    wait_for(&mut h, "notes.txt");
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert!(!h.state().module.is_open());

    h.state_mut().module.bind_pressed("open");
    wait_for(&mut h, "Forgot password? Use recovery key");
    type_into(&mut h, "Password", "wrong");
    click(&mut h, "OK");
    wait_for(&mut h, "Incorrect password.");
    click(&mut h, "OK");
    wait_for(&mut h, "Forgot password? Use recovery key");
    type_into(&mut h, "Password", "pw");
    click(&mut h, "OK");
    wait_for(&mut h, "notes.txt");
    assert!(h.state().module.window_open());
    let mut state = h.into_state();
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut state.settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    state.module.stop(&mut cx);
}

fn double_click(h: &mut Harness<'_, State>, label: &str) {
    for _ in 0..2 {
        h.get_by_label(label).click();
        h.step();
    }
}

#[test]
fn a_double_click_opens_a_folder_and_a_search_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), false);
    create_with_a_file(dir.path(), &mut h);
    let folder = dir.path().join("a folder");
    std::fs::create_dir_all(folder.join("inside")).unwrap();
    std::fs::write(folder.join("inside/deep.xyz"), "deep").unwrap();
    h.input_mut().dropped_files.push(Arc::new(Dropped(folder)));
    h.step();
    wait_for(&mut h, "Copy");
    click(&mut h, "Copy");
    wait_for(&mut h, "a folder");

    // both clicks at the same place: what comes up there is ".."
    let at = h.get_by_label("a folder").rect().center();
    for _ in 0..2 {
        h.hover_at(at);
        for pressed in [true, false] {
            let modifiers = egui::Modifiers::NONE;
            let button = egui::PointerButton::Primary;
            h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
        }
        h.step();
    }
    h.step();
    assert!(h.query_by_label("inside").is_some(), "still in the folder");

    type_into(&mut h, "Search the vault", "ins");
    h.step();
    click(&mut h, "inside");
    assert!(h.query_by_label("deep.xyz").is_none(), "one click only selects a result");
    // long enough that the next clicks are a double click of their own
    h.run_steps(60);
    double_click(&mut h, "inside");
    wait_for(&mut h, "deep.xyz");
}

#[test]
fn vault_window_dark() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), true);
    create_with_a_file(dir.path(), &mut h);
    h.step();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("vault_window_dark", &options);
    }
}

#[test]
fn going_to_sleep_locks_the_vault_and_a_lock_screen_only_when_asked() {
    use lum_platform::desktop::DesktopEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), false);
    create_with_a_file(dir.path(), &mut h);
    h.state_mut().module.desktop_event(&DesktopEvent::Sleeping);
    h.step();
    h.step();
    assert!(!h.state().module.is_open());

    let mut state = h.into_state();
    // the next harness has a context of its own, without fonts
    state.ready = false;
    state.settings.set("vault.lock_on_screen_lock", serde_json::json!(false));
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut state.settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    state.module.apply_settings(&mut cx).unwrap();
    let mut h = harness(state, false);
    h.state_mut().module.bind_pressed("open");
    wait_for(&mut h, "Forgot password? Use recovery key");
    h.state_mut().module.desktop_event(&DesktopEvent::Locked);
    h.step();
    assert!(h.state().module.is_open(), "switched off");
}
