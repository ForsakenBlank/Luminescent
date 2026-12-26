//! What the page does with more than one node at a time: frames, lining up, tidying, nudging, finding; the starter
//! recipes and the History panel.

use super::*;
use crate::theme::Tone;
use crate::widgets::Button;
use arrange::Line;

impl AutomationUi {
    pub(super) fn frame_mut(&mut self, id: &str) -> Option<&mut Value> {
        self.ws["frames"].as_array_mut()?.iter_mut().find(|f| f["id"] == id)
    }

    pub(super) fn add_frame(&mut self, rect: Rect) {
        self.step("", f64::NAN);
        let frame = frames::new(rect, "Frame");
        let id = doc::str_of(&frame, "id").to_owned();
        match self.ws["frames"].as_array_mut() {
            Some(list) => list.push(frame),
            None => self.ws["frames"] = json!([frame]),
        }
        self.push(Push::Quiet);
        self.ask_frame_title(&id, "Frame");
    }

    fn ask_frame_title(&mut self, id: &str, title: &str) {
        let dialog =
            AskDialog::ask_text(egui::Id::unique("automation-frame-title"), "Frame", "Title:", title);
        self.ask = Some(Ask { what: Asking::RenameFrame(id.to_owned()), dialog });
    }

    pub(super) fn change_frame(&mut self, id: &str, key: &str, value: Value) {
        if frames::all(&self.ws).iter().all(|f| f.id != id) {
            return;
        }
        self.step("", f64::NAN);
        if let Some(f) = self.frame_mut(id) {
            f[key] = value;
        }
        self.push(Push::Quiet);
    }

    fn delete_frame(&mut self, id: &str) {
        self.step("", f64::NAN);
        if let Some(list) = self.ws["frames"].as_array_mut() {
            list.retain(|f| f["id"] != id);
        }
        self.push(Push::Quiet);
    }

    /// Sets a key of the selected nodes that only changes how they look. `Null` takes it out again.
    fn change_look(&mut self, key: &str, value: &Value) {
        self.step("", f64::NAN);
        for id in self.selected.clone() {
            let Some(n) = self.node_mut(&id).and_then(Value::as_object_mut) else { continue };
            if value.is_null() {
                n.shift_remove(key);
            } else {
                n.insert(key.to_owned(), value.clone());
            }
        }
        self.push(Push::Quiet);
    }

    /// Moves nodes, as one step to undo (or one with the last, with the same `key`).
    fn move_nodes(&mut self, moves: &arrange::Moves, key: &str, now: f64) {
        self.step(key, now);
        for (id, at) in moves {
            if let Some(n) = self.node_mut(id) {
                n["x"] = json!(f64::from(at.x.round()));
                n["y"] = json!(f64::from(at.y.round()));
            }
        }
        self.push(Push::Quiet);
    }

    pub(super) fn tidy(&mut self, all: &[arrange::Placed]) {
        // a selection of several is tidied on its own
        let few = self.selected.len() > 1;
        let boxes: Vec<arrange::Placed> =
            all.iter().filter(|(id, _)| !few || self.selected.contains(id)).cloned().collect();
        let end = |w: &Value, key: &str| w[key][0].as_str().unwrap_or_default().to_owned();
        let wires: Vec<(String, String)> =
            self.wires().iter().map(|w| (end(w, "src"), end(w, "dst"))).collect();
        let moves = arrange::tidy(&boxes, &wires);
        let held: Vec<(String, Vec<String>)> = frames::all(&self.ws)
            .into_iter()
            .map(|f| {
                let inside =
                    all.iter().filter(|(_, r)| f.rect.contains(r.center())).map(|(id, _)| id.clone());
                (f.id, inside.collect())
            })
            .collect();
        self.move_nodes(&moves, "", f64::NAN);
        // the frames follow what stood in them
        for (id, nodes) in held {
            let there = all.iter().filter(|(n, _)| nodes.contains(n)).map(|(n, r)| {
                let to = moves.iter().find(|(m, _)| m == n).map_or(r.min, |(_, at)| *at);
                Rect::from_min_size(to, r.size())
            });
            if let Some(rect) = there.reduce(|a, b| a.union(b))
                && let Some(f) = self.frame_mut(&id)
            {
                frames::put(f, frames::round(rect));
            }
        }
        self.push(Push::Quiet);
    }

