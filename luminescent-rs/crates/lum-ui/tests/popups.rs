//! The command palette and the hotkey cheat sheet: pictures in Dark and Light, and how the palette searches,
//! moves, fills and runs. Pictures are compared on Linux only, like `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_ui::Tokens;
use lum_ui::cheatsheet::{CheatSheet, Group};
use lum_ui::palette::{Entry, Palette};

fn index() -> Vec<Entry> {
    vec![
        Entry::new("page:dashboard", "Open Dashboard", "Luminescent", "page"),
        Entry::new("page:themes", "Open Themes", "Luminescent", "page"),
        Entry::new("act:timer:stopwatch", "New stopwatch", "Timer / Stopwatch · Ctrl+Alt+T", "action"),
        Entry::new("act:timer:countdown", "New countdown · 25:00", "Timer / Stopwatch", "action"),
        Entry::new("act:reminders:new", "Remind me at a time…", "Reminders · Ctrl+Alt+R", "action"),
        Entry::new("theme:dark", "Theme: Dark", "active", "theme"),
        Entry::new("theme:light", "Theme: Light", "theme", "theme"),
        Entry::new("settings:timer", "Settings › Timer / Stopwatch", "settings", "settings"),
        Entry::new("lum:Reset stuck keys", "Reset stuck keys", "Luminescent", "luminescent"),
    ]
}

struct State {
    palette: Palette,
    light: bool,
    ready: bool,
    ran: Vec<Entry>,
}

fn setup(ctx: &egui::Context, light: bool) {
    lum_platform::apps::no_icons();
    lum_ui::fonts::install(ctx);
    lum_ui::Motion::off().install(ctx);
    if light { Tokens::light() } else { Tokens::dark() }.install(ctx);
}

fn palette(dir: &tempfile::TempDir, light: bool, text: &str) -> Harness<'static, State> {
    let mut palette = Palette::new(dir.path().join("palette.json"));
    palette.open(index(), text, None);
    let builder = Harness::builder().with_size([1000.0, 800.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                setup(ui.ctx(), state.light);
                state.ready = true;
            }
            if let Some(entry) = state.palette.show(ui.ctx(), &|_| Vec::new()) {
                state.ran.push(entry);
            }
        },
        State { palette, light, ready: false, ran: Vec::new() },
    )
}

fn photograph<S>(harness: &mut Harness<'_, S>, name: &str) {
    harness.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        harness.snapshot_options(name, &options);
    }
}

#[test]
fn palette_dark() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut palette(&dir, false, "time"), "palette_dark");
}

#[test]
fn palette_light() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut palette(&dir, true, ""), "palette_light");
}

#[test]
fn typing_narrows_the_list_and_enter_runs_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "");
    harness.run();
    assert_eq!(harness.state().palette.results().len(), 9);
    harness.event(egui::Event::Text("stopw".into()));
    harness.run();
    assert_eq!(harness.state().palette.results()[0].id, "act:timer:stopwatch");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().ran[0].id, "act:timer:stopwatch");
    assert!(!harness.state().palette.is_open());
    harness.state().palette.flush();
    let saved = std::fs::read_to_string(dir.path().join("palette.json")).unwrap();
    assert_eq!(saved, r#"{"recent": ["act:timer:stopwatch"]}"#);
}

#[test]
fn arrows_move_tab_fills_and_esc_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "open");
    harness.run();
    harness.key_press(Key::ArrowDown);
    harness.run();
    harness.key_press_modifiers(Modifiers::NONE, Key::Tab);
    harness.run();
    let filled = harness.state().palette.text().to_owned();
    assert!(filled.starts_with("Open "), "{filled}");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().palette.is_open());
    assert!(harness.state().ran.is_empty());
}

#[test]
fn a_search_without_a_match_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "zzqx");
    harness.run();
    harness.get_by_label_contains("Nothing matches");
}

#[test]
fn the_selection_follows_a_mouse_that_moves() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "");
    harness.run();
    let rows = harness.state().palette.results().to_vec();
    let at = harness.get_by_label(&rows[3].label).rect().center();
    harness.hover_at(at);
    harness.run();
    harness.hover_at(at + egui::vec2(3.0, 2.0));
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().ran[0].id, rows[3].id);
}

