//! The window that sets the ring up: the ring on the left, everything there is to put on it on the right.

use egui::{Align, DragAndDrop, Id, Layout, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use serde_json::Value;

use super::{DEEPEST, Item, MOST, Options, Style, direction, draw};
use crate::dashboard::icons::Icons;
use crate::fonts::Weight;
use crate::module::Reply;
use crate::palette::Entry;
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha};
use crate::tools::edit::cursor_screen_rect;
use crate::widgets::{Button, TextInput, list, menu};
use crate::{Request, Services, UiCx};

const SIZE: egui::Vec2 = vec2(860.0, 540.0);
const ROW: f32 = 34.0;

/// What is held by the mouse: a row of the list, or a choice of the ring by its place.
#[derive(Debug, Clone)]
enum Drag {
    New(Item),
    Place(usize),
}

#[derive(Debug, Default)]
pub(super) struct Editor {
    panel: Option<FloatingPanel>,
    entries: Vec<Entry>,
    answer: Option<std::sync::mpsc::Receiver<Vec<Entry>>>,
    search: String,
    /// The rings gone into.
    path: Vec<usize>,
    renaming: Option<(usize, String)>,
}

enum Act {
    /// Into the place `i`, pushing the others on.
    Put(usize, Item),
    Move(usize, usize),
    Remove(usize),
    Into(usize),
    Name(usize, String),
}

fn list_of<'a>(all: &'a mut Vec<Item>, path: &[usize]) -> Option<&'a mut Vec<Item>> {
    let mut list = all;
    for i in path {
        list = &mut list.get_mut(*i)?.items;
    }
    Some(list)
}