    /// The arrow keys move the selected nodes by the grid, five times as far with Shift.
    pub(super) fn nudge(&mut self, ui: &Ui, now: f64) {
        let mut by = vec2(0.0, 0.0);
        // Shift first: a key asked for without it is found with it as well
        ui.ctx().input_mut(|i| {
            for (modifiers, far) in [(Modifiers::SHIFT, 5.0), (Modifiers::NONE, 1.0)] {
                for (key, d) in [
                    (Key::ArrowLeft, vec2(-1.0, 0.0)),
                    (Key::ArrowRight, vec2(1.0, 0.0)),
                    (Key::ArrowUp, vec2(0.0, -1.0)),
                    (Key::ArrowDown, vec2(0.0, 1.0)),
                ] {
                    by += d * far * i.count_and_consume_key(modifiers, key) as f32;
                }
            }
        });
        if by == vec2(0.0, 0.0) {
            return;
        }
        let by = by * self.grid.max(1.0);
        let moves = self
            .selected
            .iter()
            .filter_map(|id| self.node(id))
            .map(|n| {
                let at = |key: &str| n[key].as_f64().unwrap_or(0.0) as f32;
                (doc::str_of(n, "id").to_owned(), pos2(at("x"), at("y")) + by)
            })
            .collect();
        self.move_nodes(&moves, "nudge", now);
    }

