//! The Settings page: a widget for every field of both systems' schema dumps, what Save & Apply writes,
//! search, pins, the hotkey recorder and its clash warnings, profiles, module buttons, small sizes, and a picture
//! of every section in Dark and Light (compared on Linux only, like `snapshots.rs`).

#![allow(clippy::unwrap_used)]

use std::path::Path;

use egui::{Event, Key, Modifiers, Rect, pos2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions, SnapshotResults};
use lum_core::settings::{DefaultPlaces, FieldType, Schema, Settings, SettingsFiles};
use lum_ui::settings::model::{Control, control_of};
use lum_ui::settings::{Env, ModuleInfo, Out, SettingsUi};
use lum_ui::themes::demo::{Demo, Look};

struct State {
    demo: Demo,
    settings: Settings,
    ui: SettingsUi,
    outs: Vec<Out>,
    module: Option<ModuleInfo>,
    others: Vec<(String, String)>,
}

fn files(dir: &Path) -> SettingsFiles {
    SettingsFiles {
        settings: dir.join("settings.json"),
        profiles: dir.join("profiles.json"),
        profiles_dir: dir.join("profiles"),
    }
}

fn state(dir: &Path, look: Look, schema: &'static Schema) -> State {
    let mut settings = Settings::open(files(dir), schema, DefaultPlaces::placeholders());
    let mut n = 0;
    settings.set_id_source(move || {
        n += 1;
        format!("profile{n}")
    });
    State {
        demo: Demo::new(dir, look),
        settings,
        ui: SettingsUi::with_schema(schema, dir.join("picker.json"), dir.join("colours.json")),
        outs: Vec::new(),
        module: None,
        others: Vec::new(),
    }
}

fn harness_with(state: State, size: [f32; 2], render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let harness = builder.build_ui_state(
        |ui, state: &mut State| {
            let ctx = ui.ctx().clone();
            state.demo.ready(&ctx);
            let State { settings, ui: page, outs, module, others, .. } = state;
            let key_user = |combo: &str| others.iter().find(|(c, _)| c == combo).map(|(_, w)| w.clone());
            let key_list = || others.clone();
            let info = |key: &str| module.clone().filter(|m| m.title.to_lowercase() == key);
            let env = Env {
                key_user: &key_user,
                dashboard_keys: &key_list,
                module: &info,
                themes: &|| vec![("light".to_owned(), "Light".to_owned())],
                items: &|| vec![("i1".to_owned(), "Tools › Firefox".to_owned())],
                notes: &|| vec![("n1".to_owned(), "Shopping".to_owned())],
                version: "2.0.0-test",
                today: "2026-11-27",
                now: jiff::civil::date(2026, 11, 27).at(14, 30, 0, 0),
                can_update: false,
            };
            // the overlay's panel is what paints behind the page
            let tokens = lum_ui::Tokens::of(&ctx);
            ui.painter().rect_filled(ui.max_rect(), 0.0, tokens.p.bg_base);
            let near = Rect::from_min_size(pos2(0.0, 0.0), ui.max_rect().size());
            outs.push(page.page_ui(ui, near, settings, &env));
        },
        state,
    );
    harness.ctx.options_mut(|o| o.input_options.max_double_click_delay = 5.0);
    harness
}

fn harness(dir: &tempfile::TempDir, size: [f32; 2]) -> Harness<'static, State> {
    harness_with(state(dir.path(), Look::Dark, Schema::get()), size, false)
}

fn saved(h: &Harness<'_, State>) -> Option<Vec<String>> {
    h.state().outs.iter().rev().find_map(|o| o.saved.as_ref().map(|s| s.changed.clone()))
}

fn settle(h: &mut Harness<'_, State>) {
    for _ in 0..40 {
        h.step();
    }
    h.run();
}

fn check<'a>(h: &'a Harness<'_, State>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::Role::Switch, label)
}

/// Clicks a switch wherever on the page it is.
fn flip(h: &mut Harness<'_, State>, label: &str) {
    check(h, label).scroll_to_me();
    settle(h);
    check(h, label).click();
    h.run();
}

/// Clicks the `n`th Record button of the page.
fn record(h: &mut Harness<'_, State>, n: usize) {
    h.get_all_by_label_contains("Record").nth(n).unwrap().scroll_to_me();
    settle(h);
    h.get_all_by_label_contains("Record").nth(n).unwrap().click();
    h.run();
}

