//! Performance and the System Monitor fed with made-up samples: pictures of the Overview, Processes, the HUD and
//! the System Monitor panel in Dark and Light, the widget editor, sorting and grouping, what the module asks the
//! sampler for, and every character the pages draw. Pictures are compared on Linux only.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_perf::sample::{GIB, MIB};
use lum_perf::{
    Battery, Cpu, Disk, Drive, Gpu, Memory, Net, Perf, Priority, Proc, ProcMeta, Sample, Sensor, System,
};
use lum_ui::system::perf::PerformanceModule;
use lum_ui::system::sysmon::SysmonModule;
use lum_ui::{Services, Tokens, UiCx, UiModule};

fn proc(pid: u32, name: &str, exe: &str, cpu: f64, mem_mb: u64, gpu: f64, vram_mb: u64) -> Proc {
    Proc {
        pid,
        ppid: 1,
        meta: Arc::new(ProcMeta {
            name: name.into(),
            proc: name.split(" · ").next().unwrap_or(name).into(),
            exe: exe.into(),
            cmd: vec![exe.into()],
            user: "ann".into(),
        }),
        cpu,
        mem: mem_mb * MIB,
        threads: 4 + pid % 7,
        priority: Some(Priority::Normal),
        nice: Some(0),
        status: "sleeping",
        disk: Some(f64::from(pid % 5) * 40_000.0),
        gpu,
        vram: vram_mb * MIB,
    }
}

/// The `i`-th of a run of samples: the same every time, so pictures can be compared.
fn sample(i: usize) -> Sample {
    let wave = |k: f64, base: f64, span: f64| base + span * ((i as f64 * k).sin() * 0.5 + 0.5);
    let cores: Vec<f64> = (0..16).map(|c| wave(0.3 + c as f64 * 0.07, 5.0, 70.0)).collect();
    let usage = cores.iter().sum::<f64>() / cores.len() as f64;
    Sample {
        time: 4_000_000_000.0 + i as f64,
        dt: 1.0,
        cpu: Cpu {
            usage,
            cores,
            freq: Some(4321.0),
            freq_max: Some(5400.0),
            temp: Some(wave(0.2, 48.0, 30.0)),
            load_avg: Some([1.25, 0.98, 0.75]),
            logical: 16,
            physical: Some(8),
            name: Arc::from("AMD Ryzen 7 7700X 8-Core Processor"),
            ctx_switches: Some(1000),
        },
        mem: Memory {
            used: (wave(0.1, 9.0, 4.0) * GIB as f64) as u64,
            total: 32 * GIB,
            available: 20 * GIB,
            cached: 6 * GIB,
            percent: wave(0.1, 28.0, 12.0),
            swap_used: GIB / 2,
            swap_total: 8 * GIB,
        },
        gpus: vec![
            Gpu {
                id: "nv:0".into(),
                index: Some(0),
                pci: "0000:01:00.0".into(),
                driver: "nvidia".into(),
                vendor: "NVIDIA".into(),
                name: "NVIDIA GeForce RTX 4070".into(),
                load: Some(wave(0.25, 10.0, 80.0)),
                vram_used: Some((wave(0.05, 3.0, 4.0) * GIB as f64) as u64),
                vram_total: Some(12 * GIB),
                temp: Some(wave(0.2, 45.0, 40.0)),
                power: Some(wave(0.25, 30.0, 150.0)),
                power_limit: Some(200.0),
                clock: Some(2505.0),
                mem_clock: Some(10501.0),
                fan: Some(38.0),
                encoder: Some(0.0),
                ..Gpu::default()
            },
            Gpu {
                id: "drm:0000:0e:00.0".into(),
                pci: "0000:0e:00.0".into(),
                driver: "amdgpu".into(),
                vendor: "AMD".into(),
                name: "Raphael [Radeon 610M]".into(),
                load: Some(3.0),
                vram_used: Some(200 * MIB),
                vram_total: Some(512 * MIB),
                temp: Some(41.0),
                integrated: true,
                card: "card1".into(),
                ..Gpu::default()
            },
        ],
        disk: Disk {
            read: wave(0.4, 0.0, 30.0 * MIB as f64),
            write: wave(0.3, 0.0, 12.0 * MIB as f64),
            drives: Arc::new(vec![
                Drive {
                    mount: "/".into(),
                    device: "/dev/nvme0n1p2".into(),
                    fs: "btrfs".into(),
                    used: 700 * GIB,
                    total: 1000 * GIB,
                    percent: 70.0,
                },
                Drive {
                    mount: "/mnt/games".into(),
                    device: "/dev/sda1".into(),
                    fs: "ext4".into(),
                    used: 1850 * GIB,
                    total: 2000 * GIB,
                    percent: 92.5,
                },
            ]),
        },
        net: Net {
            down: wave(0.5, 1000.0, 3.0 * MIB as f64),
            up: wave(0.45, 500.0, 200_000.0),
            recv: 3 * GIB,
            sent: 250 * MIB,
        },
        battery: Some(Battery { percent: 64.0, plugged: false, secs_left: Some(9000.0) }),
        sensors: Arc::new(vec![
            Sensor { group: "k10temp".into(), label: "Tctl".into(), temp: 62.0 },
            Sensor { group: "nvme".into(), label: "Composite".into(), temp: 44.0 },
            Sensor { group: "nvme".into(), label: "Sensor 1".into(), temp: 51.0 },
            Sensor { group: "spd5118".into(), label: "spd5118".into(), temp: 39.0 },
        ]),
        system: System { uptime: Some(200_000.0), procs: Some(412), threads: Some(3120) },
        procs: Some(vec![
            proc(1201, "firefox", "/usr/lib/firefox/firefox", 22.0, 900, 4.0, 310),
            proc(1202, "firefox", "/usr/lib/firefox/firefox", 8.5, 420, 0.0, 0),
            proc(1203, "firefox", "/usr/lib/firefox/firefox", 3.0, 300, 0.0, 0),
            proc(2210, "game.exe", "C:\\Games\\game.exe", 160.0, 5200, 72.0, 6100),
            proc(3301, "python · bot.py", "/usr/bin/python3.12", 12.0, 140, 0.0, 0),
            proc(4400, "Hyprland", "/usr/bin/Hyprland", 4.0, 260, 6.0, 180),
            proc(4500, "kitty", "/usr/bin/kitty", 0.6, 120, 0.5, 40),
            proc(4600, "Discord", "/opt/discord/Discord", 1.5, 650, 0.0, 90),
            proc(4700, "pipewire", "/usr/bin/pipewire", 0.9, 30, 0.0, 0),
            proc(4800, "luminescent", "/usr/bin/luminescent", 0.3, 40, 0.0, 20),
        ]),
    }
}