    /// The frames behind everything: drag one by its title, its corner changes the size.
    pub(super) fn draw_frames(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        layouts: &canvas::Layouts,
        tokens: &Tokens,
    ) {
        for f in frames::all(&self.ws) {
            frames::paint(ui.painter(), tokens, &f);
            let id = egui::Id::unique(("automation-frame", &f.id));
            let head = ui.interact(f.head(), id, Sense::click_and_drag());
            head.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Frame {}", f.title))
            });
            let grip = ui.interact(f.grip(), id.with("size"), Sense::drag());
            if grip.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
            if head.double_clicked() {
                self.ask_frame_title(&f.id, &f.title);
            }
            if self.space || self.drag != Drag::None {
                continue;
            }
            if grip.drag_started_by(PointerButton::Primary) {
                self.before_move = Some(self.snapshot());
                self.drag = Drag::Size { frame: f.id.clone() };
            } else if head.drag_started_by(PointerButton::Primary)
                && let Some(start) = ui.input(|i| i.pointer.press_origin())
            {
                self.before_move = Some(self.snapshot());
                let origin = boxes(layouts, |_| true)
                    .into_iter()
                    .filter(|(_, r)| f.rect.contains(r.center()))
                    .map(|(id, r)| (id, r.min.x, r.min.y))
                    .collect();
                let along = frames::all(&self.ws)
                    .into_iter()
                    .filter(|g| f.rect.contains_rect(g.rect))
                    .map(|g| (g.id, g.rect.min.x, g.rect.min.y))
                    .collect();
                self.drag = Drag::Move { start: self.view.to_scene(rect, start), origin, frames: along };
            }
        }
    }

    pub(super) fn frame_menu(
        &self,
        ui: &mut Ui,
        id: &str,
        layouts: &canvas::Layouts,
        act: &mut Option<MenuAct>,
    ) {
        let Some(f) = frames::all(&self.ws).into_iter().find(|f| f.id == id) else { return };
        let id = f.id.clone();
        if menu::item(ui, "Rename…").clicked() {
            let (id, title) = (id.clone(), f.title.clone());
            *act = Some(Box::new(move |s| s.ask_frame_title(&id, &title)));
        }
        menu::submenu(ui, "Colour", |ui| {
            for (name, hex) in std::iter::once(("None", "")).chain(frames::COLOURS) {
                if menu::item(ui, name).clicked() {
                    let id = id.clone();
                    *act = Some(Box::new(move |s| s.change_frame(&id, "colour", json!(hex))));
                }
            }
        });
        let inside =
            boxes(layouts, |_| true).into_iter().map(|(_, r)| r).filter(|r| f.rect.contains(r.center()));
        if let Some(all) = inside.reduce(|a, b| a.union(b))
            && menu::item(ui, "Fit round its nodes").clicked()
        {
            let id = id.clone();
            *act = Some(Box::new(move |s| {
                s.step("", f64::NAN);
                if let Some(f) = s.frame_mut(&id) {
                    frames::put(f, frames::round(all));
                }
                s.push(Push::Quiet);
            }));
        }
        menu::separator(ui);
        if menu::danger(ui, "Delete the frame (its nodes stay)").clicked() {
            *act = Some(Box::new(move |s| s.delete_frame(&id)));
        }
    }

    /// The part of a node's menu about how it looks and where it is.
    pub(super) fn look_menu(
        &self,
        ui: &mut Ui,
        nid: &str,
        layouts: &canvas::Layouts,
        now: f64,
        act: &mut Option<MenuAct>,
    ) {
        menu::separator(ui);
        let Some(n) = self.node(nid) else { return };
        let is_folded = n["folded"] == true;
        let label = if is_folded { "Show its fields" } else { "Show only its ports" };
        if doc::str_of(n, "type") != "comment" && menu::item(ui, label).clicked() {
            let folded = if is_folded { Value::Null } else { json!(true) };
            *act = Some(Box::new(move |s| s.change_look("folded", &folded)));
        }
        menu::submenu(ui, "Colour", |ui| {
            for (name, hex) in std::iter::once(("The colour of its kind", "")).chain(frames::COLOURS) {
                if menu::item(ui, name).clicked() {
                    let colour = if hex.is_empty() { Value::Null } else { json!(hex) };
                    *act = Some(Box::new(move |s| s.change_look("colour", &colour)));
                }
            }
        });
        let picked = boxes(layouts, |id| self.selected.contains(id));
        if picked.len() > 1 {
            menu::submenu(ui, "Line up", |ui| {
                for (label, how, least) in [
                    ("Left edges", Line::Left, 2),
                    ("Top edges", Line::Top, 2),
                    ("Same gap from left to right", Line::Across, 3),
                    ("Same gap from top to bottom", Line::Down, 3),
                ] {
                    if picked.len() >= least && menu::item(ui, label).clicked() {
                        let moves = arrange::line_up(&picked, how);
                        *act = Some(Box::new(move |s| s.move_nodes(&moves, "", now)));
                    }
                }
                if menu::item(ui, "Tidy up").clicked() {
                    let picked = picked.clone();
                    *act = Some(Box::new(move |s| s.tidy(&picked)));
                }
            });
        }
        if menu::item(ui, "Put a frame round it").clicked()
            && let Some(all) = picked.iter().map(|(_, r)| *r).reduce(|a, b| a.union(b))
        {
            *act = Some(Box::new(move |s| s.add_frame(frames::round(all))));
        }
        if self.keeps_history && menu::item(ui, "Show in the history").clicked() {
            let spec = lum_automation::spec::spec(doc::str_of(n, "type"));
            let name = match doc::str_of(n, "title") {
                "" => spec.map_or("", |s| s.title.as_str()),
                title => title,
            };
            let log = log::Log::of_node(&self.wid, nid, name);
            *act = Some(Box::new(move |s| s.log = Some(log)));
        }
        menu::separator(ui);
    }

    /// Brings a node to the middle and selects it.
    fn go_to(&mut self, nid: &str, layouts: &canvas::Layouts) {
        let Some((at, l)) = layouts.get(nid) else { return };
        self.view.center = *at + l.layout.size / 2.0;
        self.selected = BTreeSet::from([nid.to_owned()]);
        self.wires_selected.clear();
        self.bring_to_front(nid);
        self.save_view();
    }

    pub(super) fn show_find(&mut self, ui: &Ui, rect: Rect, layouts: &canvas::Layouts) {
        let Some(mut finder) = self.find.take() else { return };
        match finder.show(ui.ctx(), rect, self.nodes()) {
            find::Found::Closed => return,
            find::Found::Node(nid) => self.go_to(&nid, layouts),
            find::Found::Nothing => {}
        }
        self.find = Some(finder);
    }

    pub(super) fn show_log(&mut self, ui: &Ui, rect: Rect, layouts: &canvas::Layouts, on: bool) {
        self.log_rect = None;
        self.keeps_history = on;
        if let Some((wid, nid)) = self.go_after.take() {
            // the workspace of the step is shown since the last frame
            if wid == self.wid {
                self.go_to(&nid, layouts);
            }
        }
        let (Some(mut log), true) = (self.log.take(), on) else { return };
        let Some(handle) = self.handle.clone() else { return };
        // a busy engine keeps the list as it was
        handle.try_look(|e| log.follow(e.history()));
        let (did, at) = log.show(ui.ctx(), rect);
        self.log_rect = Some(at);
        match did {
            log::LogDid::Nothing => {}
            log::LogDid::Closed => {
                self.log_rect = None;
                return;
            }
            log::LogDid::Clear => handle.with(|e| e.clear_history()),
            log::LogDid::Copy(text) => self.out.copy = Some(text),
            log::LogDid::Again(seq) => handle.with(|e| e.send_again(seq)),
            log::LogDid::Jump(wid, nid) => {
                if wid == self.wid {
                    self.go_to(&nid, layouts);
                } else if self.tabs.iter().any(|(id, _, _)| *id == wid) {
                    self.show_workspace(&wid);
                    self.go_after = Some((wid, nid));
                    ui.ctx().request_repaint();
                }
            }
        }
        self.log = Some(log);
    }

    /// A workspace with nothing in it: how to start, and a few ready-made ones.
    pub(super) fn empty_page(&mut self, ui: &mut Ui, rect: Rect, tokens: &Tokens) {
        const CARD: egui::Vec2 = vec2(250.0, 84.0);
        const GAP: f32 = 12.0;
        let across = (((rect.width() - 48.0 + GAP) / (CARD.x + GAP)) as usize).clamp(1, 3);
        let rows = recipes::RECIPES.len().div_ceil(across);
        let height = 92.0 + rows as f32 * (CARD.y + GAP);
        let mut y = (rect.center().y - 24.0 - height / 2.0).max(rect.min.y + 90.0);
        let mut line = |ui: &Ui, text: &str, px: f32, weight, colour| {
            let font = tokens.font(px, weight, false);
            let galley = ui.painter().layout(text.to_owned(), font, colour, (rect.width() - 48.0).max(40.0));
            let size = galley.size();
            ui.painter().galley(pos2(rect.center().x - size.x / 2.0, y), galley, colour);
            y += size.y + 6.0;
        };
        line(ui, "Nothing here yet", 16.0, crate::fonts::Weight::SemiBold, tokens.p.text_primary);
        let how = "Right-click or double-click to add a node, or start from one of these.";
        line(ui, how, 13.0, crate::fonts::Weight::Regular, tokens.p.text_secondary);
        y += 14.0;
        let mut picked = None;
        for (i, chunk) in recipes::RECIPES.chunks(across).enumerate() {
            let width = chunk.len() as f32 * (CARD.x + GAP) - GAP;
            for (j, r) in chunk.iter().enumerate() {
                let at = pos2(
                    rect.center().x - width / 2.0 + j as f32 * (CARD.x + GAP),
                    y + i as f32 * (CARD.y + GAP),
                );
                if recipe_card(ui, tokens, Rect::from_min_size(at, CARD), r).clicked() {
                    picked = Some(r);
                }
            }
        }
        if let (Some(r), Some(handle)) = (picked, &self.handle) {
            handle.with(|e| e.fill_workspace(&self.wid, &r.flow()));
            self.stale = true;
            self.fit_next = true;
        }
    }

    pub(super) fn add_recipe(&mut self, r: &recipes::Recipe) {
        let Some(handle) = self.handle.clone() else { return };
        if let Some(wid) = handle.with(|e| e.import_workspace(&r.flow())) {
            self.show_workspace(&wid);
            self.fit_next = true;
        }
    }

    pub(super) fn restore(&mut self, wid: &str) {
        let Some(handle) = self.handle.clone() else { return };
        if handle.with(|e| e.restore_workspace(wid)) {
            self.show_workspace(wid);
        }
    }

    /// Everything in view once, for a workspace that was just filled.
    pub(super) fn fit_once(&mut self, rect: Rect, layouts: &canvas::Layouts) {
        if self.fit_next && !layouts.is_empty() {
            self.fit_next = false;
            self.fit(rect, layouts);
        }
    }

    pub(super) fn history_button(&mut self, ui: &mut Ui) {
        let button = Button::ghost("History").checked(self.log.is_some());
        let tip = "What ran and what failed, also while this page was closed";
        if ui.add(button).on_hover_text(tip).clicked() {
            self.log = if self.log.is_some() { None } else { Some(log::Log::default()) };
        }
    }
}