fn leak(json: &str) -> &'static Schema {
    Box::leak(Box::new(Schema::parse(json).unwrap()))
}

#[test]
fn every_field_of_both_schema_dumps_gets_a_widget() {
    for dump in ["settings_schema.linux.json", "settings_schema.windows.json"] {
        let path = format!("{}/../../fixtures/{dump}", env!("CARGO_MANIFEST_DIR"));
        let schema = leak(&std::fs::read_to_string(path).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness_with(state(dir.path(), Look::Dark, schema), [1000.0, 700.0], false);
        let mut seen = 0;
        for section in &schema.sections {
            h.state_mut().ui.open_section(&section.key);
            settle(&mut h);
            let drawn: Vec<(String, Control)> = h.state().ui.drawn().to_vec();
            for field in &section.fields {
                let full = format!("{}.{}", section.key, field.key);
                let found = drawn.iter().find(|(key, _)| *key == full);
                // the list of the bar's pages is edited in Navigation bar, which these dumps do not have
                if field.kind == FieldType::Hidden || full == "ui.nav_order" {
                    assert!(found.is_none(), "{dump}: {full} is hidden but was drawn");
                    continue;
                }
                let (_, control) = found.unwrap_or_else(|| panic!("{dump}: {full} has no widget"));
                assert_eq!(Some(*control), control_of(&section.key, field), "{dump}: {full}");
                seen += 1;
            }
        }
        assert!(seen > 240, "{dump}: only {seen} fields were drawn");
    }
}

#[test]
fn the_options_only_the_rust_app_has_are_on_the_page_and_found_by_search() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    h.state_mut().ui.open_section("appearance");
    settle(&mut h);
    let drawn: Vec<(String, Control)> = h.state().ui.drawn().to_vec();
    let kind = |key: &str| drawn.iter().find(|(k, _)| k == key).map(|(_, c)| *c);
    assert_eq!(kind("appearance.keep_shades"), Some(Control::Switch));
    assert_eq!(kind("appearance.gif_speed"), Some(Control::Choice));
    check(&h, "Keep my colour in the shades");
    h.state_mut().ui.open_section("general");
    settle(&mut h);
    check(&h, "Enter saves and closes");
    // their defaults are the ones the person asked for
    let settings = &h.state().settings;
    assert!(settings.get_bool("appearance.keep_shades", false));
    assert!(settings.get_bool("general.enter_saves", false));
    assert_eq!(settings.get_f64("appearance.gif_speed"), Some(1.0));
}

#[test]
fn the_look_settings_reach_the_tokens_and_odd_values_are_cleaned() {
    use lum_ui::Tokens;
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::open(files(dir.path()), Schema::get(), DefaultPlaces::placeholders());
    let tokens = |settings: &Settings| Tokens::with_settings(lum_ui::Palette::dark(), settings);
    let fresh = tokens(&settings);
    assert!(fresh.enter_saves);
    assert_eq!(fresh.gif_speed, 1.0);
    settings.set("general.enter_saves", serde_json::json!(false));
    // a hand-written whole number, one that is too fast, and one that is not a number
    settings.set("appearance.gif_speed", serde_json::json!(2));
    let t = tokens(&settings);
    assert!(!t.enter_saves);
    assert_eq!(t.gif_speed, 2.0);
    settings.set("appearance.gif_speed", serde_json::json!(40));
    assert_eq!(tokens(&settings).gif_speed, 4.0);
    settings.set("appearance.gif_speed", serde_json::json!(0));
    assert_eq!(tokens(&settings).gif_speed, 0.0, "Paused");
    settings.set("appearance.gif_speed", serde_json::json!("fast"));
    assert_eq!(tokens(&settings).gif_speed, 1.0);
}

#[test]
fn nothing_is_left_to_repaint_once_the_sections_are_built() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    // `run` fails when the page keeps asking for frames
    for _ in 0..40 {
        h.step();
    }
    h.run();
}

