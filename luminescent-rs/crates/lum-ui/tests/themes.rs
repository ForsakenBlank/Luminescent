//! Pictures of the Themes window in Dark, Light and a custom gradient theme, and checks of how a switch of theme
//! reaches the screen. Pictures are compared on Linux only, like `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use egui_kittest::{Harness, SnapshotOptions, SnapshotResults};
use lum_ui::themes::demo::{Demo, Look};

fn harness(look: Look, dir: &tempfile::TempDir) -> Harness<'static, Demo> {
    let builder = Harness::builder().with_size([1280.0, 860.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), Demo::new(dir.path(), look))
}

fn photograph(harness: &mut Harness<'_, Demo>, name: &str) {
    harness.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        harness.snapshot_options(name, &options);
    }
}

#[test]
fn page_dark() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(Look::Dark, &dir), "themes_page_dark");
}

#[test]
fn page_light() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(Look::Light, &dir), "themes_page_light");
}

#[test]
fn page_gradient() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(Look::Gradient, &dir), "themes_page_gradient");
}

#[test]
fn looks_are_saved_used_in_part_and_shared() {
    use egui_kittest::kittest::Queryable;
    use lum_core::looks::{Look as Whole, Part};
    use lum_ui::themes::looks::LookAsk;
    use lum_ui::themes::page::FileJob;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(Look::Dark, &dir);
    h.state_mut().show_looks = true;
    photograph(&mut h, "themes_looks_dark");
    h.get_by_label("Look: Neon").click();
    h.run();
    let asked = std::mem::take(&mut h.state_mut().asked);
    let [LookAsk::Apply(neon, parts)] = asked.as_slice() else { panic!("{asked:?}") };
    assert_eq!((neon.name.as_str(), parts.len()), ("Neon", 4));

    // out into a file and in again, with the ticks for what it changes
    let mut mine = Whole { id: "m".into(), name: "Mine".into(), ..(**neon).clone() };
    mine.hyprland.insert("general:gaps_in".into(), serde_json::json!(4));
    h.state_mut().ui.strip().looks().put(mine.clone());
    let file = dir.path().join("Mine");
    let exchange = |h: &mut Harness<'_, Demo>, job: FileJob, path: std::path::PathBuf| {
        let Demo { ui, store, .. } = h.state_mut();
        ui.strip().file_chosen(&job, path, store);
        while h.state_mut().ui.strip().is_working() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.step();
        }
        h.run();
    };
    exchange(&mut h, FileJob::ExportLook("m".into()), file.clone());
    exchange(&mut h, FileJob::ImportLook, file.with_extension("lumlook"));
    let looks = h.state_mut().ui.strip().looks().all().to_vec();
    assert_eq!(looks.len(), 2);
    assert_ne!(looks[1].id, "m");
    assert_eq!((&looks[1].settings, &looks[1].hyprland), (&mine.settings, &mine.hyprland));
    assert_eq!(looks[1].theme["colours"], mine.theme["colours"]);
    photograph(&mut h, "themes_look_import_dark");
    h.get_by_label(Part::Hyprland.label()).click();
    h.get_by_label("Use it").click();
    h.run();
    let asked = std::mem::take(&mut h.state_mut().asked);
    let [LookAsk::Apply(_, parts)] = asked.as_slice() else { panic!("{asked:?}") };
    assert_eq!(parts.as_slice(), [Part::Theme, Part::Bar, Part::Overlay, Part::Dashboard]);

    h.get_by_label_contains("Save the current look").click();
    h.run();
    h.get_by_label("OK").click();
    h.run();
    assert!(matches!(h.state().asked.as_slice(), [LookAsk::Save { id, .. }] if id.is_empty()));
}

mod cards {
    use egui_kittest::kittest::Queryable;
    use lum_theme::ThemeStore;

    use super::*;

    fn order(store: &ThemeStore) -> Vec<String> {
        store.groups().into_iter().flat_map(|g| g.themes).collect()
    }

