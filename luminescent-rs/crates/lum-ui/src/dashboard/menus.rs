//! The page's menus: the toolbar's, and the right-click menus of the open space, a box and a row.

use egui::{Pos2, Ui, vec2};
use lum_core::dashboard::{DashboardStore, FULL_PAGES, ItemView, TabView};
use serde_json::json;

use super::dialogs::{Ask, Focus};
use super::{Act, Cx, DashboardUi, app_picker};
use crate::overlay::nav::Side;
use crate::overlay::pages;
use crate::widgets::{Button, IconButton, IconShape, menu};

const TIDY_STYLES: [(&str, &str); 3] = [
    ("columns", "Columns (every box keeps its width)"),
    ("grid", "Grid (tabs the same width)"),
    ("rows", "Rows (left to right, then the next row)"),
];
const TIDY_ORDERS: [(&str, &str); 3] =
    [("position", "Keep the order they are in"), ("name", "By name, A to Z"), ("size", "Biggest first")];
const FRAMES: [(&str, &str); 3] = [
    ("panel", "Panel (a background and a border)"),
    ("border", "Just a border"),
    ("none", "Nothing (only the picture)"),
];
const FITS: [(&str, &str); 3] =
    [("fit", "Fit inside"), ("fill", "Fill the box (crop the edges)"), ("stretch", "Stretch to the box")];
const CORNERS: [(i64, &str); 5] =
    [(0, "Square"), (6, "A little round"), (12, "Round"), (24, "Very round"), (999, "As round as it goes")];
const SOLID: [f64; 5] = [1.0, 0.85, 0.7, 0.5, 0.3];
const SNAPS: [(i64, &str); 5] =
    [(0, "Off (smooth, pixel by pixel)"), (4, "4 px"), (8, "8 px"), (16, "16 px"), (32, "32 px")];

fn mark(on: bool) -> &'static str {
    if on { "●  " } else { "     " }
}

/// The pages that can sit on the dashboard as a box: not the ones that fill the screen.
pub(super) fn boxable_pages() -> Vec<(&'static str, &'static str)> {
    pages::all_pages().filter(|(key, _)| !FULL_PAGES.contains(key)).map(|(k, n)| (*k, *n)).collect()
}

/// What a box can have in front of its title.
const ICONS: &[IconShape] = &[
    IconShape::Star,
    IconShape::Gamepad,
    IconShape::Code,
    IconShape::Media,
    IconShape::Film,
    IconShape::Picture,
    IconShape::Globe,
    IconShape::Folder,
    IconShape::Edit,
    IconShape::Book,
    IconShape::Bolt,
    IconShape::Chip,
    IconShape::Cup,
    IconShape::Moon,
    IconShape::Sun,
    IconShape::Sparkle,
];