fn recipe_card(ui: &mut Ui, tokens: &Tokens, rect: Rect, r: &recipes::Recipe) -> egui::Response {
    let p = &tokens.p;
    let response = ui.interact(rect, egui::Id::unique(("automation-recipe", r.id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, r.name));
    let hot = response.hovered();
    ui.painter().rect_filled(rect, tokens.rs(), if hot { p.bg_card_hover } else { p.bg_card });
    let edge = egui::Stroke::new(1.0, if hot { p.primary } else { p.border });
    ui.painter().rect_stroke(rect, tokens.rs(), edge, egui::StrokeKind::Inside);
    crate::widgets::focus::ring(ui, &response, rect, tokens.rs(), tokens);
    let width = rect.width() - 28.0;
    let painter = ui.painter_at(rect);
    let title = tokens.font(13.5, crate::fonts::Weight::SemiBold, false);
    let title = painter.layout(r.name.to_owned(), title, p.text_primary, width);
    let about = tokens.font(12.0, crate::fonts::Weight::Regular, false);
    let help = tokens.tone(Tone::Help);
    let about = painter.layout(r.about.to_owned(), about, help, width);
    let y = rect.center().y - (title.size().y + 4.0 + about.size().y) / 2.0;
    let below = y + title.size().y + 4.0;
    painter.galley(pos2(rect.min.x + 14.0, y), title, p.text_primary);
    painter.galley(pos2(rect.min.x + 14.0, below), about, help);
    response
}