#[test]
fn saving_writes_what_the_python_app_would() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::fs::read_to_string(format!(
        "{}/../../fixtures/sample_home/settings.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    std::fs::write(dir.path().join("settings.json"), &original).unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    let before = h.state().settings.all().clone();
    settle(&mut h);

    flip(&mut h, "Show notifications");
    h.get_by_label("Save & Apply").click();
    h.run();
    assert_eq!(saved(&h), Some(vec!["general".to_owned()]), "only the General section changed");

    // the same values as before but for the one the person changed, with hotkeys written the way Python's
    // normaliser writes them ("super" is "windows" there)
    let mut expected = before;
    expected["general"]["tray_messages"] = serde_json::json!(false);
    if cfg!(windows) {
        // the sample is from Linux; "bash" is not a choice here, so saving puts the default
        for section in expected.values_mut() {
            if section["shell"] == "bash" {
                section["shell"] = serde_json::json!("cmd");
            }
        }
    }
    for section in Schema::get().sections.iter() {
        for field in section.fields.iter().filter(|f| f.kind == FieldType::Hotkey) {
            let value = expected[&section.key][&field.key].as_str().unwrap().to_owned();
            expected[&section.key][&field.key] =
                serde_json::json!(lum_platform::hotkeys::keys::normalize(&value));
        }
    }
    let written = std::fs::read_to_string(dir.path().join("settings.json")).unwrap();
    let on_disk: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(on_disk, serde_json::Value::Object(expected));
    assert!(written.starts_with("{\n  \""), "indented by two like json.dump(indent=2)");
}

#[test]
fn undo_puts_back_what_was_saved_and_reset_page_goes_to_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    assert!(h.query_by_label("1 UNSAVED CHANGE").is_some());
    h.get_by_label("Undo changes").click();
    h.run();
    assert!(h.query_by_label("CHANGES UNDONE").is_some());
    assert!(h.state().settings.get_bool("general.tray_messages", false));

    h.state_mut().settings.set("general.tray_messages", serde_json::json!(false));
    h.state_mut().settings.save_quiet().unwrap();
    h.run();
    h.get_by_label("Reset page").click();
    h.run();
    assert!(h.query_by_label("1 UNSAVED CHANGE").is_none(), "it asks first");
    h.query_all_by_label("Reset page").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("1 UNSAVED CHANGE").is_some(), "the default differs from the stored value");
}

#[test]
fn one_setting_goes_back_to_its_default_from_its_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    let row = check(&h, "Show notifications").rect();
    h.get_by_label("Reset Show notifications").click();
    h.run();
    assert!(h.query_by_label("ALL SAVED").is_some(), "its default is what was saved");
    h.hover_at(row.center());
    h.run();
    assert!(h.query_by_label("Reset Show notifications").is_none(), "nothing to put back");
}

#[test]
fn the_count_lists_the_changes_and_ctrl_s_saves_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    h.get_by_label("1 UNSAVED CHANGE").click();
    h.run();
    h.get_by_label_contains("Show notifications:  on → off");
    h.key_press(Key::Escape);
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, Key::S);
    h.run();
    assert!(h.query_by_label("SAVED AND APPLIED").is_some());
}

#[test]
fn a_search_lists_hits_of_every_section_and_enter_goes_to_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::CTRL, Key::F);
    h.run();
    // a choice's name, with its words the other way round
    h.get_by_label("Search settings").type_text("right top");
    h.run();
    h.run();
    let drawn: Vec<String> = h.state().ui.drawn().iter().map(|(k, _)| k.clone()).collect();
    assert!(drawn.contains(&"general.toast_position".to_owned()), "{drawn:?}");
    let sections: std::collections::HashSet<&str> =
        drawn.iter().filter_map(|k| k.split_once('.')).map(|(s, _)| s).collect();
    assert!(sections.len() > 1, "{sections:?}");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    h.get_by_label_contains("All results").click();
    h.run();
    assert!(h.query_by_label_contains("All results").is_none());
}

#[test]
fn search_hides_other_sections_and_counts_matches() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    assert!(h.query_by_role_and_label(egui::Role::Button, "Notes").is_some());
    let search = h.get_by_label("Search settings");
    search.focus();
    h.run();
    h.get_by_label("Search settings").type_text(if cfg!(windows) { "registry" } else { "autostart" });
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(egui::Role::Button, "General").is_some());
    assert!(
        h.query_by_role_and_label(egui::Role::Button, "Notes").is_none(),
        "a section without a match is hidden"
    );
}

#[test]
fn only_matching_settings_hides_the_other_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    assert!(h.query_by_label("Notification style").is_some());
    h.state_mut().settings.set("ui.settings_search_list", serde_json::json!(false));
    h.get_by_label("Only matching settings").click();
    h.run();
    h.get_by_label("Search settings").focus();
    h.run();
    h.get_by_label("Search settings").type_text(if cfg!(windows) { "registry" } else { "autostart" });
    h.run();
    h.run();
    assert!(h.query_by_label("Notification style").is_none());
    assert!(h.state().settings.get_bool("ui.settings_search_only", false));
}

