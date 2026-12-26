//! `--smoke`: start, check every part once, then quit with 0 (1 on any error). CI runs it on Linux and Windows.
//! Each phase adds its pages, panels and pop-ups here, as the Python `_smoke` builds every page.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lum_core::actions::Action;
use lum_core::backup;

use crate::launcher::App;

type Check = fn(&mut App) -> Result<(), String>;

const CHECKS: &[(&str, Check)] = &[
    ("settings save and load back", settings_round_trip),
    ("profiles", profiles),
    ("event bus", event_bus),
    ("actions", actions),
    ("backup", backup_zip),
    ("first start of 2.0: safety backup, load check, source folder", first_start),
    ("ctl socket", ctl_socket),
    ("widget kit in Dark and Light", widget_kit),
    ("hotkeys and the tray menu", hello_tray),
    ("the overlay: open, switch pages, close", overlay),
    ("command palette and cheat sheet", palette_and_cheat_sheet),
    ("notification cards, the warning, prewarm and quit", messages),
    ("themes switch and restyle", themes),
    ("themes window, editor and colour dialog", themes_window),
    ("looks go on and off again", looks),
    ("the day and night themes take turns", daylight),
    ("dashboard: boxes, items, palette, tray and running", dashboard),
    ("settings page: every section, save and apply", settings_page),
    ("everyday tools: panels, pages, palette", everyday_tools),
    ("screen tools: frozen screens, picker, ruler, text grab, doodle", screen_tools),
    ("automation: the engine, an event trigger, the hotkeys", automation),
    ("performance sampler, and a threshold trigger reading it", perf_sampler),
    ("system modules: Performance window, HUD, System Monitor and their pages", system_modules),
    ("the Boost page and the root helper", boost_and_helper),
    ("Hearing Guard: panel and page on a silent stand-in output", hearing_guard),
    ("Media controls: panel, page and buttons, with no players asked", media_controls),
    ("Ghost Vault: the create dialog on a stand-in folder, cancelled", ghost_vault),
    ("Metadata Stripper: the panel opens and Esc closes it", metadata_stripper),
    ("Atlas Sync: the panel opens without hosting and Esc closes it", atlas_sync),
    ("Prompt Log: the panel opens on a stand-in home and Esc closes it", prompt_log),
    ("Keybinds: the panel opens on a stand-in config and Esc closes it", keybinds),
    ("Caelestia & Glass: the panel opens on a stand-in home and Esc closes it", caelestia),
    ("System Settings: the window and its overlay page, nothing applied", system_settings),
    ("updates: the check, the tray, the Settings list and an install, all from stand-in files", updater),
    ("the launcher entry and its icons, written into a stand-in folder", launcher_entry),
];

pub fn run(app: &mut App) -> u8 {
    let mut errors: Vec<String> = Vec::new();
    for (name, check) in CHECKS {
        let outcome = lum_core::guard::safely(name, || check(app));
        match outcome {
            Some(Ok(())) => {}
            Some(Err(e)) => errors.push(format!("{name}: {e}")),
            None => errors.push(format!("{name}: panicked (see the log)")),
        }
    }
    errors.extend(app.host.errors().into_iter().map(|(key, e)| format!("module {key} failed: {e}")));
    let report = if errors.is_empty() { "OK".to_owned() } else { format!("FAILED\n{}", errors.join("\n")) };
    tracing::info!("SMOKE {report}");
    println!("SMOKE {report}");
    u8::from(!errors.is_empty())
}

fn settings_round_trip(app: &mut App) -> Result<(), String> {
    let before = app.settings.all().clone();
    app.settings.save(false).map_err(|e| e.to_string())?;
    app.settings.reload();
    if app.settings.all() != &before {
        return Err("settings.json read back differently".into());
    }
    Ok(())
}

fn profiles(app: &mut App) -> Result<(), String> {
    let s = &mut app.settings;
    let start = s.active_profile();
    let id = s.create_profile("Smoke test").map_err(|e| e.to_string())?;
    s.switch_profile(&id, false).map_err(|e| e.to_string())?;
    if s.active_profile() != id {
        return Err("could not switch to a new profile".into());
    }
    s.delete_profile(&id).map_err(|e| e.to_string())?;
    if s.active_profile() != start || s.profiles().iter().any(|p| p.id == id) {
        return Err("deleting the profile did not go back to the one before".into());
    }
    Ok(())
}

fn event_bus(app: &mut App) -> Result<(), String> {
    let heard = app.events.subscribe();
    app.emit("theme.changed", "smoke");
    match heard.try_recv() {
        Ok(event) if event.name == "theme.changed" && event.text == "smoke" => Ok(()),
        other => Err(format!("expected the event back, got {other:?}")),
    }
}

fn actions(app: &mut App) -> Result<(), String> {
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    app.actions
        .set_owner("smoke", vec![Action::from_label("Check", move || flag.store(true, Ordering::SeqCst))]);
    let ok = app.actions.run("smoke:check").map(|_| ()).map_err(|e| e.to_string());
    app.actions.remove_owner("smoke");
    ok?;
    if !ran.load(Ordering::SeqCst) {
        return Err("the action did not run".into());
    }
    Ok(())
}