    fn drag(h: &mut Harness<'_, Demo>, from: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.hover_at(from);
        h.event(button(from, true));
        h.step();
        for t in [0.3, 0.7, 1.0] {
            h.hover_at(from + (to - from) * t);
            h.step();
        }
        h.event(button(to, false));
        h.run_steps(8);
    }

    #[test]
    fn a_card_dropped_between_two_others_stays_there() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(Look::Dark, &dir);
        for name in ["One", "Two", "Three"] {
            h.state_mut().store.new_theme(name, None, "");
        }
        h.run();
        let at = |h: &Harness<'_, Demo>, name: &str| h.get_by_label(name).rect();
        let (three, one) = (at(&h, "Three").center(), at(&h, "One"));
        drag(&mut h, three, egui::pos2(one.min.x + 20.0, one.center().y));
        let names: Vec<String> = order(&h.state().store)
            .iter()
            .filter_map(|id| h.state().store.get(id).map(|t| t.name().to_owned()))
            .filter(|n| ["One", "Two", "Three"].contains(&n.as_str()))
            .collect();
        assert_eq!(names, ["Three", "One", "Two"]);
    }

    #[test]
    fn a_card_can_be_dropped_anywhere_in_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(Look::Dark, &dir);
        let folder = h.state_mut().store.add_folder("Work", "#3DBE96").id;
        h.state_mut().store.set_group_order(&[folder.clone(), "mine".to_owned()]);
        let inside = h.state_mut().store.new_theme("Inside", None, &folder).id().to_owned();
        let moved = h.state_mut().store.new_theme("Moved", None, "").id().to_owned();
        h.run();
        let (from, to) = (h.get_by_label("Moved").rect().center(), h.get_by_label("Inside").rect());
        drag(&mut h, from, egui::pos2(to.max.x - 10.0, to.center().y));
        let store = &h.state().store;
        assert_eq!(store.get(&moved).unwrap().folder(), folder);
        let group = store.groups().into_iter().find(|g| g.key == folder).unwrap();
        assert_eq!(group.themes, [inside, moved]);
    }

    #[test]
    fn typing_in_the_search_box_leaves_only_what_matches() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(Look::Dark, &dir);
        h.state_mut().store.new_theme("Deep sea", None, "");
        h.run();
        h.get_by_label("Find a theme").focus();
        h.run();
        h.get_by_label("Find a theme").type_text("sea");
        photograph(&mut h, "themes_search_dark");
        h.get_by_label("Deep sea");
        assert!(h.query_by_label("Light").is_none());
    }
}

mod picker {
    use egui::{Rect, pos2, vec2};
    use egui_kittest::{Harness, SnapshotOptions};
    use lum_theme::{Gradient, GradientKind, Rgb};
    use lum_ui::Tokens;
    use lum_ui::picker::{ColourDialog, Picked, PickerEvent, PickerKind};

    struct State {
        dialog: ColourDialog,
        ready: bool,
        light: bool,
        enter_saves: bool,
        events: Vec<PickerEvent>,
    }