/// "Look": what this box has of its own. The first entry of each goes back to Settings → Dashboard & Scripts.
fn look_menu(ui: &mut Ui, cx: &Cx<'_>, tab: &TabView<'_>, acts: &mut Vec<Act>) {
    use super::look::{HEADERS, VIEWS};
    let id = tab.id().to_owned();
    let set = |acts: &mut Vec<Act>, key: &'static str, value: serde_json::Value| {
        acts.push(Act::Geometry(id.clone(), vec![(key, value)]));
    };
    let none = serde_json::Value::Null;
    menu::submenu(ui, "Look", |ui| {
        if tab.kind() == "items" {
            menu::submenu(ui, "Items", |ui| {
                if menu::check_item(ui, "Like the setting", &mut tab.look("view").is_none()).clicked() {
                    set(acts, "view", none.clone());
                }
                for (key, name, _) in VIEWS {
                    if menu::check_item(ui, name, &mut (tab.look("view") == Some(*key))).clicked() {
                        set(acts, "view", json!(key));
                    }
                }
            });
        }
        menu::submenu(ui, "Header", |ui| {
            let own = if tab.kind() == "widget" { "As widgets have it" } else { "Like the setting" };
            if menu::check_item(ui, own, &mut tab.look("header").is_none()).clicked() {
                set(acts, "header", none.clone());
            }
            for (key, name, _) in HEADERS {
                if menu::check_item(ui, name, &mut (tab.look("header") == Some(*key))).clicked() {
                    set(acts, "header", json!(key));
                }
            }
        });
        menu::submenu(ui, "Colour", |ui| {
            if menu::check_item(ui, "The theme's", &mut tab.look("accent").is_none()).clicked() {
                set(acts, "accent", none.clone());
            }
            for (name, hex) in lum_core::notes::COLOURS {
                if menu::swatch_item(ui, name, hex, tab.look("accent") == Some(hex)).clicked() {
                    set(acts, "accent", json!(hex));
                }
            }
        });
        menu::submenu(ui, "Icon", |ui| {
            if menu::check_item(ui, "None", &mut tab.look("icon").is_none()).clicked() {
                set(acts, "icon", none.clone());
            }
            egui::Grid::new("box-icons").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                for (i, icon) in ICONS.iter().enumerate() {
                    let name = format!("{icon:?}");
                    let on = tab.look("icon") == Some(name.as_str());
                    let button = IconButton::shape(*icon).size(30.0).checked(on).tooltip(name.clone());
                    if ui.add(button).clicked() {
                        set(acts, "icon", json!(name));
                        ui.close();
                    }
                    if i % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        });
        menu::submenu(ui, "Background", |ui| {
            if menu::check_item(ui, "Like the setting", &mut tab.solid().is_none()).clicked() {
                set(acts, "solid", none.clone());
            }
            for (v, name) in
                [(1.0, "Solid"), (0.75, "A little see-through"), (0.45, "See-through"), (0.0, "Clear")]
            {
                let on = tab.solid().is_some_and(|s| (s - v).abs() < 0.01);
                if menu::check_item(ui, name, &mut on.clone()).clicked() {
                    set(acts, "solid", json!(v));
                }
            }
        });
        let _ = cx;
    });
}

impl DashboardUi {
    // ── the toolbar ───────────────────────────────────────────────────────

    pub(super) fn boards_bar(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        acts: &mut Vec<Act>,
    ) {
        let count = store.board_count();
        let active = store.active_board();
        let pills: f32 = store.boards().map(|b| b.name().chars().count() as f32 * 7.5 + 30.0).sum();
        let compact = count > 1 && pills + 560.0 > cx.slot.canvas.width() - 120.0;
        if count > 1 && !compact {
            for board in store.boards() {
                let pill = ui.add(Button::new(board.name()).checked(board.id() == active.id()));
                if pill.clicked() {
                    acts.push(Act::SwitchBoard(board.id().to_owned()));
                }
                let id = board.id().to_owned();
                pill.context_menu(|ui| self.board_menu(ui, store, cx, &id, acts));
            }
        }
        let label = if compact {
            active.name().to_owned()
        } else if count > 1 {
            String::new()
        } else {
            "Dashboards".to_owned()
        };
        let more = if compact { Button::new(label).checked(true) } else { Button::ghost(label) };
        let more = ui.add(more.menu().name("Dashboards"));
        crate::widgets::tip(more.clone(), "Switch dashboard, new dashboard, rename, delete…");
        let id = active.id().to_owned();
        egui::Popup::menu(&more).show(|ui| self.board_menu(ui, store, cx, &id, acts));
        super::dock_rule(ui, matches!(cx.env.toolbar.side, Side::Left | Side::Right));
    }