#[test]
fn a_section_can_be_pinned_and_stays_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    h.hover_at(pos2(60.0, 300.0));
    h.run();
    // the star of any section shows while the mouse is over it
    let star = h.get_all_by_label_contains("Pin ").next().unwrap();
    star.click();
    h.run();
    let pinned = h.state().settings.get_str_list("ui.settings_pinned");
    assert_eq!(pinned.len(), 1);
}

fn press_combo(h: &mut Harness<'_, State>, modifiers: Modifiers, key: Key) {
    h.event(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers });
    h.run();
}

fn open(h: &mut Harness<'_, State>, key: &str) {
    h.state_mut().ui.open_section(key);
    settle(h);
}

#[test]
fn recording_a_hotkey_warns_when_another_one_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    h.state_mut().settings.set("general.force_quit_hotkey", serde_json::json!("ctrl+u"));
    h.state_mut().settings.save_quiet().unwrap();
    open(&mut h, "general");
    // the settings hotkey is the third hotkey on the page: its Record button
    record(&mut h, 2);
    assert_eq!(
        h.state().outs.iter().rev().find_map(|o| o.suspend_keys),
        Some(true),
        "hotkeys pause while recording"
    );
    assert!(h.state().ui.busy());
    press_combo(&mut h, Modifiers::CTRL, Key::U);
    assert_eq!(h.state().outs.iter().rev().find_map(|o| o.suspend_keys), Some(false));
    assert!(!h.state().ui.busy());
    h.run();
    assert!(h.query_by_label_contains("Also used by General → Quit everything hotkey").is_some());

    h.get_by_label("Save & Apply").click();
    h.run();
    h.run();
    assert!(h.query_by_label("OK").is_some(), "saving with a clash is refused with a message");
    assert_eq!(saved(&h), None);
}

#[test]
fn a_key_a_dashboard_item_uses_is_a_clash_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state(dir.path(), Look::Dark, Schema::get());
    state.others = vec![("ctrl+shift+k".to_owned(), "Dashboard → Apps → Firefox".to_owned())];
    let mut h = harness_with(state, [1000.0, 700.0], false);
    open(&mut h, "general");
    record(&mut h, 2);
    press_combo(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::K);
    h.run();
    assert!(h.query_by_label_contains("Also used by Dashboard → Apps → Firefox").is_some());
}

#[test]
fn profiles_can_be_made_switched_renamed_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    h.get_by_label("New profile").click();
    h.run();
    h.run();
    h.get_by_label("OK").click();
    h.run();
    // an empty name makes nothing
    assert_eq!(h.state().settings.profiles().len(), 1);

    h.get_by_label("New profile").click();
    h.run();
    h.run();
    let ask = "Name (it starts as a copy of the current settings):";
    h.get_by_role_and_label(egui::Role::TextInput, ask).focus();
    h.run();
    h.get_by_role_and_label(egui::Role::TextInput, ask).type_text("Work");
    h.run();
    h.get_by_label("OK").click();
    h.run();
    h.run();
    assert_eq!(h.state().settings.profiles().len(), 2);
    assert_eq!(h.state().settings.active_profile(), "profile1");
    assert!(
        saved(&h).is_some_and(|c| c.contains(&"notes".to_owned())),
        "a profile switch applies everything"
    );

    h.get_by_role_and_label(egui::Role::Button, "Delete").click();
    h.run();
    h.run();
    // the profile bar's button and the question's
    h.get_all_by_role_and_label(egui::Role::Button, "Delete").last().unwrap().click();
    h.run();
    h.run();
    assert_eq!(h.state().settings.profiles().len(), 1);
    assert_eq!(h.state().settings.active_profile(), "default");
}

#[test]
fn changes_not_saved_are_asked_about_before_a_profile_switch() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    h.get_by_label("New profile").click();
    h.run();
    h.run();
    assert!(h.query_by_label("Discard").is_some(), "the question has a Discard button");
    h.get_by_label("Discard").click();
    h.run();
    h.run();
    assert!(h.query_by_label("OK").is_some(), "then it asks for the new profile's name");
}