/// On stand-in folders: a 1.9.21 setup gets its safety zip and its broken file named, and a source folder is
/// copied into a fresh one. The running app has remembered its version.
fn first_start(app: &mut App) -> Result<(), String> {
    use lum_core::migrate;
    let err = |e: std::io::Error| e.to_string();
    let old = tempfile::tempdir().map_err(err)?;
    let paths = lum_core::Paths::custom(old.path());
    paths.create_dirs().map_err(err)?;
    std::fs::write(paths.settings_file(), r#"{"general": {"seen_version": "1.9.21"}}"#).map_err(err)?;
    std::fs::write(paths.data_file("notes.json"), r#"{"notes": []}"#).map_err(err)?;
    std::fs::write(paths.data_file("themes.json"), "{broken").map_err(err)?;
    let today = jiff::civil::date(2026, 12, 10);
    let run = migrate::first_run(&paths, today);
    match &run.backup {
        Some(Ok((zip, 3))) if zip.is_file() => {}
        other => return Err(format!("expected a safety zip of 3 files, got {other:?}")),
    }
    if run.unreadable != ["data/themes.json"] {
        return Err(format!("expected themes.json to be named, got {:?}", run.unreadable));
    }
    if crate::launcher::welcome_text(&run).is_empty() {
        return Err("the welcome text is empty".into());
    }
    let fresh = tempfile::tempdir().map_err(err)?;
    let fresh = lum_core::Paths::custom(fresh.path());
    fresh.create_dirs().map_err(err)?;
    if !migrate::first_run(&fresh, today).fresh {
        return Err("an empty folder did not count as fresh".into());
    }
    let copied =
        migrate::copy_from_source(&paths.home, &fresh, today.at(12, 0, 0, 0)).map_err(|e| e.to_string())?;
    if copied < 3 || !fresh.data_file("notes.json").is_file() {
        return Err(format!("the source folder was not copied over ({copied} files)"));
    }
    if app.settings.get_str("general.seen_version") != Some(lum_core::VERSION) {
        return Err("the app did not remember its version".into());
    }
    Ok(())
}

fn backup_zip(app: &mut App) -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let zip = dir.path().join("smoke.zip");
    let count = backup::export(&app.paths, &zip).map_err(|e| e.to_string())?;
    let members = backup::check(&zip).map_err(|e| e.to_string())?;
    if members.len() != count {
        return Err(format!("wrote {count} files but the zip lists {}", members.len()));
    }
    Ok(())
}

/// Builds every widget, the panel and each dialog on a context with no window, so it passes in CI on both
/// systems with no display.
fn widget_kit(_app: &mut App) -> Result<(), String> {
    lum_ui::gallery::build_headless()
}

/// The Themes page, every page of the editor, every quick tool and the colour dialog, in three looks, in a
/// folder of their own so the real themes stay as they are.
fn themes_window(app: &mut App) -> Result<(), String> {
    let dir = app.paths.home.join("smoke-themes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    lum_ui::themes::demo::build_headless(&dir)?;
    let (answer, _) = app.handle_ctl("overlay themes");
    if answer != "ok" || !app.overlay.is_open() || app.overlay.current() != "themes" {
        return Err(format!("ctl overlay themes did not open the Themes page ({answer})"));
    }
    app.hide_overlay();
    let ctx = headless_context();
    for _ in 0..2 {
        lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
    }
    if app.overlay.is_visible() {
        return Err("the overlay did not go away".into());
    }
    Ok(())
}

/// Talks to its own ctl socket. The answer comes from this thread, so the request goes from another one.
fn ctl_socket(app: &mut App) -> Result<(), String> {
    let endpoint = app.endpoint.clone();
    let client = std::thread::spawn(move || endpoint.request("ping", Duration::from_secs(5)));
    let request =
        app.ctl_requests.recv_timeout(Duration::from_secs(5)).map_err(|_| "no request arrived".to_owned())?;
    let (answer, _) = app.handle_ctl(&request.line);
    let _ = request.reply.send(answer);
    match client.join() {
        Ok(Ok(answer)) if answer == "pong" => Ok(()),
        Ok(Ok(answer)) => Err(format!("answered {answer:?}")),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("the client thread panicked".into()),
    }
}

/// The Hello tray parts that need no desktop: the hotkey books, `ctl overlay`, the tray menu and icon, and the
/// overlay drawn without windows until Esc closes it.
fn hello_tray(app: &mut App) -> Result<(), String> {
    use lum_platform::hotkeys::Options;
    app.hotkeys.register("smoke", "ctrl+shift+f12", "x", "smoke", Options::default())?;
    if app.hotkeys.owner_of("Ctrl + Shift + F12") != Some("smoke") {
        return Err("the hotkey was not registered".into());
    }
    app.hotkeys.unregister_all("smoke");
    let menu = app.tray_menu();
    if !menu.iter().any(|m| matches!(m, lum_platform::tray::MenuItem::Action { id, .. } if id == "open")) {
        return Err("the tray menu has no Open".into());
    }
    let modules = menu.iter().find_map(|m| match m {
        lum_platform::tray::MenuItem::Sub { text, items } if text.ends_with("Modules") => Some(items.len()),
        _ => None,
    });
    if modules.unwrap_or(0) < 10 {
        return Err(format!("Tray → Modules lists {modules:?} modules"));
    }
    // the switches scripts and Hyprland binds use, and settings only once that is allowed
    let mut ask = |line: &str| app.handle_ctl(line).0;
    for (line, answer) in [
        ("toggle themes", "ok"),
        ("toggle themes", "ok"),
        ("module qr off", "off"),
        ("module qr toggle", "on"),
        ("hotkeys off", "off"),
        ("hotkeys on", "on"),
        ("get ui.click_outside_closes", "true"),
    ] {
        let got = ask(line);
        if got != answer {
            return Err(format!("ctl {line} answered {got:?}"));
        }
    }
    if !ask("set ui.show_clock false").starts_with("error") {
        return Err("a script changed a setting without being allowed to".into());
    }
    app.settings.set("general.ctl_set", serde_json::json!(true));
    let mut ask = |line: &str| app.handle_ctl(line).0;
    let wrong =
        ["set ui.show_clock 3", "set ui.nothing 3", "set ui.overlay_screen moon", "module nothing on"];
    if let Some(line) = wrong.into_iter().find(|line| !ask(line).starts_with("error")) {
        return Err(format!("ctl {line} was taken"));
    }
    if ask("set ui.show_clock false") != "ok" || ask("get ui.show_clock") != "false" {
        return Err("ctl set did not change the setting".into());
    }
    ask("set ui.show_clock true");
    if lum_platform::tray::sparkle_icon(32, [0x7B, 0x6C, 0xF6]).rgba.iter().all(|&b| b == 0) {
        return Err("the tray icon is empty".into());
    }
    Ok(())
}

fn headless_context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    lum_ui::setup(&ctx, lum_ui::Tokens::dark());
    lum_ui::Motion::off().install(&ctx);
    ctx
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn input(events: &[egui::Event]) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))),
        events: events.to_vec(),
        ..Default::default()
    }
}