    fn board_menu(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        bid: &str,
        acts: &mut Vec<Act>,
    ) {
        let Some(board) = store.board(bid) else { return };
        let active = store.active_id().to_owned();
        let count = store.board_count();
        if count > 1 {
            for other in store.boards() {
                if menu::item(ui, &format!("{}{}", mark(other.id() == active), other.name())).clicked() {
                    acts.push(Act::SwitchBoard(other.id().to_owned()));
                }
            }
            menu::separator(ui);
        }
        if menu::item(ui, "New dashboard…").clicked() {
            acts.push(Act::Ask(Ask::NewBoardHow));
        }
        if menu::item(ui, &format!("Rename “{}”…", board.name())).clicked() {
            acts.push(Act::Ask(Ask::RenameBoard(bid.to_owned())));
        }
        if count > 1 {
            let at = store.boards().position(|b| b.id() == bid).unwrap_or(0);
            if at > 0 && menu::item(ui, &format!("Move “{}” left", board.name())).clicked() {
                acts.push(Act::MoveBoard(bid.to_owned(), -1));
            }
            if at + 1 < count && menu::item(ui, &format!("Move “{}” right", board.name())).clicked() {
                acts.push(Act::MoveBoard(bid.to_owned(), 1));
            }
        }
        let others: Vec<&str> =
            cx.slot.screens.iter().map(|s| s.name.as_str()).filter(|n| *n != self.host).collect();
        if !others.is_empty() {
            crate::widgets::menu::submenu(ui, &format!("Show “{}” on screen", board.name()), |ui| {
                let pinned = store.pinned_screens(bid);
                for name in &others {
                    let on = pinned.iter().any(|p| p == name);
                    if menu::item(ui, &format!("{}{name}", mark(on))).clicked() {
                        acts.push(Act::SetPin(
                            (*name).to_owned(),
                            if on { String::new() } else { bid.to_owned() },
                        ));
                    }
                }
            });
        }
        if menu::item(ui, &format!("Export “{}” to a file…", board.name())).clicked() {
            acts.push(Act::ExportBoard(bid.to_owned()));
        }
        if menu::item(ui, "Import from a file…").clicked() {
            acts.push(Act::ImportBoard);
        }
        ui.add_enabled_ui(count > 1, |ui| {
            if menu::danger(ui, &format!("Delete “{}”…", board.name())).clicked() {
                acts.push(Act::Ask(Ask::DeleteBoard(bid.to_owned())));
            }
        });
    }

    /// What can be added: a tab of items, a picture, a page.
    pub(super) fn add_menu(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        at: Option<Pos2>,
        acts: &mut Vec<Act>,
    ) {
        let screen = cx.slot.screen.to_owned();
        let board = self.board_for(&screen);
        let at_or_free = |this: &DashboardUi| at.unwrap_or_else(|| this.free_spot(cx.slot));
        if menu::item(ui, "Tab of items…").clicked() {
            acts.push(Act::Ask(Ask::NewTab {
                at: at_or_free(self),
                screen: screen.clone(),
                board: board.clone(),
            }));
        }
        if menu::item(ui, "Picture or GIF…").clicked() {
            acts.push(Act::ChoosePicture {
                at: at_or_free(self),
                screen: screen.clone(),
                board: board.clone(),
            });
        }
        crate::widgets::menu::submenu(ui, "Widget", |ui| {
            for (kind, name, _) in super::widget::KINDS {
                if menu::item(ui, name).clicked() {
                    acts.push(Act::AddWidgets {
                        kinds: vec![*kind],
                        at: at_or_free(self),
                        screen: screen.clone(),
                        board: board.clone(),
                    });
                }
            }
        });
        let pick = |ui: &mut Ui, acts: &mut Vec<Act>, this: &DashboardUi| {
            // a page has one state (what is typed, where it is scrolled), so two boxes of it would fight over it
            let shown = if board.is_empty() { Some(store.active_board()) } else { store.board(&board) };
            let there: Vec<String> = shown
                .into_iter()
                .flat_map(|b| b.tabs().collect::<Vec<_>>())
                .filter(|t| t.kind() == "page")
                .map(|t| t.page().to_owned())
                .collect();
            for (key, name) in boxable_pages() {
                if there.iter().any(|p| p == key) {
                    let item = ui.add_enabled_ui(false, |ui| menu::item(ui, name)).inner;
                    item.on_disabled_hover_text("This dashboard has that page already");
                    continue;
                }
                if menu::item(ui, name).clicked() {
                    let at = at_or_free(this);
                    acts.push(Act::AddPage {
                        key: key.to_owned(),
                        at,
                        screen: screen.clone(),
                        board: board.clone(),
                        size: Self::page_size(cx.slot, at),
                    });
                }
            }
        };
        if at.is_some() {
            crate::widgets::menu::submenu(ui, "Page", |ui| pick(ui, acts, self));
        } else {
            menu::separator(ui);
            menu::heading(ui, "PAGES  (resizable boxes)");
            pick(ui, acts, self);
        }
    }