#[test]
fn a_module_that_is_off_offers_turn_it_on_and_one_that_runs_has_its_buttons() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state(dir.path(), Look::Dark, Schema::get());
    state.module = Some(ModuleInfo { title: "Notes".into(), running: false, ..Default::default() });
    let mut h = harness_with(state, [1000.0, 700.0], false);
    open(&mut h, "notes");
    assert!(h.query_by_label("Notes is turned off.").is_some());
    h.get_by_label("Turn it on").click();
    h.run();
    assert!(h.state().outs.iter().any(|o| o.turn_on == ["notes"]));

    h.state_mut().module = Some(ModuleInfo {
        title: "Notes".into(),
        running: true,
        actions: vec![
            ("notes:new_note".into(), "New note".into()),
            ("notes:show".into(), "Show notes".into()),
        ],
        error: None,
    });
    h.run();
    h.get_by_label("New note").click();
    h.run();
    assert!(h.state().outs.iter().any(|o| o.run == ["notes:new_note"]));
}

#[test]
fn the_notification_test_and_quit_buttons_ask_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 5200.0]);
    open(&mut h, "general");
    h.get_by_label("Show a notification").click();
    h.run();
    let test = h.state().outs.iter().find_map(|o| o.toast_test.clone()).unwrap();
    assert_eq!(test.0, "Luminescent");
    assert!(test.2.contains_key("general"), "it carries the values on the page");
    h.get_by_role_and_label(egui::Role::Button, "Quit everything").click();
    h.run();
    assert!(h.state().outs.iter().any(|o| o.quit));
    h.get_by_role_and_label(egui::Role::Button, "Restart").click();
    h.run();
    assert!(h.state().outs.iter().any(|o| o.restart));
}

#[test]
fn the_backup_buttons_ask_for_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 5200.0]);
    open(&mut h, "general");
    h.get_by_label("Export backup…").click();
    h.run();
    h.get_by_label("Import backup…").click();
    h.run();
    let files: Vec<_> = h.state().outs.iter().flat_map(|o| o.files.iter()).collect();
    assert_eq!(files.len(), 2);
    assert!(files[0].save && files[0].request.title == "Export backup");
}

fn reminders_on_disk(dir: &tempfile::TempDir) -> Vec<serde_json::Value> {
    let written = std::fs::read_to_string(dir.path().join("settings.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&written).unwrap();
    saved["reminders"]["items"].as_array().cloned().unwrap_or_default()
}

#[test]
fn the_reminders_editor_adds_duplicates_edits_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1100.0, 900.0]);
    open(&mut h, "reminders");
    h.get_by_label("+ Add").click();
    settle(&mut h);
    h.get_by_role_and_label(egui::Role::TextInput, "Reminder title").focus();
    h.run();
    h.get_by_role_and_label(egui::Role::TextInput, "Reminder title").type_text(" today");
    settle(&mut h);
    h.get_by_label("Duplicate").click();
    settle(&mut h);
    h.get_by_label("Save & Apply").click();
    h.run();
    let items = reminders_on_disk(&dir);
    assert_eq!(items.len(), 2);
    assert!(items[0]["title"].as_str().unwrap().starts_with("New reminder"));
    assert!(items[0]["title"].as_str().unwrap().ends_with("today"));
    assert!(items[1]["title"].as_str().unwrap().ends_with("(copy)"));
    assert_ne!(items[0]["id"], items[1]["id"]);
    assert_eq!(items[0]["schedule"]["type"], "daily", "a new reminder is a daily one at 09:00");

    // the profile bar has a Delete as well; the editor's is the one lower down
    h.get_all_by_label("Delete").last().unwrap().click();
    settle(&mut h);
    h.get_by_label("Save & Apply").click();
    h.run();
    assert_eq!(reminders_on_disk(&dir).len(), 1);
}

