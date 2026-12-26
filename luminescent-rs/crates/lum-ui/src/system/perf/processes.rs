//! The Processes page: every app and script with its icon, grouped by app (a group opens to show its
//! processes), searchable, sortable by any column, the busy cells tinted, and a right-click menu to end them,
//! change their priority or cores, or remember them for rules and Game mode.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Align, Align2, Key, Layout, Modifiers, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use lum_perf::format::{bytes, human_rate};
use lum_perf::{Priority, Proc, Sample};
use serde_json::Value;

use super::apps::{App, Icons, draw_icon, group_apps, proc_cpu};
use super::data;
use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha};
use crate::widgets::{Button, Checkbox, EmptyState, IconShape, TextInput, menu};

/// Key, heading and width of every column; the name column takes what is left.
pub const COLUMNS: &[(&str, &str, f32)] = &[
    ("name", "Name", 240.0),
    ("pid", "PID", 70.0),
    ("cpu", "CPU", 70.0),
    ("mem", "Memory", 90.0),
    ("gpu", "GPU", 60.0),
    ("vram", "VRAM", 84.0),
    ("disk", "Disk", 84.0),
    ("threads", "Threads", 66.0),
    ("priority", "Priority", 96.0),
    ("user", "User", 90.0),
    ("cmd", "Command line", 300.0),
];
const NUMERIC: &[&str] = &["pid", "cpu", "mem", "gpu", "vram", "disk", "threads"];
const ROW: f32 = 26.0;

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    End {
        pids: Vec<u32>,
        names: Vec<String>,
        force: bool,
    },
    Priority(Vec<(u32, String)>, Priority),
    Cores(Vec<(u32, String)>, Vec<usize>),
    Rule(String, Priority),
    Game(String, &'static str),
    Reveal(String),
    Copy(String),
    Columns(Vec<String>),
    /// Sorted by this column, downwards or not.
    Sort(String, bool),
    /// A column was dragged to this width.
    Width(String, f32),
    Group(bool),
}

#[derive(Debug, Clone)]
pub struct CoresDialog {
    targets: Vec<(u32, String)>,
    checks: Vec<bool>,
}

#[derive(Debug)]
pub struct State {
    pub search: String,
    pub mine: bool,
    sort: (String, bool),
    expanded: HashSet<String>,
    selected: HashSet<String>,
    cores: Option<CoresDialog>,
    shown: Option<Shown>,
    /// Columns being dragged wider, until they are let go.
    widths: HashMap<String, f32>,
    /// The row the arrows go on from, and one they moved to that has to come into view.
    at: Option<String>,
    reveal: bool,
    /// How far the list is scrolled and how high it is.
    scrolled: (f32, f32),
}

/// The table as it was made last, and what it was made from.
#[derive(Debug, Clone)]
struct Shown {
    key: u64,
    rows: Arc<Vec<Line>>,
    summary: String,
}

impl Default for State {
    fn default() -> State {
        State {
            search: String::new(),
            mine: false,
            sort: ("cpu".to_owned(), true),
            expanded: HashSet::new(),
            selected: HashSet::new(),
            cores: None,
            shown: None,
            widths: HashMap::new(),
            at: None,
            reveal: false,
            scrolled: (0.0, 0.0),
        }
    }
}

impl State {
    /// Sorted as it was left (`proc_sort`).
    pub fn sorted_as(saved: &Value) -> State {
        let mut state = State::default();
        if let (Some(key), Some(down)) = (saved[0].as_str(), saved[1].as_bool())
            && COLUMNS.iter().any(|c| c.0 == key)
        {
            state.sort = (key.to_owned(), down);
        }
        state
    }

    /// The arrows move the selection, with Shift they add to it.
    fn arrows(&mut self, ui: &Ui, rows: &[Line]) {
        let steps = [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 12), (Key::PageUp, -12)];
        let (step, more) = ui.input_mut(|i| {
            let more = i.modifiers.shift;
            let mods = if more { Modifiers::SHIFT } else { Modifiers::NONE };
            let step: isize = steps.iter().filter(|(k, _)| i.consume_key(mods, *k)).map(|(_, n)| n).sum();
            let ends = i32::from(i.consume_key(mods, Key::End)) - i32::from(i.consume_key(mods, Key::Home));
            (step + ends as isize * rows.len() as isize, more)
        });
        if step == 0 || rows.is_empty() {
            return;
        }
        let here = |key: &str| rows.iter().position(|l| l.key == key);
        let from = self.at.as_deref().and_then(here).or_else(|| self.selected.iter().find_map(|k| here(k)));
        let to = match from {
            Some(i) => i.saturating_add_signed(step).min(rows.len() - 1),
            None if step > 0 => 0,
            None => rows.len() - 1,
        };
        let key = rows[to].key.clone();
        if !more {
            self.selected.clear();
        }
        self.selected.insert(key.clone());
        self.at = Some(key);
        self.reveal = true;
    }
}

