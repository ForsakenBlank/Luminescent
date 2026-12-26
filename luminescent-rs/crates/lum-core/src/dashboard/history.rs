//! Undo and redo for the dashboard: what the whole of it was before each change that was made by hand.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::DashboardStore;
use super::view::str_of;

/// Changes of the same kind this close together are one step: an arrow key held down is not fifty.
const TOGETHER: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone)]
struct Step {
    label: String,
    document: Map<String, Value>,
}

#[derive(Debug, Default)]
pub(super) struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    last: Option<(String, Instant)>,
}

/// Which board is up, the lock, folded boxes and what a page box remembers are not changes to undo: they stay as they
/// are now.
fn with_view_of(mut document: Map<String, Value>, now: &Map<String, Value>) -> Map<String, Value> {
    fn boxes<'a>(d: &'a mut Map<String, Value>, ids: &mut Vec<String>) -> Vec<&'a mut Map<String, Value>> {
        let boards = d.get_mut("boards").and_then(Value::as_array_mut).into_iter().flatten();
        boards
            .filter_map(Value::as_object_mut)
            .inspect(|b| ids.push(str_of(b, "id").to_owned()))
            .filter_map(|b| b.get_mut("tabs")?.as_array_mut())
            .flatten()
            .filter_map(Value::as_object_mut)
            .collect()
    }
    let mut now = now.clone();
    let (mut had, mut ids) = (Vec::new(), Vec::new());
    let views: HashMap<String, (Option<Value>, Option<Value>)> = boxes(&mut now, &mut had)
        .into_iter()
        .map(|t| (str_of(t, "id").to_owned(), (t.get("collapsed").cloned(), t.get("state").cloned())))
        .collect();
    for tab in boxes(&mut document, &mut ids) {
        let Some((folded, state)) = views.get(str_of(tab, "id")) else { continue };
        for (key, value) in [("collapsed", folded), ("state", state)] {
            if let Some(value) = value {
                tab.insert(key.to_owned(), value.clone());
            }
        }
    }
    if let Some(locked) = now.get("locked") {
        document.insert("locked".to_owned(), locked.clone());
    }
    if ids.iter().any(|id| id == str_of(&now, "active")) {
        document.insert("active".to_owned(), now["active"].clone());
    }
    document
}

impl DashboardStore {
    /// Something was changed by hand: `before` is the document as it was. Nothing is kept when it is still the same.
    /// Changes with the same `kind` right after each other are one step. Keeps at most `steps`.
    pub fn record(
        &mut self,
        before: Map<String, Value>,
        label: &str,
        kind: Option<String>,
        steps: usize,
    ) -> bool {
        if steps == 0 || with_view_of(before.clone(), &self.data) == self.data {
            return false;
        }
        let same = kind.is_some()
            && self
                .history
                .last
                .as_ref()
                .is_some_and(|(k, at)| Some(k) == kind.as_ref() && at.elapsed() < TOGETHER);
        if !same {
            self.history.undo.push_back(Step { label: label.to_owned(), document: before });
        }
        while self.history.undo.len() > steps {
            self.history.undo.pop_front();
        }
        self.history.redo.clear();
        self.history.last = kind.map(|k| (k, Instant::now()));
        true
    }

    /// What Ctrl+Z would take back ("Deleted “Firefox”").
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo.back().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo.last().map(|s| s.label.as_str())
    }

    /// Takes the last change back and says which it was.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.history.undo.pop_back()?;
        let now = self.swap(step.document);
        self.history.redo.push(Step { label: step.label.clone(), document: now });
        Some(step.label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let step = self.history.redo.pop()?;
        let now = self.swap(step.document);
        self.history.undo.push_back(Step { label: step.label.clone(), document: now });
        Some(step.label)
    }

    fn swap(&mut self, document: Map<String, Value>) -> Map<String, Value> {
        self.history.last = None;
        let document = with_view_of(document, &self.data);
        let now = std::mem::replace(&mut self.data, document);
        self.structural();
        now
    }
}