    /// The board a box added on `screen` goes to: the one pinned there, else the active one.
    pub(super) fn board_for(&self, screen: &str) -> String {
        self.pins.get(screen).cloned().unwrap_or_default()
    }

    pub(super) fn tidy_menu(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        acts: &mut Vec<Act>,
    ) {
        menu::heading(ui, "ARRANGE");
        for (key, label) in TIDY_STYLES {
            let mut on = cx.env.tidy_style == key;
            if menu::check_item(ui, label, &mut on).clicked() {
                acts.push(Act::SetSetting("dashboard.tidy_style", json!(key)));
                acts.push(Act::Tidy(None));
            }
        }
        menu::separator(ui);
        menu::heading(ui, "ORDER");
        for (key, label) in TIDY_ORDERS {
            let mut on = cx.env.tidy_order == key;
            if menu::check_item(ui, label, &mut on).clicked() {
                acts.push(Act::SetSetting("dashboard.tidy_order", json!(key)));
                acts.push(Act::Tidy(None));
            }
        }
        menu::separator(ui);
        if menu::item(ui, "Tidy up now").clicked() {
            acts.push(Act::Tidy(None));
        }
        let shown: Vec<String> = self.drawn.iter().map(|d| d.id.clone()).collect();
        if menu::item(ui, "Fold every box").clicked() {
            acts.push(Act::Fold(shown.clone(), true));
        }
        if menu::item(ui, "Unfold every box").clicked() {
            acts.push(Act::Fold(shown, false));
        }
        let _ = store;
    }

    // ── the open space ────────────────────────────────────────────────────