#[test]
fn editing_a_reminder_changes_only_what_was_edited_and_keeps_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::fs::read_to_string(format!(
        "{}/../../fixtures/sample_home/settings.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    std::fs::write(dir.path().join("settings.json"), &original).unwrap();
    let mut h = harness(&dir, [1100.0, 900.0]);
    open(&mut h, "reminders");
    let before = reminders_on_disk(&dir);
    h.get_by_role_and_label(egui::Role::CheckBox, "Enabled").click();
    settle(&mut h);
    h.get_by_label("Save & Apply").click();
    h.run();
    let after = reminders_on_disk(&dir);
    assert_eq!(after.len(), before.len());
    let mut expected = before[0].clone();
    expected["enabled"] = serde_json::json!(!before[0]["enabled"].as_bool().unwrap());
    assert_eq!(after[0], expected, "the schedule and actions are as they were");
    assert_eq!(&after[1..], &before[1..]);
}

#[test]
fn test_this_reminder_asks_the_app_to_fire_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1100.0, 1500.0]);
    open(&mut h, "reminders");
    h.get_by_label("+ Add").click();
    settle(&mut h);
    h.get_by_label("\u{25b6} Test this reminder now").click();
    h.run();
    assert!(h.state().outs.iter().any(|o| o.preview_reminder.is_some()));
}

#[test]
fn the_page_switcher_list_keeps_dashboard_and_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 5200.0]);
    open(&mut h, "ui");
    assert!(h.query_by_label("Dashboard in the bar").is_none(), "the list moved to Navigation bar");
    open(&mut h, "nav");
    assert!(h.query_by_label("Dashboard in the bar").is_some());
    h.get_by_label("Notes in the bar").click();
    h.run();
    let order = h.state().ui.draft().unwrap().value("ui", "nav_order").unwrap().clone();
    assert!(order.as_array().unwrap().iter().any(|v| v == "notes"));
    assert!(order.as_array().unwrap().iter().any(|v| v == "dashboard"));
}

#[test]
fn a_style_of_the_bar_fills_in_the_options_and_can_be_kept_and_shared() {
    use lum_ui::overlay::nav::{NavStyle, preset, preset_of};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 5200.0]);
    open(&mut h, "nav");
    let style = |h: &Harness<'_, State>| {
        let draft = h.state().ui.draft().unwrap();
        NavStyle::read(|key| draft.value("nav", key).cloned())
    };
    assert_eq!(preset_of(&style(&h)), Some("classic"), "nobody's bar changes with the update");
    h.get_by_label("Island").click();
    h.run();
    assert_eq!(Some(style(&h)), preset("island"));
    check(&h, "Capitals").click();
    h.run();
    assert_eq!(preset_of(&style(&h)), None);
    h.get_by_label("Save as my own style…").click();
    h.run();
    h.event(egui::Event::Text("Shouting".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    let mine = style(&h);
    h.get_by_label("Classic").click();
    h.run();
    h.get_by_label("Shouting").click();
    h.run();
    assert_eq!(style(&h), mine);

    h.get_by_label("Paste style…").click();
    h.run();
    h.event(egui::Event::Text(preset("dock").unwrap().to_text()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(Some(style(&h)), preset("dock"));
}

#[test]
fn it_draws_in_a_small_box() {
    for size in [[360.0, 220.0], [360.0, 640.0], [500.0, 300.0]] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir, size);
        settle(&mut h);
        for key in ["general", "ui", "nav", "dashboard", "doodle"] {
            open(&mut h, key);
        }
        h.get_by_label("Save & Apply");
    }
}

#[test]
fn a_page_that_stops_recording_when_the_overlay_goes_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    open(&mut h, "general");
    record(&mut h, 0);
    assert!(h.state().ui.busy());
    assert!(h.state_mut().ui.on_hide(), "keys were paused and the app must resume them");
    assert!(!h.state().ui.busy());
}

fn section_pictures(look: Look, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let schema = Schema::get();
    let mut h = harness_with(state(dir.path(), look, schema), [980.0, 620.0], true);
    let mut results = SnapshotResults::new();
    for section in &schema.sections {
        h.state_mut().ui.open_section(&section.key);
        settle(&mut h);
        if cfg!(target_os = "linux") {
            let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
            results.add(h.try_snapshot_options(format!("settings_{}_{name}", section.key), &options));
        }
    }
}

#[test]
fn every_section_in_dark() {
    section_pictures(Look::Dark, "dark");
}

#[test]
fn every_section_in_light() {
    section_pictures(Look::Light, "light");
}

#[test]
fn dashboard_and_scripts_shows_every_setting_with_its_help_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 1200.0]);
    open(&mut h, "dashboard");
    let section = Schema::get().section("dashboard").unwrap();
    for key in [
        "use_terminal",
        "terminal",
        "keep_open",
        "python_path",
        "show_in_tray",
        "show_icons",
        "group_delay_ms",
        "tidy_style",
        "tidy_order",
        "snap",
    ] {
        let field = section.field(key).unwrap_or_else(|| panic!("{key} is not in the schema"));
        assert!(h.query_all_by_label_contains(&field.label).next().is_some(), "{key}: its label is missing");
        if !field.help.is_empty() {
            assert!(h.query_by_label(&field.help).is_some(), "{key}: its help text is missing");
        }
    }
}

