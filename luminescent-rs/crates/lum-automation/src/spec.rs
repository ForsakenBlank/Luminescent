//! What each node type looks like: its ports, fields and help text.
//!
//! The list is the Python app's own (`@node(...)` in `core/automation.py`), dumped to
//! `fixtures/automation_nodes.json`, so titles, labels and help texts can not drift from it. The dump was made on
//! Linux; the four help texts that read differently on Windows are swapped in here.

use std::sync::OnceLock;

use serde_json::Value;

const NODES_JSON: &str = include_str!("../../../fixtures/automation_nodes.json");
/// The nodes Python does not have, written the same way.
const OWN_JSON: &str = include_str!("own_nodes.json");

/// The colour of each category's header, and its name in the node picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub id: String,
    pub label: String,
    pub colour: String,
}

/// What a choice field offers: a fixed list, or one the app fills in (themes, dashboard items...).
#[derive(Debug, Clone, PartialEq)]
pub enum Choices {
    Fixed(Vec<(String, String)>),
    /// The Python function's name (`_lum_actions`, `_themes`...).
    Dynamic(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec {
    pub key: String,
    pub label: String,
    /// text, multiline, number, bool, choice, hotkey, time, date, file or folder.
    pub kind: String,
    pub default: Value,
    pub choices: Choices,
    /// It can take its value from a wire (a ◆ on its left).
    pub pin: bool,
    pub hint: String,
    /// A field Python's nodes do not have: what a node saved without it works as.
    pub old: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeSpec {
    pub id: String,
    pub title: String,
    pub category: String,
    pub ins: Vec<String>,
    pub outs: Vec<String>,
    pub values: Vec<String>,
    pub fields: Vec<FieldSpec>,
    pub help: String,
    pub width: u32,
    /// Its status line moves by itself (a countdown), so an open editor redraws it.
    pub live: bool,
}

impl NodeSpec {
    pub fn field(&self, key: &str) -> Option<&FieldSpec> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// What a node saved without the field `key` has there.
    pub fn missing(&self, key: &str) -> Option<&Value> {
        self.field(key).map(|f| f.old.as_ref().unwrap_or(&f.default))
    }

    pub fn is_trigger(&self) -> bool {
        self.category == "trigger"
    }

    /// The fields with their defaults, in order (`default_fields`).
    pub fn default_fields(&self) -> serde_json::Map<String, Value> {
        self.fields.iter().map(|f| (f.key.clone(), f.default.clone())).collect()
    }
}

#[derive(Debug)]
pub struct Specs {
    pub categories: Vec<Category>,
    pub compare_ops: Vec<(String, String)>,
    pub nodes: Vec<NodeSpec>,
}

pub fn specs() -> &'static Specs {
    static SPECS: OnceLock<Specs> = OnceLock::new();
    SPECS.get_or_init(|| parse(NODES_JSON))
}

pub fn spec(type_id: &str) -> Option<&'static NodeSpec> {
    specs().nodes.iter().find(|n| n.id == type_id)
}

pub fn category(id: &str) -> Option<&'static Category> {
    specs().categories.iter().find(|c| c.id == id)
}

fn parse(text: &str) -> Specs {
    let root: Value = serde_json::from_str(text).expect("the node list is part of the build and valid JSON");
    let categories = list(&root["categories"])
        .iter()
        .map(|c| Category { id: s(&c["id"]), label: s(&c["label"]), colour: s(&c["colour"]) })
        .collect();
    let compare_ops = pairs(&root["compare_ops"]);
    let own: Value = serde_json::from_str(OWN_JSON).expect("our own nodes are valid JSON");
    let nodes = list(&root["nodes"]).iter().chain(list(&own)).map(node).collect();
    Specs { categories, compare_ops, nodes }
}

fn node(n: &Value) -> NodeSpec {
    let id = s(&n["id"]);
    let help = platform_help(&id, s(&n["help"]));
    NodeSpec {
        title: s(&n["title"]),
        category: s(&n["category"]),
        ins: strings(&n["ins"]),
        outs: strings(&n["outs"]).into_iter().chain(own_outs(&id)).collect(),
        values: strings(&n["values"]),
        fields: list(&n["fields"]).iter().map(field).chain(own_fields(&id)).collect(),
        help,
        width: n["width"].as_u64().unwrap_or(260) as u32,
        live: n["live"].as_bool().unwrap_or(false),
        id,
    }
}

/// The outputs only this app has.
fn own_outs(id: &str) -> Option<String> {
    let can_fail = matches!(
        id,
        "type_text"
            | "set_clipboard"
            | "lum_action"
            | "dash_item"
            | "switch_board"
            | "theme"
            | "open"
            | "open_note"
            | "timer"
            | "volume"
            | "speak"
            | "keep_awake"
            | "power"
    );
    can_fail.then(|| "failed".to_owned())
}

