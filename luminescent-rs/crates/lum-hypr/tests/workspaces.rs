//! Workspace sets: the Lua that runs inside Hyprland, driven by a pretend Hyprland with two monitors (A and B),
//! ported from `tests/test_workspaces.py`. The Lua runs in `mlua`'s own Lua 5.4, so no `lua` program is needed.
//! The log says what was focused and with which animation style: "4@A(slide right)".

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use lum_hypr::workspaces::{self, Anim, Config, config, lua_code, monitor_order, stray};
use serde_json::{Value, json};

const MOCK: &str = r#"
local mons = { A = { name = "A" }, B = { name = "B" } }
local spaces, list = {}, {}
local focused = mons.A
local style = "slide"
log = {}
local function ws(key, mon)
  if not spaces[key] then
    local w = { special = false, monitor = mon }
    if type(key) == "number" then w.id = key w.name = tostring(key) else w.name = key:sub(6) end
    spaces[key] = w
    list[#list + 1] = w
  end
  return spaces[key]
end
hl = { dsp = { window = {}, workspace = {} } }
function hl.get_active_monitor() return focused end
function hl.get_active_workspace() return focused.active_workspace end
function hl.get_workspace(id) return spaces[id] end
function hl.get_workspaces() return list end
function hl.animation(a) style = a.enabled and a.style or "none" end
function hl.timer(fn) pending = fn return { set_enabled = function() pending = nil end } end
binds = {}
function hl.bind(keys, fn) binds[keys] = { fn = fn, on = true } local b = binds[keys]
  return { set_enabled = function(_, v) b.on = v end } end
function press(keys) local b = binds[keys] if b and b.on then b.fn() end end
function hl.unbind() end
function hl.workspace_rule(r) rules[#rules + 1] = r.workspace .. "@" .. tostring(r.monitor) return { set_enabled = function() end } end
function hl.dsp.focus(t) return { kind = "focus", id = t.workspace } end
function hl.dsp.window.move(t) return { kind = "movewin", id = t.workspace, window = t.window, follow = t.follow } end
function hl.dsp.workspace.move(t) return { kind = "movews", id = t.workspace, monitor = t.monitor } end
function hl.dsp.workspace.change_id(t) return { kind = "renumber", id = t.workspace, to = t.id } end
function hl.dispatch(d)
  if d.kind == "movews" then
    local w = spaces[d.id]
    if w then w.monitor = mons[d.monitor] log[#log + 1] = "ws" .. d.id .. ">" .. d.monitor end
    return
  end
  if d.kind == "renumber" then
    local w = spaces[d.id]
    spaces[d.id] = nil spaces[d.to] = w w.id = d.to w.name = tostring(d.to)
    log[#log + 1] = d.id .. "=>" .. d.to
    return
  end
  if d.window then log[#log + 1] = d.window .. ">" .. d.id .. (d.follow == false and " quiet" or "") return end
  local w = ws(d.id, focused)
  focused = w.monitor                       -- like Hyprland: focusing a workspace goes to the monitor it is on
  focused.active_workspace = w
  log[#log + 1] = (d.kind == "movewin" and "win>" or "") .. (w.id or w.name) .. "@" .. focused.name .. "(" .. style .. ")"
end
rules = {}
function at(mon, key) focused = mons[mon] focused.active_workspace = ws(key, focused) end
function tick() if pending then local f = pending pending = nil f() end end
function out() print(table.concat(log, " ")) log = {} end
"#;

fn anim() -> Anim {
    Anim { enabled: true, speed: 5.0, bezier: "quick".into(), style: "slide".into() }
}

/// Runs Lua and gives back what it printed, one entry a line.
fn lua(code: &str) -> Vec<String> {
    let lua = mlua::Lua::new();
    let out = Arc::new(Mutex::new(String::new()));
    let sink = out.clone();
    let print = lua
        .create_function(move |_, args: mlua::Variadic<mlua::Value>| {
            let parts: Vec<String> = args.iter().map(|v| v.to_string().unwrap_or_default()).collect();
            let mut text = sink.lock().unwrap();
            text.push_str(&parts.join("\t"));
            text.push('\n');
            Ok(())
        })
        .unwrap();
    lua.globals().set("print", print).unwrap();
    lua.load(code).exec().unwrap_or_else(|e| panic!("the Lua failed: {e}"));
    let text = out.lock().unwrap().clone();
    text.trim().lines().map(str::to_owned).collect()
}

fn cfg(saved: Value) -> Config {
    let mut saved = saved;
    saved["on"] = json!(true);
    config(&saved)
}

fn ab() -> Vec<String> {
    vec!["A".into(), "B".into()]
}

fn run_with(saved: Value, script: &str, own: &[&str], strays: &[String], anim: &Anim) -> Vec<String> {
    let own: HashSet<String> = own.iter().map(|s| (*s).to_owned()).collect();
    let code = lua_code(&cfg(saved), anim, &ab(), &own, strays);
    lua(&format!("{MOCK}{code}{script}"))
}

fn run(saved: Value, script: &str) -> Vec<String> {
    run_with(saved, script, &[], &[], &anim())
}

#[test]
fn it_always_slides_the_way_you_pressed() {
    let lines = run(
        json!({"per": 4, "sets": 2}),
        r#"
    local W = LUMI.ws
    at("A", 1) W.step(-1) out()           -- Left on 1 goes round to 4 and still comes in from the left
    at("A", 4) W.step(1) out()            -- Right on 4 goes round to 1 and comes in from the right
    at("A", 2) W.step(1) out()
    at("A", 2) W.set(-1) out()            -- Up from the first set goes round to the last: from the top, no fade
    at("A", 2) W.set(1) out()
    tick() at("A", 1) hl.dispatch(hl.dsp.focus({ workspace = 3 })) out()   -- afterwards your own style is back
    "#,
    );
    assert_eq!(
        lines,
        [
            "4@A(slide left)",
            "1@A(slide right)",
            "3@A(slide right)",
            "6@A(slide top)",
            "6@A(slide bottom)",
            "3@A(slide)"
        ]
    );
}

#[test]
fn each_monitor_keeps_its_own_workspaces() {
    let lines = run(
        json!({"per": 4, "sets": 2}),
        r#"
    local W = LUMI.ws
    at("A", 3) W.step(1) out()
    at("B", 9) W.step(1) W.step(1) out()  -- B has 9-16
    at("B", 9) W.step(-1) out()           -- round to 12 on B
    at("B", 10) W.set(1) out()            -- 10 -> 14: the same spot in B's second set
    "#,
    );
    assert_eq!(
        lines,
        ["4@A(slide right)", "10@B(slide right) 11@B(slide right)", "12@B(slide left)", "14@B(slide bottom)"]
    );
}

#[test]
fn named_workspaces_are_part_of_the_round() {
    let lines = run(
        json!({"per": 4, "sets": 1}),
        r#"
    local W = LUMI.ws
    at("A", "name:gaming") at("A", 4)
    W.step(1) out()                       -- 4 -> gaming
    W.step(1) out()                       -- gaming -> 1
    W.step(-1) out()                      -- 1 -> gaming
    W.step(-1) out()                      -- gaming -> 4
    at("B", 5) W.step(-1) out()           -- gaming is on A: B just goes round
    "#,
    );
    assert_eq!(
        lines,
        [
            "gaming@A(slide right)",
            "1@A(slide right)",
            "gaming@A(slide left)",
            "4@A(slide left)",
            "8@B(slide left)"
        ]
    );
    let off = run(
        json!({"per": 4, "sets": 1, "named": false}),
        r#"
    at("A", "name:gaming") at("A", 4) LUMI.ws.step(1) out()
    at("A", "name:gaming") LUMI.ws.step(1) out()      -- still a way out of it: back to where you were
    "#,
    );
    assert_eq!(off, ["1@A(slide right)", "1@A(slide right)"]);
}

#[test]
fn a_workspace_on_the_wrong_screen_is_brought_back() {
    let lines = run(
        json!({"per": 4, "sets": 1}),
        r#"
    at("B", 4) at("A", 3)                 -- 4 belongs to A's block but is open on B
    LUMI.ws.step(1) out()
    "#,
    );
    assert_eq!(lines[0], "ws4>A 4@A(slide right)");
}

#[test]
fn wrap_choices_and_other_looks() {
    let first = |saved: Value, script: &str| run(saved, script).first().cloned().unwrap_or_default();
    assert_eq!(
        first(json!({"per": 4, "sets": 2, "split": false}), r#"at("B", 4) LUMI.ws.step(1) out()"#),
        "1@B(slide right)"
    );
    assert_eq!(
        first(
            json!({"per": 4, "sets": 2, "wrap": "stop"}),
            r#"at("A", 4) LUMI.ws.step(1) at("A", 2) LUMI.ws.set(-1) print(#log)"#
        ),
        "0"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 2, "wrap": "next_set"}), r#"at("B", 12) LUMI.ws.step(1) out()"#),
        "13@B(slide right)"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 2, "wrap": "next_set"}), r#"at("B", 16) LUMI.ws.step(1) out()"#),
        "9@B(slide right)"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 1}), r#"at("A", 1) LUMI.ws.step(1, true) out()"#),
        "win>2@A(slide right)"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 1, "anim": "fade"}), r#"at("A", 1) LUMI.ws.step(-1) out()"#),
        "4@A(fade)"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 1, "anim": "none"}), r#"at("A", 1) LUMI.ws.step(-1) out()"#),
        "4@A(none)"
    );
    assert_eq!(
        first(json!({"per": 4, "sets": 1, "anim": "hypr"}), r#"at("A", 1) LUMI.ws.step(-1) out()"#),
        "4@A(slide)"
    );
    // your own slidefade keeps its look, with a direction
    let fade20 = Anim { style: "slidefade 20%".into(), ..anim() };
    let lines =
        run_with(json!({"per": 4, "sets": 1}), r#"at("A", 1) LUMI.ws.step(-1) out()"#, &[], &[], &fade20);
    assert_eq!(lines[0], "4@A(slidefade left 20%)");
}

#[test]
fn old_settings_still_load() {
    // 1.9.0's names
    let c = config(&json!({"on": true, "wrap": "slide", "vertical": "slidevert"}));
    assert_eq!(c.wrap, "round");
    assert_eq!(c.anim, "slide");
    let c = config(&json!({"per": 40, "sets": 0, "anim": "zoom", "first": null}));
    assert_eq!((c.per, c.sets, c.anim.as_str(), c.first.as_str()), (10, 1, "slide", ""));
}

#[test]
fn rules_go_to_the_right_monitor() {
    let lines =
        run_with(json!({"per": 2, "sets": 1}), r#"print(table.concat(rules, " "))"#, &["1"], &[], &anim());
    assert_eq!(lines[0], "2@A 3@B 4@B");
}

#[test]
fn changing_a_setting_reuses_the_binds() {
    let none = HashSet::new();
    let first = lua_code(&cfg(json!({"per": 4, "sets": 2})), &anim(), &ab(), &none, &[]);
    let second = lua_code(&cfg(json!({"per": 2, "sets": 1})), &anim(), &ab(), &none, &[]);
    let script = r#"
    at("A", 2) press("SUPER + CONTROL + Right") out()
    at("A", 2) press("SUPER + CONTROL + Down") print(#log)      -- one set now: Down is switched off
    "#;
    // 2 per set now: Right on 2 goes round to 1
    assert_eq!(lua(&format!("{MOCK}{first}\n{second}{script}")), ["1@A(slide right)", "0"]);
}

#[test]
fn number_keys_pick_inside_the_set() {
    let lines = run(
        json!({"per": 4, "sets": 2, "digits": true}),
        r#"
    at("B", 14) press("SUPER + CONTROL + code:10") out()             -- the 1 key in B's second set
    at("A", 1) press("SUPER + CONTROL + SHIFT + code:13") out()      -- the 4 key, with the window
    print(binds["SUPER + CONTROL + code:14"] == nil)                 -- 5 is not in a set of 4
    "#,
    );
    assert_eq!(lines, ["13@B(slide left)", "win>4@A(slide right)", "true"]);
}

#[test]
fn turning_sets_on_keeps_windows_on_their_monitor() {
    let c = cfg(json!({"per": 4, "sets": 2}));
    let spaces = json!([{"id": 4, "monitor": "B"}, {"id": 1, "monitor": "A"}, {"id": -98, "monitor": "A"},
                        {"id": 9, "monitor": "B"}, {"id": 40, "monitor": "A"}, {"id": 1, "monitor": "A"}]);
    let strays = stray(&c, &ab(), &spaces, &json!([]));
    // 4 is open on B: it becomes B's 12, in place
    let lines = run_with(json!({"per": 4, "sets": 2}), "out()", &[], &strays, &anim());
    assert!(lines.is_empty() || lines == [""]);
    let code = lua_code(&c, &anim(), &ab(), &HashSet::new(), &strays);
    let lines = lua(&format!("{MOCK}at(\"B\", 4) at(\"A\", 1)\n{code}out()"));
    assert_eq!(lines, ["4=>12"]);
    // 12 is taken already: the windows of 4 go over to it without pulling you along
    let spaces = json!([{"id": 4, "monitor": "B"}, {"id": 12, "monitor": "B"}]);
    let clients =
        json!([{"address": "0xabc", "workspace": {"id": 4}}, {"address": "0xdef", "workspace": {"id": 12}}]);
    let strays = stray(&c, &ab(), &spaces, &clients);
    assert_eq!(strays.len(), 1);
    assert!(
        strays[0].contains("0xabc")
            && strays[0].contains("follow = false")
            && strays[0].contains("workspace = 12")
    );
}

#[test]
fn monitor_order_and_layout() {
    let mons = json!([{"name": "HDMI-A-2", "x": 1920, "y": 0}, {"name": "HDMI-A-3", "x": 0, "y": 0}]);
    assert_eq!(monitor_order(&mons, &json!([]), ""), ["HDMI-A-3", "HDMI-A-2"]); // left to right
    let rules = json!([{"workspaceString": "name:gaming", "monitor": "HDMI-A-3"},
                       {"workspaceString": "1", "monitor": "HDMI-A-2"}]);
    let order = monitor_order(&mons, &rules, "");
    assert_eq!(order, ["HDMI-A-2", "HDMI-A-3"]); // your rule for 1 wins
    assert_eq!(monitor_order(&mons, &rules, "HDMI-A-3"), ["HDMI-A-3", "HDMI-A-2"]);
    assert_eq!(monitor_order(&mons, &rules, "gone"), order);
    let c = config(&json!({"per": 4, "sets": 2}));
    assert_eq!(
        workspaces::layout(&c, &order)[1],
        ("HDMI-A-3".to_owned(), vec![vec![9, 10, 11, 12], vec![13, 14, 15, 16]])
    );
    let c = config(&json!({"per": 3, "sets": 1, "split": false}));
    assert_eq!(workspaces::layout(&c, &order), [(String::new(), vec![vec![1, 2, 3]])]);
}

#[test]
fn the_animation_and_caelestia_bar() {
    let reply = json!([[{"name": "global"}, {"name": "workspaces", "enabled": true, "speed": 4.0, "bezier": "quick", "style": "slidefade 20%"}]]);
    let a = workspaces::anim_of(&reply);
    assert_eq!(a, Anim { enabled: true, speed: 4.0, bezier: "quick".into(), style: "slidefade 20%".into() });
    assert_eq!(workspaces::anim_of(&json!(null)), Anim::default());
    assert_eq!(workspaces::slide_parts("slidevert"), ("slide", String::new()));
    let shell = json!({"bar": {"workspaces": {"shown": 5, "other": true}}, "keep": 1});
    let next = workspaces::caelestia_shown(&shell, 4).unwrap();
    assert_eq!(next, json!({"bar": {"workspaces": {"shown": 4, "other": true}}, "keep": 1}));
    assert!(workspaces::caelestia_shown(&next, 4).is_none());
    assert_eq!(
        workspaces::caelestia_shown(&json!({}), 3).unwrap(),
        json!({"bar": {"workspaces": {"shown": 3}}})
    );
}