impl Editor {
    pub(super) fn open(&mut self, services: &Services) {
        let (reply, answer) = Reply::new();
        services.send(Request::Entries(reply));
        self.answer = Some(answer);
        let panel = self.panel.get_or_insert_with(|| {
            let screen = cursor_screen_rect().unwrap_or(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)));
            let at = centred_on(SIZE, screen);
            let place = Geometry { x: at.x, y: at.y, w: SIZE.x, h: SIZE.y };
            FloatingPanel::new("ring-editor", "Quick ring", place)
                .min_size(vec2(720.0, 480.0))
                .drag_needs_edit_mode(false)
        });
        panel.opacity = 0.98;
        panel.open();
    }

    pub(super) fn close(&mut self) {
        if let Some(panel) = &mut self.panel {
            panel.close();
        }
    }

    pub(super) fn show(&mut self, cx: &UiCx<'_>, options: &Options, services: &Services, icons: &mut Icons) {
        let Some(mut panel) = self.panel.take() else { return };
        if panel.is_open() {
            if let Some(entries) = self.answer.as_ref().and_then(|a| a.try_recv().ok()) {
                self.entries = entries;
                self.answer = None;
            }
            let mut items = options.items.clone();
            if list_of(&mut items, &self.path).is_none() {
                self.path.clear();
            }
            let mut act = None;
            panel.show(cx.ctx, |ui| {
                let all = ui.max_rect().shrink2(vec2(16.0, 14.0));
                let left =
                    Rect::from_min_max(all.min, pos2(all.min.x + (all.width() * 0.55).max(360.0), all.max.y));
                let right = Rect::from_min_max(pos2(left.max.x + 16.0, all.min.y), all.max);
                let list = list_of(&mut items, &self.path).map(|l| l.clone()).unwrap_or_default();
                act = self.ring(ui, left, &list, options, icons).or(self.choices(ui, right, &list, icons));
            });
            if let Some(act) = act
                && self.act(act, &mut items)
            {
                let value: Vec<Value> = items.iter().map(Item::write).collect();
                services.send(Request::SaveSetting { key: "ring.items".into(), value: Value::Array(value) });
            }
        }
        self.panel = Some(panel);
    }

    /// Whether that changed the ring.
    fn act(&mut self, act: Act, items: &mut Vec<Item>) -> bool {
        let Some(list) = list_of(items, &self.path) else { return false };
        match act {
            Act::Put(at, item) if list.len() < MOST => {
                list.insert(at.min(list.len()), item);
                true
            }
            Act::Put(..) => false,
            Act::Move(from, to) if from < list.len() && from != to => {
                let item = list.remove(from);
                list.insert(to.min(list.len()), item);
                true
            }
            Act::Move(..) => false,
            Act::Remove(i) if i < list.len() => {
                list.remove(i);
                true
            }
            Act::Remove(_) => false,
            Act::Into(i) => {
                self.path.push(i);
                false
            }
            Act::Name(i, name) => {
                let Some(item) = list.get_mut(i) else { return false };
                item.label = name;
                true
            }
        }
    }

    fn ring(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        list: &[Item],
        options: &Options,
        icons: &mut Icons,
    ) -> Option<Act> {
        let tokens = Tokens::of(ui.ctx());
        let mut act = None;
        let mut head = ui.new_child(UiBuilder::new().max_rect(rect));
        head.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !self.path.is_empty() && ui.add(Button::ghost("\u{2190}  Back")).clicked() {
                self.path.pop();
            }
            let text =
                if self.path.is_empty() { "Drag onto the ring, or click" } else { "A ring in the ring" };
            ui.add(Text::new(text).px(12.5).tone(Tone::Secondary));
            let room = list.len() < MOST && self.path.len() + 1 < DEEPEST;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(room, Button::ghost("+  A ring in it")).clicked() {
                    act = Some(Act::Put(list.len(), Item::ring("More")));
                }
            });
        });
        let centre = pos2(rect.center().x, rect.center().y + 10.0);
        let size = ((rect.width().min(rect.height() - 90.0)) / 2.0 - 44.0).clamp(80.0, 150.0);
        let shown = Options { size, labels: true, ..options.clone() };
        let mouse = ui.ctx().pointer_latest_pos();
        let drag = DragAndDrop::payload::<Drag>(ui.ctx());
        let near = |p: Pos2| (size - 60.0..size + 70.0).contains(&p.distance(centre));
        // where a drop goes: on the ring between the others, or on the empty middle at the end
        let target = drag.as_ref().and(mouse).filter(|p| p.distance(centre) < size + 70.0).map(|p| {
            let count = (list.len() + usize::from(matches!(drag.as_deref(), Some(Drag::New(_))))).max(1);
            if near(p) { super::towards(p - centre, count, 1.0).unwrap_or(0) } else { list.len() }
        });
        if list.is_empty() && shown.style != Style::Pie {
            ui.painter().circle_stroke(centre, size, Stroke::new(1.0, tokens.p.border));
        }
        draw::circle(ui, list, target.filter(|t| *t < list.len()), centre, &shown, &tokens, icons);
        for (i, item) in list.iter().enumerate() {
            let at = centre + direction(i, list.len()) * size;
            let hit = Rect::from_center_size(at, vec2(64.0, 56.0));
            let response = ui.interact(hit, ui.scope_id().with(("place", i)), Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("On the ring: {}", item.label))
            });
            if response.drag_started() {
                DragAndDrop::set_payload(ui.ctx(), Drag::Place(i));
            }
            if response.clicked() && item.is_ring() {
                act = Some(Act::Into(i));
            }
            response.context_menu(|ui| {
                if item.is_ring() && menu::item(ui, "What is in it").clicked() {
                    act = Some(Act::Into(i));
                }
                if menu::item(ui, "Another name\u{2026}").clicked() {
                    self.renaming = Some((i, item.label.clone()));
                }
                menu::separator(ui);
                if menu::item(ui, "Take it off").clicked() {
                    act = Some(Act::Remove(i));
                }
            });
            response.on_hover_text(&item.label);
        }
        if ui.input(|i| i.pointer.any_released())
            && let Some(drag) = DragAndDrop::take_payload::<Drag>(ui.ctx())
        {
            act = match (&*drag, target) {
                (Drag::New(item), Some(at)) => Some(Act::Put(at, item.clone())),
                (Drag::Place(from), Some(at)) => Some(Act::Move(*from, at)),
                // dragged off the ring
                (Drag::Place(from), None) => Some(Act::Remove(*from)),
                (Drag::New(_), None) => None,
            };
        }
        if let Some(drag) = drag
            && let Some(at) = mouse
        {
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("ring-drag"));
            let painter = ui.ctx().layer_painter(layer);
            let text = match &*drag {
                Drag::New(item) => item.label.clone(),
                Drag::Place(i) => list.get(*i).map(|item| item.label.clone()).unwrap_or_default(),
            };
            let galley =
                painter.layout_no_wrap(text, tokens.font(12.0, Weight::Medium, false), tokens.p.text_primary);
            let back = Rect::from_min_size(at + vec2(14.0, 10.0), galley.size() + vec2(20.0, 12.0));
            painter.rect_filled(back, tokens.rs(), tokens.p.bg_card_hover);
            painter.galley(back.min + vec2(10.0, 6.0), galley, tokens.p.text_primary);
        }
        let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 34.0), rect.max);
        let mut foot =
            ui.new_child(UiBuilder::new().max_rect(foot).layout(Layout::left_to_right(Align::Center)));
        if let Some((i, mut name)) = self.renaming.take() {
            foot.add(TextInput::new(&mut name).width(240.0).name("Another name"));
            let save = foot.add(Button::primary("Rename")).clicked()
                || foot.input(|i| i.key_pressed(egui::Key::Enter));
            let cancel = foot.add(Button::ghost("Cancel")).clicked();
            if save && !name.trim().is_empty() {
                act = Some(Act::Name(i, name.trim().to_owned()));
            } else if !cancel {
                self.renaming = Some((i, name));
            }
        } else {
            let text = format!(
                "{} of {MOST}. Drag one off the ring to take it away; right-click for more.",
                list.len()
            );
            foot.add(Text::new(text).px(11.5).tone(Tone::Help).elide());
        }
        act
    }

    fn choices(&mut self, ui: &mut Ui, rect: Rect, list: &[Item], icons: &mut Icons) -> Option<Act> {
        let tokens = Tokens::of(ui.ctx());
        let mut act = None;
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect));
        ui.spacing_mut().item_spacing.y = 8.0;
        let width = ui.available_width();
        ui.add(
            TextInput::new(&mut self.search)
                .search()
                .hint("Find something to put on it\u{2026}")
                .width(width)
                .name("Find something"),
        );
        let query = self.search.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let fits = |e: &&Entry| {
            let text = format!("{} {}", e.label, e.hint).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let shown: Vec<&Entry> = self.entries.iter().filter(fits).collect();
        if shown.is_empty() {
            let text = if self.answer.is_some() { "\u{2026}" } else { "Nothing is called that." };
            ui.add(Text::new(text).px(12.5).tone(Tone::Muted));
            return None;
        }
        let high = ui.available_height();
        ui.spacing_mut().item_spacing.y = 2.0;
        list::virtual_list(&mut ui, Id::unique("ring-choices"), shown.len(), ROW, high, |ui, i| {
            let entry = shown[i];
            let (row, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
            if response.hovered() {
                ui.painter().rect_filled(row, tokens.rs(), tokens.p.bg_card_hover);
            }
            let item = Item::of(entry);
            draw::icon(
                ui,
                &item,
                pos2(row.min.x + 18.0, row.center().y),
                16.0,
                tokens.p.text_secondary,
                icons,
            );
            let words = Rect::from_min_max(pos2(row.min.x + 38.0, row.min.y), row.max);
            let mut words =
                ui.new_child(UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
            words.add(Text::new(&entry.label).px(12.5).elide());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &entry.label));
            if response.drag_started() {
                DragAndDrop::set_payload(ui.ctx(), Drag::New(item));
            } else if response.clicked() && list.len() < MOST {
                act = Some(Act::Put(list.len(), item));
            }
            if list.len() >= MOST {
                ui.painter().rect_filled(row, 0.0, alpha(tokens.p.bg_base, 0.35));
            }
            response
        });
        act
    }
}