/// What the editor shows for a node type this version does not know (a file from a newer one).
pub fn unknown() -> &'static NodeSpec {
    static UNKNOWN: OnceLock<NodeSpec> = OnceLock::new();
    UNKNOWN.get_or_init(|| NodeSpec {
        id: "unknown".into(),
        title: "Unknown node".into(),
        category: String::new(),
        ins: Vec::new(),
        outs: Vec::new(),
        values: Vec::new(),
        fields: Vec::new(),
        help: "This version of Luminescent does not have this node, so it does nothing here. It is kept as it is.".into(),
        width: 260,
        live: false,
    })
}

/// The fields only this app has. New nodes get the safe default, saved ones go on as they were.
fn own_fields(id: &str) -> Vec<FieldSpec> {
    match id {
        "command" => vec![FieldSpec {
            key: "quote".into(),
            label: "Inserted text is only text, never a command".into(),
            kind: "bool".into(),
            default: Value::Bool(true),
            choices: Choices::Fixed(Vec::new()),
            pin: false,
            hint: String::new(),
            old: Some(Value::Bool(false)),
        }],
        _ => Vec::new(),
    }
}

fn field(f: &Value) -> FieldSpec {
    let choices = match &f["choices"] {
        Value::Object(o) => Choices::Dynamic(o.get("dynamic").map(s).unwrap_or_default()),
        other => Choices::Fixed(pairs(other)),
    };
    FieldSpec {
        key: s(&f["key"]),
        label: s(&f["label"]),
        kind: s(&f["kind"]),
        default: f["default"].clone(),
        choices,
        pin: f["pin"].as_bool().unwrap_or(false),
        hint: s(&f["hint"]),
        old: None,
    }
}

/// Help texts that are not Python's any more, because the node does something else now.
fn new_help(id: &str) -> Option<&'static str> {
    Some(match id {
        "file_op" => {
            "Done carries the new path. Deleted files go to the bin (Settings → Automation can switch that off). Your home folder and what it is in are never deleted, and neither is a path in which {input} or a variable was empty."
        }
        "command" => {
            "Runs the commands one after another (in the background, or in a terminal you can watch). Done/failed carry the output; line fires for every line it prints. What {input}, {clipboard} and variables bring in stays plain text, unless you untick that."
        }
        #[cfg(not(windows))]
        "idle" => {
            "Fires when the PC has not been used for that long, and again when you are back. Keys and the mouse both count, and a playing video counts as being here (Settings → Automation). On desktops that do not say, only the mouse is seen."
        }
        _ => return None,
    })
}

#[cfg(windows)]
fn platform_help(id: &str, linux: String) -> String {
    if let Some(help) = new_help(id) {
        return help.to_owned();
    }
    match id {
        "window" => linux.trim_end_matches(" Needs Hyprland.").to_owned(),
        "speak" => {
            "Windows reads it with its own voice. Linux needs spd-say (speech-dispatcher) or espeak-ng."
                .into()
        }
        "type_text" => "Types into the window that has the keyboard.".into(),
        "wallpaper" => linux
            .replace("GIFs play with swww, videos with mpvpaper.", "Windows shows the first frame of a GIF."),
        _ => linux,
    }
}

#[cfg(not(windows))]
fn platform_help(id: &str, linux: String) -> String {
    new_help(id).map_or(linux, str::to_owned)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn strings(v: &Value) -> Vec<String> {
    list(v).iter().map(s).collect()
}

fn pairs(v: &Value) -> Vec<(String, String)> {
    list(v).iter().map(|p| (s(&p[0]), s(&p[1]))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_node_type_is_there() {
        let specs = specs();
        assert_eq!(specs.nodes.len(), 65 + 21);
        let count = |cat: &str| specs.nodes.iter().filter(|n| n.category == cat).count();
        assert_eq!(
            (count("trigger"), count("action"), count("logic"), count("value"), count("other")),
            (13 + 10, 30 + 11, 10, 11, 1)
        );
        assert_eq!(specs.categories[1].label, "Actions");
        assert_eq!(specs.compare_ops[10], ("ge".to_owned(), "≥".to_owned()));
    }

    #[test]
    fn fields_keep_their_defaults_and_choices() {
        let interval = spec("interval").unwrap();
        assert_eq!(interval.title, "Every…");
        assert!(interval.live);
        assert_eq!(interval.field("seconds").unwrap().default, serde_json::json!(5));
        assert!(interval.field("seconds").unwrap().pin);
        let action = spec("lum_action").unwrap().field("action").unwrap();
        assert_eq!(action.choices, Choices::Dynamic("_lum_actions".into()));
        assert_eq!(spec("hotkey").unwrap().width, 330);
        let fields = spec("notify").unwrap().default_fields();
        assert_eq!(fields.keys().collect::<Vec<_>>(), ["title", "message", "style"]);
    }
}