    fn harness(dir: &tempfile::TempDir, light: bool, start: Picked) -> Harness<'static, State> {
        let mut dialog = ColourDialog::new(dir.path().join("picker.json"), dir.path().join("colours.json"));
        dialog.open(
            "test",
            "Accent colour",
            start,
            true,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 1100.0)),
        );
        let builder = Harness::builder().with_size([1000.0, 1100.0]).with_pixels_per_point(1.0);
        let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
        builder.build_ui_state(
            |ui, state: &mut State| {
                if !state.ready {
                    lum_ui::fonts::install(ui.ctx());
                    lum_ui::Motion::off().install(ui.ctx());
                    let tokens = if state.light { Tokens::light() } else { Tokens::dark() };
                    tokens.install(ui.ctx());
                    state.ready = true;
                }
                let mut tokens = (*Tokens::of(ui.ctx())).clone();
                tokens.enter_saves = state.enter_saves;
                tokens.install(ui.ctx());
                let events = state.dialog.show(ui.ctx());
                state.events.extend(events);
            },
            State { dialog, ready: false, light, enter_saves: true, events: Vec::new() },
        )
    }

    fn dusk() -> Gradient {
        let stops = vec![
            (0.0, Rgb::from_u32(0xF06AB8)),
            (0.5, Rgb::from_u32(0x7B6CF6)),
            (1.0, Rgb::from_u32(0x3DBE96)),
        ];
        Gradient::new(GradientKind::Linear, 135.0, stops).unwrap()
    }

    #[test]
    fn gradient_mode_opens_on_a_gradient() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(&dir, false, Picked::Gradient(dusk()));
        harness.run();
        assert_eq!(harness.state().dialog.value(), Some(Picked::Gradient(dusk())));
        if cfg!(target_os = "linux") {
            let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
            harness.snapshot_options("picker_gradient_dark", &options);
        }
    }

    #[test]
    fn enter_is_done_and_the_setting_off_leaves_it_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(&dir, false, Picked::Colour(Rgb::from_u32(0x7B6CF6)));
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
        let done =
            |h: &Harness<'_, State>| h.state().events.iter().any(|e| matches!(e.kind, PickerKind::Done(_)));
        assert!(done(&harness), "Enter pressed Done");
        assert!(!harness.state().dialog.is_open());

        let dir = tempfile::tempdir().unwrap();
        let mut off = self::harness(&dir, false, Picked::Colour(Rgb::from_u32(0x7B6CF6)));
        off.state_mut().enter_saves = false;
        off.run();
        off.key_press(egui::Key::Enter);
        off.run();
        assert!(!done(&off), "nothing happens with the setting off");
        assert!(off.state().dialog.is_open());
    }

    #[test]
    fn solid_mode_opens_on_a_colour() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(&dir, true, Picked::Colour(Rgb::from_u32(0x7B6CF6)));
        harness.run();
        assert_eq!(harness.state().dialog.value(), Some(Picked::Colour(Rgb::from_u32(0x7B6CF6))));
        if cfg!(target_os = "linux") {
            let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
            harness.snapshot_options("picker_solid_light", &options);
        }
    }
}

mod editor {
    use egui_kittest::kittest::Queryable;

    use super::*;