/// The overlay drawn without windows: `ctl overlay` opens it, Ctrl+3 goes to the third page, typing on the
/// Themes page asks for the palette, Esc closes it and the page it was on is remembered.
fn overlay(app: &mut App) -> Result<(), String> {
    use egui::{Key, Modifiers};
    let (answer, _) = app.handle_ctl("overlay");
    if answer != "ok" || !app.overlay.is_open() {
        return Err(format!("ctl overlay answered {answer:?}"));
    }
    let ctx = headless_context();
    let pass = |app: &mut App, events: &[egui::Event]| {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    pass(app, &[]);
    if pass(app, &[]) == 0 {
        return Err("the overlay drew nothing".into());
    }
    if app.open_times.is_empty() {
        return Err("the open was not timed".into());
    }
    pass(app, &[key(Key::Num3, Modifiers::CTRL)]);
    if app.overlay.current() != "themes" {
        return Err(format!("Ctrl+3 went to {}", app.overlay.current()));
    }
    pass(app, &[]);
    let empty = app.overlay_config.chrome_items.is_empty();
    app.overlay.chrome.set_editing(true, empty);
    pass(app, &[]);
    pass(app, &[]);
    if app.settings.get("ui.chrome_items").and_then(|v| v.as_array()).map_or(0, Vec::len) != 3 {
        return Err("editing the layout did not save the default one".into());
    }
    pass(app, &[key(Key::Escape, Modifiers::NONE)]);
    if app.overlay.chrome.editing || !app.overlay.is_open() {
        return Err("Esc did not just leave edit mode".into());
    }
    for page in ["settings", "clipboard", "automation", "dashboard"] {
        app.open_overlay(page);
        pass(app, &[]);
        pass(app, &[]);
    }
    let (answer, _) = app.handle_ctl("overlay nowhere");
    if !answer.starts_with("error:") {
        return Err(format!("an unknown page answered {answer:?}"));
    }
    pass(app, &[key(Key::Escape, Modifiers::NONE)]);
    pass(app, &[]);
    if app.overlay.is_visible() {
        return Err("Esc did not close the overlay".into());
    }
    if app.settings.get_str("ui.last_page") != Some("dashboard") {
        return Err("the page it was on was not remembered".into());
    }
    Ok(())
}

/// The palette finds a theme by a few letters and Enter applies it; the cheat sheet lists the overlay's
/// hotkeys and Esc closes it in toggle mode.
fn palette_and_cheat_sheet(app: &mut App) -> Result<(), String> {
    use egui::{Key, Modifiers};
    let start = app.themes.active_id().to_owned();
    let (answer, _) = app.handle_ctl("palette");
    if answer != "ok" || !app.palette.is_open() {
        return Err(format!("ctl palette answered {answer:?}"));
    }
    let ctx = headless_context();
    let pass = |app: &mut App, events: &[egui::Event]| {
        lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
    };
    // an area is only measured on its first pass
    pass(app, &[]);
    pass(app, &[]);
    pass(app, &[egui::Event::Text("theme light".into())]);
    match app.palette.results().first() {
        Some(e) if e.id == "theme:light" => {}
        other => return Err(format!("\"theme light\" found {other:?} first")),
    }
    pass(app, &[key(Key::Enter, Modifiers::NONE)]);
    if app.palette.is_open() || app.themes.active_id() != "light" {
        return Err("Enter did not apply the theme it found".into());
    }
    app.apply_theme(&start);
    let entries = app.palette_entries();
    let has = |id: &str| entries.iter().find(|e| e.id == id);
    let field = has("set:ui:overlay_dim").ok_or("the palette does not list single settings")?;
    if !field.label.contains("Dim") || has("flip:general:tray_messages").is_none() {
        return Err(format!("the palette's settings are odd: {field:?}"));
    }
    match has("lum:Show the hotkey cheat sheet") {
        Some(e) if e.hint.contains('+') => {}
        other => return Err(format!("the palette shows no hotkey: {other:?}")),
    }
    app.cheat_sheet("", true);
    pass(app, &[]);
    pass(app, &[]);
    if !app.cheatsheet.is_open() {
        return Err("the cheat sheet did not open".into());
    }
    pass(app, &[key(Key::Escape, Modifiers::NONE)]);
    if app.cheatsheet.is_open() {
        return Err("Esc did not close the cheat sheet".into());
    }
    Ok(())
}

/// A card from `ctl notify`, the warning from `ctl alert` closed with Enter, the overlay's prewarm, and the quit
/// question (Cancel keeps it running).
fn messages(app: &mut App) -> Result<(), String> {
    use egui::{Key, Modifiers};
    app.cards_on();
    let ctx = headless_context();
    let pass = |app: &mut App, events: &[egui::Event]| {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    for line in
        ["notify Smoke test | A card from the smoke test", "alert Smoke test | A warning in the middle"]
    {
        let (answer, _) = app.handle_ctl(line);
        if answer != "ok" {
            return Err(format!("ctl {line} answered {answer:?}"));
        }
    }
    pass(app, &[]);
    if app.toasts.len() != 1 || pass(app, &[]) == 0 {
        return Err("the card was not drawn".into());
    }
    app.set_quiet(true);
    let up = app.toasts.len();
    let before = app.notices.list().len();
    app.handle_ctl("notify Smoke test | A quiet one");
    app.handle_ctl("notify Smoke test failed | A loud one");
    pass(app, &[]);
    let kept = app.notices.list();
    if kept.len() != before + 2 || !kept[1].quiet || kept[0].quiet {
        return Err(format!("Do not disturb kept {kept:?}"));
    }
    // the answer to switching it on, and the error
    if app.toasts.len() != up + 2 {
        return Err(format!("{} cards on Do not disturb", app.toasts.len()));
    }
    app.set_quiet(false);
    // keys count only a moment after it came up
    app.alerts.keys_after = 0.0;
    pass(app, &[key(Key::Enter, Modifiers::NONE)]);
    if !app.alerts.is_empty() {
        return Err("Enter did not close the warning".into());
    }
    app.handle(crate::launcher::AppMsg::Prewarm);
    pass(app, &[]);
    app.confirm_quit();
    pass(app, &[]);
    pass(app, &[]);
    pass(app, &[key(Key::Escape, Modifiers::NONE)]);
    if app.quitting {
        return Err("Cancel on the quit question quit".into());
    }
    app.toasts.clear();
    Ok(())
}

/// A theme switch by name, next and back: the tokens for egui change, and the active theme is reported.
fn themes(app: &mut App) -> Result<(), String> {
    let start = app.themes.active_id().to_owned();
    let (answer, _) = app.handle_ctl("theme light");
    if answer != "ok: Light" {
        return Err(format!("ctl theme light answered {answer:?}"));
    }
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    lum_ui::setup(&ctx, lum_ui::Tokens::dark());
    let tokens = app.take_restyle().ok_or("switching themes made no new tokens")?;
    if !tokens.p.is_light() {
        return Err("Light is not light".into());
    }
    tokens.install(&ctx);
    if !lum_ui::Tokens::of(&ctx).p.is_light() {
        return Err("the new tokens were not installed".into());
    }
    let (answer, _) = app.handle_ctl("theme back");
    if answer != format!("ok: {}", app.themes.get(&start).map_or("", |t| t.name())) {
        return Err(format!("ctl theme back answered {answer:?}"));
    }
    if app.take_restyle().is_none() {
        return Err("going back made no new tokens".into());
    }
    let (answer, _) = app.handle_ctl("theme no such theme");
    if !answer.starts_with("error:") {
        return Err(format!("an unknown theme answered {answer:?}"));
    }
    panel_glass(app)
}

/// The night theme comes on in its time, and one picked by hand stays until the next turn.
fn daylight(app: &mut App) -> Result<(), String> {
    let start = app.themes.active_id().to_owned();
    app.apply_theme("light");
    let now = jiff::ZonedDateTime::now();
    let at =
        |hours: i64| now.checked_add(jiff::Span::new().hours(hours)).map(|t| t.strftime("%H:%M").to_string());
    let (night, day) = (at(-2).map_err(|e| e.to_string())?, at(2).map_err(|e| e.to_string())?);
    let ctx = headless_context();
    app.settings.set("appearance.theme_schedule", "times".into());
    app.settings.set("appearance.night_from", night.into());
    app.settings.set("appearance.day_from", day.into());
    app.settings_saved(&["appearance".to_owned()]);
    app.follow_daylight(&ctx);
    if app.themes.active_id() != "dark" {
        return Err(format!("it is night and the theme is {}", app.themes.active_id()));
    }
    app.apply_theme("light");
    app.settings_saved(&["appearance".to_owned()]);
    app.follow_daylight(&ctx);
    let picked = app.themes.active_id().to_owned();
    app.settings.set("appearance.theme_schedule", "off".into());
    app.settings_saved(&["appearance".to_owned()]);
    app.apply_theme(&start);
    if picked == "light" { Ok(()) } else { Err("a theme picked by hand did not stay".into()) }
}

/// Every ready-made look is put on, and the look before it brings back exactly what there was.
fn looks(app: &mut App) -> Result<(), String> {
    use lum_ui::themes::looks::LookAsk;
    let now = |app: &App| {
        let mut look = lum_core::looks::Look::default();
        look.take_settings(&app.settings);
        look.theme.insert("id".into(), app.themes.active_id().into());
        look
    };
    let start = now(app);
    let themes = app.themes.themes().len();
    let ready = app.themes_ui.strip().ready().to_vec();
    for look in ready.iter().chain(&ready) {
        let parts = look.parts();
        app.look_found(LookAsk::Apply(Box::new(look.clone()), parts), Default::default());
        let missing = look.settings.iter().find(|(k, v)| app.settings.get(k) != Some(*v));
        if missing.is_some() || !app.themes.active().name().starts_with(&look.name) {
            return Err(format!("{} did not go on: {missing:?}", look.name));
        }
        let before = app.themes_ui.strip().looks().before().cloned().ok_or("nothing was kept")?;
        let parts = before.parts();
        app.look_found(LookAsk::Apply(Box::new(before), parts), Default::default());
        if now(app) != start {
            return Err(format!("{} left something behind", look.name));
        }
    }
    if app.themes.themes().len() != themes + ready.len() {
        return Err("a look used twice made its theme twice".into());
    }
    app.take_restyle();
    Ok(())
}

/// Luminescent's own glass follows the setting, and performance mode turns it off.
fn panel_glass(app: &mut App) -> Result<(), String> {
    let before =
        (app.settings.get("ui.panel_glass").cloned(), app.settings.get("ui.performance_mode").cloned());
    app.settings.set("ui.panel_glass", true.into());
    let on = app.glass();
    app.settings.set("ui.performance_mode", true.into());
    let performance = app.glass();
    for (key, value) in [("ui.panel_glass", before.0), ("ui.performance_mode", before.1)] {
        app.settings.set(key, value.unwrap_or(false.into()));
    }
    if !on.on("panels") || on.alpha("panels", 1.0) >= 1.0 {
        return Err(format!("panel glass on made no glass panels: {on:?}"));
    }
    if !performance.kinds.is_empty() {
        return Err(format!("performance mode left glass on: {performance:?}"));
    }
    Ok(())
}

/// The dashboard drawn without windows: a box with a heading and an item, the page open on it, the item in the
/// palette and the tray, and a group with nothing in it run without trouble.
fn dashboard(app: &mut App) -> Result<(), String> {
    use serde_json::json;
    let tab = app.dashboard.add_tab("Smoke", 96, 232, "", "");
    app.dashboard.add_item(&tab, lum_core::dashboard::DashboardStore::blank_item("heading", "Things"), -1);
    let mut item = lum_core::dashboard::DashboardStore::blank_item("item", "Say hello");
    item.insert("path".into(), json!("echo"));
    item.insert("hotkey".into(), json!("ctrl+alt+9"));
    app.dashboard.add_item(&tab, item, -1);
    let group = lum_core::dashboard::DashboardStore::blank_item("group", "Nothing yet");
    app.dashboard.add_item(&tab, group, -1);
    app.open_overlay("dashboard");
    let ctx = headless_context();
    // the first frame of an open is still fading in and paints nothing
    let mut drawn = 0;
    for _ in 0..3 {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        drawn = ctx.tessellate(output.shapes, output.pixels_per_point).len();
    }
    if drawn == 0 {
        return Err("the dashboard drew nothing".into());
    }
    if !app.dashboard_palette_entries().iter().any(|e| e.id.starts_with("item:") && e.label == "Say hello") {
        return Err("the item is not in the command palette".into());
    }
    let has_menu = app
        .tray_menu()
        .iter()
        .any(|m| matches!(m, lum_platform::tray::MenuItem::Sub { text, .. } if text.contains("Dashboard")));
    if !has_menu {
        return Err("the tray menu has no Dashboard submenu".into());
    }
    let group_id = app
        .dashboard
        .tab(&tab)
        .and_then(|t| t.items().find(|i| i.kind() == "group").map(|i| i.id().to_owned()));
    let Some(group_id) = group_id else { return Err("the group is gone".into()) };
    app.run_dashboard_item(&group_id, None);
    app.hide_overlay();
    let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
    let _ = output;
    app.dashboard.delete_tabs(&[tab]);
    Ok(())
}

/// The Snippets, Calculator, Timers, Notes and Reminders drawn without windows: their panels opened by their actions, their pages on
/// the overlay, and a sum in the palette.
fn everyday_tools(app: &mut App) -> Result<(), String> {
    for module in ["snippets", "calculator", "timer", "notes", "reminders", "qr"] {
        if !app.host.is_running(module) {
            return Err(format!("{module} is not running"));
        }
    }
    for action in
        ["snippets:open", "calculator:toggle", "timer:new_stopwatch", "notes:toggle", "qr:clipboard"]
    {
        let answer = app.run_action(action);
        if answer != "ok" {
            return Err(format!("{action}: {answer}"));
        }
    }
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let mut shapes = 0;
        for _ in 0..3 {
            let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
            shapes = ctx.tessellate(output.shapes, output.pixels_per_point).len();
        }
        shapes
    };
    if painted(app) == 0 {
        return Err("the panels drew nothing".into());
    }
    for page in ["clipboard", "calculator", "timers", "notes", "today", "stats", "calendar"] {
        app.open_overlay(page);
        if painted(app) == 0 {
            return Err(format!("the {page} page drew nothing"));
        }
        app.hide_overlay();
        painted(app);
    }
    let live = app.host.running_refs().flat_map(|m| m.palette_live("2+3*4")).collect::<Vec<_>>();
    if !live.iter().any(|e| e.label == "= 14") {
        return Err("a sum typed into the palette gets no answer".into());
    }
    if !app.host.running_refs().flat_map(|m| m.palette_entries()).any(|e| e.id.starts_with("note:")) {
        return Err("the palette lists no notes".into());
    }
    Ok(())
}

/// The colour picker, the ruler and text grab opened by their actions on stand-in screenshots (two screens, one
/// at 2x), drawn, and closed with Esc.
fn screen_tools(app: &mut App) -> Result<(), String> {
    use lum_ui::window::{self, Screen};
    for module in ["colorpicker", "textgrab", "ruler", "screenshot"] {
        if !app.host.is_running(module) {
            return Err(format!("{module} is not running"));
        }
    }
    let ctx = headless_context();
    window::install_capture(&ctx, std::sync::Arc::new(lum_platform::capture::Fake::default()));
    let screen = |name: &str, x: f32| {
        Screen::new(name, egui::Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(640.0, 400.0)))
    };
    window::install_screens(&ctx, vec![screen("A", 0.0), screen("B", 640.0).with_scale(2.0)]);
    let drawn = |app: &mut App| {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    // other tools' panels may still be fading out: count once things are still
    let settled = |app: &mut App| (0..5).map(|_| drawn(app)).last().unwrap_or(0);
    // a frozen screen is a picture of its own: shapes alone also change with a card that comes or goes
    let pictures = |app: &mut App, events: &[egui::Event]| {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        let drawn = ctx.tessellate(output.shapes, output.pixels_per_point);
        let of_its_own = |p: &&egui::ClippedPrimitive| matches!(&p.primitive, egui::epaint::Primitive::Mesh(m) if m.texture_id != egui::TextureId::default());
        drawn.iter().filter(of_its_own).count()
    };
    // where there is no snippets folder yet, the question about it is still up from before and takes the first Esc
    pictures(app, &[key(egui::Key::Escape, egui::Modifiers::NONE)]);
    for action in ["colorpicker:pick", "ruler:measure", "textgrab:grab", "screenshot:area"] {
        settled(app);
        let before = pictures(app, &[]);
        let answer = app.run_action(action);
        if answer != "ok" {
            return Err(format!("{action}: {answer}"));
        }
        let mut shown = 0;
        for _ in 0..100 {
            shown = pictures(app, &[]);
            // one for each of the two screens
            if shown >= before + 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if shown < before + 2 {
            return Err(format!("{action} showed no frozen screens"));
        }
        pictures(app, &[key(egui::Key::Escape, egui::Modifiers::NONE)]);
        settled(app);
        if pictures(app, &[]) > before {
            return Err(format!("Esc left {action}'s frozen screens behind"));
        }
    }
    // every snapper spot is an action, so the palette lists it
    for action in ["snapper:snap_left", "snapper:snap_maximise", "snapper:tile"] {
        if app.actions.find(action).is_err() {
            return Err(format!("{action} is not an action"));
        }
    }
    // the doodle: the blackboard puts its overlays up, panic takes them down again
    if !app.host.is_running("doodle") {
        return Err("doodle is not running".into());
    }
    let before = settled(app);
    app.run_action("doodle:blackboard");
    if settled(app) <= before {
        return Err("the doodle's blackboard drew nothing".into());
    }
    app.run_action("doodle:panic");
    if settled(app) > before {
        return Err("panic left the doodle's overlays up".into());
    }
    Ok(())
}

/// The Settings page drawn section by section: every shown field gets a widget, and applying what changed does
/// not trouble the app.
fn settings_page(app: &mut App) -> Result<(), String> {
    app.open_settings("");
    let ctx = headless_context();
    let pass = |app: &mut App| {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    pass(app);
    let sections: Vec<(String, usize)> = app
        .settings
        .schema()
        .sections
        .iter()
        .map(|s| (s.key.clone(), s.fields.iter().filter(|f| lum_ui::settings::model::is_shown(f)).count()))
        .collect();
    for (key, shown) in sections {
        app.settings_ui.open_section(&key);
        pass(app);
        if pass(app) == 0 {
            return Err(format!("the {key} section drew nothing"));
        }
        let drawn = app.settings_ui.drawn().len();
        if drawn != shown {
            return Err(format!("the {key} section drew {drawn} of its {shown} settings"));
        }
    }
    app.settings_saved(&["general".to_owned()]);
    pass(app);
    app.hide_overlay();
    pass(app);
    Ok(())
}

/// The engine runs on its thread: an event from the bus reaches an event trigger, which sets a variable; a
/// Hotkey trigger is offered to the app; switching the workspace off takes it away again.
fn automation(app: &mut App) -> Result<(), String> {
    use serde_json::json;
    let auto = app.automation().ok_or("the engine did not start")?;
    let example = auto.read(|e| {
        lum_automation::doc::workspaces(e.doc())
            .iter()
            .any(|w| w["name"] == "Example" && w["enabled"] == false)
    });
    if !example {
        return Err("the first start should bring the Example workspace, switched off".into());
    }
    let wid = auto.with(|e| {
        let wid = e.add_workspace("Smoke", None);
        if let Some(ws) = lum_automation::doc::workspace_mut(e.doc_mut(), &wid) {
            ws["nodes"] = json!([
                {"id": "ev", "type": "event", "fields": {"event": "overlay.opened", "filter": ""}},
                {"id": "set", "type": "var_set", "fields": {"name": "smoke", "value": "{input}"}},
                {"id": "key", "type": "hotkey", "fields": {"combo": "ctrl+alt+shift+f12"}}
            ]);
            ws["wires"] = json!([{"id": "w1", "src": ["ev", "out:fire"], "dst": ["set", "in:run"]}]);
        }
        e.replaced(&wid);
        wid
    });
    app.emit("overlay.opened", "dashboard");
    let auto = app.automation().ok_or("the engine went away")?;
    let mut got = String::new();
    for _ in 0..500 {
        got = auto.read(|e| e.get_var("smoke"));
        if !got.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if got != "dashboard" {
        return Err(format!("the event trigger did not set the variable (it is {got:?})"));
    }
    if auto.read(|e| e.hotkey_nodes().len()) != 1 {
        return Err("the Hotkey trigger was not offered to the app".into());
    }
    auto.with(|e| {
        e.set_enabled(&wid, false);
        e.delete_workspace(&wid);
        e.delete_var("smoke");
    });
    app.poll();
    Ok(())
}

/// The sampler runs only while wanted and finds this process; a threshold trigger reads it through the engine's
/// host (memory above 0 % fires at once) and lets it stop again.
fn perf_sampler(app: &mut App) -> Result<(), String> {
    use lum_perf::Want;
    use serde_json::json;
    let perf = app.perf.clone();
    let seq = perf.seq();
    perf.want("smoke", Some(Want::every(0.5).with_procs(true)), None);
    let sample = perf.wait_newer(seq, Duration::from_secs(10));
    perf.want("smoke", None, None);
    let sample = sample.ok_or("no sample within 10 s")?;
    if sample.mem.total == 0 || sample.cpu.cores.is_empty() {
        return Err("the sample has no memory or cores".into());
    }
    let procs = sample.procs.as_ref().ok_or("processes were asked for but not read")?;
    if !procs.iter().any(|p| p.pid == std::process::id()) {
        return Err(format!("this process is not among the {} found", procs.len()));
    }
    let auto = app.automation().ok_or("the engine did not start")?;
    let wid = auto.with(|e| {
        let wid = e.add_workspace("Smoke levels", None);
        if let Some(ws) = lum_automation::doc::workspace_mut(e.doc_mut(), &wid) {
            ws["nodes"] = json!([
                {"id": "lv", "type": "threshold", "fields": {"metric": "ram", "op": "above", "value": 0, "for_s": 0}},
                {"id": "set", "type": "var_set", "fields": {"name": "smoke_ram", "value": "{input}"}}
            ]);
            ws["wires"] = json!([{"id": "w1", "src": ["lv", "out:crossed"], "dst": ["set", "in:run"]}]);
        }
        e.replaced(&wid);
        wid
    });
    let mut got = String::new();
    for _ in 0..1000 {
        got = auto.read(|e| e.get_var("smoke_ram"));
        if !got.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    auto.with(|e| {
        e.set_enabled(&wid, false);
        e.delete_workspace(&wid);
        e.delete_var("smoke_ram");
    });
    app.poll();
    match got.parse::<f64>() {
        Ok(v) if v > 0.0 && v <= 100.0 => Ok(()),
        _ => Err(format!("the threshold trigger did not fire with the memory reading (got {got:?})")),
    }
}

/// Performance's window, the HUD and the System Monitor panel open from their actions, get numbers from the
/// sampler and draw; their overlay pages draw too; closing them stops asking for numbers.
fn system_modules(app: &mut App) -> Result<(), String> {
    for module in ["performance", "sysmon"] {
        if !app.host.is_running(module) {
            return Err(format!("{module} is not running"));
        }
    }
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    let seq = app.perf.seq();
    for action in ["performance:toggle", "performance:hud", "sysmon:toggle"] {
        let answer = app.run_action(action);
        if answer != "ok" {
            return Err(format!("{action}: {answer}"));
        }
    }
    painted(app);
    if app.perf.wait_newer(seq, Duration::from_secs(10)).is_none() {
        return Err("the open windows got no numbers within 10 s".into());
    }
    let after = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    if after <= before {
        return Err(format!("the windows drew nothing ({before} meshes before, {after} after)"));
    }
    for page in ["performance", "sysmon"] {
        app.open_overlay(page);
        if (0..3).map(|_| painted(app)).last().unwrap_or(0) == 0 {
            return Err(format!("the {page} page drew nothing"));
        }
        app.hide_overlay();
        painted(app);
    }
    for action in ["performance:toggle", "performance:hud", "sysmon:toggle"] {
        app.run_action(action);
    }
    (0..12).for_each(|_| {
        painted(app);
    });
    Ok(())
}

/// Hearing Guard's panel opens from its action and draws, and so does its overlay page. --smoke gives it a
/// stand-in output that hears nothing, so the real volume is never touched.
fn hearing_guard(app: &mut App) -> Result<(), String> {
    if !app.host.is_running("hearing") {
        return Err("hearing is not running".into());
    }
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    let answer = app.run_action("hearing:toggle");
    if answer != "ok" {
        return Err(format!("hearing:toggle: {answer}"));
    }
    let after = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    if after <= before {
        return Err(format!("the panel drew nothing ({before} meshes before, {after} after)"));
    }
    app.run_action("hearing:toggle");
    painted(app);
    app.open_overlay("hearing");
    if (0..3).map(|_| painted(app)).last().unwrap_or(0) == 0 {
        return Err("the hearing page drew nothing".into());
    }
    app.hide_overlay();
    painted(app);
    Ok(())
}

/// The Media panel opens from its action and draws, and so does its page; the play / pause, next and previous
/// actions run. --smoke gives the module no players, so nothing on this computer is asked or told.
fn media_controls(app: &mut App) -> Result<(), String> {
    if !app.host.is_running("media") {
        return Err("media is not running".into());
    }
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    for action in ["media:toggle", "media:play_pause", "media:next", "media:previous"] {
        let answer = app.run_action(action);
        if answer != "ok" {
            return Err(format!("{action}: {answer}"));
        }
    }
    let after = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    if after <= before {
        return Err(format!("the panel drew nothing ({before} meshes before, {after} after)"));
    }
    app.run_action("media:toggle");
    painted(app);
    app.open_overlay("media");
    if (0..3).map(|_| painted(app)).last().unwrap_or(0) == 0 {
        return Err("the media page drew nothing".into());
    }
    app.hide_overlay();
    painted(app);
    Ok(())
}

/// Opening the vault shows the create-password dialog (the stand-in folder in the throw-away data folder has no
/// vault yet) and Esc cancels it. No real vault is opened, written or deleted, and no password is derived.
fn ghost_vault(app: &mut App) -> Result<(), String> {
    if !app.host.is_running("vault") {
        return Err("vault is not running".into());
    }
    let ctx = headless_context();
    let painted = |app: &mut App, events: &[egui::Event]| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app, &[])).last().unwrap_or(0);
    let answer = app.run_action("vault:open");
    if answer != "ok" {
        return Err(format!("vault:open: {answer}"));
    }
    // the vault thread looks at the folder first; the dialog comes once it has
    let mut after = 0;
    for _ in 0..200 {
        after = painted(app, &[]);
        if after > before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if after <= before {
        return Err(format!("the create dialog drew nothing ({before} meshes before, {after} after)"));
    }
    let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
    painted(app, &[esc]);
    let closed = (0..10).map(|_| painted(app, &[])).last().unwrap_or(0);
    if closed > before {
        return Err(format!("Esc left the dialog up ({before} meshes before, {closed} after)"));
    }
    Ok(())
}

/// The panel only reads and writes when someone drops or picks a file, so opening it touches nothing.
fn metadata_stripper(app: &mut App) -> Result<(), String> {
    if !app.host.is_running("metadata") {
        return Err("metadata is not running".into());
    }
    let ctx = headless_context();
    let painted = |app: &mut App, events: &[egui::Event]| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app, &[])).last().unwrap_or(0);
    let answer = app.run_action("metadata:toggle");
    if answer != "ok" {
        return Err(format!("metadata:toggle: {answer}"));
    }
    let after = (0..3).map(|_| painted(app, &[])).last().unwrap_or(0);
    if after <= before {
        return Err(format!("the panel drew nothing ({before} meshes before, {after} after)"));
    }
    let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
    painted(app, &[esc]);
    let closed = (0..30).map(|_| painted(app, &[])).last().unwrap_or(0);
    if closed > before {
        return Err(format!("Esc left the panel up ({before} meshes before, {closed} after)"));
    }
    Ok(())
}

/// Opening the panel listens on nothing: hosting starts only when Let Atlas connect is pressed.
fn atlas_sync(app: &mut App) -> Result<(), String> {
    panel_opens_and_closes(app, "atlas_sync", "open")
}

/// The Prompt Log looks in a home of its own inside the data folder here, never at the real shell histories.
fn prompt_log(app: &mut App) -> Result<(), String> {
    panel_opens_and_closes(app, "promptlog", "open")
}

/// Keybinds reads a config inside the data folder here and talks to no Hyprland, so nothing real is read or
/// edited.
fn keybinds(app: &mut App) -> Result<(), String> {
    panel_opens_and_closes(app, "keybinds", "open")
}

/// A module's panel draws when its action opens it, and Esc closes it again.
fn caelestia(app: &mut App) -> Result<(), String> {
    panel_opens_and_closes(app, "caelestia", "open")
}

fn panel_opens_and_closes(app: &mut App, module: &str, action: &str) -> Result<(), String> {
    if !app.host.is_running(module) {
        return Err(format!("{module} is not running"));
    }
    let ctx = headless_context();
    let painted = |app: &mut App, events: &[egui::Event]| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(events), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app, &[])).last().unwrap_or(0);
    let answer = app.run_action(&format!("{module}:{action}"));
    if answer != "ok" {
        return Err(format!("{module}:{action}: {answer}"));
    }
    let after = (0..3).map(|_| painted(app, &[])).last().unwrap_or(0);
    if after <= before {
        return Err(format!("the panel drew nothing ({before} meshes before, {after} after)"));
    }
    let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
    painted(app, &[esc]);
    let closed = (0..30).map(|_| painted(app, &[])).last().unwrap_or(0);
    if closed > before {
        return Err(format!("Esc left the panel up ({before} meshes before, {closed} after)"));
    }
    Ok(())
}

