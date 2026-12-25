//! System Settings against a pretend Hyprland: Apply with "keep these?" that goes back by itself after 15
//! seconds on a made-up clock, Keep my changes after a config reload, workspace sets put back, every page
//! drawing, and every character the side bar uses. Nothing here touches a real screen.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_hypr::fake::FakeHyprland;
use lum_perf::settings::Desk;
use lum_platform::desktop::DesktopEvent;
use lum_ui::system::settings::SystemModule;
use lum_ui::{Request, Services, Tokens, UiCx, UiModule};
use serde_json::{Value, json};

const MONITORS: &str = r#"[
    {"name": "DP-1", "make": "Dell", "model": "U2720Q", "x": 0, "y": 0, "width": 2560, "height": 1440,
     "refreshRate": 143.97, "scale": 1.0, "transform": 0, "focused": true,
     "availableModes": ["2560x1440@143.97Hz", "2560x1440@59.95Hz", "1920x1080@60.00Hz"]},
    {"name": "HDMI-A-1", "make": "LG", "model": "TV", "x": 2560, "y": 0, "width": 1920, "height": 1080,
     "refreshRate": 60.0, "scale": 1.0, "transform": 0, "availableModes": ["1920x1080@60.00Hz"]}
]"#;

fn fake() -> FakeHyprland {
    let fake = FakeHyprland::start();
    fake.answer(|c| match c {
        "j/monitors all" | "j/monitors" => Some(MONITORS.into()),
        "j/getoption input:sensitivity" => Some(r#"{"float": 0.0}"#.into()),
        "j/getoption decoration:rounding" => Some(r#"{"int": 8}"#.into()),
        "j/getoption general:gaps_in" => Some(r#"{"css": "5 5 5 5"}"#.into()),
        "repl return type(hl.timer)" => Some("function".into()),
        c if c.starts_with("j/getoption") => Some("no such option".into()),
        _ => None,
    });
    fake
}

struct State {
    module: SystemModule,
    settings: Settings,
    services: Services,
    ready: bool,
    page: bool,
    _dir: tempfile::TempDir,
}

fn make(fake: &FakeHyprland, saved: &[(&str, Value)]) -> State {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::custom(dir.path());
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    for (k, v) in saved {
        settings.set(k, v.clone());
    }
    let services = Services::detached(paths.data.clone());
    let mut module = SystemModule::with_desk(&services, Desk::stand_in(fake.hypr()));
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, settings, services, ready: false, page: false, _dir: dir }
}

fn harness(state: State) -> Harness<'static, State> {
    harness_with(state, false)
}

fn harness_with(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([1200.0, 800.0]).with_pixels_per_point(1.0);
    let builder = if render { builder.wgpu() } else { builder };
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
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, Tokens::of(&ctx).p.bg_base);
            if state.page {
                state.module.page(ui, rect, &mut cx);
            }
            state.module.show(&mut cx);
        },
        state,
    )
}

