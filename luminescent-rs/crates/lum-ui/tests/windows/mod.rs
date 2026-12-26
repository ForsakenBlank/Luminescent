//! The app with real separate windows, for tests: every viewport is a pass of its own with its own size and
//! input, as eframe and the layer host draw them. The other tests embed all windows in one, and so passed while
//! questions were drawn into the hidden main window and keys were read from the wrong one.

// every test program takes the parts it needs
#![allow(dead_code, clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, ViewportId, vec2};

/// The hidden main window; real windows go by a part of their title.
pub const ROOT: &str = "(main window)";

/// Something on screen that has a name: a button, a label, a text box.
#[derive(Debug, Clone)]
pub struct Seen {
    pub name: String,
    pub role: Role,
    pub rect: Rect,
}

#[derive(Debug, Default)]
struct Shared {
    /// Window titles as they were given, by viewport.
    titles: HashMap<ViewportId, String>,
    /// What each window showed in the last frame it was drawn in.
    seen: HashMap<ViewportId, Vec<Seen>>,
    /// The windows drawn in this frame.
    drawn: Vec<ViewportId>,
    /// The window that has the keyboard and the mouse this frame, and what happens there.
    target: String,
    events: Vec<Event>,
    time: f64,
}

impl Shared {
    fn input(&mut self, id: ViewportId, size: egui::Vec2) -> RawInput {
        let title = self.titles.get(&id).cloned().unwrap_or_default();
        let focused = title.contains(&self.target);
        RawInput {
            viewport_id: id,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            focused,
            events: if focused { std::mem::take(&mut self.events) } else { Vec::new() },
            ..Default::default()
        }
    }

    fn keep(&mut self, id: ViewportId, out: &egui::FullOutput) {
        let mut list = Vec::new();
        if let Some(update) = &out.platform_output.accesskit_update {
            for (_, node) in &update.nodes {
                let Some(name) = node.label().or(node.value()) else { continue };
                let b = node.bounds().unwrap_or_default();
                let rect = Rect::from_min_max(
                    egui::pos2(b.x0 as f32, b.y0 as f32),
                    egui::pos2(b.x1 as f32, b.y1 as f32),
                );
                list.push(Seen { name: name.to_owned(), role: node.role(), rect });
            }
        }
        self.seen.insert(id, list);
        self.drawn.push(id);
    }
}

pub struct Windows {
    pub ctx: egui::Context,
    shared: Rc<RefCell<Shared>>,
}

impl Windows {
    pub fn new() -> Windows {
        let ctx = egui::Context::default();
        lum_ui::setup(&ctx, lum_ui::Tokens::dark());
        lum_ui::Motion::off().install(&ctx);
        ctx.enable_accesskit();
        ctx.set_embed_viewports(false);
        let shared = Rc::new(RefCell::new(Shared::default()));
        shared.borrow_mut().titles.insert(ViewportId::ROOT, ROOT.to_owned());
        let state = shared.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            let input = {
                let mut s = state.borrow_mut();
                s.titles.insert(id, viewport.builder.title.clone().unwrap_or_default());
                let size = viewport.builder.inner_size.unwrap_or(vec2(1000.0, 700.0));
                let mut input = s.input(id, size);
                input.viewports = std::iter::once((
                    id,
                    egui::ViewportInfo { parent: Some(viewport.ids.parent), ..Default::default() },
                ))
                .collect();
                input
            };
            let out = lum_ui::headless_pass(ctx, input, |ui| (viewport.viewport_ui_cb)(ui));
            state.borrow_mut().keep(id, &out);
        });
        Windows { ctx, shared }
    }

    /// One frame of `app` in which `events` go to the window with `target` in its title.
    pub fn frame_with(&mut self, target: &str, events: Vec<Event>, app: impl FnMut(&mut Ui)) {
        let input = {
            let mut s = self.shared.borrow_mut();
            s.time += 0.1;
            s.drawn.clear();
            s.target = target.to_owned();
            s.events = events;
            // the main window is 2x1 and see-through in the real app
            s.input(ViewportId::ROOT, vec2(2.0, 1.0))
        };
        let out = lum_ui::headless_pass(&self.ctx, input, app);
        self.shared.borrow_mut().keep(ViewportId::ROOT, &out);
    }

    /// The titles of the windows drawn in the last frame, without the main window.
    pub fn open(&self) -> Vec<String> {
        let s = self.shared.borrow();
        let real = s.drawn.iter().filter(|id| **id != ViewportId::ROOT);
        real.filter_map(|id| s.titles.get(id).cloned()).collect()
    }

    /// Everything named `name` in the last frame (or with it in its name, when nothing is called just that), with
    /// the window it was drawn in.
    pub fn find(&self, name: &str) -> Vec<(String, Seen)> {
        let exact = self.matching(|n| n == name);
        if exact.is_empty() { self.matching(|n| n.contains(name)) } else { exact }
    }

    fn matching(&self, fits: impl Fn(&str) -> bool) -> Vec<(String, Seen)> {
        let s = self.shared.borrow();
        let mut found = Vec::new();
        for id in &s.drawn {
            for seen in s.seen[id].iter().filter(|w| fits(&w.name)) {
                found.push((s.titles[id].clone(), seen.clone()));
            }
        }
        found
    }

    /// The window that shows `name`.
    pub fn window_of(&self, name: &str) -> Option<String> {
        self.find(name).into_iter().next().map(|(title, _)| title)
    }

    /// What a click on the thing named `name` in the window `target` sends: press and release go in two frames,
    /// as egui needs to see the press first.
    pub fn click_on(&self, target: &str, name: &str) -> [Vec<Event>; 2] {
        let found = self.find(name).into_iter().find(|(title, _)| title.contains(target));
        let at = found.unwrap_or_else(|| panic!("{name:?} is not in the window {target:?}")).1.rect.center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        [vec![Event::PointerMoved(at), button(true)], vec![button(false)]]
    }
}

pub fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .to_vec()
}