/// The Boost page reads this computer's settings and draws, and the root helper sits next to the app and refuses
/// a write that is not on its list (it is run directly here, without pkexec). Game mode is left alone: on a real
/// desktop it would change the power mode and the effects.
fn boost_and_helper(app: &mut App) -> Result<(), String> {
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    let answer = app.run_action("performance:boost");
    if answer != "ok" {
        return Err(format!("performance:boost: {answer}"));
    }
    let after = (0..20)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            painted(app)
        })
        .last()
        .unwrap_or(0);
    if after <= before {
        return Err(format!("the Boost page drew nothing ({before} meshes before, {after} after)"));
    }
    app.run_action("performance:toggle");
    (0..6).for_each(|_| {
        painted(app);
    });
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let helper = me.with_file_name(format!("luminescent-helper{}", std::env::consts::EXE_SUFFIX));
    if !helper.is_file() {
        return Err(format!("{} is missing", helper.display()));
    }
    let out = std::process::Command::new(&helper)
        .args(["sysfs", "/etc/hostname", "x"])
        .output()
        .map_err(|e| format!("the helper did not start: {e}"))?;
    let said = String::from_utf8_lossy(&out.stderr);
    if out.status.code() != Some(2) || !said.starts_with("refused") {
        return Err(format!("the helper took a write that is not on its list ({:?}, {said:?})", out.status));
    }
    Ok(())
}