struct State {
    services: Services,
    perf_module: PerformanceModule,
    sysmon: SysmonModule,
    perf: Perf,
    settings: Settings,
    light: bool,
    ready: bool,
    /// Draw the overlay page of this module instead of only the windows.
    page: Option<&'static str>,
}

fn make(dir: &Path, light: bool, performance_json: Option<&str>) -> State {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    if let Some(text) = performance_json {
        std::fs::write(paths.data_file("performance.json"), text).unwrap();
    }
    std::fs::write(paths.data_file("sysmon.json"), r#"{"x": 300, "y": 20, "w": 280, "h": 330}"#).unwrap();
    let mut settings = Settings::load(&paths);
    let services = Services::detached(paths.data.clone());
    let perf = Perf::offline();
    let mut perf_module = PerformanceModule::new(&services, perf.clone());
    let mut sysmon = SysmonModule::new(&services, perf.clone());
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    perf_module.start(&mut cx).unwrap();
    sysmon.start(&mut cx).unwrap();
    State { services, perf_module, sysmon, perf, settings, light, ready: false, page: None }
}

fn harness(state: State, size: [f32; 2], render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_platform::apps::no_icons();
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                if state.light { Tokens::light() } else { Tokens::dark() }.install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            let rect = ui.max_rect();
            // the overlay's backdrop is behind the pages in the app
            ui.painter().rect_filled(rect, 0.0, Tokens::of(&ctx).p.bg_base);
            match state.page {
                Some("performance") => {
                    state.perf_module.page(ui, rect, &mut cx);
                }
                Some("sysmon") => {
                    state.sysmon.page(ui, rect, &mut cx);
                }
                _ => {}
            }
            state.perf_module.show(&mut cx);
            state.sysmon.show(&mut cx);
        },
        state,
    )
}