#[test]
fn the_recent_come_back_first() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("palette.json"), r#"{"recent": ["theme:light"]}"#).unwrap();
    let mut harness = palette(&dir, false, "");
    harness.run();
    assert_eq!(harness.state().palette.results()[0].id, "theme:light");
}

#[test]
fn open_windows_come_in_go_away_and_come_here() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "");
    harness.run();
    harness.key_press(Key::ArrowDown);
    harness.run();
    let on = harness.state().palette.results()[1].id.clone();
    let window = |id: &str, title: &str, hint: &str| Entry::new(format!("win:{id}"), title, hint, "window");
    harness.state_mut().palette.add(vec![
        window("0xa", "The Rust Book - Mozilla Firefox", "firefox · workspace 2"),
        window("0xb", "cargo test", "kitty · workspace 1"),
        window("0xc", "Song - Spotify", "Spotify · scratchpad"),
    ]);
    harness.run();
    let results = harness.state().palette.results().to_vec();
    assert_eq!(results[0].id, "win:0xa", "the windows are above the pages");
    assert_eq!(results[4].id, on);
    harness.key_press(Key::ArrowUp);
    harness.key_press(Key::ArrowUp);
    harness.run();
    photograph(&mut harness, "palette_windows_dark");
    // Delete closes the one that is selected (Spotify) and the list goes on
    harness.key_press(Key::Delete);
    harness.run();
    let closed = harness.state_mut().palette.take_closed();
    assert_eq!(closed.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["win:0xc"]);
    assert!(harness.state().palette.is_open());
    assert!(harness.state().palette.results().iter().all(|e| e.id != "win:0xc"));

    harness.event(egui::Event::Text("kitty".into()));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    harness.run();
    assert_eq!(harness.state().ran[0].id, "winhere:0xb");
    harness.state().palette.flush();
    assert!(!dir.path().join("palette.json").exists(), "a window is not remembered");
}

struct Sheet {
    sheet: CheatSheet,
    light: bool,
    ready: bool,
}

fn groups() -> Vec<Group> {
    let rows = |list: &[(&str, &str)]| list.iter().map(|(l, c)| ((*l).to_owned(), (*c).to_owned())).collect();
    vec![
        Group {
            name: "Overlay & Interface".into(),
            on: true,
            rows: rows(&[
                ("Open Luminescent", "ctrl+shift+space"),
                ("Command palette", "ctrl+alt+space"),
                ("Hotkey cheat sheet", "ctrl+alt+/"),
            ]),
        },
        Group { name: "Notes".into(), on: true, rows: rows(&[("Show / hide Notes", "ctrl+alt+n")]) },
        Group { name: "Screen Doodle".into(), on: false, rows: rows(&[("Hold to draw", "alt")]) },
        Group {
            name: "Timer / Stopwatch".into(),
            on: true,
            rows: rows(&[
                ("New stopwatch", "ctrl+alt+t"),
                ("A label long enough to wrap onto a second line", "f9"),
            ]),
        },
        Group { name: "General".into(), on: true, rows: rows(&[("Quit all", "ctrl+u")]) },
    ]
}

fn sheet(light: bool, toggle: bool) -> Harness<'static, Sheet> {
    let mut sheet = CheatSheet::default();
    sheet.open(groups(), Vec::new(), toggle);
    let builder = Harness::builder().with_size([1600.0, 900.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut Sheet| {
            if !state.ready {
                setup(ui.ctx(), state.light);
                state.ready = true;
            }
            state.sheet.show(ui.ctx());
        },
        Sheet { sheet, light, ready: false },
    )
}

#[test]
fn cheat_sheet_dark() {
    photograph(&mut sheet(false, false), "cheatsheet_dark");
}

#[test]
fn cheat_sheet_light_toggle_mode() {
    photograph(&mut sheet(true, true), "cheatsheet_light");
}