fn wait_for(h: &mut Harness<'_, State>, what: &str, done: impl Fn(&State) -> bool) {
    let started = Instant::now();
    while !done(h.state()) {
        assert!(started.elapsed() < Duration::from_secs(30), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn wait_sent(fake: &FakeHyprland, what: &str, pred: impl Fn(&str) -> bool) -> String {
    let started = Instant::now();
    loop {
        if let Some(c) = fake.sent().into_iter().find(|c| pred(c)) {
            return c;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "Hyprland was never sent {what}: {:?}",
            fake.sent()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A clock the test moves by hand.
fn made_up_clock(module: &mut SystemModule) -> Arc<Mutex<Instant>> {
    let now = Arc::new(Mutex::new(Instant::now()));
    let clock = now.clone();
    module.set_clock(move || *clock.lock().unwrap());
    now
}

fn settings_sent(services: &Services, key: &str) -> Vec<Value> {
    services
        .take()
        .into_iter()
        .filter_map(|r| match r {
            Request::SetSetting { key: k, value } if k == key => Some(value),
            _ => None,
        })
        .collect()
}

#[test]
fn new_display_settings_go_back_by_themselves_after_15_seconds() {
    let fake = fake();
    let mut state = make(&fake, &[]);
    let now = made_up_clock(&mut state.module);
    state.module.open_page("displays");
    let mut h = harness(state);
    wait_for(&mut h, "the monitors", |s| s.module.monitors().is_some_and(|m| m.len() == 2));
    assert_eq!(h.state().module.monitors().unwrap()[0].label, "Dell U2720Q");
    h.state_mut().module.monitors_mut().unwrap()[0].scale = 1.25;
    fake.clear();
    h.state_mut().module.apply_displays();
    wait_for(&mut h, "keep these?", |s| s.module.keep_pending());
    let applied = wait_sent(&fake, "the new monitors", |c| c.contains("scale = \"1.25\""));
    assert!(applied.starts_with("eval hl.monitor"), "{applied}");
    fake.clear();
    // 14 seconds: still waiting for an answer
    *now.lock().unwrap() += Duration::from_secs(14);
    h.step();
    assert!(h.state().module.keep_pending());
    assert!(fake.sent().iter().all(|c| !c.starts_with("eval hl.monitor")));
    // 15: back to how they were, with nobody answering
    *now.lock().unwrap() += Duration::from_secs(1);
    h.step();
    assert!(!h.state().module.keep_pending());
    let back = wait_sent(&fake, "the old monitors", |c| c.starts_with("eval hl.monitor"));
    assert!(back.contains("scale = \"1\"") && !back.contains("1.25"), "{back}");
    // nothing is remembered for Keep my changes
    assert!(settings_sent(&h.state().services, "syscontrol.monitors").is_empty());
}

#[test]
fn kept_display_settings_are_remembered() {
    let fake = fake();
    let mut state = make(&fake, &[]);
    made_up_clock(&mut state.module);
    state.module.open_page("displays");
    let mut h = harness(state);
    wait_for(&mut h, "the monitors", |s| s.module.monitors().is_some());
    h.state_mut().module.monitors_mut().unwrap()[1].transform = 1;
    h.state_mut().module.apply_displays();
    wait_for(&mut h, "keep these?", |s| s.module.keep_pending());
    h.state_mut().module.answer_keep(true);
    let saved = settings_sent(&h.state().services, "syscontrol.monitors");
    let mons = saved.last().and_then(Value::as_array).expect("the monitors were remembered");
    assert_eq!(mons.len(), 2);
    assert_eq!(mons[1]["name"], "HDMI-A-1");
    assert_eq!(mons[1]["transform"], 1);
    assert!(mons[1].get("modes").is_none());
}

#[test]
fn keep_my_changes_puts_them_back_after_a_reload() {
    let fake = fake();
    let saved = json!({"hypr:decoration:rounding": 12, "win:extensions": true});
    let monitors = json!([{"name": "DP-1", "x": 0, "y": 0, "width": 2560, "height": 1440, "refresh": 59.95,
                           "scale": 1.5, "transform": 0, "enabled": true, "primary": false, "vrr": null,
                           "mirror": ""},
                          {"name": "HDMI-A-1", "x": 1707, "y": 0, "width": 1920, "height": 1080, "refresh": 60.0,
                           "scale": 1.0, "transform": 0, "enabled": true, "primary": false, "vrr": null,
                           "mirror": ""}]);
    let mut state = make(&fake, &[("syscontrol.saved", saved), ("syscontrol.monitors", monitors)]);
    // once at start (after 1.5 s)
    wait_sent(&fake, "the rounding at start", |c| c == "eval hl.config({ decoration = { rounding = 12 } })");
    fake.clear();
    state.module.desktop_event(&DesktopEvent::Reloaded);
    wait_sent(&fake, "the rounding after a reload", |c| {
        c == "eval hl.config({ decoration = { rounding = 12 } })"
    });
    let mons = wait_sent(&fake, "the monitors after a reload", |c| c.starts_with("eval hl.monitor"));
    assert!(mons.contains("mode = \"2560x1440@59.95\"") && mons.contains("scale = \"1.5\""), "{mons}");
    assert!(mons.contains("position = \"1707x0\""), "{mons}");
    // only what Hyprland forgets is put back
    assert!(fake.sent().iter().all(|c| !c.contains("extensions")));
}

#[test]
fn keep_my_changes_off_puts_nothing_back() {
    let fake = fake();
    let mut state = make(
        &fake,
        &[("syscontrol.keep", json!(false)), ("syscontrol.saved", json!({"hypr:decoration:rounding": 12}))],
    );
    state.module.desktop_event(&DesktopEvent::Reloaded);
    std::thread::sleep(Duration::from_millis(2000));
    assert!(fake.sent().iter().all(|c| !c.contains("rounding")), "{:?}", fake.sent());
}

#[test]
fn workspace_sets_go_back_in_after_a_reload() {
    let fake = fake();
    let mut state =
        make(&fake, &[("syscontrol.workspaces", json!({"on": true, "per": 3, "sets": 2, "bar": false}))]);
    wait_sent(&fake, "the workspace sets at start", |c| c.starts_with("eval") && c.contains("LUMI.ws"));
    fake.clear();
    state.module.desktop_event(&DesktopEvent::Reloaded);
    wait_sent(&fake, "the workspace sets after a reload", |c| c.starts_with("eval") && c.contains("LUMI.ws"));
}

#[test]
fn every_page_draws() {
    let fake = fake();
    let mut state = make(&fake, &[]);
    state.page = true;
    state.module.open_page("displays");
    let mut h = harness(state);
    wait_for(&mut h, "the options", |s| s.module.options().is_some());
    let opts = h.state().module.options().unwrap();
    let rounding = opts.iter().find(|t| t.key == "hypr:decoration:rounding").expect("rounding");
    assert!(rounding.keep && rounding.group == "desktop");
    for page in ["displays", "screen", "sound", "workspaces", "mouse", "desktop", "power", "about"] {
        h.state_mut().module.open_page(page);
        for _ in 0..4 {
            h.step();
        }
    }
    wait_for(&mut h, "the monitors", |s| s.module.monitors().is_some());
    h.state_mut().module.open_page("displays");
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().module.panel_open());
}

#[test]
fn displays_page_dark() {
    let fake = fake();
    let mut state = make(&fake, &[]);
    state.page = true;
    let mut h = harness_with(state, true);
    wait_for(&mut h, "the monitors", |s| s.module.monitors().is_some());
    // the options' groups join the side bar once read; the picture waits for them
    wait_for(&mut h, "the options", |s| s.module.options().is_some());
    for _ in 0..4 {
        h.step();
    }
    let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
    h.snapshot_options("syssettings_displays_dark", &options);
}

#[test]
fn every_character_the_side_bar_uses_is_in_the_fonts() {
    let ctx = egui::Context::default();
    lum_ui::fonts::install(&ctx);
    Tokens::dark().install(&ctx);
    lum_ui::headless_pass(&ctx, egui::RawInput::default(), |_| {});
    let tokens = Tokens::of(&ctx);
    let mut text: String = "▭☀♪▦ℹ★·×→←↑↓…".into();
    for (_, _, icon) in lum_perf::settings::GROUPS {
        text.push_str(icon);
    }
    let font = tokens.font(13.0, lum_ui::fonts::Weight::Medium, false);
    let missing: String = text.chars().filter(|c| !ctx.fonts_mut(|f| f.has_glyph(&font, *c))).collect();
    assert!(missing.is_empty(), "missing in the fonts: {missing}");
}

/// The owner's mouse: its DPI buttons step through four speeds.
fn g502() -> lum_perf::settings::mouse::Mouse {
    use lum_perf::settings::mouse::{Button, Mapping, Mouse, Profile, Slot};
    let slot = |i: usize, dpi| Slot {
        path: format!("/r{i}"),
        dpi,
        dpi_y: None,
        active: i == 1,
        disabled: false,
        choices: (2..=512).map(|n| n * 50).collect(),
    };
    let button = |index, mapping| Button { path: format!("/b{index}"), index, mapping };
    Mouse {
        path: "/d".into(),
        name: "Logitech G502 HERO".into(),
        model: "usb:046d:c08b:0".into(),
        profiles: vec![Profile {
            path: "/p0".into(),
            index: 0,
            active: true,
            disabled: false,
            rate: 1000,
            rates: vec![125, 250, 500, 1000],
            slots: [800, 1600, 2400, 3200].into_iter().enumerate().map(|(i, dpi)| slot(i, dpi)).collect(),
            buttons: vec![
                button(0, Mapping::Button(1)),
                button(7, Mapping::Special((1 << 30) + 9)),
                button(8, Mapping::Special((1 << 30) + 10)),
            ],
        }],
    }
}

fn mouse_page(found: lum_perf::settings::mouse::Found, render: bool) -> Harness<'static, State> {
    let fake = fake();
    let mut state = make(&fake, &[]);
    state.module.set_mice(found);
    state.module.open_page("mouse");
    let mut h = harness_with(state, render);
    wait_for(&mut h, "the options", |s| s.module.options().is_some());
    for _ in 0..4 {
        h.step();
    }
    h
}

#[test]
fn the_mouse_card_says_what_the_mouse_does_and_how_to_get_ratbagd() {
    use egui_kittest::kittest::Queryable;
    use lum_perf::settings::mouse::{Found, INSTALL};
    let h = mouse_page(Found::Mice(vec![g502()]), false);
    h.get_by_label("Now 1600 DPI, and its buttons switch to other speeds.");
    h.get_by_label("One speed only");
    h.get_by_label("Apply");
    let h = mouse_page(Found::Missing, false);
    h.get_by_label(INSTALL);
    h.get_by_label("Copy the command");
}

#[test]
fn mouse_card_dark() {
    use lum_perf::settings::mouse::Found;
    let mut h = mouse_page(Found::Mice(vec![g502()]), cfg!(target_os = "linux"));
    if cfg!(target_os = "linux") {
        h.snapshot("syssettings_mouse_dark");
    }
}

#[test]
fn searching_goes_over_every_page_and_one_option_can_be_reset() {
    let fake = fake();
    let saved = json!({"hypr:decoration:rounding": 8, "hypr:input:sensitivity": 0.4});
    let mut state = make(&fake, &[("syscontrol.saved", saved)]);
    state.page = true;
    let mut h = harness_with(state, cfg!(target_os = "linux"));
    wait_for(&mut h, "the options", |s| s.module.options().is_some());
    h.get_by_label("Search system settings").focus();
    h.step();
    h.get_by_label("Search system settings").type_text("ro");
    h.step();
    h.get_by_label("Search system settings").type_text("unded");
    h.step();
    h.step();
    h.get_by_label("Reset Rounded corners");
    assert!(h.query_by_label("Pointer speed").is_none());
    if cfg!(target_os = "linux") {
        let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
        h.snapshot_options("syssettings_search_dark", &options);
    }
    h.state().services.take();
    h.get_by_label("Reset Rounded corners").click();
    h.step();
    h.step();
    let left = settings_sent(&h.state().services, "syscontrol.saved");
    assert_eq!(left, [json!({"hypr:input:sensitivity": 0.4})], "only that one is forgotten");
    wait_sent(&fake, "a reload", |c| c.contains("reload"));
}

#[cfg(unix)]
#[test]
fn hyprlands_animations_are_changed_kept_and_given_back() {
    use egui_kittest::kittest::Queryable;
    let fake = FakeHyprland::start();
    fake.answer(|c| {
        c.contains("animations").then(|| {
            json!([
                [{"name": "windows", "overridden": true, "enabled": true, "speed": 4.0, "bezier": "mine", "style": ""},
                    {"name": "workspaces", "overridden": true, "enabled": true, "speed": 6.0, "bezier": "mine",
                        "style": "slidefade 15%"},
                    {"name": "global", "overridden": true, "enabled": true, "speed": 8.0, "bezier": "default",
                        "style": ""}],
                [{"name": "mine", "X0": 0.3, "Y0": 0.1, "X1": 0.2, "Y1": 1.0}],
            ])
            .to_string()
        })
    });
    let mut state = make(&fake, &[]);
    let clock = made_up_clock(&mut state.module);
    state.module.open_page("motion");
    let mut h = harness_with(state, cfg!(target_os = "linux"));
    let started = Instant::now();
    while h.query_by_label("First handle").is_none() {
        assert!(started.elapsed() < Duration::from_secs(30), "the animations never came");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.get_by_label("Going to another workspace").click();
    h.run_steps(3);
    if cfg!(target_os = "linux") {
        h.snapshot("syssettings_animations_dark");
    }
    // pulling a handle: once it rests it goes to Hyprland and into the settings
    let from = h.get_by_label("First handle").rect().center();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.hover_at(from);
    h.event(button(from, true));
    h.step();
    for y in [-10.0, -40.0] {
        h.hover_at(from + egui::vec2(0.0, y));
        h.step();
    }
    h.event(button(from + egui::vec2(0.0, -40.0), false));
    h.step();
    assert!(fake.sent().iter().all(|c| !c.contains("hl.curve")), "not while it moves");
    *clock.lock().unwrap() += Duration::from_secs(1);
    h.step();
    let sent = wait_sent(&fake, "the curve", |c| c.contains("hl.curve"));
    assert!(sent.contains("leaf = \"workspaces\"") && sent.contains("style = \"slidefade 15%\""), "{sent}");
    assert!(!sent.contains("windows"), "the others stay as the config has them: {sent}");
    let saved = settings_sent(&h.state().services, "syscontrol.animations").pop().expect("kept");
    let curve = saved["workspaces"]["curve"].as_array().unwrap();
    assert!(curve[1].as_f64().unwrap() > 0.2 && curve[2] == 0.2, "{saved}");

    // a reload of the config takes them away, and they are put back
    fake.clear();
    h.state_mut().module.desktop_event(&lum_platform::desktop::DesktopEvent::Reloaded);
    wait_sent(&fake, "the curve again", |c| c.contains("hl.curve"));

    fake.clear();
    h.get_by_label("As your config has it").click();
    h.run_steps(2);
    wait_sent(&fake, "a reload", |c| c.trim() == "reload");
    assert_eq!(settings_sent(&h.state().services, "syscontrol.animations"), [json!({})]);
}