    pub(super) fn canvas_menu(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        acts: &mut Vec<Act>,
    ) {
        let slot = cx.slot;
        self.ctx_screen = slot.screen.to_owned();
        let at = self.menu_at.map(|p| p - slot.canvas.min.to_vec2()).unwrap_or(Pos2::ZERO);
        crate::widgets::menu::submenu(ui, "+  Add here", |ui| self.add_menu(ui, store, cx, Some(at), acts));
        // another screen: which dashboard it shows
        if slot.extra_screen.is_some() && slot.screens.len() > 1 {
            crate::widgets::menu::submenu(ui, "This screen shows", |ui| {
                let current = store.screen_board(slot.screen).map(|b| b.id().to_owned());
                if menu::item(
                    ui,
                    &format!("{}The active dashboard (follows the toolbar)", mark(current.is_none())),
                )
                .clicked()
                {
                    acts.push(Act::SetPin(slot.screen.to_owned(), String::new()));
                }
                menu::separator(ui);
                for board in store.boards() {
                    let on = current.as_deref() == Some(board.id());
                    if menu::item(ui, &format!("{}Always “{}”", mark(on), board.name())).clicked() {
                        acts.push(Act::SetPin(slot.screen.to_owned(), board.id().to_owned()));
                    }
                }
            });
        }
        if !self.selected.is_empty() {
            menu::separator(ui);
            menu::heading(ui, &format!("{} SELECTED", self.selected.len()));
            let sel = self.selected.clone();
            if menu::item(ui, "Fold them").clicked() {
                acts.push(Act::Fold(sel.clone(), true));
            }
            if menu::item(ui, "Unfold them").clicked() {
                acts.push(Act::Fold(sel.clone(), false));
            }
            self.move_to_board_menu(ui, store, &sel, acts);
            self.screen_menu(ui, cx, &sel, acts);
            if menu::danger(ui, "Remove them…").clicked() {
                acts.push(Act::Remove(sel));
            }
        }
        menu::separator(ui);
        if menu::item_with_hint(ui, "Select all", "Ctrl+A").clicked() {
            acts.push(Act::SelectAll);
        }
        if menu::item(ui, "Tidy up this screen").clicked() {
            acts.push(Act::Tidy(Some(slot.screen.to_owned())));
        }
        for (label, what, key, act) in [
            (store.undo_label(), "Undo", "Ctrl+Z", Act::Undo),
            (store.redo_label(), "Redo", "Ctrl+Shift+Z", Act::Redo),
        ] {
            let text = label.map(|l| format!("{what}: {l}"));
            if text.is_some_and(|text| menu::item_with_hint(ui, &text, key).clicked()) {
                acts.push(act);
            }
        }
        crate::widgets::menu::submenu(ui, "Snap to a grid", |ui| {
            for (v, text) in SNAPS {
                let mut on = cx.env.snap == v || (v == 0 && cx.env.snap <= 1);
                if menu::check_item(ui, text, &mut on).clicked() {
                    acts.push(Act::SetSetting("dashboard.snap", json!(v)));
                }
            }
        });
        crate::widgets::menu::submenu(ui, "Toolbar", |ui| {
            let bar = cx.env.toolbar;
            let sides = [
                (Side::Bottom, "bottom", "At the bottom"),
                (Side::Top, "top", "At the top"),
                (Side::Left, "left", "On the left"),
                (Side::Right, "right", "On the right"),
            ];
            for (side, key, text) in sides {
                let mut on = bar.side == side;
                if menu::check_item(ui, text, &mut on).clicked() {
                    acts.push(Act::SetSetting("dashboard.toolbar_position", json!(key)));
                }
            }
            menu::separator(ui);
            let mut hides = bar.hides;
            if menu::check_item(ui, "Hide until the mouse is there", &mut hides).clicked() {
                acts.push(Act::SetSetting("dashboard.toolbar_autohide", json!(!bar.hides)));
            }
        });
        let board = store.screen_board(slot.screen).or_else(|| Some(store.active_board())).filter(|_| true);
        if let Some(board) = board
            && !board.has_tools()
            && menu::item(ui, "Bring back the Tools tab").clicked()
        {
            let on_main = slot.extra_screen.is_none();
            acts.push(Act::RestoreTools {
                x: at.x as i64,
                y: at.y as i64,
                board: board.id().to_owned(),
                screen: if on_main { String::new() } else { slot.screen.to_owned() },
            });
        }
        menu::separator(ui);
        let locked = cx.locked;
        if menu::item(ui, if locked { "Unlock layout" } else { "Lock layout" }).clicked() {
            acts.push(Act::SetLocked(!locked));
        }
    }

    fn move_to_board_menu(&self, ui: &mut Ui, store: &DashboardStore, ids: &[String], acts: &mut Vec<Act>) {
        let here = ids
            .first()
            .and_then(|id| store.board_of_tab(id))
            .map_or_else(|| store.active_id().to_owned(), |b| b.id().to_owned());
        let others: Vec<(String, String)> = store
            .boards()
            .filter(|b| b.id() != here)
            .map(|b| (b.id().to_owned(), b.name().to_owned()))
            .collect();
        if others.is_empty() {
            return;
        }
        let title = if ids.len() > 1 {
            format!("Move {} boxes to dashboard", ids.len())
        } else {
            "Move to dashboard".to_owned()
        };
        crate::widgets::menu::submenu(ui, &title, |ui| {
            for (bid, name) in &others {
                if menu::item(ui, name).clicked() {
                    acts.push(Act::MoveToBoard(ids.to_vec(), bid.clone()));
                }
            }
        });
    }

