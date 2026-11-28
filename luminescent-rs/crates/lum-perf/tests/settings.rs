//! System Settings against a pretend Hyprland: options read and set the way Hyprland wants them, and monitors
//! go in as one `hl.monitor` call.
#![cfg(unix)]

use lum_hypr::fake::FakeHyprland;
use lum_perf::settings::{self, Desk, displays};
use lum_perf::tweaks::{Kind, Val};

fn fake() -> FakeHyprland {
    let fake = FakeHyprland::start();
    fake.answer(|c| match c {
        "j/getoption input:sensitivity" => Some(r#"{"option": "input:sensitivity", "float": -0.25}"#.into()),
        "j/getoption input:natural_scroll" => Some(r#"{"option": "input:natural_scroll", "int": 1}"#.into()),
        "j/getoption general:gaps_in" => Some(r#"{"option": "general:gaps_in", "css": "5 5 5 5"}"#.into()),
        "j/getoption input:kb_layout" => Some(r#"{"option": "input:kb_layout", "str": "us,de"}"#.into()),
        "j/getoption general:layout" => Some(r#"{"option": "general:layout", "str": "dwindle"}"#.into()),
        "j/monitors all" => Some(
            r#"[{"name": "DP-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "refreshRate": 60.0,
                "scale": 1.0, "availableModes": ["1920x1080@60.00Hz"]}]"#
                .into(),
        ),
        c if c.starts_with("j/getoption") => Some("no such option".into()),
        _ => None,
    });
    fake
}

#[test]
fn hyprland_options_are_read_and_set_as_hyprland_wants_them() {
    let fake = fake();
    let desk = Desk::hyprland(fake.hypr());
    let all = settings::read_all(&desk);
    let find = |key: &str| all.iter().find(|t| t.key == key).unwrap_or_else(|| panic!("{key} missing"));
    let speed = find("hypr:input:sensitivity");
    assert_eq!(speed.value, Some(Val::Float(-0.25)));
    assert!(matches!(speed.kind, Kind::Float { .. }) && speed.keep && speed.group == "mouse");
    assert_eq!(find("hypr:input:natural_scroll").value, Some(Val::Bool(true)));
    assert_eq!(find("hypr:general:gaps_in").value, Some(Val::Int(5)));
    assert_eq!(find("hypr:input:kb_layout").value, Some(Val::Text("us,de".into())));
    // options this Hyprland does not have are left out
    assert!(!all.iter().any(|t| t.key == "hypr:misc:vrr"));

    fake.clear();
    settings::set(&desk, "hypr:input:sensitivity", &Val::Float(0.5)).expect("set");
    settings::set(&desk, "hypr:input:natural_scroll", &Val::Bool(false)).expect("set");
    settings::set(&desk, "hypr:general:layout", &Val::Text("master".into())).expect("set");
    let sent = fake.sent();
    assert!(sent.contains(&"eval hl.config({ input = { sensitivity = 0.5 } })".to_owned()), "{sent:?}");
    // a switch that is a 0 / 1 number in Hyprland gets a number
    assert!(sent.contains(&"eval hl.config({ input = { natural_scroll = 0 } })".to_owned()), "{sent:?}");
    assert!(sent.contains(&"eval hl.config({ general = { layout = \"master\" } })".to_owned()), "{sent:?}");
}

#[test]
fn monitors_go_in_as_one_lua_call() {
    let fake = fake();
    let desk = Desk::hyprland(fake.hypr());
    let mut mons = displays::monitors(&desk);
    assert_eq!(mons.len(), 1);
    mons[0].scale = 1.25;
    fake.clear();
    displays::apply(&desk, &mons).expect("apply");
    assert_eq!(
        fake.sent(),
        [
            "eval hl.monitor({ output = \"DP-1\", disabled = false, mode = \"1920x1080@60.00\", position = \"0x0\", scale = \"1.25\", transform = 0 })"
        ]
    );
    mons[0].enabled = false;
    assert_eq!(displays::apply(&desk, &mons), Err("At least one monitor has to stay on.".into()));
}
