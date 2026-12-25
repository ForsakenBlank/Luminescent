//! The Wallpapers page, its hotkeys and the slideshow.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::paths::Paths;
use lum_core::settings::Settings;
use lum_ui::wallpapers::WallpapersModule;
use lum_ui::{Request, Services, Tokens, UiCx, UiModule};
use serde_json::json;

struct State {
    module: WallpapersModule,
    services: Services,
    settings: Settings,
    set: Vec<(String, Option<String>)>,
    other: Vec<Request>,
    page: bool,
    ready: bool,
}

fn picture(path: &Path, from: [u8; 3], to: [u8; 3]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let image = image::RgbImage::from_fn(640, 360, |x, y| {
        let t = (x + y) as f32 / 1000.0;
        image::Rgb([0, 1, 2].map(|i| (f32::from(from[i]) * (1.0 - t) + f32::from(to[i]) * t) as u8))
    });
    image.save(path).unwrap();
}

fn state(dir: &Path, more: &[(&str, serde_json::Value)]) -> State {
    let walls = dir.join("walls");
    picture(&walls.join("Autumn.png"), [240, 130, 30], [120, 50, 10]);
    picture(&walls.join("Deep sea.png"), [20, 80, 190], [5, 20, 80]);
    picture(&walls.join("Nature/Forest.jpg"), [40, 150, 70], [10, 60, 30]);
    picture(&walls.join("Nature/Loop.gif"), [150, 90, 220], [70, 30, 120]);
    std::fs::write(walls.join("Torn.png"), "not a picture").unwrap();
    let paths = Paths::custom(dir.join("lum"));
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    settings.set("wallpapers.folders", json!(walls.to_string_lossy()));
    for (key, value) in more {
        settings.set(key, value.clone());
    }
    let services = Services::detached(paths.data.clone());
    let mut module = WallpapersModule::new(&services);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, services, settings, set: Vec::new(), other: Vec::new(), page: true, ready: false }
}

fn harness(state: State) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([820.0, 470.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, s: &mut State| {
            if !s.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                s.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &s.settings);
            s.module.show(&mut cx);
            if s.page {
                let rect = ui.max_rect();
                s.module.page(ui, rect, &mut cx);
            }
            for request in s.services.take() {
                match request {
                    Request::Wallpaper { path, monitor } => {
                        let name = Path::new(&path).file_name().unwrap().to_string_lossy().into_owned();
                        s.set.push((name, monitor));
                    }
                    Request::WallpaperMonitors(reply) => reply.send(false),
                    other => s.other.push(other),
                }
            }
        },
        state,
    )
}

/// Runs passes until `done`, since the folder and the pictures are read on threads.
fn until(h: &mut Harness<'_, State>, what: &str, done: impl Fn(&Harness<'_, State>) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
}

fn tile<'a>(h: &'a Harness<'_, State>, name: &'a str) -> Option<egui_kittest::Node<'a>> {
    h.query_by_role_and_label(egui::Role::Button, name)
}

#[test]
fn the_page_shows_finds_sets_and_stars_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(state(dir.path(), &[]));
    until(&mut h, "found", |h| h.state().module.found() == 5);
    until(&mut h, "drawn", |h| h.state().module.pictures() == (4, 1));
    h.run_steps(3);

    tile(&h, "Deep sea").unwrap().click();
    until(&mut h, "set", |h| h.state().set.len() == 1);
    assert_eq!(h.state().set[0], ("Deep sea.png".to_owned(), None));
    h.run_steps(2);
    assert!(tile(&h, "Deep sea, on the desktop now").is_some());
    tile(&h, "Forest").unwrap().hover();
    h.run_steps(3);
    h.get_by_label("Favourite: Forest").click();
    h.run_steps(3);
    if cfg!(target_os = "linux") {
        h.snapshot("wallpapers_page_dark");
    }

    h.get_by_label("Orange").click();
    h.run_steps(3);
    assert!(tile(&h, "Autumn").is_some());
    assert!(tile(&h, "Forest").is_none());
    h.get_by_label("Orange").click();
    h.get_by_label("★  Favourites").click();
    h.run_steps(3);
    assert!(tile(&h, "Forest").is_some());
    assert!(tile(&h, "Autumn").is_none());

    // the star and what is on the desktop are still there next time
    let State { mut module, mut settings, .. } = state(dir.path(), &[]);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    h.state_mut().module.stop(&mut cx);
    module.stop(&mut cx);
    module.start(&mut cx).unwrap();
    let saved = std::fs::read_to_string(dir.path().join("lum/data/wallpapers.json")).unwrap();
    assert!(saved.contains("Forest.jpg") && saved.contains("Deep sea.png"), "{saved}");
}

#[test]
fn hotkeys_go_on_past_a_file_that_is_gone_and_back_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state(dir.path(), &[]);
    state.page = false;
    let mut h = harness(state);
    // nothing was read yet: the first press waits for the folder
    h.state_mut().module.bind_pressed("next");
    until(&mut h, "the first", |h| h.state().set.len() == 1);
    std::fs::remove_file(dir.path().join("walls/Deep sea.png")).unwrap();
    h.state_mut().module.bind_pressed("next");
    until(&mut h, "past the one that is gone", |h| h.state().set.len() == 2);
    h.state_mut().module.bind_pressed("previous");
    until(&mut h, "back", |h| h.state().set.len() == 3);
    let names: Vec<&str> = h.state().set.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Autumn.png", "Forest.jpg", "Autumn.png"]);
    assert!(h.state().other.is_empty(), "no warnings: {:?}", h.state().other);
}