    /// "Move to screen", when there is more than one.
    fn screen_menu(&self, ui: &mut Ui, cx: &Cx<'_>, ids: &[String], acts: &mut Vec<Act>) {
        if cx.slot.screens.len() < 2 {
            return;
        }
        crate::widgets::menu::submenu(ui, "Move to screen", |ui| {
            for screen in cx.slot.screens {
                let all_here =
                    ids.iter().all(|id| self.drawn.iter().any(|d| &d.id == id && d.screen == screen.name));
                let label = if screen.name == self.host {
                    format!("{}  (this screen)", screen.name)
                } else {
                    screen.name.clone()
                };
                ui.add_enabled_ui(!all_here, |ui| {
                    if menu::item(ui, &format!("{}{label}", mark(all_here))).clicked() {
                        let boxes =
                            ids.iter()
                                .map(|id| {
                                    let at =
                                        self.drawn.iter().find(|d| &d.id == id).map_or(Pos2::ZERO, |d| {
                                            d.rect.min - cx.slot.canvas.min.to_vec2()
                                        });
                                    (id.clone(), at.x as i64, at.y as i64)
                                })
                                .collect();
                        acts.push(Act::PlaceBoxes { boxes, screen: screen.name.clone() });
                    }
                });
            }
        });
    }

    // ── a box ─────────────────────────────────────────────────────────────

    pub(super) fn tab_menu(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &Cx<'_>, tab: &TabView<'_>) {
        let mut acts = Vec::new();
        let id = tab.id().to_owned();
        let several = self.is_selected(&id) && self.selected.len() > 1;
        let group = if several { self.selected.clone() } else { vec![id.clone()] };
        self.ctx_screen = cx.slot.screen.to_owned();
        match tab.kind() {
            "picture" => self.picture_entries(ui, cx, tab, &mut acts),
            "widget" => {
                if tab.widget() == "script" && menu::item(ui, "Set it up…").clicked() {
                    self.script_dialog = Some(super::script::ScriptDialog::new(tab));
                }
                look_menu(ui, cx, tab, &mut acts);
            }
            "page" => {
                let name = pages::title(tab.page()).unwrap_or(tab.page());
                if menu::item(ui, &format!("Open {name} as the full page")).clicked() {
                    self.out.open_page = Some(tab.page().to_owned());
                }
                if menu::item(ui, "Rename box…").clicked() {
                    acts.push(Act::Ask(Ask::RenameTab(id.clone())));
                }
                look_menu(ui, cx, tab, &mut acts);
            }
            _ => {
                if menu::item(ui, "Add item…").clicked() {
                    acts.push(Act::NewItem { tab: id.clone(), kind: "item", index: -1 });
                }
                if cx.env.app_picker && app_picker::available() && menu::item(ui, "Add apps…").clicked() {
                    acts.push(Act::AddApps { tab: id.clone(), index: -1 });
                }
                if menu::item(ui, "Add files…").clicked() {
                    acts.push(Act::AddFiles(id.clone()));
                }
                if menu::item(ui, "Add group (runs several items)…").clicked() {
                    acts.push(Act::NewItem { tab: id.clone(), kind: "group", index: -1 });
                }
                if menu::item(ui, "Add heading…").clicked() {
                    acts.push(Act::NewHeading { tab: id.clone(), index: -1 });
                }
                if menu::item(ui, "Add separator").clicked() {
                    acts.push(Act::AddSeparator { tab: id.clone(), index: -1 });
                }
                menu::separator(ui);
                if menu::item(ui, "Rename tab…").clicked() {
                    acts.push(Act::Ask(Ask::RenameTab(id.clone())));
                }
                if menu::item(ui, "Sort items A–Z").clicked() {
                    acts.push(Act::SortTab(id.clone()));
                }
                look_menu(ui, cx, tab, &mut acts);
            }
        }
        menu::separator(ui);
        self.move_to_board_menu(ui, store, &group, &mut acts);
        self.screen_menu(ui, cx, &group, &mut acts);
        menu::separator(ui);
        let text = if several {
            format!("Remove the {} selected boxes…", group.len())
        } else if tab.kind() == "items" {
            "Delete tab…".to_owned()
        } else {
            "Take it off the dashboard".to_owned()
        };
        if menu::item(ui, &text).clicked() {
            acts.push(Act::Remove(group));
        }
        self.acts.extend(acts);
    }