/// A row as it is shown: a group, a process inside an open group, or a lone process.
#[derive(Debug)]
struct Line {
    key: String,
    depth: u8,
    pids: Vec<u32>,
    app: App,
    priority: Option<Priority>,
    user: String,
    group_of: usize,
    open: Option<bool>,
}

fn me() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default()
}

fn short_user(user: &str) -> &str {
    user.rsplit('\\').next().unwrap_or(user)
}

fn visible(p: &Proc, query: &str, mine: Option<&str>) -> bool {
    if let Some(me) = mine
        && !me.is_empty()
        && short_user(&p.meta.user) != me
    {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    p.meta.name.to_lowercase().contains(query)
        || p.pid.to_string() == query
        || p.meta.cmd.join(" ").to_lowercase().contains(query)
        || p.meta.exe.to_lowercase().contains(query)
}

fn sort_value(line: &Line, key: &str) -> f64 {
    match key {
        "pid" => f64::from(line.pids[0]),
        "threads" => line.app.threads as f64,
        k => line.app.value(k),
    }
}

fn sort_text(line: &Line, key: &str) -> String {
    match key {
        "priority" => line.priority.map_or("", Priority::label).to_owned(),
        "user" => short_user(&line.user).to_lowercase(),
        "cmd" => line.app.meta.cmd.join(" ").to_lowercase(),
        _ => line.app.name().to_lowercase(),
    }
}

fn one(p: &Proc, per_core: bool, logical: usize) -> App {
    let mut a = group_apps(std::slice::from_ref(p), per_core, logical).remove(0);
    a.pid = p.pid;
    a
}

fn lines(procs: &[&Proc], state: &State, group: bool, per_core: bool, logical: usize) -> Vec<Line> {
    let (key, desc) = (&state.sort.0, state.sort.1);
    let order = |a: &Line, b: &Line| {
        let o = if NUMERIC.contains(&key.as_str()) {
            sort_value(a, key).total_cmp(&sort_value(b, key))
        } else {
            sort_text(a, key).cmp(&sort_text(b, key))
        };
        if desc { o.reverse() } else { o }
    };
    let make = |p: &Proc, depth: u8, key: String| Line {
        key,
        depth,
        pids: vec![p.pid],
        app: one(p, per_core, logical),
        priority: p.priority,
        user: p.meta.user.clone(),
        group_of: 1,
        open: None,
    };
    if !group {
        let mut out: Vec<Line> = procs.iter().map(|p| make(p, 0, format!("p:{}", p.pid))).collect();
        out.sort_by(order);
        return out;
    }
    let owned: Vec<Proc> = procs.iter().map(|p| (*p).clone()).collect();
    let apps = group_apps(&owned, per_core, logical);
    let mut tops: Vec<Line> = apps
        .into_iter()
        .map(|a| {
            let key = format!("g:{}", a.name());
            let first = owned.iter().find(|p| p.pid == a.pid);
            Line {
                open: (a.pids.len() > 1).then(|| state.expanded.contains(&key)),
                key,
                depth: 0,
                pids: a.pids.clone(),
                priority: first.and_then(|p| p.priority),
                user: a.meta.user.clone(),
                group_of: a.pids.len(),
                app: a,
            }
        })
        .collect();
    tops.sort_by(order);
    let mut out = Vec::with_capacity(tops.len());
    for top in tops {
        let open = top.open == Some(true);
        let name = top.app.meta.name.clone();
        out.push(top);
        if open {
            let mut kids: Vec<Line> = owned
                .iter()
                .filter(|p| p.meta.name == name)
                .map(|p| make(p, 1, format!("p:{}", p.pid)))
                .collect();
            kids.sort_by(order);
            out.extend(kids);
        }
    }
    out
}

fn cell_text(line: &Line, key: &str) -> String {
    let a = &line.app;
    let many = line.group_of > 1;
    match key {
        "name" => {
            if many {
                format!("{}  ({})", a.name(), line.group_of)
            } else {
                a.name().to_owned()
            }
        }
        "pid" if many => String::new(),
        "pid" => line.pids[0].to_string(),
        "cpu" => format!("{:.1} %", a.cpu),
        "mem" => bytes(a.mem),
        "gpu" if a.gpu > 0.0 => format!("{:.0} %", a.gpu),
        "vram" if a.vram > 0 => bytes(a.vram),
        "disk" if a.disk > 0.0 => human_rate(Some(a.disk)),
        "threads" => a.threads.to_string(),
        "priority" if !many => line.priority.map_or("", Priority::label).to_owned(),
        "user" => short_user(&line.user).to_owned(),
        "cmd" if !many => a.meta.cmd.join(" "),
        _ => String::new(),
    }
}

/// How strongly a cell is tinted (Python's heat map: memory counts four times, VRAM twice).
fn heat(line: &Line, key: &str, total_mem: f64, vram_total: f64) -> f64 {
    let a = &line.app;
    match key {
        "cpu" => a.cpu / 100.0,
        "mem" => a.mem as f64 / total_mem * 4.0,
        "gpu" => a.gpu / 100.0,
        "vram" => a.vram as f64 / vram_total * 2.0,
        _ => 0.0,
    }
}

/// Draws the page. `procs` is `None` until the first sample with processes.
pub fn page(
    ui: &mut Ui,
    rect: Rect,
    data: &Value,
    sample: Option<&Sample>,
    state: &mut State,
    icons: &mut Icons,
    tokens: &Tokens,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let per_core = data["cpu_mode"] == "core";
    let group = data["group_apps"].as_bool().unwrap_or(true);
    let shown: Vec<String> = data::str_list(&data["proc_columns"]);
    let logical = sample.map_or(1, |s| s.cpu.logical);
    let empty = Vec::new();
    let all = sample.and_then(|s| s.procs.as_ref()).unwrap_or(&empty);
    let query = state.search.trim().to_lowercase();
    let mine = state.mine.then(me);
    // made again for a new sample or another view, not for every move of the mouse
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    sample.map(|s| (s.time.to_bits(), all.len())).hash(&mut hasher);
    (&query, &mine, group, per_core, &state.sort).hash(&mut hasher);
    let mut open: Vec<&String> = state.expanded.iter().collect();
    open.sort();
    open.hash(&mut hasher);
    let key = hasher.finish();
    let kept = state.shown.as_ref().filter(|shown| shown.key == key).cloned();
    let Shown { rows, summary, .. } = kept.unwrap_or_else(|| {
        let procs: Vec<&Proc> = all.iter().filter(|p| visible(p, &query, mine.as_deref())).collect();
        let total_cpu: f64 = procs.iter().map(|p| proc_cpu(p, per_core, logical)).sum();
        let summary = format!(
            "  {} processes  ·  CPU {total_cpu:.0} %  ·  RAM {}  ·  VRAM {}",
            procs.len(),
            bytes(procs.iter().map(|p| p.mem).sum()),
            bytes(procs.iter().map(|p| p.vram).sum()),
        );
        let rows = Arc::new(lines(&procs, state, group, per_core, logical));
        let made = Shown { key, rows, summary };
        state.shown = Some(made.clone());
        made
    });
    let inner = Rect::from_min_max(rect.min + vec2(24.0, 16.0), rect.max - vec2(24.0, 12.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.horizontal(|ui| {
        ui.set_min_height(crate::widgets::header::ROW);
        ui.add(crate::widgets::page_title("Processes"));
        if sample.is_some_and(|s| s.procs.is_some()) {
            ui.add(Text::new(summary).px(11.0).mono().tone(Tone::Muted));
        }
    });
    let selected_pids = |state: &State, lines: &[Line]| -> Vec<(u32, String)> {
        let mut seen = HashSet::new();
        lines
            .iter()
            .filter(|l| state.selected.contains(&l.key))
            .flat_map(|l| l.pids.iter().map(|p| (*p, l.app.name().to_owned())).collect::<Vec<_>>())
            .filter(|(p, _)| seen.insert(*p))
            .collect()
    };
    let narrow = inner.width() < 640.0;
    let mut grouped = group;
    let mut boxes = |ui: &mut Ui, mine: &mut bool| {
        ui.add(Checkbox::new(mine, "Only mine"))
            .on_hover_text("Hide processes that belong to the system and other users");
        ui.add(Checkbox::new(&mut grouped, "Group by app"));
    };
    if narrow {
        ui.horizontal(|ui| boxes(ui, &mut state.mine));
    }
    let row = vec2(inner.width(), 32.0);
    // from the right, so the search box takes exactly what is left
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let any = !state.selected.is_empty();
        let end_task = ui.add_enabled_ui(any, |ui| ui.add(Button::danger("End task"))).inner;
        let end_task = crate::widgets::tip(
            end_task,
            "Ends the selected apps (Delete). Shift+Delete forces them to quit.",
        );
        let end_task = end_task.on_disabled_hover_text("Select an app first").clicked();
        let cols = ui.add(Button::new("Columns").menu());
        egui::Popup::menu(&cols).show(|ui| {
            for (key, title, _) in &COLUMNS[1..] {
                let mut on = shown.iter().any(|s| s == key);
                if menu::check_item(ui, title, &mut on).clicked() {
                    let mut next: Vec<String> = shown.iter().filter(|s| s != key).cloned().collect();
                    if on {
                        next.push((*key).to_owned());
                    }
                    acts.push(Act::Columns(next));
                }
            }
        });
        if !narrow {
            boxes(ui, &mut state.mine);
        }
        let w = ui.available_width().max(160.0);
        let search = ui.add(
            TextInput::new(&mut state.search)
                .search()
                .hint("Search apps, scripts, PIDs, command lines…")
                .width(w)
                .name("Search apps"),
        );
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            search.request_focus();
        }
        if ui.ctx().memory(|m| m.focused().is_none_or(|id| id == search.id)) {
            state.arrows(ui, &rows);
        }
        // in the search box Delete is the box's
        if ui.ctx().memory(|m| m.focused().is_none()) {
            let force = ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Delete));
            let soft = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
            let sel = selected_pids(state, &rows);
            if (force || soft) && !sel.is_empty() {
                acts.push(end(&sel, force));
            }
        }
        if end_task {
            let sel = selected_pids(state, &rows);
            if !sel.is_empty() {
                acts.push(end(&sel, false));
            }
        }
    });
    if grouped != group {
        acts.push(Act::Group(grouped));
    }
    let own_width = |key: &str, usual: f32| {
        let saved = data["proc_widths"][key].as_f64().map(|w| w as f32);
        state.widths.get(key).copied().or(saved).unwrap_or(usual).clamp(44.0, 900.0)
    };
    let cols: Vec<(&str, &str, f32)> = COLUMNS
        .iter()
        .copied()
        .filter(|(k, _, _)| *k == "name" || shown.iter().any(|s| s == k))
        .map(|(k, title, w)| (k, title, own_width(k, w)))
        .collect();
    let fixed: f32 = cols[1..].iter().map(|c| c.2).sum();
    // the page's own edges, however wide the row above came out
    let room = Rect::from_min_max(pos2(inner.left(), ui.cursor().min.y), inner.max);
    // what is selected is written out under the list
    let one = {
        let mut lines = rows.iter().filter(|l| state.selected.contains(&l.key));
        lines.next().filter(|_| state.selected.len() == 1)
    };
    let foot_h = if one.is_some() { 38.0 } else { 20.0 };
    let list_room = Rect::from_min_max(room.min, room.max - vec2(0.0, foot_h));
    let name_w = (room.width() - fixed).max(200.0);
    let wide = name_w + fixed;
    let mut toggled = None;
    let mut clicked: Option<(String, bool)> = None;
    let mut menu_act = None;
    let mut across = ui.new_child(UiBuilder::new().max_rect(list_room));
    let sideways = egui::ScrollArea::horizontal()
        .id_salt("perf-procs-across")
        .auto_shrink([false, false])
        .scroll_bar_visibility(if wide > room.width() + 0.5 {
            egui::scroll_area::ScrollBarVisibility::AlwaysVisible
        } else {
            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        });
    sideways.show(&mut across, |ui| {
        let (table, _) =
            ui.allocate_exact_size(vec2(wide.max(room.width()), room.height() - foot_h), Sense::hover());
        let widths: Vec<f32> = cols.iter().map(|c| if c.0 == "name" { name_w } else { c.2 }).collect();
        let head = Rect::from_min_size(table.min, vec2(table.width(), 24.0));
        let mut x = head.left();
        for ((key, title, _), w) in cols.iter().zip(&widths) {
            let cell = Rect::from_min_size(pos2(x, head.top()), vec2(*w, head.height()));
            let r = ui.interact(cell, ui.scope_id().with(("proc-head", *key)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *title));
            let arrow = if state.sort.0 == *key { if state.sort.1 { " ▾" } else { " ▴" } } else { "" };
            let colour = if r.hovered() { tokens.p.text_primary } else { tokens.p.text_secondary };
            ui.painter().text(
                cell.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                format!("{title}{arrow}"),
                tokens.font(11.5, Weight::Medium, false),
                colour,
            );
            if *key != "name" {
                // the edge between two columns: drag it to make this one wider
                let edge = Rect::from_center_size(cell.left_center(), vec2(7.0, cell.height()));
                let grip = ui.interact(edge, ui.scope_id().with(("proc-edge", *key)), Sense::drag());
                if grip.hovered() || grip.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().vline(
                        edge.center().x,
                        head.y_range().shrink(4.0),
                        Stroke::new(1.0, tokens.p.primary),
                    );
                }
                if grip.dragged() {
                    state.widths.insert((*key).to_owned(), (*w - grip.drag_delta().x).clamp(44.0, 900.0));
                }
                if grip.drag_stopped()
                    && let Some(w) = state.widths.remove(*key)
                {
                    acts.push(Act::Width((*key).to_owned(), w));
                }
            }
            if r.clicked() {
                state.sort = if state.sort.0 == *key {
                    (key.to_string(), !state.sort.1)
                } else {
                    (key.to_string(), NUMERIC.contains(key))
                };
                acts.push(Act::Sort(state.sort.0.clone(), state.sort.1));
            }
            x += w;
        }
        ui.painter().line_segment([head.left_bottom(), head.right_bottom()], tokens.p.line());
        let body = Rect::from_min_max(
            pos2(table.left(), head.bottom() + 2.0),
            pos2(table.right(), table.bottom() - 4.0),
        );
        let total_mem = sample.map_or(1.0, |s| s.mem.total.max(1) as f64);
        let vram_total =
            sample.and_then(|s| s.gpus.iter().filter_map(|g| g.vram_total).max()).unwrap_or(0).max(1) as f64;
        let mut list = ui.new_child(UiBuilder::new().max_rect(body));
        if rows.is_empty() {
            // the table can be wider than what is in sight
            let seen = body.intersect(ui.clip_rect());
            let mut room = ui.new_child(UiBuilder::new().max_rect(seen));
            if sample.is_none_or(|s| s.procs.is_none()) {
                EmptyState::new(IconShape::Gauge, "Reading running apps…").show(&mut room);
            } else if query.is_empty() {
                EmptyState::new(IconShape::Gauge, "Nothing to show").show(&mut room);
            } else {
                let title = format!("Nothing matches “{}”", state.search.trim());
                let clear = EmptyState::new(IconShape::Search, title).button(Button::new("Clear"));
                if clear.show(&mut room).is_some() {
                    state.search.clear();
                }
            }
            return;
        }
        let mut scroll = egui::ScrollArea::vertical().id_salt("perf-procs").auto_shrink([false, false]);
        if std::mem::take(&mut state.reveal)
            && let Some(i) = rows.iter().position(|l| Some(&l.key) == state.at.as_ref())
        {
            let (top, high) = state.scrolled;
            let row = i as f32 * ROW;
            if row < top {
                scroll = scroll.vertical_scroll_offset(row);
            } else if row + ROW > top + high {
                scroll = scroll.vertical_scroll_offset(row + ROW - high);
            }
        }
        let shown = scroll.show_rows(&mut list, ROW, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &rows[range] {
                let (rect, _) = ui.allocate_exact_size(vec2(table.width(), ROW), Sense::hover());
                let r = ui.interact(rect, ui.scope_id().with(("proc-row", &line.key)), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, line.app.name()));
                let selected = state.selected.contains(&line.key);
                if selected {
                    ui.painter().rect_filled(
                        rect,
                        crate::theme::Tokens::of(ui.ctx()).p.chip(4.0),
                        alpha(tokens.p.primary, 0.28),
                    );
                } else if r.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        crate::theme::Tokens::of(ui.ctx()).p.chip(4.0),
                        tokens.p.bg_card_hover,
                    );
                }
                let mut x = rect.left();
                for ((key, _, _), w) in cols.iter().zip(&widths) {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, ROW));
                    let h = heat(line, key, total_mem, vram_total);
                    if h > 0.02 {
                        ui.painter().rect_filled(
                            cell.shrink2(vec2(1.0, 2.0)),
                            2.0,
                            alpha(tokens.p.primary, (h.min(1.0) * 150.0 / 255.0) as f32),
                        );
                    }
                    if *key == "name" {
                        let mut nx = cell.left() + 4.0 + 16.0 * f32::from(line.depth);
                        if let Some(open) = line.open {
                            let arrow =
                                Rect::from_center_size(pos2(nx + 7.0, cell.center().y), vec2(14.0, 14.0));
                            let ar = ui.interact(
                                arrow,
                                ui.scope_id().with(("proc-open", &line.key)),
                                Sense::click(),
                            );
                            ar.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    if open { "Close group" } else { "Open group" },
                                )
                            });
                            crate::widgets::choice::chevron(
                                ui.painter(),
                                arrow.center(),
                                vec2(8.0, 5.0),
                                open,
                                tokens.p.text_secondary,
                            );
                            if ar.clicked() {
                                toggled = Some(line.key.clone());
                            }
                        }
                        nx += 16.0;
                        let icon = Rect::from_center_size(pos2(nx + 9.0, cell.center().y), vec2(18.0, 18.0));
                        let texture = icons.get(ui.ctx(), &line.app.meta, line.pids[0]);
                        draw_icon(ui.painter(), icon, texture.as_ref(), line.app.name(), tokens);
                        let text_rect = Rect::from_min_max(pos2(icon.right() + 6.0, cell.top()), cell.max);
                        let galley = ui.painter().layout(
                            cell_text(line, key),
                            tokens.font(12.5, Weight::Regular, false),
                            tokens.p.text_primary,
                            f32::INFINITY,
                        );
                        let clip = ui.painter().with_clip_rect(text_rect);
                        clip.galley(
                            pos2(text_rect.left(), cell.center().y - galley.size().y / 2.0),
                            galley,
                            tokens.p.text_primary,
                        );
                    } else {
                        let text = cell_text(line, key);
                        if !text.is_empty() {
                            let numeric = NUMERIC.contains(key) && *key != "pid";
                            let (at, align) = if numeric {
                                (cell.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER)
                            } else {
                                (cell.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER)
                            };
                            let clip = ui.painter().with_clip_rect(cell);
                            clip.text(
                                at,
                                align,
                                text,
                                tokens.font(12.0, Weight::Regular, NUMERIC.contains(key)),
                                tokens.p.text_primary,
                            );
                        }
                    }
                    x += w;
                }
                if r.clicked() {
                    clicked = Some((line.key.clone(), ui.input(|i| i.modifiers.command)));
                }
                if r.secondary_clicked() && !state.selected.contains(&line.key) {
                    state.selected = HashSet::from([line.key.clone()]);
                }
                r.context_menu(|ui| {
                    let sel = selected_pids(state, &rows);
                    if let Some(a) = row_menu(ui, line, &sel) {
                        menu_act = Some(a);
                    }
                });
            }
        });
        state.scrolled = (shown.state.clamped_offset().y, shown.inner_rect.height());
    });
    if let Some(key) = toggled {
        if !state.expanded.remove(&key) {
            state.expanded.insert(key);
        }
    } else if let Some((key, add)) = clicked {
        state.at = Some(key.clone());
        if add {
            if !state.selected.remove(&key) {
                state.selected.insert(key);
            }
        } else {
            state.selected = HashSet::from([key]);
        }
    }
    if let Some(a) = menu_act {
        if let Act::Cores(targets, _) = &a {
            let n = logical.max(1);
            let current = targets
                .first()
                .and_then(|(pid, _)| lum_perf::actions::affinity(*pid).ok())
                .unwrap_or_else(|| (0..n).collect());
            state.cores = Some(CoresDialog {
                targets: targets.clone(),
                checks: (0..n).map(|i| current.contains(&i)).collect(),
            });
        } else {
            acts.push(a);
        }
    }
    let foot = Rect::from_min_max(pos2(room.left(), room.bottom() - foot_h + 2.0), room.max);
    match one {
        None => {
            ui.painter().text(
                foot.left_center(),
                Align2::LEFT_CENTER,
                "Right-click an app to end it, change its priority or the cores it may use.",
                tokens.font(12.0, Weight::Regular, false),
                tokens.p.text_muted,
            );
        }
        Some(line) => details(&mut ui, foot, line),
    }
    if let Some(dialog) = state.cores.as_mut() {
        match cores_dialog(&mut ui, rect, dialog, tokens) {
            Some(Some(a)) => {
                acts.push(a);
                state.cores = None;
            }
            Some(None) => state.cores = None,
            None => {}
        }
    }
    state.selected.retain(|k| rows.iter().any(|l| &l.key == k) || all.is_empty());
    acts
}