fn tall_picture(look: Look, section: &str, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_with(state(dir.path(), look, Schema::get()), [980.0, 2300.0], true);
    h.state_mut().ui.open_section(section);
    settle(&mut h);
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(600);
        h.snapshot_options(name, &options);
    }
}

#[test]
fn the_whole_of_general_with_its_buttons_and_lists() {
    tall_picture(Look::Dark, "general", "settings_general_whole_dark");
}

#[test]
fn the_whole_of_the_overlay_section_with_the_page_switcher() {
    tall_picture(Look::Light, "ui", "settings_ui_whole_light");
}

fn small_picture(look: Look, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_with(state(dir.path(), look, Schema::get()), [420.0, 260.0], true);
    h.state_mut().ui.open_section("ui");
    settle(&mut h);
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
        h.snapshot_options(format!("settings_small_{name}"), &options);
    }
}

#[test]
fn a_small_box_in_dark() {
    small_picture(Look::Dark, "dark");
}

#[test]
fn a_small_box_in_light() {
    small_picture(Look::Light, "light");
}

fn reminders_picture(look: Look, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let sample = std::fs::read_to_string(format!(
        "{}/../../fixtures/sample_home/settings.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    std::fs::write(dir.path().join("settings.json"), sample).unwrap();
    let mut h = harness_with(state(dir.path(), look, Schema::get()), [1000.0, 1500.0], true);
    h.state_mut().ui.open_section("reminders");
    settle(&mut h);
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(600);
        h.snapshot_options(name, &options);
    }
}

#[test]
fn the_reminders_editor_with_a_weekly_reminder_dark() {
    reminders_picture(Look::Dark, "settings_reminders_editor_dark");
}

#[test]
fn the_reminders_editor_with_a_weekly_reminder_light() {
    reminders_picture(Look::Light, "settings_reminders_editor_light");
}

#[test]
fn the_updates_list_asks_github_through_the_merged_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    h.state_mut().ui.open_section("general");
    settle(&mut h);
    let mut merged = Out::default();
    for out in std::mem::take(&mut h.state_mut().outs) {
        merged.merge(out);
    }
    assert!(merged.check_releases, "the Updates section's request was lost on the way to the app");
}

#[test]
fn merging_keeps_every_request() {
    let mut merged = Out::default();
    merged.merge(Out { quit: true, export_to: Some("a.zip".into()), ..Default::default() });
    merged.merge(Out {
        check_releases: true,
        skip_version: Some("v2.0.1".into()),
        run: vec!["notes:toggle".into()],
        ..Default::default()
    });
    merged.merge(Out::default());
    assert!(merged.quit && merged.check_releases);
    assert_eq!(merged.export_to.as_deref(), Some(Path::new("a.zip")));
    assert_eq!(merged.skip_version.as_deref(), Some("v2.0.1"));
    assert_eq!(merged.run, vec!["notes:toggle".to_owned()]);
}

#[test]
fn saving_keeps_what_was_stored_elsewhere_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    // a module switched off from the tray and a reminder made in the palette, with an edit still on the page
    let settings = &mut h.state_mut().settings;
    settings.set("notes.enabled", serde_json::json!(false));
    settings.set("reminders.items", serde_json::json!([{"id": "a", "title": "Tea"}]));
    settings.save_quiet().unwrap();
    h.run();
    assert!(
        h.query_by_label("1 UNSAVED CHANGE").is_some(),
        "the edit is still there, and nothing else counts"
    );
    h.get_by_label("Save & Apply").click();
    h.run();
    assert_eq!(saved(&h), Some(vec!["general".to_owned()]));
    let settings = &h.state().settings;
    assert!(!settings.get_bool("general.tray_messages", true));
    assert!(!settings.get_bool("notes.enabled", true), "it stays off");
    assert_eq!(settings.get("reminders.items").unwrap()[0]["title"], "Tea");
}