#[test]
fn esc_closes_the_cheat_sheet_only_in_toggle_mode() {
    let mut hold = sheet(false, false);
    hold.run();
    hold.key_press(Key::Escape);
    hold.run();
    assert!(hold.state().sheet.is_open(), "hold mode goes when the keys are let go");
    let mut toggle = sheet(false, true);
    toggle.run();
    toggle.key_press(Key::Escape);
    toggle.run();
    assert!(!toggle.state().sheet.is_open());
}

struct Messages {
    toasts: lum_ui::toast::Toasts,
    look: lum_ui::toast::Look,
    alerts: lum_ui::alert::Alerts,
    light: bool,
    ready: bool,
    copied: Vec<String>,
}

fn messages(light: bool) -> Harness<'static, Messages> {
    use lum_ui::toast::{Look, Toasts};
    let mut toasts = Toasts::default();
    // the glow in Dark, the stripe in Light; the theme previews show the other styles
    let look = Look { style: if light { "stripe" } else { "glow" }.into(), ..Look::default() };
    toasts.push("Theme: Dark", "", 60_000, &look);
    toasts.push("Calculator", "12 * 7 = 84  (copied)", 60_000, &look);
    toasts.push("Luminescent error", "The overlay was rebuilt to recover.", 60_000, &look);
    toasts.push("⚠ Disk nearly full", "Only 2 GB are left on /home.", 60_000, &look);
    let long = "A long message that goes on. ".repeat(60);
    toasts.push("Reminders", &long, 60_000, &look);
    let mut alerts = lum_ui::alert::Alerts::default();
    alerts.show_alert(
        "CPU is hot",
        "The processor is at 92 °C. Close something heavy or let it cool down.",
        "warning",
        0.0,
        None,
    );
    let builder = Harness::builder().with_size([1400.0, 900.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut Messages| {
            if !state.ready {
                setup(ui.ctx(), state.light);
                state.ready = true;
            }
            let screen = ui.ctx().content_rect();
            let out = state.toasts.show(ui.ctx(), &state.look, screen, &[]);
            state.copied.extend(out.copy);
            state.alerts.show(ui.ctx());
        },
        Messages { toasts, look, alerts, light, ready: false, copied: Vec::new() },
    )
}

#[test]
fn notification_cards_and_the_warning_dark() {
    photograph(&mut messages(false), "messages_dark");
}

#[test]
fn notification_cards_and_the_warning_light() {
    photograph(&mut messages(true), "messages_light");
}

#[test]
fn got_it_closes_the_warning_and_a_right_click_copies_a_card() {
    let mut harness = messages(false);
    harness.run();
    harness.get_by_label("Got it").click();
    harness.run();
    assert!(harness.state().alerts.is_empty());
    let card = harness.get_by_label("Theme: Dark").rect().center();
    harness.hover_at(card);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: card,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
    assert_eq!(harness.state().copied, ["Theme: Dark"]);
}

#[test]
fn the_quit_question_answers_once() {
    use lum_ui::dialog::{AskDialog, DialogWindow, Outcome};
    struct Q {
        window: DialogWindow,
        answers: Vec<Outcome>,
        ready: bool,
    }
    let dialog = AskDialog::confirm(
        egui::Id::unique("q"),
        "Quit Luminescent",
        "Close Luminescent and every module?",
        "Quit",
        "Cancel",
        false,
    );
    let mut harness = Harness::builder().with_size([900.0, 600.0]).build_ui_state(
        |ui, q: &mut Q| {
            if !q.ready {
                setup(ui.ctx(), false);
                q.ready = true;
            }
            let outcome = q.window.show(ui.ctx());
            if outcome != Outcome::Open {
                q.answers.push(outcome);
            }
        },
        Q { window: DialogWindow::new(dialog, None), answers: Vec::new(), ready: false },
    );
    harness.run();
    harness.get_by_label("Quit").click();
    harness.run();
    assert_eq!(harness.state().answers, [Outcome::Accepted("Quit".into())]);
}

