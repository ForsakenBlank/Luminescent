//! The Performance page with the real sampler thread, drawn in a window of its own inside the main one as the
//! overlay does it, but with nothing on screen. It says when the page hangs, and how often it measures (once a
//! second is right). `flip` only switches the sampler on and off as fast as it can. With `GPU=1` it reads the
//! graphics card too, and with `NOTES=1` it keeps the notes about each reading.
//!
//! cargo run --profile try -p lum-ui --example perf_hang -- [seconds] [flip]
#![allow(clippy::unwrap_used)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::system::perf::PerformanceModule;
use lum_ui::{Services, Tokens, UiCx, UiModule};

static BEAT: AtomicU64 = AtomicU64::new(0);

/// Only the sampler, asked for numbers and told off again as fast as the old page did.
fn flip(secs: u64) {
    let perf = lum_perf::Perf::new();
    let start = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs + 5));
        eprintln!("HANG in flip");
        std::process::exit(1);
    });
    let mut n = 0u64;
    while start.elapsed() < Duration::from_secs(secs) {
        perf.want("page", Some(lum_perf::Want::every(1.0).with_procs(true)), None);
        perf.want("page", None, None);
        n += 1;
        std::thread::sleep(Duration::from_micros(300));
    }
    eprintln!("no hang: {n} flips, {} samples in {secs} s", perf.seq());
}

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(20);
    let gpu = std::env::var_os("GPU").is_some();
    lum_perf::reads::configure(gpu, gpu, std::env::var_os("NOTES").is_some());
    if std::env::args().nth(2).as_deref() == Some("flip") {
        return flip(secs);
    }
    let dir = tempfile::tempdir().unwrap();
    if std::env::var_os("NOTES").is_some() {
        lum_perf::reads::open(dir.path());
    }
    let paths = Paths::custom(dir.path());
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    let ctx = egui::Context::default();
    lum_ui::setup(&ctx, Tokens::dark());
    lum_ui::Motion::from_settings(&settings).install(&ctx);
    ctx.enable_accesskit();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    ctx.set_request_repaint_callback(move |i| {
        let _ = tx.lock().unwrap().send(i.delay);
    });
    let wake = ctx.clone();
    ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut viewport| {
        let id = viewport.ids.this;
        let input = egui::RawInput {
            viewport_id: id,
            viewports: std::iter::once((
                id,
                egui::ViewportInfo { parent: Some(viewport.ids.parent), ..Default::default() },
            ))
            .collect(),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 780.0))),
            time: Some(ctx.input_for(viewport.ids.parent, |i| i.time)),
            focused: true,
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
        if let Some(o) = out.viewport_output.get(&id)
            && o.repaint_delay < Duration::from_secs(3600)
        {
            ctx.request_repaint_after_for(o.repaint_delay, viewport.ids.parent);
        }
    });
    let services = Services::new(paths.data.clone(), move || wake.request_repaint());
    let perf = lum_perf::Perf::new();
    let mut module = PerformanceModule::new(&services, perf.clone());
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    std::thread::spawn(|| {
        loop {
            let was = BEAT.load(Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(4));
            if BEAT.load(Ordering::Relaxed) == was {
                eprintln!("HANG at pass {was}");
                std::process::abort();
            }
        }
    });
    let start = Instant::now();
    let (mut n, mut slowest, mut shapes) = (0u64, Duration::ZERO, 0usize);
    let mut reported = 0;
    while start.elapsed() < Duration::from_secs(secs) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 780.0))),
            time: Some(start.elapsed().as_secs_f64()),
            focused: true,
            ..Default::default()
        };
        let t = Instant::now();
        let out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            module.show(&mut UiCx::new(&ctx, &settings));
            let id = egui::ViewportId::from_hash_of("overlay");
            // the overlay opens a while after the app, as it does for real
            if n > 200 {
                ctx.show_viewport_immediate(id, egui::ViewportBuilder::default(), |ui, _| {
                    let ctx = ui.ctx().clone();
                    let rect = ui.max_rect();
                    module.page(ui, rect, &mut UiCx::new(&ctx, &settings));
                });
            }
        });
        shapes = shapes.max(out.shapes.len());
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
        slowest = slowest.max(t.elapsed());
        n += 1;
        BEAT.store(n, Ordering::Relaxed);
        if start.elapsed().as_secs() != reported {
            reported = start.elapsed().as_secs();
            eprintln!(
                "{reported:>3} s  pass {n}  samples {}  slowest {slowest:?}  shapes {shapes}",
                perf.seq()
            );
        }
        let _ = rx.recv_timeout(Duration::from_millis(16));
    }
    eprintln!("no hang: {n} passes, {} samples, slowest {slowest:?}", perf.seq());
    perf.shutdown();
}