/// System Settings opens from its actions and draws its window and its overlay page. Nothing is applied: on a real
/// desktop that would change the screens.
fn system_settings(app: &mut App) -> Result<(), String> {
    if !app.host.is_running("syscontrol") {
        return Err("syscontrol is not running".into());
    }
    let ctx = headless_context();
    let painted = |app: &mut App| -> usize {
        let output = lum_ui::headless_pass(&ctx, input(&[]), |ui| app.show_modules(ui.ctx()));
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    let before = (0..3).map(|_| painted(app)).last().unwrap_or(0);
    let answer = app.run_action("syscontrol:displays");
    if answer != "ok" {
        return Err(format!("syscontrol:displays: {answer}"));
    }
    let after = (0..20)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            painted(app)
        })
        .last()
        .unwrap_or(0);
    if after <= before {
        return Err(format!(
            "the System Settings window drew nothing ({before} meshes before, {after} after)"
        ));
    }
    app.run_action("syscontrol:toggle");
    painted(app);
    app.open_overlay("syscontrol");
    if (0..3).map(|_| painted(app)).last().unwrap_or(0) == 0 {
        return Err("the System Settings page drew nothing".into());
    }
    app.hide_overlay();
    (0..6).for_each(|_| {
        painted(app);
    });
    Ok(())
}

