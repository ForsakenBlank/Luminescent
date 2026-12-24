//! What a change on the dashboard is called when it can be undone, and undoing it with the boxes gliding back.

use egui::{Context, vec2};
use lum_core::dashboard::DashboardStore;
use serde_json::Value;

use super::dialogs::Ask;
use super::{Act, DashboardUi, Env, UNDO_FOR};

/// A change about to be made.
pub(super) struct Change {
    pub label: String,
    /// Changes with the same one right after each other are one step.
    pub kind: Option<String>,
    /// Something is gone or everything moved: Undo is offered on the toolbar.
    pub offer: bool,
}

fn change(label: impl Into<String>) -> Option<Change> {
    Some(Change { label: label.into(), kind: None, offer: false })
}

fn offered(label: impl Into<String>) -> Option<Change> {
    Some(Change { label: label.into(), kind: None, offer: true })
}

fn boxes(store: &DashboardStore, ids: &[String]) -> String {
    match ids {
        [one] => format!("“{}”", store.tab(one).map(|t| t.title().to_owned()).unwrap_or_default()),
        many => format!("{} boxes", many.len()),
    }
}

fn item(store: &DashboardStore, id: &str) -> String {
    let name = store.find_item(id).map(|(_, i)| i.name().to_owned()).unwrap_or_default();
    if name.is_empty() { "a separator".to_owned() } else { format!("“{name}”") }
}

fn board(store: &DashboardStore, id: &str) -> String {
    format!("“{}”", store.board(id).map(|b| b.name().to_owned()).unwrap_or_default())
}

/// What `act` does to the dashboard; `None` when that is nothing to undo.
pub(super) fn of_act(act: &Act, store: &DashboardStore) -> Option<Change> {
    match act {
        Act::Geometry(id, changes) => {
            let has = |key: &str| changes.iter().any(|(k, _)| *k == key);
            let what = if has("x") || has("y") {
                "Moved"
            } else if has("w") || has("h") {
                "Resized"
            } else if has("collapsed") {
                return None;
            } else {
                "Changed"
            };
            let label = format!("{what} {}", boxes(store, std::slice::from_ref(id)));
            Some(Change { label, kind: Some(what.to_owned()), offer: false })
        }
        Act::DeleteItem(id) => offered(format!("Deleted {}", item(store, id))),
        Act::MoveItem { id, .. } => change(format!("Moved {}", item(store, id))),
        Act::SortTab(id) => offered(format!("Sorted {}", boxes(store, std::slice::from_ref(id)))),
        Act::MoveToBoard(ids, _) => change(format!("Moved {}", boxes(store, ids))),
        Act::PlaceBoxes { boxes: b, .. } => {
            let ids: Vec<String> = b.iter().map(|(id, _, _)| id.clone()).collect();
            change(format!("Moved {}", boxes(store, &ids)))
        }
        Act::MoveBoard(id, _) => change(format!("Moved {}", board(store, id))),
        Act::SetPin(screen, _) => change(format!("Changed what {screen} shows")),
        Act::RestoreTools { .. } => change("Brought back the Tools tab"),
        Act::AddPaths { .. } => change("Added items"),
        Act::AddWidgets { kinds, .. } if kinds.len() > 1 => change("Added widgets"),
        Act::AddWidgets { .. } => change("Added a widget"),
        Act::AddPage { .. } => change("Added a page"),
        Act::AddSeparator { .. } => change("Added a separator"),
        Act::Tidy(_) => offered("Tidied up"),
        _ => None,
    }
}

/// The same for a question that was answered.
pub(super) fn of_ask(ask: &Ask, store: &DashboardStore) -> Option<Change> {
    match ask {
        Ask::NewTab { .. } => change("Added a tab"),
        Ask::RenameTab(id) => change(format!("Renamed {}", boxes(store, std::slice::from_ref(id)))),
        Ask::RenameItem(id) => change(format!("Renamed {}", item(store, id))),
        Ask::RenameBoard(id) => change(format!("Renamed {}", board(store, id))),
        Ask::Heading { .. } => change("Added a heading"),
        Ask::NewBoardName { .. } => change("Added a dashboard"),
        Ask::DeleteBoard(id) => offered(format!("Deleted {}", board(store, id))),
        Ask::DeleteItem(id) => offered(format!("Deleted {}", item(store, id))),
        Ask::RemoveBoxes(ids) => offered(format!("Removed {}", boxes(store, ids))),
        _ => None,
    }
}

impl DashboardUi {
    /// Keeps what the dashboard was before a change that was just made.
    pub(super) fn made(
        &mut self,
        change: Option<Change>,
        before: serde_json::Map<String, Value>,
        store: &mut DashboardStore,
        env: &Env<'_>,
    ) {
        let Some(change) = change else { return };
        if store.record(before, &change.label, change.kind, env.undo_steps) {
            self.offer = change.offer.then(|| std::time::Instant::now() + UNDO_FOR);
        }
    }

    /// Takes the last change back (or makes it again), and lets the boxes glide to where they were.
    pub(super) fn take_back(&mut self, ctx: &Context, store: &mut DashboardStore, again: bool) {
        self.offer = None;
        let place = |store: &DashboardStore, id: &str| store.tab(id).map(|t| (t.x(), t.y()));
        let was: Vec<(String, Option<(i64, i64)>)> =
            self.drawn.iter().map(|d| (d.id.clone(), place(store, &d.id))).collect();
        let done = if again { store.redo() } else { store.undo() };
        if done.is_none() {
            return;
        }
        let now = ctx.input(|i| i.time);
        for (id, was) in was {
            if let (Some(old), Some(new)) = (was, place(store, &id))
                && old != new
            {
                self.glides.insert(id, (vec2((old.0 - new.0) as f32, (old.1 - new.1) as f32), now));
            }
        }
        self.selected.retain(|id| store.tab(id).is_some());
        ctx.request_repaint();
    }
}
