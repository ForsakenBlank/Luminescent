//! The media player with a pretend player: its looks, and what its buttons, bar and wheel ask for.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_audio::media::{Able, Backend, Control, Cover, Player, Repeat};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::audio::media::MediaModule;
use lum_ui::{Services, Tokens, UiCx, UiModule};
use serde_json::json;

struct Pretend(Arc<Mutex<Vec<Control>>>);

impl Backend for Pretend {
    fn query(&mut self) -> Result<Vec<Player>, String> {
        let side = 64u32;
        let rgba = (0..side * side).flat_map(|i| {
            let (x, y) = (i % side, i / side);
            if (x + y) % 32 < 16 { [220, 90, 40, 255] } else { [60, 30, 70, 255] }
        });
        Ok(vec![Player {
            id: "org.mpris.MediaPlayer2.spotify".into(),
            name: "spotify".into(),
            // paused, so that the pictures do not depend on the clock
            status: "Paused".into(),
            title: "A Song with a Rather Long Name".into(),
            artist: "Someone".into(),
            album: "An Album".into(),
            position: 65_000_000,
            length: 200_000_000,
            cover: Some(Cover { key: "c".into(), side, rgba: Arc::new(rgba.collect()) }),
            able: Able { seek: true, raise: true, previous: false, ..Able::default() },
            volume: Some(40),
            shuffle: Some(true),
            repeat: Some(Repeat::Track),
        }])
    }

    fn control(&mut self, _id: &str, what: Control) {
        self.0.lock().unwrap().push(what);
    }
}

struct State {
    module: MediaModule,
    settings: Settings,
    page: bool,
    ready: bool,
}

fn harness(
    dir: &tempfile::TempDir,
    style: &str,
    page: bool,
    size: [f32; 2],
) -> (Harness<'static, State>, Arc<Mutex<Vec<Control>>>) {
    let paths = Paths::custom(dir.path());
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    settings.set("media.style", json!(style));
    settings.set("media.accent_from_art", json!(style != "compact"));
    let told = Arc::new(Mutex::new(Vec::new()));
    let services = Services::detached(paths.data.clone());
    let mut module = MediaModule::new(&services, false).with_backend(Box::new(Pretend(told.clone())));
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, Tokens::of(&ctx).p.bg_base);
            let mut cx = UiCx::new(&ctx, &state.settings);
            if state.page {
                state.module.page(ui, rect, &mut cx);
            } else {
                state.module.widget(ui, rect, "media", &mut cx);
            }
        },
        State { module, settings, page, ready: false },
    );
    // the player is asked on a thread
    for _ in 0..100 {
        h.step();
        if h.query_by_label_contains("A Song").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.step();
    (h, told)
}

fn wait_for(told: &Mutex<Vec<Control>>, n: usize) -> Vec<Control> {
    for _ in 0..200 {
        if told.lock().unwrap().len() >= n {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    told.lock().unwrap().clone()
}

fn photograph(h: &mut Harness<'_, State>, name: &str) {
    if cfg!(target_os = "linux") {
        h.snapshot_options(name, &SnapshotOptions::new().threshold(1.5).max_failed_pixels(200));
    }
}

fn look(style: &str, page: bool, size: [f32; 2], name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = harness(&dir, style, page, size);
    photograph(&mut h, name);
}

#[test]
fn a_small_cover_beside_the_words() {
    look("compact", false, [380.0, 170.0], "media_compact_dark");
}

#[test]
fn a_large_cover_above_the_words() {
    look("large", false, [320.0, 440.0], "media_large_dark");
}

#[test]
fn the_cover_behind_everything() {
    look("behind", false, [420.0, 170.0], "media_behind_dark");
}

#[test]
fn the_page_of_the_overlay() {
    look("compact", true, [900.0, 640.0], "media_page_dark");
}

#[test]
fn a_click_on_the_bar_goes_there_and_the_wheel_changes_the_volume() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, told) = harness(&dir, "compact", false, [380.0, 170.0]);
    let bar = h.get_by_label("Place in the track").rect();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.hover_at(bar.center());
    h.step();
    h.event(button(bar.center(), true));
    h.step();
    h.event(button(bar.center(), false));
    h.step();
    let first = wait_for(&told, 1);
    let Control::Seek(to) = first[0] else { panic!("{first:?}") };
    assert!((99_000_000..=101_000_000).contains(&to), "{to}");
    h.get_by_label("Repeats this track").click();
    h.step();
    h.step();
    assert_eq!(wait_for(&told, 2)[1], Control::Repeat(Repeat::Off));
    h.get_by_label("Previous").click();
    h.step();
    h.get_by_label("Shuffle is on").click();
    h.step();
    h.step();
    assert_eq!(wait_for(&told, 3)[2], Control::Shuffle(false), "there is no track before this one");
    h.hover_at(bar.center());
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    for _ in 0..20 {
        h.step();
    }
    let last = *wait_for(&told, 4).last().unwrap();
    assert!(matches!(last, Control::Volume(v) if v > 40), "{last:?}");
}
