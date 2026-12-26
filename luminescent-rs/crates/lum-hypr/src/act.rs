//! What automations ask of Hyprland: going to a workspace, moving and changing windows, and any dispatcher by name.

use serde_json::{Map, Value};

use crate::Hypr;
use crate::lua::{dispatch, lstr};
use crate::socket::Client;

/// What is sent: Lua, or a dispatcher written the old way.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Code {
    Lua(String),
    Classic(String),
}

fn text<'a>(fields: &'a Map<String, Value>, key: &str) -> &'a str {
    fields.get(key).and_then(Value::as_str).unwrap_or_default().trim()
}

/// The window whose app or title contains `want`, the one used last first; without `want` the one in use.
fn found<'a>(clients: &'a [Client], want: &str) -> Result<&'a Client, String> {
    let want = want.to_lowercase();
    let mut fits: Vec<&Client> = clients
        .iter()
        .filter(|c| !c.address.is_empty())
        .filter(|c| c.class.to_lowercase().contains(&want) || c.title.to_lowercase().contains(&want))
        .collect();
    fits.sort_by_key(|c| c.focus_history_id);
    fits.first().copied().ok_or_else(|| {
        if want.is_empty() { "no window is open".to_owned() } else { format!("no window is called {want}") }
    })
}

fn code(what: &str, fields: &Map<String, Value>, clients: &[Client]) -> Result<Code, String> {
    let need = |key: &str, why: &str| match text(fields, key) {
        "" => Err(why.to_owned()),
        t => Ok(t.to_owned()),
    };
    let on = |key: &str| fields.get(key).and_then(Value::as_bool).unwrap_or(false);
    let window =
        || found(clients, text(fields, "match")).map(|c| (lstr(&format!("address:{}", c.address)), c));
    let lua = match what {
        "hypr_go" => {
            let to = need("workspace", "say which workspace")?;
            dispatch(&format!("hl.dsp.focus({{ workspace = {} }})", lstr(&to)))
        }
        "hypr_move" => {
            let to = need("target", "say which workspace or monitor")?;
            let kind = if text(fields, "to") == "monitor" { "monitor" } else { "workspace" };
            let (w, _) = window()?;
            dispatch(&format!(
                "hl.dsp.window.move({{ {kind} = {}, window = {w}, follow = {} }})",
                lstr(&to),
                on("follow")
            ))
        }
        "hypr_state" => {
            let (w, client) = window()?;
            let of = |call: &str, more: &str| dispatch(&format!("hl.dsp.{call}({{ {more}window = {w} }})"));
            match text(fields, "action") {
                "float" => of("window.float", "action = \"enable\", "),
                "tile" => of("window.float", "action = \"disable\", "),
                "fullscreen" => of("window.fullscreen", "mode = \"fullscreen\", "),
                "maximise" => of("window.fullscreen", "mode = \"maximized\", "),
                "pin" => {
                    // only a floating window can be pinned
                    let first = if client.floating {
                        String::new()
                    } else {
                        of("window.float", "action = \"enable\", ") + " "
                    };
                    first + &of("window.pin", "action = \"toggle\", ")
                }
                "centre" => of("window.center", ""),
                "focus" => of("focus", ""),
                "close" => of("window.close", ""),
                _ => of("window.float", "action = \"toggle\", "),
            }
        }
        "hypr_launch" => {
            let command = need("command", "say what to open")?;
            let workspace = need("workspace", "say which workspace")?;
            let silent = if on("silent") { " silent" } else { "" };
            let rules = format!("{{ workspace = {} }}", lstr(&format!("{workspace}{silent}")));
            dispatch(&format!("hl.dsp.exec_cmd({}, {rules})", lstr(&command)))
        }
        _ => {
            let call = need("call", "type a dispatcher")?;
            return Ok(if call.starts_with("hl.") {
                Code::Lua(dispatch(&call))
            } else {
                Code::Classic(call)
            });
        }
    };
    Ok(Code::Lua(lua))
}

/// Does it. Asks and waits for the compositor: not on the UI thread.
pub fn run(hypr: &Hypr, what: &str, fields: &Map<String, Value>) -> Result<(), String> {
    let clients = if matches!(what, "hypr_move" | "hypr_state") { hypr.clients() } else { Vec::new() };
    match code(what, fields, &clients)? {
        Code::Lua(lua) => hypr.lua(&lua),
        Code::Classic(call) => {
            let reply = hypr.request(&format!("dispatch {call}")).map_err(|e| e.to_string())?;
            let reply = reply.trim();
            if reply == "ok" { Ok(()) } else { Err(reply.lines().next().unwrap_or("no reply").to_owned()) }
        }
    }
}

/// What the command palette and Window Snapper do with one window, by its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Goes to it, whatever workspace it is on.
    Focus,
    /// To the workspace that is in front of you.
    Bring,
    Close,
    /// Above every other window and on every workspace, or not any more.
    Pin,
    /// Into the scratchpad, or out of it again.
    Scratchpad,
}

/// The workspace that is only there when it is called.
const SCRATCHPAD: &str = "scratchpad";

fn is_special(client: &Client) -> bool {
    client.workspace.name.starts_with("special")
}