/// Two lines about the app that is selected: where it is, and how it was started.
fn details(ui: &mut Ui, rect: Rect, line: &Line) {
    let meta = &line.app.meta;
    let first = match line.pids.as_slice() {
        [pid] => format!("PID {pid}  ·  {}  ·  {}", short_user(&line.user), meta.exe),
        pids => format!("{} processes  ·  {}  ·  {}", pids.len(), short_user(&line.user), meta.exe),
    };
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.add(Text::new(first.trim_end_matches([' ', '·'])).px(12.0).tone(Tone::Secondary).elide());
    let command = meta.cmd.join(" ");
    let said = ui.add(Text::new(&command).px(11.0).mono().tone(Tone::Muted).elide());
    crate::widgets::tip(said, command);
}

/// What ending one of these does to the whole desktop, for the question before it.
pub fn warning_for(names: &[String]) -> Option<&'static str> {
    let has =
        |wanted: &[&str]| names.iter().any(|n| wanted.iter().any(|w| short_name(n).eq_ignore_ascii_case(w)));
    if has(&["hyprland", ".hyprland-wrapped", "gnome-shell", "kwin_wayland", "sway"]) {
        Some("This is your desktop: every window closes and you are logged out.")
    } else if has(&["quickshell", "qs", "caelestia", ".quickshell-wrapped"]) {
        Some(
            "This draws your bar, launcher and notifications. “caelestia shell -d” in a terminal starts it again.",
        )
    } else if has(&["luminescent"]) {
        Some(
            "This is Luminescent itself: its hotkeys, reminders and automations stop until you start it again.",
        )
    } else if has(&["pipewire", "wireplumber", "pipewire-pulse"]) {
        Some("This plays your sound: apps can stay silent until they are restarted.")
    } else {
        None
    }
}