#[test]
fn the_chosen_row_is_always_in_sight() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = palette(&dir, false, "");
    let many = (0..50).map(|n| Entry::new(format!("n:{n}"), format!("Row number {n:02}"), "x", "note"));
    harness.state_mut().palette.open(many.collect(), "", None);
    harness.run();
    let seen = |h: &Harness<'_, State>, label: &str| {
        h.query_by_label(label).is_some_and(|n| {
            let r = n.rect();
            r.min.y > 180.0 && r.max.y < 180.0 + 460.0
        })
    };
    assert!(seen(&harness, "Row number 00"));
    for _ in 0..3 {
        harness.key_press(Key::PageDown);
        harness.run();
    }
    assert!(seen(&harness, "Row number 24"), "three pages down");
    assert!(!seen(&harness, "Row number 00"));
    harness.event(egui::Event::Text("row".into()));
    harness.run();
    assert!(seen(&harness, "Row number 00"), "a new search starts at its first result");
}

/// More hotkeys than fit in rows: they go into columns, and what is still too much is said and can be scrolled to.
#[test]
fn a_full_cheat_sheet_leaves_nothing_out() {
    let group = |n: usize, rows: usize| Group {
        name: format!("Module {n}"),
        on: true,
        rows: (0..rows).map(|r| (format!("Hotkey {n}.{r}"), format!("ctrl+alt+f{}", r + 1))).collect(),
    };
    let mut harness = sheet(false, true);
    let mut list: Vec<Group> = (0..14).map(|n| group(n, [2, 9, 3, 5][n % 4])).collect();
    harness.state_mut().sheet.open(list.clone(), Vec::new(), true);
    photograph(&mut harness, "cheatsheet_columns");
    list.extend((14..30).map(|n| group(n, 7)));
    harness.state_mut().sheet.open(list, Vec::new(), true);
    photograph(&mut harness, "cheatsheet_more");
    harness.event(egui::Event::Text("module 29".into()));
    photograph(&mut harness, "cheatsheet_search");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().sheet.is_open(), "the first Esc empties the search");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().sheet.is_open());
}

#[test]
fn keys_do_not_close_a_warning_that_just_came_up() {
    let mut alerts = lum_ui::alert::Alerts::default();
    alerts.show_alert("CPU is hot", "", "warning", 0.0, None);
    let mut harness = Harness::builder().with_size([1000.0, 700.0]).with_step_dt(0.1).build_ui_state(
        |ui, alerts: &mut lum_ui::alert::Alerts| {
            setup(ui.ctx(), false);
            alerts.show(ui.ctx());
        },
        alerts,
    );
    harness.step();
    harness.key_press(Key::Space);
    harness.step();
    assert!(!harness.state().is_empty(), "that space was meant for something else");
    harness.run_steps(10);
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert!(harness.state().is_empty());
}

#[test]
fn an_update_counts_up_on_one_card() {
    let mut harness = messages(false);
    harness.state_mut().toasts.clear();
    harness.state_mut().alerts = Default::default();
    for (text, done) in [("Getting 2.0.7…", 0.0), ("Downloading… 65 %", 0.65)] {
        let look = harness.state().look.clone();
        let toasts = &mut harness.state_mut().toasts;
        toasts.upsert("update", "Updating Luminescent", text, Some(done), 3000, &look);
    }
    photograph(&mut harness, "update_card_dark");
}

#[test]
fn what_is_new_is_drawn_as_the_changelog_is_meant() {
    use lum_ui::dialog::{AskDialog, Icon, Outcome};
    let log = "# Changelog\n\n## 2.0.6\n\n* **One thing** that is new and that\n  goes on over two lines in the \
               file, as\n  every line there does.\n* **Another.** With a word on it.\n\n## 2.0.5\n\n* An older one.\n";
    let text = lum_update::changes_markdown(log, "2.0.4");
    let id = egui::Id::unique("news");
    let mut dialog = AskDialog::message(id, "What is new in Luminescent 2.0.6", &text, Icon::None).markdown();
    let mut ready = false;
    let builder = Harness::builder().with_size([760.0, 460.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut harness = builder.build_ui(move |ui| {
        if !std::mem::replace(&mut ready, true) {
            setup(ui.ctx(), false);
        }
        assert_eq!(dialog.show(ui.ctx()), Outcome::Open);
    });
    harness.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        harness.snapshot_options("whats_new_dark", &options);
    }
}