#[test]
fn an_edit_goes_into_the_profile_a_theme_switched_to_without_the_old_ones_values() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    let settings = &mut h.state_mut().settings;
    let work = settings.create_profile("Work").unwrap();
    settings.switch_profile(&work, false).unwrap();
    settings.set("notes.font_size", serde_json::json!(20));
    settings.save_quiet().unwrap();
    settings.switch_profile("default", false).unwrap();
    settings.set("notes.font_size", serde_json::json!(12));
    settings.save_quiet().unwrap();
    settle(&mut h);
    open(&mut h, "calculator");
    check(&h, "Enable Calculator").click();
    h.run();
    h.state_mut().settings.switch_profile(&work, false).unwrap();
    h.run();
    h.get_by_label("Save & Apply").click();
    h.run();
    let settings = &h.state().settings;
    assert_eq!(settings.active_profile(), work);
    assert_eq!(settings.get_i64("notes.font_size"), Some(20), "the new profile keeps its own");
    assert!(!settings.get_bool("calculator.enabled", true), "and has the edit");
}

/// Another section while it records: nothing on screen could end it any more, and every hotkey stayed off.
#[test]
fn a_recording_ends_when_its_field_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    open(&mut h, "general");
    record(&mut h, 2);
    assert!(!h.state_mut().ui.recording_left(), "its field is there");
    h.run();
    h.get_by_label("Animations").click();
    h.run();
    h.state_mut().ui.recording_left();
    h.run();
    assert!(h.state_mut().ui.recording_left(), "and says so, for the keys to work again");
    assert!(!h.state().ui.busy(), "it ended with the section");
}

#[test]
fn a_search_across_sections_with_a_changed_setting() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_with(state(dir.path(), Look::Dark, Schema::get()), [980.0, 620.0], true);
    settle(&mut h);
    flip(&mut h, "Show notifications");
    h.get_by_label("Search settings").focus();
    h.run();
    h.get_by_label("Search settings").type_text("notifications show");
    h.run();
    h.run();
    if cfg!(target_os = "linux") {
        let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("settings_search_dark", &options);
    }
}

#[test]
fn parts_fold_and_the_side_list_jumps_to_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    open(&mut h, "general");
    let drawn = |h: &Harness<'_, State>| h.state().ui.drawn().iter().any(|(k, _)| k == "general.tray_scroll");
    assert!(drawn(&h));
    h.get_by_label("Go to Tray").click();
    settle(&mut h);
    let heading = h.get_by_role_and_label(egui::Role::Button, "Tray");
    assert!(heading.rect().min.y > 40.0 && heading.rect().max.y < 200.0, "{:?}", heading.rect());
    heading.click();
    settle(&mut h);
    assert!(!drawn(&h), "folded away");
    h.get_by_label("Go to Tray").click();
    settle(&mut h);
    assert!(drawn(&h), "and it opens again when it is asked for");
}

#[test]
fn a_look_is_shown_while_it_is_chosen_and_undo_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    open(&mut h, "appearance");
    assert!(h.state().settings.get_bool("appearance.theme_style", true));
    flip(&mut h, "Let themes change shapes and motion");
    assert!(!h.state().settings.get_bool("appearance.theme_style", true), "tried at once");
    assert!(h.state().outs.iter().any(|o| o.restyle));
    assert_eq!(h.state().settings.all()["appearance"]["theme_style"], true, "but not stored");
    h.get_by_label("Undo changes").click();
    h.run();
    assert!(h.state().settings.get_bool("appearance.theme_style", false));
}

#[test]
fn the_long_list_with_tick_boxes_is_still_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state(dir.path(), Look::Dark, Schema::get());
    state.settings.set("ui.settings_style", serde_json::json!("list"));
    state.settings.set("ui.settings_switches", serde_json::json!(false));
    let mut h = harness_with(state, [1000.0, 700.0], cfg!(target_os = "linux"));
    open(&mut h, "general");
    h.get_by_role_and_label(egui::Role::CheckBox, "Show notifications");
    assert!(h.query_by_label("Go to Tray").is_none());
    if cfg!(target_os = "linux") {
        // the folder at the top right has another name every time
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
        h.snapshot_options("settings_as_a_list_dark", &options);
    }
}

#[test]
fn one_option_opened_from_somewhere_else_is_in_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, [1000.0, 700.0]);
    settle(&mut h);
    h.state_mut().ui.open_field("general", "tray_messages");
    settle(&mut h);
    let row = check(&h, "Show notifications").rect();
    assert!(row.min.y > 60.0 && row.max.y < 640.0, "{row:?}");
}