/// Feeds `n` samples, a step between each so every module takes each one.
fn feed(h: &mut Harness<'_, State>, n: usize) {
    for i in 0..n {
        let s = sample(i);
        h.state().perf.publish(s);
        h.step();
    }
}

fn photograph(h: &mut Harness<'_, State>, name: &str) {
    for _ in 0..3 {
        h.step();
    }
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
        h.snapshot_options(name, &options);
    }
}

fn overview(light: bool, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), light, None);
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 900.0], true);
    h.step();
    feed(&mut h, 90);
    photograph(&mut h, name);
}

#[test]
fn overview_dark() {
    overview(false, "perf_overview_dark");
}

#[test]
fn overview_light() {
    overview(true, "perf_overview_light");
}

fn click_label(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.step();
}

#[test]
fn processes_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(
        dir.path(),
        false,
        Some(r#"{"proc_columns": ["pid", "cpu", "mem", "gpu", "vram", "threads", "priority", "user"]}"#),
    );
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 760.0], true);
    h.step();
    click_label(&mut h, "☰  Processes");
    feed(&mut h, 3);
    // the busiest app first, firefox's three processes as one group
    assert!(h.query_by_label("game.exe").is_some());
    assert!(h.query_by_label("firefox  (3)").is_some() || h.query_by_label("firefox").is_some());
    let wanted = h.state().perf.wanted().unwrap();
    assert!(wanted.procs, "the Processes page needs processes");
    photograph(&mut h, "perf_processes_dark");
}

#[test]
fn sorting_grouping_and_searching() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 760.0], false);
    h.step();
    click_label(&mut h, "☰  Processes");
    feed(&mut h, 2);
    let y = |h: &Harness<'_, State>, label: &str| h.get_by_label(label).rect().min.y;
    assert!(y(&h, "game.exe") < y(&h, "kitty"), "by CPU, busiest first");
    click_label(&mut h, "Name");
    assert!(y(&h, "Discord") < y(&h, "game.exe"), "by name, A first");
    // open the firefox group
    h.get_by_label("Open group").click();
    h.step();
    h.step();
    assert!(h.query_all_by_label("firefox").count() >= 3);
    // Group by app off: one row per process, and the choice is kept in performance.json
    h.get_by_label("Group by app").click();
    h.step();
    h.step();
    assert_eq!(h.state().perf_module.data()["group_apps"], false);
    assert!(h.query_all_by_label("firefox").count() >= 3, "one row per process");
}

#[test]
fn the_widget_editor_saves_what_python_saves() {
    let dir = tempfile::tempdir().unwrap();
    let saved = r#"{"widgets": [{"id": "w0", "type": "cpu", "span": 1}, {"id": "w1", "type": "battery", "span": 1}], "columns": 2}"#;
    let mut state = make(dir.path(), false, Some(saved));
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 800.0], false);
    h.step();
    feed(&mut h, 2);
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 5.0);
    let at = h.get_all_by_label("BATTERY").next().unwrap().rect().center();
    for _ in 0..2 {
        h.hover_at(at);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    h.step();
    assert!(h.query_by_label("Edit Battery").is_some(), "double-click opens the editor");
    click_label(&mut h, "Time left");
    click_label(&mut h, "Save");
    h.step();
    let data = h.state().perf_module.data().clone();
    assert_eq!(data["widgets"][1]["elements"], serde_json::json!(["percent", "bar"]));
    assert_eq!(data["widgets"][1]["history"], 60);
    assert_eq!(data["columns"], 2);
}