/// The update check and the list read GitHub's answers from stand-in files, and a release is installed into a
/// stand-in program folder. The app's own program folder stays unknown, so nothing is swapped, started or opened.
fn updater(app: &mut App) -> Result<(), String> {
    use lum_update::{Files, Installed, Program};
    let err = |e: std::io::Error| e.to_string();
    let dir = tempfile::tempdir().map_err(err)?;
    let windows = cfg!(windows);
    let build = dir.path().join("build");
    std::fs::create_dir_all(&build).map_err(err)?;
    let program_name = if windows { "Luminescent.exe" } else { "Luminescent" };
    std::fs::write(build.join(program_name), "99.0.0").map_err(err)?;
    let archive = dir.path().join(lum_update::ASSET);
    lum_update::pack(&build, &archive, windows).map_err(err)?;
    let asset = "https://downloads.invalid/Luminescent";
    let release = |tag: &str| {
        serde_json::json!({"tag_name": tag, "published_at": "2026-12-10T10:00:00Z", "body": "**Smoke**",
            "assets": [{"name": lum_update::ASSET, "browser_download_url": asset}]})
    };
    let latest = dir.path().join("latest.json");
    let list = dir.path().join("list.json");
    std::fs::write(&latest, release("v99.0.0").to_string()).map_err(err)?;
    std::fs::write(&list, serde_json::json!([release("v1.9.21"), release("v99.0.0")]).to_string())
        .map_err(err)?;
    let net = Files::default()
        .with(lum_update::latest_api(), &latest)
        .with(lum_update::all_api(), &list)
        .with(asset, &archive);
    let net = std::sync::Arc::new(net);
    app.updates = crate::launcher::Updates::with(net.clone(), None, dir.path().to_owned());

    app.check_updates(true);
    if !app.pump_until(Duration::from_secs(10), |app| app.updates.latest.is_some()) {
        return Err("the check did not find v99.0.0".into());
    }
    let menu = format!("{:?}", app.tray_menu());
    if !menu.contains("Update now to v99.0.0") {
        return Err("the tray has no Update now entry".into());
    }
    // the way the Settings page asks: its output merged frame by frame, then handed to the app
    let mut asked = lum_ui::settings::Out::default();
    asked.merge(lum_ui::settings::Out { check_releases: true, ..Default::default() });
    asked.merge(lum_ui::settings::Out::default());
    app.settings_out(asked);
    let listed =
        |app: &App| matches!(app.settings_ui.releases(), lum_ui::settings::Releases::Got(l) if l.len() == 2);
    if !app.pump_until(Duration::from_secs(10), listed) {
        return Err(format!("the Settings list did not fill in: {:?}", app.settings_ui.releases()));
    }

    let program = Program::at(dir.path().join("apps").join("Luminescent"), windows);
    std::fs::create_dir_all(&program.dir).map_err(err)?;
    std::fs::write(program.exe(), "2.0.0").map_err(err)?;
    let release = lum_update::Release { asset: asset.to_owned(), ..Default::default() };
    let done =
        lum_update::install(&program, &release, net.as_ref(), dir.path(), std::process::id(), &mut |_| {})
            .map_err(|e| e.to_string())?;
    let new_exe = match done {
        Installed::Swapped => program.exe(),
        Installed::Script(_) => program.stage().join("new").join("Luminescent").join(program_name),
    };
    if std::fs::read_to_string(&new_exe).map_err(err)? != "99.0.0" {
        return Err("the new version did not land in the program folder".into());
    }
    app.updates = crate::launcher::Updates::new(false);
    Ok(())
}

/// The entry and every icon size land in a temp folder, nothing is written twice, and no cache program runs.
/// On Windows the Start menu shortcut needs PowerShell, so the check only proves nothing is started.
fn launcher_entry(_app: &mut App) -> Result<(), String> {
    use lum_platform::launcher_entry::Entry;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let entry = Entry {
        dir: dir.path().join("share"),
        exe,
        state: dir.path().join("desktop_win.json"),
        run_tools: false,
    };
    let first = entry.install()?;
    let again = entry.install()?;
    if cfg!(windows) {
        return if first || again { Err("a shortcut was made without PowerShell".into()) } else { Ok(()) };
    }
    if !first || again {
        return Err(format!("written {first}, then again {again}"));
    }
    for size in [16, 48, 512] {
        let icon = entry.dir.join(format!("icons/hicolor/{size}x{size}/apps/luminescent.png"));
        if !icon.is_file() {
            return Err(format!("no {size} px icon"));
        }
    }
    entry.remove();
    if entry.dir.join("applications/luminescent.desktop").exists() {
        return Err("the entry was not taken away".into());
    }
    Ok(())
}