fn end(sel: &[(u32, String)], force: bool) -> Act {
    let mut names: Vec<String> = sel.iter().map(|s| s.1.clone()).collect();
    names.sort();
    names.dedup();
    Act::End { pids: sel.iter().map(|s| s.0).collect(), names, force }
}

/// The name a rule or a Game mode list uses: the script for `python · bot.py`.
fn short_name(name: &str) -> String {
    name.rsplit(" · ").next().unwrap_or(name).to_owned()
}

fn row_menu(ui: &mut Ui, line: &Line, sel: &[(u32, String)]) -> Option<Act> {
    let mut act = None;
    let name = short_name(line.app.name());
    if menu::item(ui, "End task").clicked() {
        act = Some(end(sel, false));
    }
    if menu::item(ui, "Force quit").clicked() {
        act = Some(end(sel, true));
    }
    crate::widgets::menu::submenu(ui, "Priority", |ui| {
        for p in Priority::ALL {
            let mut on = line.priority == Some(p) && sel.len() == 1;
            if menu::check_item(ui, p.label(), &mut on).clicked() {
                act = Some(Act::Priority(sel.to_vec(), p));
                ui.close();
            }
        }
    });
    if menu::item(ui, "CPU cores…").clicked() {
        act = Some(Act::Cores(sel.to_vec(), Vec::new()));
    }
    menu::separator(ui);
    crate::widgets::menu::submenu(ui, &format!("Always give {name}"), |ui| {
        for p in Priority::ALL {
            if menu::item(ui, &format!("{} priority", p.label())).clicked() {
                act = Some(Act::Rule(name.clone(), p));
            }
        }
    });
    crate::widgets::menu::submenu(ui, "Game mode", |ui| {
        let items = [
            (format!("Start Game mode when {name} runs"), "auto"),
            (format!("Lower {name}'s priority in Game mode"), "lower"),
            (format!("Close {name} when Game mode starts"), "close"),
        ];
        for (text, key) in items {
            if menu::item(ui, &text).clicked() {
                act = Some(Act::Game(name.clone(), key));
            }
        }
    });
    menu::separator(ui);
    if !line.app.meta.exe.is_empty() && menu::item(ui, "Open file location").clicked() {
        act = Some(Act::Reveal(line.app.meta.exe.clone()));
    }
    if menu::item(ui, "Copy command line").clicked() {
        act = Some(Act::Copy(line.app.meta.cmd.join(" ")));
    }
    if menu::item(ui, "Copy PID").clicked() {
        act = Some(Act::Copy(sel.iter().map(|s| s.0.to_string()).collect::<Vec<_>>().join(" ")));
    }
    act
}

