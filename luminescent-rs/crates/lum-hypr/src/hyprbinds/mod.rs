//! Your Hyprland keybinds, readable, and editable in your config files (Python's `core/hyprbinds.py`).
//!
//! With a Lua config (`hyprland.lua`) `hyprctl binds` only says that each bind runs "__lua" (since Hyprland 0.57
//! "HL.Dispatcher(exec_cmd)" or "function: 0x5625...") with a number: the number is Hyprland's reference to the
//! dispatcher (or your function) in its Lua registry. To show
//! "SUPER + G → Open BROWSER: zen-browser" two sources are combined:
//!
//! * Hyprland itself (read only): the real keys and flags of every bind, and, through the Lua registry, the
//!   values the dispatcher was made with (the command after all the `..`, the workspace a loop produced...) or
//!   the file:line of a Lua function,
//! * your config files: every `hl.bind(...)` call with its file and line, the dispatcher it uses
//!   (`hl.dsp.window.close`...) and the variables in it (`mainMod`, `BROWSER`...), worked out as far as plain
//!   strings go.
//!
//! The two lists are matched in order (binds are made in the order the config runs), so binds made in a loop
//! map onto that loop's `hl.bind` line.
//!
//! Editing changes the source text of one `hl.bind` call (keys, or comments it out, or appends a new one),
//! keeps a backup in `data/hypr-backups`, reloads Hyprland and rolls back if Hyprland reports a config error.
//! hyprlang configs (`bind = ...` lines in `.conf` files) are listed and can be opened, but not edited here.

pub mod edit;
pub mod eval;
pub mod lex;
pub mod list;
pub mod parse;

pub use edit::{ADDED_MARK, Places, add, change_keys, delete, edit};
pub use list::{
    Bind, OwnBind, WORKSPACES_OWNER, find_conf_line, key_label, keysym_of_code, load, mods_of, runs_command,
};
pub use parse::{config_files, parse_config, parse_file};

/// Whether a bind from `hyprctl binds` was made in Lua, so its `arg` is a number in the Lua registry.
pub(crate) fn is_lua(bind: &serde_json::Value) -> bool {
    bind.get("dispatcher")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|d| d == "__lua" || d.starts_with(LUA_DISPATCHER) || d.starts_with("function: "))
}

const LUA_DISPATCHER: &str = "HL.Dispatcher(";

/// The dispatcher's own name when Hyprland says it (0.57 and later): `exec_cmd`, `move`, without the group it is in.
pub(crate) fn lua_dispatcher(bind: &serde_json::Value) -> Option<&str> {
    bind.get("dispatcher")?.as_str()?.strip_prefix(LUA_DISPATCHER)?.strip_suffix(')')
}

/// What editing needs from Hyprland.
pub trait Hyprland {
    /// Reloads the config and gives Hyprland a moment to read it.
    fn reload(&self);
    /// The errors Hyprland found in the config, if any.
    fn config_errors(&self) -> Vec<String>;
}

#[cfg(unix)]
mod live {
    use std::time::Duration;

    use serde_json::Value;

    use super::Hyprland;
    use super::lex::tokenize;
    use crate::Hypr;

    impl Hyprland for Hypr {
        fn reload(&self) {
            if let Err(e) = self.request("reload") {
                tracing::warn!("could not reload Hyprland: {e}");
            }
            std::thread::sleep(Duration::from_millis(400));
        }

        fn config_errors(&self) -> Vec<String> {
            let errors = self.query("configerrors");
            let list = errors.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
            list.into_iter()
                .filter_map(|e| e.as_str().map(str::to_owned))
                .filter(|e| !e.trim().is_empty())
                .collect()
        }
    }