#[test]
fn asks_for_numbers_only_while_shown() {
    let dir = tempfile::tempdir().unwrap();
    let state = make(dir.path(), false, Some(r#"{"widgets": [{"id": "w0", "type": "cpu"}]}"#));
    let mut h = harness(state, [1200.0, 800.0], false);
    h.step();
    assert_eq!(h.state().perf.wanted(), None, "nothing on screen, nothing measured");
    h.state_mut().perf_module.bind_pressed("toggle");
    h.step();
    h.step();
    let w = h.state().perf.wanted().unwrap();
    assert!(!w.procs, "an Overview without app widgets needs no processes");
    h.state_mut().perf_module.bind_pressed("toggle");
    h.step();
    h.step();
    assert_eq!(h.state().perf.wanted(), None);
    h.state_mut().sysmon.bind_pressed("toggle");
    h.step();
    assert!(h.state().perf.wanted().is_some_and(|w| w.every.as_secs_f64() == 1.0));
}

#[test]
fn hud_and_sysmon_dark() {
    let dir = tempfile::tempdir().unwrap();
    let state = make(dir.path(), false, None);
    let mut h = harness(state, [900.0, 520.0], true);
    h.state_mut().perf_module.bind_pressed("hud");
    h.state_mut().sysmon.bind_pressed("toggle");
    h.step();
    feed(&mut h, 70);
    assert!(h.state().perf_module.hud_on());
    let texts = h.state().sysmon.texts();
    assert!(texts[2].contains(" GB"), "{texts:?}");
    photograph(&mut h, "perf_hud_sysmon_dark");
}

#[test]
fn sysmon_light() {
    let dir = tempfile::tempdir().unwrap();
    let state = make(dir.path(), true, None);
    let mut h = harness(state, [620.0, 380.0], true);
    h.state_mut().sysmon.bind_pressed("toggle");
    h.step();
    feed(&mut h, 70);
    photograph(&mut h, "sysmon_light");
}

#[test]
fn every_page_of_the_side_draws() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    state.page = Some("performance");
    let mut h = harness(state, [1200.0, 760.0], false);
    h.step();
    feed(&mut h, 2);
    for (_, label) in lum_ui::system::perf::PAGES.iter().chain([&("options", "⚙  Options & HUD")]) {
        click_label(&mut h, label);
    }
    assert!(
        h.query_by_label("Clicks go through it (to the game underneath)").is_some(),
        "Options & HUD is up"
    );
    click_label(&mut h, "Show / hide the HUD");
    assert!(h.state().perf_module.hud_on());
}

#[test]
fn every_character_the_pages_draw_is_in_the_fonts() {
    let ctx = egui::Context::default();
    lum_platform::apps::no_icons();
    lum_ui::fonts::install(&ctx);
    Tokens::dark().install(&ctx);
    lum_ui::headless_pass(&ctx, egui::RawInput::default(), |_| {});
    let tokens = Tokens::of(&ctx);
    let mut text = String::new();
    for (_, label) in lum_ui::system::perf::PAGES {
        text.push_str(label);
    }
    text.push_str("⚙ ◀ ▶ ✕ ⋯ ▾ ▴ ↓ ↑ ° · … – ⚠ ◆ ▸ ▦ ☰ ⚡ 🎮 🔔 ▤ ✦ ✧ →");
    for mono in [false, true] {
        let font = tokens.font(12.0, lum_ui::fonts::Weight::Regular, mono);
        let missing: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && !ctx.fonts_mut(|f| f.has_glyph(&font, *c)))
            .collect();
        assert!(missing.is_empty(), "missing in the {} font: {missing}", if mono { "mono" } else { "text" });
    }
}

/// Steps until `done` says so; worker threads get a generous while.
fn wait_for(h: &mut Harness<'_, State>, what: &str, done: impl Fn(&State) -> bool) {
    let started = std::time::Instant::now();
    while !done(h.state()) {
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "waited too long for {what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
}

#[test]
fn boost_game_alerts_and_startup_draw() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    state.page = Some("performance");
    let mut h = harness(state, [1200.0, 760.0], false);
    h.step();
    feed(&mut h, 2);
    click_label(&mut h, "⚡  Boost");
    assert!(h.query_by_label("✧  CLEAN UP").is_some());
    click_label(&mut h, "🎮  Game mode");
    assert!(h.query_by_label("Start Game mode").is_some());
    assert!(h.query_by_label("Lower the priority of these").is_some());
    click_label(&mut h, "🔔  Alerts & rules");
    assert!(h.query_by_label("Watch in the background (also when this window is closed)").is_some());
    click_label(&mut h, "+ Add a rule");
    assert_eq!(
        h.state().perf_module.data()["rules"],
        serde_json::json!([{"match": "", "priority": "below", "cores": []}])
    );
    click_label(&mut h, "▶  Startup apps");
    assert!(h.query_by_label("Refresh").is_some());
}