    fn editing(look: Look, dir: &tempfile::TempDir) -> Harness<'static, Demo> {
        let mut demo = Demo::new(dir.path(), look);
        demo.edit_active();
        let builder = Harness::builder().with_size([1360.0, 900.0]).with_pixels_per_point(1.0);
        let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
        builder.build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), demo)
    }

    #[test]
    fn general() {
        let mut results = SnapshotResults::new();
        for (look, name) in [(Look::Dark, "dark"), (Look::Light, "light"), (Look::Gradient, "gradient")] {
            let dir = tempfile::tempdir().unwrap();
            let mut harness = editing(look, &dir);
            photograph(&mut harness, &format!("editor_general_{name}"));
            results.extend_harness(&mut harness);
        }
    }

    #[test]
    fn colours() {
        let mut results = SnapshotResults::new();
        for (look, name) in [(Look::Dark, "dark"), (Look::Light, "light"), (Look::Gradient, "gradient")] {
            let dir = tempfile::tempdir().unwrap();
            let mut harness = editing(look, &dir);
            harness.run();
            harness.get_by_label("Colours").click();
            photograph(&mut harness, &format!("editor_colours_{name}"));
            results.extend_harness(&mut harness);
        }
    }

    #[test]
    fn a_text_that_is_hard_to_read_is_said_and_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let mut demo = Demo::new(dir.path(), Look::Dark);
        let mut theme = demo.store.active().clone();
        theme.colours_mut().insert("text_muted".into(), serde_json::json!("#2A2A30"));
        demo.store.update_theme(theme);
        // its row is at the top then
        demo.store.set_favourite("lum:text_muted", true);
        demo.edit_active();
        let builder = Harness::builder().with_size([1360.0, 900.0]).with_pixels_per_point(1.0);
        let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
        let mut h = builder.build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), demo);
        h.run();
        h.state_mut().ui.editor().unwrap().show_page("colours");
        photograph(&mut h, "editor_hard_to_read_dark");
        h.get_all_by_label("Fix").next().unwrap().click();
        h.run();
        h.run();
        assert_eq!(h.query_all_by_label("Fix").count(), 0);
        let muted = h.state_mut().ui.editor().unwrap().live_palette().text_muted;
        let card = lum_ui::theme::Palette::dark().bg_card;
        assert!(lum_ui::theme::contrast_of(muted, card) >= 3.0);
    }

    #[test]
    fn try_it_live_shows_the_edit_and_gives_the_old_look_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = editing(Look::Dark, &dir);
        h.state_mut().live = true;
        h.run();
        let before = h.state().store.active().palette();
        h.state_mut().ui.editor().unwrap().set_accent_for_test("#FF0000");
        h.run();
        h.run();
        let shown = h.state().shown_in.clone().expect("Luminescent is shown in it").palette();
        assert_eq!(shown.get(lum_theme::Role::Primary).hex(), "#FF0000");
        assert_eq!(h.state().store.active().palette(), before, "nothing is saved");
        h.state_mut().live = false;
        h.run();
        assert!(h.state().shown_in.is_none());
    }

    #[test]
    fn the_warnings_page_has_the_status_colours() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = editing(Look::Light, &dir);
        h.run();
        h.state_mut().ui.editor().unwrap().show_page("alerts");
        h.run();
        assert!(h.query_all_by_label("Danger").count() > 0);
    }

    #[test]
    fn a_module() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(Look::Dark, &dir);
        harness.run();
        // the desktop pages push the modules below the fold of the list
        harness.state_mut().ui.editor().unwrap().show_page("notes");
        photograph(&mut harness, "editor_module_dark");
    }

    #[test]
    fn desktop_pages() {
        let mut results = SnapshotResults::new();
        for page in ["caelestia_colours", "caelestia_look", "glass", "borders", "terminal", "extras"] {
            let dir = tempfile::tempdir().unwrap();
            let mut harness = editing(Look::Dark, &dir);
            harness.run();
            harness.state_mut().ui.editor().unwrap().show_page(page);
            photograph(&mut harness, &format!("editor_{page}_dark"));
            results.extend_harness(&mut harness);
        }
    }

    #[test]
    fn a_theme_brings_a_style() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(Look::Dark, &dir);
        harness.run();
        harness.state_mut().ui.editor().unwrap().show_page("style");
        harness.run();
        harness.get_by_label("Sharp").click();
        harness.run_steps(8);
        harness.get_by_label("Only a line").click();
        harness.run_steps(8);
        photograph(&mut harness, "editor_style_dark");
        harness.get_by_label("Save").click();
        harness.run();
        let theme = harness.state().store.get("dark").unwrap().clone();
        assert_eq!(theme.radius(), 0);
        let style = theme.palette().style;
        assert_eq!((style.control_radius, style.card), (Some(0.0), lum_theme::style::Card::Flat));
        // it goes along in a file, and comes back out of it
        let file = dir.path().join("sharp.lumtheme");
        harness.state().store.export("dark", &file).unwrap();
        let back = harness.state_mut().store.import_file(&file).unwrap();
        assert_eq!(back.palette().style, style);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_desktop_setting_is_pinned_and_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(Look::Dark, &dir);
        harness.run();
        harness.state_mut().ui.editor().unwrap().show_page("glass");
        harness.run();
        let before = harness.state().store.get("dark").unwrap().0.clone();
        let pin = "Have the theme set “Glass on Luminescent's windows” to what it is now";
        harness.get_by_label(pin).click();
        harness.run();
        harness.get_by_label("Let the theme leave “Glass on Luminescent's windows” alone").click();
        harness.run();
        assert!(harness.query_by_label(pin).is_some());
        // using the control is enough to have the theme set it
        harness.get_by_role_and_label(egui::Role::Switch, "Glass on Luminescent's windows").click();
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        let after = harness.state().store.get("dark").unwrap().0.clone();
        assert_eq!(after["glass"], serde_json::json!({"luminescent": true}));
        assert!(!before.contains_key("glass"));
    }

    #[test]
    fn a_theme_brings_its_own_bar() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(Look::Dark, &dir);
        harness.run();
        harness.state_mut().ui.editor().unwrap().show_page("nav");
        harness.run();
        harness.get_by_label("This theme has its own navigation bar").click();
        harness.run_steps(8);
        harness.get_by_label("Dock").click();
        harness.run_steps(8);
        photograph(&mut harness, "editor_nav_dark");
        harness.get_by_label("Save").click();
        harness.run();
        let theme = harness.state().store.get("dark").unwrap().clone();
        let bar = lum_ui::themes::previews::bar_of(&theme);
        assert_eq!(bar, lum_ui::overlay::nav::preset("dock"));
        photograph(&mut harness, "themes_card_with_a_bar");
    }

    #[test]
    fn a_quick_tool() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(Look::Dark, &dir);
        harness.run();
        harness.get_by_label("Colours").click();
        harness.run();
        harness.get_by_label_contains("Harmony").click();
        photograph(&mut harness, "editor_tool_dark");
    }
}