    /// Hyprland's Lua: each registry reference's upvalues (what a dispatcher was made with) or the file and
    /// line of a Lua function, one tab-separated line per reference.
    const DUMP: &str = r#"
local function ser(v, d)
  d = d or 0
  local t = type(v)
  if t == "string" then return string.format("%q", v) end
  if t == "number" or t == "boolean" or t == "nil" then return tostring(v) end
  if t == "table" and d < 2 then
    local parts = {}
    for k, x in pairs(v) do parts[#parts + 1] = tostring(k) .. "=" .. ser(x, d + 1) end
    return "{" .. table.concat(parts, ",") .. "}"
  end
  return "<" .. t .. ">"
end
local reg = debug.getregistry()
local out = {}
for _, a in ipairs(LUMI_ARGS) do
  local ok, line = pcall(function()
    local f = reg[a]
    if type(f) ~= "function" then return tostring(a) .. "\t?" end
    local i = debug.getinfo(f, "S")
    if i.what == "C" then
      local ups = {}
      for n = 1, 8 do
        local name, v = debug.getupvalue(f, n)
        if name == nil then break end
        ups[#ups + 1] = ser(v)
      end
      return tostring(a) .. "\tC\t" .. table.concat(ups, "\t")
    end
    return tostring(a) .. "\tL\t" .. i.source .. "\t" .. tostring(i.linedefined)
  end)
  out[#out + 1] = ok and line or (tostring(a) .. "\t?")
end
LUMI_ARGS = nil
return table.concat(out, "\n")
"#;

    /// The dumped upvalues (`"m~3"`, `2.0`, `nil`, `{...}`) as JSON values; strings stay strings.
    fn lua_values(text: &str) -> Vec<Value> {
        text.split('\t')
            .map(|part| {
                let part = part.trim();
                if part.is_empty() || part == "nil" {
                    Value::Null
                } else if part.starts_with('"') {
                    let value = tokenize(part).first().map(|t| t.value.clone());
                    Value::String(value.unwrap_or_else(|| part.trim_matches('"').to_owned()))
                } else if part == "true" || part == "false" {
                    Value::Bool(part == "true")
                } else {
                    match part.parse::<f64>() {
                        Ok(n) => serde_json::json!(n),
                        Err(_) => Value::String(part.to_owned()),
                    }
                }
            })
            .collect()
    }

    /// Hyprland's binds (`j/binds`), each with `"lua"`: `{"kind": "C", "values": [...]}` or
    /// `{"kind": "L", "source", "line"}`.
    pub fn runtime_binds(hypr: &Hypr) -> Vec<Value> {
        let mut binds = hypr.query("binds").and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let args: Vec<String> = binds
            .iter()
            .filter(|b| super::is_lua(b))
            .filter_map(|b| b.get("arg").and_then(Value::as_str))
            .filter(|a| !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect();
        let mut info = serde_json::Map::new();
        if !args.is_empty() {
            let code = format!("repl LUMI_ARGS = {{{}}} {}", args.join(","), DUMP.replace('\n', " "));
            let out = hypr.request(&code).unwrap_or_default();
            for row in out.lines() {
                let cols: Vec<&str> = row.split('\t').collect();
                match cols.as_slice() {
                    [arg, "C", rest @ ..] => {
                        let values = lua_values(&rest.join("\t"));
                        info.insert((*arg).to_owned(), serde_json::json!({"kind": "C", "values": values}));
                    }
                    [arg, "L", source, line, ..] => {
                        let source = source.strip_prefix('@').unwrap_or(source);
                        let line: u64 = line.parse().unwrap_or(0);
                        info.insert(
                            (*arg).to_owned(),
                            serde_json::json!({"kind": "L", "source": source, "line": line}),
                        );
                    }
                    _ => {}
                }
            }
        }
        for b in &mut binds {
            let arg = match b.get("arg") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            if let Some(object) = b.as_object_mut() {
                object.insert("lua".into(), info.get(&arg).cloned().unwrap_or(Value::Null));
            }
        }
        binds
    }
}

#[cfg(unix)]
pub use live::runtime_binds;
