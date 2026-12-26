//! One dashboard as a file (`.lumdash`), to give to someone or to take to another computer.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::store::groups_of;
use super::view::{TabView, str_of};
use super::{DashboardStore, new_id};
use crate::pyjson::{self, Style};

pub const EXTENSION: &str = "lumdash";

impl DashboardStore {
    /// The board as the text of a file.
    pub fn export_board(&self, bid: &str) -> Option<String> {
        let board = self.board(bid)?;
        let tabs = board.0.get("tabs").cloned().unwrap_or_else(|| json!([]));
        let file = json!({"lumdash": 1, "name": board.name(), "tabs": tabs});
        Some(pyjson::to_string(&file, Style::indented(2)))
    }

    /// Adds the dashboard in such a file and shows it. Gives back its name. `taken` says which hotkeys something uses
    /// already: items lose those.
    pub fn import_board(&mut self, text: &str, taken: &dyn Fn(&str) -> bool) -> Result<String, String> {
        let not_one = || "This is not a dashboard from Luminescent (.lumdash).".to_owned();
        let file: Value = serde_json::from_str(text).map_err(|_| not_one())?;
        let mut tabs = file.get("tabs").and_then(Value::as_array).cloned().ok_or_else(not_one)?;
        if file.get("lumdash").is_none() {
            return Err(not_one());
        }
        tabs.retain(Value::is_object);
        for script in tabs.iter_mut().filter_map(|t| t.get_mut("script")?.as_object_mut()) {
            // these would run by themselves as soon as they are on screen: whoever it is must say so first
            script.insert("ask".into(), json!(true));
        }
        self.fresh_copies(&mut tabs, taken);
        let name = file.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
        let name = name.unwrap_or("Dashboard").to_owned();
        self.push_board(&name, tabs);
        Ok(name)
    }

    /// New ids for the boxes and items, with every group running the copies of its items. Items something else has
    /// the hotkey of lose it.
    pub(super) fn fresh_copies(&mut self, tabs: &mut [Value], taken: &dyn Fn(&str) -> bool) {
        let mut ids = std::mem::replace(&mut self.next_id, Box::new(new_id));
        let mut renamed: HashMap<String, String> = HashMap::new();
        for tab in tabs.iter_mut().filter_map(Value::as_object_mut) {
            if TabView(tab).is_tools() {
                tab.insert("tools".into(), json!(true));
            }
            tab.insert("id".into(), json!(ids()));
            super::store::fill_tab(tab, &mut ids);
            let items = tab.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten();
            for item in items.filter_map(Value::as_object_mut) {
                let id = ids();
                if let Some(old) = item.insert("id".into(), json!(id)) {
                    renamed.insert(old.as_str().unwrap_or_default().to_owned(), id);
                }
                if taken(str_of(item, "hotkey")) {
                    item.insert("hotkey".into(), json!(""));
                }
            }
        }
        self.next_id = ids;
        // a group runs the copies of its items, not the ones it was copied from
        for group in tabs.iter_mut().flat_map(groups_of) {
            for id in group.iter_mut() {
                if let Some(new) = id.as_str().and_then(|old| renamed.get(old)) {
                    *id = json!(new);
                }
            }
        }
    }

    pub(super) fn push_board(&mut self, name: &str, tabs: Vec<Value>) -> String {
        let id = self.make_id();
        self.boards_mut().push(json!({"id": id, "name": name, "tabs": tabs}));
        self.data.insert("active".into(), json!(id));
        // members of a group that were on another board of another computer
        self.prune_groups();
        self.structural();
        id
    }

    /// The document as it is now, for [`DashboardStore::record`].
    pub fn snapshot(&self) -> Map<String, Value> {
        self.data.clone()
    }
}