mod behaviour {
    use egui::{Key, Modifiers};
    use egui_kittest::kittest::Queryable;
    use lum_theme::Role;
    use lum_ui::Tokens;

    use super::*;

    fn editing(dir: &tempfile::TempDir) -> Harness<'static, Demo> {
        let mut demo = Demo::new(dir.path(), Look::Dark);
        demo.edit_active();
        Harness::builder()
            .with_size([1360.0, 900.0])
            .with_pixels_per_point(1.0)
            .build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), demo)
    }

    fn background(harness: &Harness<'_, Demo>) -> lum_theme::Rgb {
        harness.state().store.get("dark").unwrap().role_value(Role::BgBase).solid()
    }

    fn flip_the_colours(harness: &mut Harness<'_, Demo>) {
        harness.run();
        harness.get_by_label("Colours").click();
        harness.run();
        harness.get_by_label_contains("Light ⇄ dark").click();
        harness.run();
        harness.get_by_label("Use these colours").click();
        harness.run();
    }

    #[test]
    fn a_new_theme_is_drawn_by_the_very_next_pass() {
        let dir = tempfile::tempdir().unwrap();
        let demo = Demo::new(dir.path(), Look::Dark);
        let mut harness = Harness::builder()
            .with_size([1280.0, 860.0])
            .build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), demo);
        harness.run();
        assert!(!Tokens::of(&harness.ctx).p.is_light());
        harness.state_mut().store.apply("light");
        harness.step();
        assert!(
            Tokens::of(&harness.ctx).p.is_light(),
            "one pass after applying, the tokens are the new theme's"
        );
    }

    #[test]
    fn saving_keeps_a_quick_tool_and_undo_takes_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        let before = background(&harness);
        flip_the_colours(&mut harness);
        harness.get_by_label("Save").click();
        harness.run();
        let flipped = background(&harness);
        assert_ne!(before, flipped, "Save puts the flipped colours into the theme");

        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        flip_the_colours(&mut harness);
        harness.key_combination_modifiers(Modifiers::COMMAND, &[Key::Z]);
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        assert_eq!(before, background(&harness), "Ctrl+Z put the colours back before saving");
    }

    #[test]
    fn cancel_asks_before_dropping_changes() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        let before = background(&harness);
        flip_the_colours(&mut harness);
        harness.get_by_label("Cancel").click();
        harness.run();
        assert!(harness.query_by_label("Discard").is_some(), "there are changes, so it asks");
        harness.get_by_label("Discard").click();
        harness.run();
        assert_eq!(before, background(&harness), "nothing reached the theme");
        assert!(harness.query_by_label("Save").is_none(), "the editor closed");
    }

    #[test]
    fn cancel_without_changes_just_closes() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        harness.run();
        harness.get_by_label("Cancel").click();
        harness.run();
        assert!(harness.query_by_label("Discard").is_none());
        assert!(harness.query_by_label("Save").is_none());
    }

    fn press_enter(harness: &mut Harness<'_, Demo>) {
        harness.key_press(Key::Enter);
        harness.run();
    }

    #[test]
    fn enter_saves_and_closes_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        let before = background(&harness);
        flip_the_colours(&mut harness);
        press_enter(&mut harness);
        assert!(harness.query_by_label("Save").is_none(), "the editor closed");
        assert!(harness.query_by_label("Discard").is_none(), "and did not ask");
        assert_ne!(before, background(&harness), "the flipped colours were saved");
    }

    #[test]
    fn enter_does_nothing_when_the_setting_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut demo = Demo::new(dir.path(), Look::Dark);
        demo.set_setting("general.enter_saves", serde_json::json!(false));
        demo.edit_active();
        let mut harness = Harness::builder()
            .with_size([1360.0, 900.0])
            .with_pixels_per_point(1.0)
            .build_ui_state(|ui, demo: &mut Demo| demo.ui(ui), demo);
        flip_the_colours(&mut harness);
        press_enter(&mut harness);
        assert!(harness.query_by_label("Save").is_some(), "the editor is still open");
    }

    #[test]
    fn escape_still_asks_when_something_is_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        flip_the_colours(&mut harness);
        harness.key_press(Key::Escape);
        harness.run();
        assert!(harness.query_by_label("Discard").is_some());
    }

    #[test]
    fn enter_in_a_quick_tool_uses_its_colours_and_leaves_the_editor_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        harness.run();
        harness.get_by_label("Colours").click();
        harness.run();
        harness.get_by_label_contains("Light ⇄ dark").click();
        harness.run();
        press_enter(&mut harness);
        assert!(harness.query_by_label("Use these colours").is_none(), "the tool closed");
        assert!(harness.query_by_label("Save").is_some(), "the editor did not save in the same breath");
    }

    fn saved_part(harness: &Harness<'_, Demo>, path: &[&str]) -> serde_json::Map<String, serde_json::Value> {
        let mut at = harness.state().store.get("dark").unwrap().0.clone();
        for key in path {
            at = at.get(*key).and_then(|v| v.as_object()).cloned().unwrap_or_default();
        }
        at
    }

    fn open_page(harness: &mut Harness<'_, Demo>, title: &str) {
        harness.run();
        harness.get_all_by_label_contains(title).next().unwrap().click();
        harness.run();
    }

    /// Caelestia's pages, and the other desktop ones but Terminal, are for Linux only.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_quick_tool_on_caelestia_colours_saves_them_with_the_theme() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        open_page(&mut harness, "Caelestia colours");
        harness.get_by_label_contains("Light ⇄ dark").click();
        harness.run();
        harness.get_by_label("Use these colours").click();
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        let colours = saved_part(&harness, &["caelestia", "colours"]);
        assert!(colours.len() > 10, "the flipped colours are the theme's now ({} of them)", colours.len());
        assert!(colours.get("surface").and_then(|v| v.as_str()).is_some_and(|v| v.starts_with('#')));
    }

    #[test]
    fn a_quick_tool_on_the_terminal_colours_saves_them_with_the_theme() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        open_page(&mut harness, "Terminal");
        harness.get_by_label_contains("Light ⇄ dark").click();
        harness.run();
        harness.get_by_label("Use these colours").click();
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        let colours = saved_part(&harness, &["terminal", "colours"]);
        assert!(colours.contains_key("background"), "the terminal's colours were saved: {colours:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_desktop_page_draws() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = editing(&dir);
        for title in ["Caelestia look", "Glass", "Window borders", "Cursor and more"] {
            open_page(&mut harness, title);
            assert!(
                harness.query_all_by_label_contains(title).count() >= 2,
                "{title}: the page shows its title"
            );
        }
    }
}