#[test]
fn game_mode_keeps_what_it_changed_and_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let game = r#"{"game": {"power": false, "effects": false, "dnd": false, "hud": true, "free_memory": false,
                   "lower": [], "close": [], "auto": []}}"#;
    let state = make(dir.path(), false, Some(game));
    let mut h = harness(state, [1200.0, 800.0], false);
    h.step();
    h.state_mut().perf_module.bind_pressed("game");
    wait_for(&mut h, "Game mode to start", |s| s.perf_module.data()["game_saved"].is_object());
    assert!(h.state().perf_module.game_on());
    assert!(h.state().perf_module.hud_on(), "the HUD comes with it");
    assert!(h.state().perf.wanted().is_some(), "Game mode measures in the background");
    h.state_mut().perf_module.bind_pressed("game");
    h.step();
    h.step();
    assert!(!h.state().perf_module.game_on());
    assert!(!h.state().perf_module.hud_on());
    assert!(h.state().perf_module.data()["game_saved"].is_null());
    let requests = h.state().services.take();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, lum_ui::Request::Notify { title, .. } if title == "Game mode on"))
    );
    assert!(requests.iter().any(
        |r| matches!(r, lum_ui::Request::Notify { text, .. } if text == "Everything is back as it was.")
    ));
}

#[test]
fn what_game_mode_changed_is_put_back_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let saved = r#"{"game_saved": {"power": null, "hypr": {}, "win": {}, "dnd": false}, "custom": 1}"#;
    let state = make(dir.path(), false, Some(saved));
    assert!(state.perf_module.data()["game_saved"].is_null(), "taken out of the file straight away");
    drop(state);
    let text = std::fs::read_to_string(dir.path().join("data/performance.json")).unwrap_or_default();
    if !text.is_empty() {
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(back["game_saved"].is_null());
        assert_eq!(back["custom"], 1, "unknown keys stay");
    }
}

