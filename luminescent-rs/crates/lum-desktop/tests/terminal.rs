//! The terminal writers against the files the Python app produced (`fixtures/terminal_cases`), and against
//! temporary copies of a home folder for everything that touches files.

use std::fs;
use std::path::Path;

use lum_desktop::terminal::{
    IncludeState, Scheme, Terminal, TerminalTheme, colour_args, fragment, greeting_script, include_state,
    info_box, kitty_theme, logo_in, logo_value, sequences, with_logo,
};
use lum_desktop::{Places, Tools};
use lum_theme::Palette;
use serde_json::{Value, json};

fn cases() -> Value {
    lum_fixtures::read_json("terminal_cases/cases.json")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().expect("list").iter().map(|s| s.as_str().expect("text").to_owned()).collect()
}

fn palette_of(case: &Value) -> Palette {
    Palette::from_values(case["colours"].as_object().expect("colours"))
}

#[test]
fn every_theme_matches_python() {
    let home = Path::new("<HOME>");
    for case in cases()["themes"].as_array().expect("themes") {
        let name = case["name"].as_str().expect("name");
        let palette = palette_of(case);
        let theme = TerminalTheme::clean(Some(&case["theme_extras"]));
        assert_eq!(Value::Object(theme.0.clone()), case["theme_settings"], "{name}: theme settings");
        let scheme = Scheme::of(&palette, &theme);
        assert_eq!(Value::Object(scheme.0.clone()), case["scheme"], "{name}: scheme");
        for term in ["kitty", "alacritty", "foot"] {
            assert_eq!(colour_args(term, &scheme), strings(&case[format!("{term}_args")]), "{name}: {term}");
        }
        assert_eq!(sequences(&scheme), case["sequences"].as_str().expect("text"), "{name}: sequences");
        assert_eq!(
            kitty_theme(&scheme, &palette, &theme),
            case["kitty_theme_conf"].as_str().expect("text"),
            "{name}: kitty theme"
        );
        assert_eq!(logo_value(&theme, home).as_deref(), case["logo_value"].as_str(), "{name}: logo");
        let conf = Path::new("<HOME>/.config/fastfetch/luminescent.jsonc");
        assert_eq!(
            greeting_script(&theme, conf),
            case["greeting_script"].as_str().expect("text"),
            "{name}: greeting script"
        );
        if let Some(g) = theme.greeting() {
            let own = case["fastfetch_config"].as_str().expect("text");
            assert_eq!(info_box(g, logo_value(&theme, home).as_deref(), None), own, "{name}: info box");
        }
    }
}

#[test]
fn fastfetch_logo_edits_match_python() {
    for case in cases()["fastfetch_logo_edits"].as_array().expect("edits") {
        let before = case["before"].as_str().expect("text");
        let got = with_logo(before, case["value"].as_str());
        let error = case["error"].as_str().expect("text");
        if error.is_empty() {
            let after = got.expect("no error").unwrap_or_else(|| before.to_owned());
            assert_eq!(after, case["after"].as_str().expect("text"), "{case}");
            assert_eq!(logo_in(&after).as_deref(), case["logo_read_back"].as_str(), "{case}");
        } else {
            assert!(got.is_err(), "{case}");
            assert_eq!(case["after"], case["before"], "{case}");
        }
    }
}

#[test]
fn kitty_include_states_match_python() {
    for case in cases()["kitty_include_state"].as_array().expect("states") {
        let want = match case["state"].as_str().expect("state") {
            "ok" => IncludeState::Ok,
            "broken" => IncludeState::Broken,
            _ => IncludeState::Missing,
        };
        assert_eq!(include_state(case["kitty_conf"].as_str()), want, "{case}");
    }
    assert_eq!(include_state(None), IncludeState::Missing);
}

#[test]
fn windows_terminal_fragments_match_python() {
    let all = cases();
    for case in all["windows_terminal"]["cases"].as_array().expect("cases") {
        let theme_case = all["themes"]
            .as_array()
            .expect("themes")
            .iter()
            .find(|t| t["name"] == case["name"])
            .expect("the theme");
        let palette = palette_of(theme_case);
        let theme = TerminalTheme::clean(Some(&theme_case["theme_extras"]));
        let own = case["updates_own_profiles"].as_bool().expect("flag");
        let got = fragment(&Scheme::of(&palette, &theme), own, None);
        assert_eq!(got, case["fragment"], "{case}");
    }
}

struct Home {
    dir: tempfile::TempDir,
    places: Places,
}

fn home() -> Home {
    let dir = tempfile::tempdir().expect("temp folder");
    let places = Places::under(dir.path(), dir.path().join("lum"));
    Home { dir, places }
}

fn terminal(h: &Home, tools: &[&str]) -> Terminal {
    let bin = h.dir.path().join("bin");
    fs::create_dir_all(&bin).expect("bin");
    for t in tools {
        write_executable(&bin.join(t), "#!/bin/sh\nexit 0\n");
    }
    let mut t =
        Terminal::new(h.places.clone(), Tools::in_dirs(vec![bin])).with_pts_dir(h.dir.path().join("pts"));
    t.set_theme(Palette::dark(), None);
    t
}

fn write_executable(path: &Path, text: &str) {
    fs::write(path, text).expect("script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
    }
}