fn window_code(what: Do, client: &Client, here: &str) -> String {
    let w = lstr(&format!("address:{}", client.address));
    let of = |call: &str, more: &str| dispatch(&format!("hl.dsp.{call}({{ {more}window = {w} }})"));
    let to = |workspace: &str, follow: bool| {
        of("window.move", &format!("workspace = {}, follow = {follow}, ", lstr(workspace)))
    };
    match what {
        Do::Focus => of("focus", ""),
        Do::Bring => format!("{} {}", to(here, false), of("focus", "")),
        Do::Close => of("window.close", ""),
        Do::Pin if client.pinned => of("window.pin", "action = \"disable\", "),
        // only a floating window can be pinned
        Do::Pin if client.floating => of("window.pin", "action = \"enable\", "),
        Do::Pin => {
            let float = of("window.float", "action = \"enable\", ");
            format!("{float} {}", of("window.pin", "action = \"enable\", "))
        }
        Do::Scratchpad if is_special(client) => format!("{} {}", to(here, false), of("focus", "")),
        Do::Scratchpad => {
            // a pinned window is on every workspace, so it would stay
            let first =
                if client.pinned { of("window.pin", "action = \"disable\", ") + " " } else { String::new() };
            first + &to(&format!("special:{SCRATCHPAD}"), false)
        }
    }
}

/// Does it to the window with this address, or to the one in use. Gives back what the window is called.
pub fn to_window(hypr: &Hypr, address: Option<&str>, what: Do) -> Result<Client, String> {
    let clients = hypr.clients();
    let client = match address {
        Some(address) => clients.iter().find(|c| c.address == address).ok_or("That window is gone.")?,
        None => {
            let active = hypr.query("activewindow").unwrap_or(Value::Null);
            let address = active["address"].as_str().unwrap_or_default();
            clients.iter().find(|c| c.address == address).ok_or("There is no window in front.")?
        }
    };
    let monitors = hypr.monitors();
    let here = monitors.iter().find(|m| m.focused).map(|m| m.active_workspace.clone()).unwrap_or_default();
    // a named workspace has a number below zero that nothing can be sent to
    let here = if here.id > 0 { here.id.to_string() } else { format!("name:{}", here.name) };
    hypr.lua(&window_code(what, client, &here))?;
    Ok(client.clone())
}

/// Shows the scratchpad over the workspace in front of you, or puts it away.
pub fn show_scratchpad(hypr: &Hypr) -> Result<(), String> {
    hypr.lua(&dispatch(&format!("hl.dsp.workspace.toggle_special({})", lstr(SCRATCHPAD))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn clients() -> Vec<Client> {
        let one = |address: &str, class: &str, title: &str, id, floating| Client {
            address: address.into(),
            class: class.into(),
            title: title.into(),
            focus_history_id: id,
            floating,
            ..Client::default()
        };
        vec![
            one("0x1", "kitty", "vim", 2, false),
            one("0x2", "firefox", "Mail", 0, true),
            one("0x3", "kitty", "~", 1, false),
        ]
    }

    fn lua(what: &str, fields: Value) -> Result<String, String> {
        match code(what, fields.as_object().expect("fields"), &clients())? {
            Code::Lua(l) => Ok(l),
            Code::Classic(c) => Ok(format!("classic {c}")),
        }
    }

    #[test]
    fn the_window_used_last_is_meant() {
        assert!(
            lua("hypr_state", json!({"action": "close", "match": ""}))
                .expect("the one in use")
                .contains("0x2")
        );
        assert!(
            lua("hypr_state", json!({"action": "close", "match": "Kitty"})).expect("found").contains("0x3")
        );
        assert_eq!(lua("hypr_state", json!({"match": "gimp"})), Err("no window is called gimp".into()));
        let pinned = lua("hypr_state", json!({"action": "pin", "match": "kitty"})).expect("found");
        assert!(pinned.contains("window.float") && pinned.contains("window.pin"));
    }

    #[test]
    fn what_is_typed_can_not_end_the_text_it_is_in() {
        let go = lua("hypr_go", json!({"workspace": "3\" }) os.exit() --"})).expect("code");
        assert!(go.contains("\\\""), "{go}");
        let moved =
            lua("hypr_move", json!({"to": "monitor", "target": "DP-1", "follow": true})).expect("code");
        assert!(moved.contains("monitor = \"DP-1\"") && moved.contains("follow = true"), "{moved}");
        assert!(lua("hypr_go", json!({"workspace": " "})).is_err());
    }

    #[test]
    fn a_dispatcher_goes_as_it_is_written() {
        assert!(
            lua("hypr_dispatch", json!({"call": "hl.dsp.window.center()"}))
                .expect("lua")
                .contains("hl.dsp.window.center()")
        );
        assert_eq!(
            lua("hypr_dispatch", json!({"call": "movefocus l"})).as_deref(),
            Ok("classic movefocus l")
        );
    }

    #[test]
    fn one_window_is_brought_pinned_and_tucked_away() {
        let client = |floating: bool, pinned: bool, on: &str| Client {
            address: "0xa".into(),
            floating,
            pinned,
            workspace: crate::socket::ActiveWorkspace { id: 2, name: on.into() },
            ..Client::default()
        };
        let tiled = client(false, false, "2");
        let bring = window_code(Do::Bring, &tiled, "3");
        assert!(bring.starts_with(
            r#"hl.dispatch(hl.dsp.window.move({ workspace = "3", follow = false, window = "address:0xa" }))"#
        ));
        assert!(bring.ends_with(r#"hl.dispatch(hl.dsp.focus({ window = "address:0xa" }))"#), "{bring}");
        let pin = window_code(Do::Pin, &tiled, "3");
        assert!(pin.contains("window.float") && pin.contains(r#"window.pin({ action = "enable""#), "{pin}");
        let pin = window_code(Do::Pin, &client(true, true, "2"), "3");
        assert!(pin.contains(r#"action = "disable""#) && !pin.contains("float"), "{pin}");
        let away = window_code(Do::Scratchpad, &tiled, "3");
        assert!(away.contains(r#"workspace = "special:scratchpad""#), "{away}");
        let back = window_code(Do::Scratchpad, &client(true, false, "special:scratchpad"), "name:web");
        assert!(back.contains(r#"workspace = "name:web""#), "{back}");
    }
}