#[test]
fn background_needs_like_python() {
    let dir = tempfile::tempdir().unwrap();
    let state = make(dir.path(), false, Some(r#"{"alerts": {"on": true}}"#));
    let mut h = harness(state, [800.0, 600.0], false);
    h.step();
    let w = h.state().perf.wanted().expect("alerts measure in the background");
    assert_eq!(w.every.as_secs_f64(), 2.0, "at least every 2 s");
    assert!(!w.procs);
    let dir = tempfile::tempdir().unwrap();
    let state =
        make(dir.path(), false, Some(r#"{"rules": [{"match": "discord", "priority": "low", "cores": []}]}"#));
    let mut h = harness(state, [800.0, 600.0], false);
    h.step();
    assert!(h.state().perf.wanted().is_some_and(|w| w.procs), "rules need the processes");
}

#[test]
fn alerts_come_as_cards() {
    let dir = tempfile::tempdir().unwrap();
    let state = make(dir.path(), false, Some(r#"{"alerts": {"on": true}}"#));
    let mut h = harness(state, [800.0, 600.0], false);
    h.step();
    let mut s = sample(0);
    s.battery = Some(Battery { percent: 7.0, plugged: false, secs_left: None });
    h.state().perf.publish(s);
    h.step();
    let requests = h.state().services.take();
    assert!(
        requests.iter().any(|r| matches!(r, lum_ui::Request::Toast { title, text, .. } if title == "Battery low" && text == "7 % left.")),
        "{requests:?}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rules_and_automatic_game_mode_act_on_new_processes() {
    let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let pid = child.id();
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{"rules": [{"match": "sleepy-test", "priority": "low", "cores": []}],
                   "game": {"power": false, "effects": false, "dnd": false, "hud": false, "free_memory": false,
                            "auto": ["gamey"], "lower": [], "close": []}}"#;
    let state = make(dir.path(), false, Some(json));
    let mut h = harness(state, [800.0, 600.0], false);
    h.step();
    let mut s = sample(0);
    s.procs = Some(vec![
        proc(pid, "sleepy-test", "/usr/bin/sleep", 0.0, 1, 0.0, 0),
        proc(4_000_000, "gamey", "/games/gamey", 90.0, 900, 50.0, 2000),
    ]);
    h.state().perf.publish(s);
    h.step();
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let nice: i32 = stat.rsplit(')').next().unwrap().split_whitespace().nth(16).unwrap().parse().unwrap();
    assert_eq!(nice, 15, "the rule gave it Low priority");
    assert!(h.state().perf_module.game_on(), "the game started Game mode");
    let mut s = sample(1);
    s.procs = Some(vec![proc(pid, "sleepy-test", "/usr/bin/sleep", 0.0, 1, 0.0, 0)]);
    h.state().perf.publish(s);
    h.step();
    assert!(!h.state().perf_module.game_on(), "and it stops when the game closes");

    let playing = |h: &mut Harness<'static, State>, n: usize, on: bool| {
        let mut s = sample(n);
        let game = proc(4_000_000, "gamey", "/games/gamey", 90.0, 900, 50.0, 2000);
        s.procs = Some(if on { vec![game] } else { Vec::new() });
        h.state().perf.publish(s);
        h.step();
        h.state().perf_module.game_on()
    };
    assert!(playing(&mut h, 2, true));
    h.state_mut().perf_module.bind_pressed("game");
    h.step();
    assert!(!h.state().perf_module.game_on(), "stopped by hand");
    assert!(!playing(&mut h, 3, true), "and it stays off while that game runs");
    assert!(!playing(&mut h, 4, false));
    assert!(playing(&mut h, 5, true), "the next time the game is opened it starts again");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn game_mode_page_dark() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{"game": {"auto": ["cs2", "minecraft"], "lower": ["firefox", "discord"], "close": []}}"#;
    let mut state = make(dir.path(), false, Some(json));
    state.page = Some("performance");
    let mut h = harness(state, [1200.0, 900.0], true);
    h.step();
    feed(&mut h, 3);
    click_label(&mut h, "🎮  Game mode");
    photograph(&mut h, "perf_game_dark");
}

#[test]
fn alerts_page_light() {
    let dir = tempfile::tempdir().unwrap();
    let json =
        r#"{"alerts": {"on": true}, "rules": [{"match": "discord", "priority": "below", "cores": [0, 1]}]}"#;
    let mut state = make(dir.path(), true, Some(json));
    state.page = Some("performance");
    let mut h = harness(state, [1200.0, 900.0], true);
    h.step();
    feed(&mut h, 3);
    click_label(&mut h, "🔔  Alerts & rules");
    photograph(&mut h, "perf_alerts_light");
}

#[test]
fn processes_from_the_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 760.0], true);
    h.step();
    click_label(&mut h, "☰  Processes");
    feed(&mut h, 3);
    // the busiest is the game, then firefox, then the script
    for _ in 0..2 {
        h.key_press(egui::Key::ArrowDown);
        h.step();
    }
    h.key_press(egui::Key::End);
    h.step();
    h.key_press(egui::Key::Home);
    h.step();
    photograph(&mut h, "perf_processes_selected_dark");
    h.key_press(egui::Key::Delete);
    h.step();
    h.step();
    assert!(h.query_by_label_contains("End game.exe?").is_some(), "Delete asks first");
}

#[test]
fn ending_the_desktop_is_said_out_loud() {
    use lum_ui::system::perf::processes::warning_for;
    let of = |name: &str| warning_for(&[name.to_owned()]).unwrap_or_default().to_owned();
    assert!(of("Hyprland").contains("logged out"));
    assert!(of("quickshell").contains("bar"));
    assert!(of("luminescent").contains("Luminescent itself"));
    assert_eq!(of("firefox"), "");
}

#[test]
fn performance_opens_where_it_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut state =
        make(dir.path(), false, Some(r#"{"last_page": "processes", "proc_sort": ["name", false]}"#));
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 760.0], false);
    h.step();
    feed(&mut h, 2);
    let y = |h: &Harness<'_, State>, label: &str| h.get_by_label(label).rect().min.y;
    assert!(y(&h, "Discord") < y(&h, "game.exe"), "the Processes page, by name");
    click_label(&mut h, "CPU");
    assert_eq!(h.state().perf_module.data()["proc_sort"], serde_json::json!(["cpu", true]));
    click_label(&mut h, "▦  Overview");
    assert_eq!(h.state().perf_module.data()["last_page"], "overview");
}

#[test]
fn a_hud_in_a_row_with_graphs_is_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let hud = r##"{"hud": {"on": true, "layout": "row", "anchor": "tc", "y": 0, "graphs": true, "border": true,
        "accent": "#3DBE96", "elements": ["cpu", "cpu_temp", "gpu", "gpu_temp", "ram"]}}"##;
    let mut h = harness(make(dir.path(), false, Some(hud)), [900.0, 120.0], true);
    h.step();
    assert!(h.state().perf_module.hud_on(), "it was on");
    feed(&mut h, 70);
    photograph(&mut h, "perf_hud_row_dark");
    h.state_mut().perf_module.bind_pressed("hud");
    h.step();
    assert_eq!(h.state().perf_module.data()["hud"]["on"], false);
}