fn backups(h: &Home) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(h.places.terminal_backups())
        .map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn linking_kitty_keeps_a_copy_and_unlinking_puts_the_file_back() {
    let h = home();
    let t = terminal(&h, &["kitty"]);
    let conf = h.places.config.join("kitty/kitty.conf");
    fs::create_dir_all(conf.parent().unwrap()).unwrap();
    fs::write(&conf, "font_size 11\n").unwrap();

    t.link_kitty().expect("linked");
    let linked = fs::read_to_string(&conf).unwrap();
    assert!(linked.starts_with("font_size 11\n\n# added by Luminescent"), "{linked}");
    assert!(linked.ends_with("include luminescent-theme.conf\n"));
    assert_eq!(t.kitty_include_state(), IncludeState::Ok);
    assert!(h.places.config.join("kitty/luminescent-theme.conf").is_file());
    let kept = backups(&h);
    assert_eq!(kept.len(), 1);
    assert!(kept[0].starts_with("kitty.conf."));
    assert_eq!(fs::read_to_string(h.places.terminal_backups().join(&kept[0])).unwrap(), "font_size 11\n");

    t.unlink_kitty().expect("unlinked");
    assert_eq!(fs::read_to_string(&conf).unwrap().trim_end(), "font_size 11");
    assert!(!h.places.config.join("kitty/luminescent-theme.conf").exists());
}

#[test]
fn a_typo_in_the_include_line_is_mended_in_place() {
    let h = home();
    let t = terminal(&h, &["kitty"]);
    let conf = h.places.config.join("kitty/kitty.conf");
    fs::create_dir_all(conf.parent().unwrap()).unwrap();
    fs::write(&conf, "font_size 11\ninclude luminescent-theme.con\nbold_font auto\n").unwrap();
    assert_eq!(t.kitty_include_state(), IncludeState::Broken);
    t.link_kitty().expect("linked");
    assert_eq!(
        fs::read_to_string(&conf).unwrap(),
        "font_size 11\ninclude luminescent-theme.conf\nbold_font auto\n"
    );
}

#[test]
fn colours_for_new_shells_keep_caelestias_own_file() {
    let h = home();
    let t = terminal(&h, &[]);
    let seq = h.places.state.join("caelestia/sequences.txt");
    fs::create_dir_all(seq.parent().unwrap()).unwrap();
    fs::write(&seq, "caelestia colours").unwrap();

    t.push_colours().expect("pushed");
    assert_eq!(fs::read_to_string(&seq).unwrap(), sequences(&t.scheme()));
    assert_eq!(
        fs::read_to_string(h.places.terminal_backups().join("caelestia-sequences.txt")).unwrap(),
        "caelestia colours"
    );

    // a second push must not take our own text for Caelestia's
    let mut other = terminal(&h, &[]);
    let mut p = Palette::dark();
    p.set(lum_theme::Role::Primary, lum_theme::Rgb::from_u32(0xFF0000));
    other.set_theme(p, None);
    other.push_colours().expect("pushed again");
    assert_eq!(
        fs::read_to_string(h.places.terminal_backups().join("caelestia-sequences.txt")).unwrap(),
        "caelestia colours"
    );

    t.give_back_colours();
    assert_eq!(fs::read_to_string(&seq).unwrap(), "caelestia colours");
    assert!(!h.places.terminal_backups().join("caelestia-sequences.txt").exists());
}

#[cfg(unix)]
#[test]
fn open_terminals_get_the_codes_from_the_folder_we_name() {
    let h = home();
    let t = terminal(&h, &[]);
    let pts = h.dir.path().join("pts");
    fs::create_dir_all(&pts).unwrap();
    fs::write(pts.join("3"), "").unwrap();
    fs::write(pts.join("ptmx"), "").unwrap();
    t.send_to_open_terminals("\x1b]10;rgb:00/00/00\x1b\\");
    assert_eq!(fs::read_to_string(pts.join("3")).unwrap(), "\x1b]10;rgb:00/00/00\x1b\\");
    assert_eq!(fs::read_to_string(pts.join("ptmx")).unwrap(), "");
}

#[test]
fn the_greeting_goes_in_and_out_and_a_foreign_file_is_kept() {
    let h = home();
    let mut t = terminal(&h, &[]);
    fs::create_dir_all(h.places.config.join("fish/conf.d")).unwrap();
    let file = h.places.config.join("fish/conf.d/luminescent-greeting.fish");
    fs::write(&file, "# my own thing\n").unwrap();
    t.set_theme(
        Palette::dark(),
        Some(&json!({"greeting": {"on": true, "text": "hi", "info": "luminescent"}})),
    );
    t.write_greeting().expect("written");
    assert!(fs::read_to_string(&file).unwrap().contains("function fish_greeting"));
    assert_eq!(
        fs::read_to_string(h.places.terminal_backups().join("luminescent-greeting.fish.yours")).unwrap(),
        "# my own thing\n"
    );
    assert!(h.places.config.join("fastfetch/luminescent.jsonc").is_file());

    t.set_theme(Palette::dark(), None);
    t.write_greeting().expect("removed");
    assert!(!file.exists());
    assert!(!h.places.config.join("fastfetch/luminescent.jsonc").exists());
}

#[test]
fn the_logo_is_swapped_with_a_copy_kept() {
    let h = home();
    let t = terminal(&h, &[]);
    let conf = t.fastfetch_conf();
    fs::create_dir_all(conf.parent().unwrap()).unwrap();
    fs::write(&conf, "{\n    \"logo\": \"arch\"\n}\n").unwrap();
    t.set_fastfetch_logo(Some("{\"source\": \"/x.png\"}")).expect("set");
    assert_eq!(t.fastfetch_logo().as_deref(), Some("{\"source\": \"/x.png\"}"));
    assert_eq!(backups(&h).len(), 1);
    t.set_fastfetch_logo(Some("\"arch\"")).expect("back");
    assert_eq!(t.fastfetch_logo().as_deref(), Some("\"arch\""));
}