    fn picture_entries(&mut self, ui: &mut Ui, cx: &Cx<'_>, tab: &TabView<'_>, acts: &mut Vec<Act>) {
        let id = tab.id().to_owned();
        let set = |acts: &mut Vec<Act>, key: &'static str, value: serde_json::Value| {
            acts.push(Act::Geometry(id.clone(), vec![(key, value)]));
        };
        if menu::item(ui, "Choose a picture…").clicked() {
            acts.push(Act::ChangePicture(tab.id().to_owned()));
        }
        crate::widgets::menu::submenu(ui, "Frame", |ui| {
            for (key, text) in FRAMES {
                let mut on = tab.frame() == key;
                if menu::check_item(ui, text, &mut on).clicked() {
                    set(acts, "frame", json!(key));
                }
            }
            if tab.frame() == "border" {
                let mut on = tab.border_accent();
                if menu::check_item(ui, "Border in the accent colour", &mut on).clicked() {
                    set(acts, "border_accent", json!(on));
                }
            }
        });
        crate::widgets::menu::submenu(ui, "Fill the box", |ui| {
            for (key, text) in FITS {
                let mut on = tab.fit() == key;
                if menu::check_item(ui, text, &mut on).clicked() {
                    set(acts, "fit", json!(key));
                }
            }
        });
        crate::widgets::menu::submenu(ui, "Corners", |ui| {
            for (v, text) in CORNERS {
                let mut on = tab.radius() == v;
                if menu::check_item(ui, text, &mut on).clicked() {
                    set(acts, "radius", json!(v));
                }
            }
        });
        crate::widgets::menu::submenu(ui, "How solid", |ui| {
            for v in SOLID {
                let mut on = (tab.opacity() - v).abs() < 0.01;
                if menu::check_item(ui, &format!("{} %", (v * 100.0) as i64), &mut on).clicked() {
                    set(acts, "opacity", json!(v));
                }
            }
        });
        if tab.picture_path().to_lowercase().ends_with(".gif") {
            crate::widgets::menu::submenu(ui, "GIF speed", |ui| {
                let mut same = tab.gif_speed().is_none();
                if menu::check_item(ui, "Like the setting (Settings → Appearance)", &mut same).clicked() {
                    set(acts, "gif_speed", serde_json::Value::Null);
                }
                menu::separator(ui);
                for (v, text) in crate::gif::SPEEDS {
                    let mut on = tab.gif_speed().is_some_and(|own| (own - v).abs() < 0.001);
                    if menu::check_item(ui, text, &mut on).clicked() {
                        set(acts, "gif_speed", json!(v));
                    }
                }
            });
        }
        let mut bar = tab.title_bar();
        if menu::check_item(ui, "Title bar", &mut bar).clicked() {
            set(acts, "title_bar", json!(bar));
        }
        if menu::item(ui, "Rename…").clicked() {
            acts.push(Act::Ask(Ask::RenameTab(tab.id().to_owned())));
        }
        if !cx.locked && menu::item(ui, "Size of the picture").clicked() {
            let path = lum_platform::runner::expand(tab.picture_path());
            let ctx = ui.ctx().clone();
            if let Some(size) = self.pictures().get(&ctx, &path).map(|t| t.size_vec2())
                && size.x > 0.0
            {
                let pad = if tab.frame() == "panel" { 16.0 } else { 0.0 };
                let w = tab.w() as f32;
                let h = ((w - pad) * size.y / size.x + pad) as i64;
                acts.push(Act::Geometry(tab.id().to_owned(), vec![("h", json!(h))]));
            }
        }
        let _ = vec2(0.0, 0.0);
    }

    // ── a row ─────────────────────────────────────────────────────────────

    pub(super) fn item_menu(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        tab: &TabView<'_>,
        item: &ItemView<'_>,
        acts: &mut Vec<Act>,
    ) {
        self.ctx_screen = cx.slot.screen.to_owned();
        let kind = item.kind();
        let iid = item.id().to_owned();
        let plain = kind == "item" && item.action().is_empty();
        let index = tab.items().position(|i| i.id() == item.id()).unwrap_or(0);
        if item.runnable() {
            if menu::item(ui, "▶  Run").clicked() {
                acts.push(Act::Run(iid.clone(), None));
                self.out.hide_overlay = true;
            }
            if plain && menu::item(ui, "Run with arguments…").clicked() {
                acts.push(Act::Ask(Ask::WithArguments(iid.clone())));
            }
            if (cx.env.is_running)(item.id()) && menu::item(ui, "■  Stop").clicked() {
                self.out.stop.push(iid.clone());
            }
            menu::separator(ui);
            if menu::item(ui, "Edit…").clicked() {
                acts.push(Act::EditItem { id: iid.clone(), focus: Focus::Name });
            }
            if menu::item(ui, "Rename…").clicked() {
                acts.push(Act::Ask(Ask::RenameItem(iid.clone())));
            }
            if plain && menu::item(ui, "Change file…").clicked() {
                acts.push(Act::EditItem { id: iid.clone(), focus: Focus::File });
            }
            if menu::item(ui, "Set hotkey…").clicked() {
                acts.push(Act::EditItem { id: iid.clone(), focus: Focus::Hotkey });
            }
        } else if kind == "heading" && menu::item(ui, "Rename…").clicked() {
            acts.push(Act::Ask(Ask::RenameItem(iid.clone())));
        }
        // the boxes of items on this item's own board, which on a pinned screen is not the active one
        let others: Vec<(String, String)> = store
            .board_of_tab(tab.id())
            .into_iter()
            .flat_map(|board| board.tabs().collect::<Vec<_>>())
            .filter(|t| t.id() != tab.id() && t.kind() == "items")
            .map(|t| (t.id().to_owned(), t.title().to_owned()))
            .collect();
        if !others.is_empty() {
            crate::widgets::menu::submenu(ui, "Move to tab", |ui| {
                for (tid, title) in &others {
                    if menu::item(ui, title).clicked() {
                        acts.push(Act::MoveItem {
                            id: iid.clone(),
                            to_tab: tid.clone(),
                            delta: 0,
                            index: -1,
                        });
                    }
                }
            });
        }
        if index > 0 && menu::item(ui, "Move up").clicked() {
            acts.push(Act::MoveItem { id: iid.clone(), to_tab: String::new(), delta: -1, index: -1 });
        }
        if index + 1 < tab.item_count() && menu::item(ui, "Move down").clicked() {
            acts.push(Act::MoveItem { id: iid.clone(), to_tab: String::new(), delta: 1, index: -1 });
        }
        let path = lum_platform::runner::expand(item.path());
        let facts = self.icons.facts(&path);
        if kind == "item" && !path.is_empty() && facts.exists {
            menu::separator(ui);
            let folder = if facts.dir {
                path.clone()
            } else {
                std::path::Path::new(&path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            if menu::item(ui, "Open terminal here").clicked() {
                self.out.terminal_here.push(if item.cwd().is_empty() {
                    folder
                } else {
                    item.cwd().to_owned()
                });
                self.out.hide_overlay = true;
            }
            if menu::item(ui, "Show in file manager").clicked() {
                self.out.reveal.push(path);
            }
        }
        menu::separator(ui);
        crate::widgets::menu::submenu(ui, "Insert below", |ui| {
            if menu::item(ui, "Item…").clicked() {
                acts.push(Act::NewItem { tab: tab.id().to_owned(), kind: "item", index: index as i64 + 1 });
            }
            if menu::item(ui, "Group…").clicked() {
                acts.push(Act::NewItem { tab: tab.id().to_owned(), kind: "group", index: index as i64 + 1 });
            }
            if menu::item(ui, "Heading…").clicked() {
                acts.push(Act::NewHeading { tab: tab.id().to_owned(), index: index as i64 + 1 });
            }
            if menu::item(ui, "Separator").clicked() {
                acts.push(Act::AddSeparator { tab: tab.id().to_owned(), index: index as i64 + 1 });
            }
        });
        menu::separator(ui);
        if menu::danger(ui, if item.runnable() { "Delete…" } else { "Delete" }).clicked() {
            if item.runnable() {
                acts.push(Act::Ask(Ask::DeleteItem(iid)));
            } else {
                acts.push(Act::DeleteItem(iid));
            }
        }
    }
}