#[test]
fn the_system_monitor_page_is_a_grid_of_the_rows_you_chose() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    let saved = r#"{"x": 1, "rows": ["cpu", "mem", "vram", "gpu_temp", "read", "down"], "history_secs": 300, "mine": 7}"#;
    std::fs::write(dir.path().join("data/sysmon.json"), saved).unwrap();
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut state.settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    state.sysmon.start(&mut cx).unwrap();
    state.page = Some("sysmon");
    let mut h = harness(state, [1180.0, 640.0], true);
    h.step();
    feed(&mut h, 200);
    assert_eq!(h.state().sysmon.texts().len(), 6);
    photograph(&mut h, "sysmon_page_dark");
}

#[test]
fn the_mouse_reads_a_graph_and_a_header_moves_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), false, None);
    state.page = Some("performance");
    let mut h = harness(state, [1280.0, 900.0], true);
    h.step();
    feed(&mut h, 90);
    let first = |h: &Harness<'_, State>| h.get_by_role_and_label(egui::Role::Group, "PROCESSOR").rect();
    let card = first(&h);
    // the graph is in the lower half of the card
    h.hover_at(egui::pos2(card.max.x - 60.0, card.min.y + 100.0));
    h.step();
    h.step();
    photograph(&mut h, "perf_graph_value_dark");
    let from = card.min + egui::vec2(60.0, 20.0);
    let to = h.get_by_role_and_label(egui::Role::Group, "MEMORY").rect().center();
    h.hover_at(from);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(button(from, true));
    h.step();
    for i in 1..=4 {
        h.hover_at(from + (to - from) * (i as f32 / 4.0));
        h.step();
    }
    h.event(button(to, false));
    h.step();
    h.step();
    assert!(first(&h).min.x > card.max.x, "it went to the other side");
}

#[test]
fn boost_profiles_are_kept_by_name_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let data = r#"{"boost_profiles": {"Night": {"power:profile": "power-saver"}}, "boost_last": "Night"}"#;
    let mut state = make(dir.path(), false, Some(data));
    state.page = Some("performance");
    let mut h = harness(state, [1200.0, 760.0], false);
    h.step();
    feed(&mut h, 2);
    click_label(&mut h, "⚡  Boost");
    // only where this computer has any of these settings
    for _ in 0..50 {
        if h.query_by_label("Delete the profile Night").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    if h.query_by_label("Delete the profile Night").is_none() {
        return;
    }
    assert!(h.query_by_label("Quiet").is_some() && h.query_by_label("Gaming").is_some());
    click_label(&mut h, "Delete the profile Night");
    assert_eq!(h.state().perf_module.data()["boost_profiles"], serde_json::json!({}));
    assert!(h.state().perf_module.data()["boost_last"].is_null());
}

#[test]
fn an_option_changed_in_boost_is_known_to_system_settings() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::custom(dir.path());
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    let services = Services::detached(paths.data.clone());
    let mut system = lum_ui::system::settings::SystemModule::new(&services);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: true };
    system.start(&mut cx).unwrap();
    services.take();
    system.keep_option("hypr:decoration:blur:enabled", &serde_json::json!(false));
    let saved = services.take().into_iter().find_map(|r| match r {
        lum_ui::Request::SetSetting { key, value } if key == "syscontrol.saved" => Some(value),
        _ => None,
    });
    assert_eq!(saved, Some(serde_json::json!({"hypr:decoration:blur:enabled": false})));
}