fn cores_dialog(ui: &mut Ui, rect: Rect, d: &mut CoresDialog, tokens: &Tokens) -> Option<Option<Act>> {
    crate::widgets::dim::scrim(ui.painter(), rect, tokens, 0.55);
    let _ = ui.interact(rect, ui.scope_id().with("perf-cores-scrim"), Sense::click());
    let rows = d.checks.len().div_ceil(4) as f32;
    let card =
        Rect::from_center_size(rect.center(), vec2(420.0f32.min(rect.width() - 32.0), 130.0 + rows * 26.0));
    ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_base);
    ui.painter().rect_stroke(card, tokens.r(), tokens.p.line(), egui::StrokeKind::Inside);
    let mut body =
        ui.new_child(UiBuilder::new().max_rect(card.shrink(18.0)).layout(Layout::top_down(Align::Min)));
    body.add(Text::new("CPU cores").px(15.0).semibold());
    let name = d.targets.first().map_or("", |t| t.1.as_str()).to_owned();
    body.add(
        Text::new(format!("Which cores {name} may run on. Fewer keeps it out of a game's way."))
            .px(12.0)
            .tone(Tone::Muted)
            .wrap(),
    );
    egui::Grid::new("perf-cores").num_columns(4).show(&mut body, |ui| {
        for (i, on) in d.checks.iter_mut().enumerate() {
            ui.add(Checkbox::new(on, format!("Core {i}")));
            if i % 4 == 3 {
                ui.end_row();
            }
        }
    });
    let mut out = None;
    let apply = |d: &CoresDialog| {
        let mut cores: Vec<usize> =
            d.checks.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
        if cores.is_empty() {
            cores = (0..d.checks.len()).collect();
        }
        Some(Act::Cores(d.targets.clone(), cores))
    };
    body.horizontal(|ui| {
        if ui.add(Button::new("All")).clicked() {
            d.checks.iter_mut().for_each(|c| *c = true);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(Button::primary("Apply")).clicked() {
                out = Some(apply(d));
            }
            if ui.add(Button::new("Cancel")).clicked() {
                out = Some(None);
            }
        });
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Some(None);
    } else if crate::dialog::enter_saves(ui.ctx()) {
        out = Some(apply(d));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_perf::ProcMeta;
    use std::sync::Arc;

    fn proc(pid: u32, name: &str, cpu: f64, user: &str) -> Proc {
        Proc {
            pid,
            ppid: 1,
            meta: Arc::new(ProcMeta {
                name: name.into(),
                user: user.into(),
                cmd: vec![format!("/usr/bin/{name}"), "--flag".into()],
                ..ProcMeta::default()
            }),
            cpu,
            mem: 1024 * u64::from(pid),
            threads: 3,
            priority: Some(Priority::Normal),
            nice: Some(0),
            status: "sleeping",
            disk: None,
            gpu: 0.0,
            vram: 0,
        }
    }

    #[test]
    fn groups_sort_and_open() {
        let procs = [
            proc(10, "firefox", 30.0, "ann"),
            proc(11, "bash", 50.0, "root"),
            proc(12, "firefox", 40.0, "ann"),
        ];
        let refs: Vec<&Proc> = procs.iter().collect();
        let mut state = State::default();
        let rows = lines(&refs, &state, true, true, 4);
        let keys: Vec<&str> = rows.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys, ["g:firefox", "g:bash"], "70 % before 50 %");
        assert_eq!(cell_text(&rows[0], "name"), "firefox  (2)");
        assert_eq!(cell_text(&rows[0], "pid"), "");
        assert_eq!(rows[0].open, Some(false));
        assert_eq!(rows[1].open, None, "a lone process has nothing to open");
        state.expanded.insert("g:firefox".into());
        let rows = lines(&refs, &state, true, true, 4);
        let keys: Vec<&str> = rows.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys, ["g:firefox", "p:12", "p:10", "g:bash"]);
        state.sort = ("name".into(), false);
        let flat = lines(&refs, &state, false, true, 4);
        let names: Vec<String> = flat.iter().map(|l| cell_text(l, "name")).collect();
        assert_eq!(names, ["bash", "firefox", "firefox"]);
        assert_eq!(cell_text(&flat[0], "cmd"), "/usr/bin/bash --flag");
        assert_eq!(cell_text(&flat[0], "priority"), "Normal");
    }

    #[test]
    fn searching_and_only_mine() {
        let p = proc(42, "python · bot.py", 1.0, "DESKTOP\\ann");
        assert!(visible(&p, "", None));
        assert!(visible(&p, "bot", None));
        assert!(visible(&p, "42", None));
        assert!(!visible(&p, "4", None), "a PID matches whole");
        assert!(visible(&p, "--flag", None));
        assert!(visible(&p, "", Some("ann")));
        assert!(!visible(&p, "", Some("bob")));
        assert_eq!(short_name("python · bot.py"), "bot.py");
    }
}
