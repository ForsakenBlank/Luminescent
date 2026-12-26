//! The quick ring: hold a key or a mouse button and up to eight choices appear round the mouse. Move towards one and let go
//! to run it, let go in the middle to do nothing. A choice is anything the command palette has, one of your keybinds, or
//! another ring.

mod draw;
mod edit;

use egui::{Context, Pos2, Rect, Vec2, ViewportBuilder, ViewportId, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::settings::Settings;
use lum_platform::desktop::{self, APP_ID};
use serde_json::{Map, Value, json};

use crate::dashboard::icons::Icons;
use crate::palette::Entry;
use crate::window::{self, Input, Keyboard, Layer, LayerSpec, Screen};
use crate::{Bind, HoldEvent, Inbox, Request, Services, UiCx, UiModule};

const TITLE: &str = "Quick ring";
/// More do not fit round the mouse so that each is easy to hit.
pub const MOST: usize = 8;
/// A ring in a ring in a ring is more than anyone finds again.
const DEEPEST: usize = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    /// What the palette calls it (`page:notes`, `act:colorpicker:pick`), `key:` and the id of a keybind of yours, or
    /// `ring` for another ring.
    pub id: String,
    pub label: String,
    pub kind: String,
    pub items: Vec<Item>,
    extra: Map<String, Value>,
}

impl Item {
    fn of(entry: &Entry) -> Item {
        Item { id: entry.id.clone(), label: entry.label.clone(), kind: entry.kind.clone(), ..Item::default() }
    }

    fn ring(label: &str) -> Item {
        Item { id: "ring".into(), label: label.to_owned(), kind: "ring".into(), ..Item::default() }
    }

    pub fn is_ring(&self) -> bool {
        self.kind == "ring"
    }

    fn read(v: &Value, deep: usize) -> Option<Item> {
        let mut m = v.as_object()?.clone();
        let mut take = |key: &str| m.shift_remove(key).unwrap_or_default();
        let words = |v: Value| v.as_str().unwrap_or_default().to_owned();
        let (id, label, kind) = (words(take("id")), words(take("label")), words(take("kind")));
        let items = take("items");
        let items = if deep + 1 < DEEPEST { read_all(&items, deep + 1) } else { Vec::new() };
        (!id.is_empty()).then_some(Item { id, label, kind, items, extra: m })
    }

    fn write(&self) -> Value {
        let mut m = self.extra.clone();
        m.insert("id".into(), json!(self.id));
        m.insert("label".into(), json!(self.label));
        m.insert("kind".into(), json!(self.kind));
        if self.is_ring() {
            m.insert("items".into(), self.items.iter().map(Item::write).collect());
        }
        Value::Object(m)
    }

    fn entry(&self) -> Entry {
        Entry::new(&self.id, &self.label, "", &self.kind)
    }
}

fn read_all(v: &Value, deep: usize) -> Vec<Item> {
    v.as_array().into_iter().flatten().filter_map(|v| Item::read(v, deep)).take(MOST).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Style {
    #[default]
    Pie,
    Bubbles,
    Minimal,
}

#[derive(Debug, Clone, PartialEq)]
struct Options {
    items: Vec<Item>,
    /// From the middle to the icons.
    size: f32,
    style: Style,
    delay: f64,
    labels: bool,
}

impl Options {
    fn read(s: &Settings) -> Options {
        Options {
            items: s.get("ring.items").map(|v| read_all(v, 0)).unwrap_or_default(),
            size: s.get_f64("ring.size").unwrap_or(110.0).clamp(70.0, 220.0) as f32,
            style: match s.get_str("ring.style") {
                Some("bubbles") => Style::Bubbles,
                Some("minimal") => Style::Minimal,
                _ => Style::Pie,
            },
            delay: s.get_f64("ring.delay_ms").unwrap_or(0.0).clamp(0.0, 2000.0) / 1000.0,
            labels: s.get_bool("ring.labels", true),
        }
    }
}

/// Which of `count` choices lies in this direction from where the mouse was: the first one is above, the others follow
/// clockwise. Too close to where it started is none.
pub fn towards(by: Vec2, count: usize, still: f32) -> Option<usize> {
    if count == 0 || by.length() < still {
        return None;
    }
    let turn = (by.x.atan2(-by.y) / std::f32::consts::TAU).rem_euclid(1.0);
    Some((turn * count as f32).round() as usize % count)
}

/// Where choice `i` of `count` is, as a direction.
fn direction(i: usize, count: usize) -> Vec2 {
    let turn = std::f32::consts::TAU * i as f32 / count.max(1) as f32;
    vec2(turn.sin(), -turn.cos())
}

/// The ring that is on screen now. Places are on its screen, from the top left corner.
#[derive(Debug, Clone)]
struct Open {
    screen: Screen,
    /// Where it is drawn: near an edge that is not quite where the mouse is.
    centre: Pos2,
    /// What moves are measured from.
    from: Pos2,
    mouse: Pos2,
    /// The rings gone into, by their place in the one before.
    path: Vec<usize>,
    picked: Option<usize>,
    /// The key is held; without it a click chooses.
    held: bool,
    since: f64,
    /// Every ring is a new surface: one that is still going away is not used again.
    number: u64,
}

impl Open {
    fn items<'a>(&self, all: &'a [Item]) -> &'a [Item] {
        self.path.iter().fold(all, |list, i| list.get(*i).map_or(&[], |item| &item.items))
    }

    /// The mouse is at `to`: which choice that is, and into a ring when it goes on past it.
    fn moved(&mut self, to: Pos2, all: &[Item], size: f32) {
        self.mouse = to;
        let items = self.items(all);
        let by = to - self.from;
        self.picked = towards(by, items.len(), size * 0.32);
        if let Some(i) = self.picked
            && items[i].is_ring()
            && !items[i].items.is_empty()
            && by.length() > size * 1.25
        {
            self.path.push(i);
            self.centre = keep_on(to, self.screen.rect.size(), size);
            self.from = to;
            self.picked = None;
        }
    }
}

/// The ring's middle so that all of it is on a screen of this size.
fn keep_on(at: Pos2, screen: Vec2, size: f32) -> Pos2 {
    let room = Rect::from_min_size(Pos2::ZERO, screen).shrink((size + 54.0).min(screen.min_elem() / 2.0));
    room.clamp(at)
}

#[derive(Debug)]
enum Cmd {
    /// Opens it at the mouse until something is clicked.
    Open,
    Edit,
}

pub struct RingModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    options: Options,
    open: Option<Open>,
    opened: u64,
    holds: Vec<bool>,
    /// The hold key could not be had, so it opens and closes the ring instead.
    refused: bool,
    icons: Icons,
    editor: edit::Editor,
}

impl std::fmt::Debug for RingModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingModule").field("open", &self.open).finish_non_exhaustive()
    }
}

impl RingModule {
    pub fn new(services: &Services) -> RingModule {
        RingModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            options: Options { items: Vec::new(), size: 110.0, style: Style::Pie, delay: 0.0, labels: true },
            open: None,
            opened: 0,
            holds: Vec::new(),
            refused: false,
            icons: Icons::default(),
            editor: edit::Editor::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// What the mouse is on, for tests.
    pub fn picked(&self) -> Option<&str> {
        let open = self.open.as_ref()?;
        open.items(&self.options.items).get(open.picked?).map(|i| i.label.as_str())
    }

    fn show_ring(&mut self, ctx: &Context, held: bool) {
        if self.options.items.is_empty() {
            self.services.send(Request::Notify {
                title: TITLE.into(),
                text: "The ring is empty. Drag what you want onto it.".into(),
                ms: 4000,
            });
            self.editor.open(&self.services);
            return;
        }
        // all in one window (tests): that window is the desktop, and its mouse is the mouse
        let inside = ctx.embed_viewports();
        let screens = if inside { Vec::new() } else { window::screens() };
        let mouse = if inside {
            ctx.pointer_latest_pos()
        } else {
            desktop::cursor().map(|(x, y)| egui::pos2(x as f32, y as f32))
        };
        let screen = mouse
            .and_then(|at| screens.iter().find(|s| s.rect.contains(at)).cloned())
            .or_else(|| screens.first().cloned())
            .unwrap_or_else(|| window::fallback_screen(ctx));
        let at = mouse.unwrap_or(screen.rect.center()) - screen.rect.min.to_vec2();
        self.opened += 1;
        self.open = Some(Open {
            centre: keep_on(at, screen.rect.size(), self.options.size),
            from: at,
            mouse: at,
            path: Vec::new(),
            picked: None,
            held,
            since: ctx.input(|i| i.time),
            number: self.opened,
            screen,
        });
        ctx.request_repaint();
    }

    /// Runs what the mouse is on, or nothing, and the ring is gone.
    fn choose(&mut self) {
        let Some(open) = self.open.take() else { return };
        let items = open.items(&self.options.items);
        let Some(item) = open.picked.and_then(|i| items.get(i)) else { return };
        if item.is_ring() {
            return;
        }
        self.services.send(Request::RunEntry(Box::new(item.entry())));
    }

    fn draw_open(&mut self, ctx: &Context) {
        let Some(mut open) = self.open.take() else { return };
        let options = &self.options;
        let icons = &mut self.icons;
        let (mut clicked, mut cancelled) = (false, false);
        let (screen, held, number) = (open.screen.clone(), open.held, open.number);
        let mut frame = |ui: &mut egui::Ui, origin: Vec2| {
            let (mouse, click, other, esc) = ui.input(|i| {
                let p = &i.pointer;
                (p.latest_pos(), p.primary_clicked(), p.secondary_clicked(), i.key_pressed(egui::Key::Escape))
            });
            if let Some(mouse) = mouse {
                open.moved(mouse - origin, &options.items, options.size);
            }
            clicked = click;
            cancelled = other || esc;
            let age = ui.input(|i| i.time) - open.since;
            if age < options.delay {
                ui.ctx().request_repaint_after_secs((options.delay - age) as f32);
                return;
            }
            draw::ring(ui, &open, options, origin, icons);
        };
        let rect = screen.rect;
        if ctx.embed_viewports() {
            let id = egui::Id::unique("lum-ring");
            egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(
                ctx,
                |ui| {
                    ui.set_clip_rect(rect);
                    ui.allocate_rect(rect, egui::Sense::click());
                    frame(ui, rect.min.to_vec2());
                },
            );
        } else {
            let name = screen.name.clone();
            let title = desktop::cover_title("Luminescent quick ring", &name);
            let id = ViewportId::from_hash_of(("lum-ring", &name, number));
            // the key that is held is not to go to the ring, and what is typed stays with the app below
            let keyboard = if held { Keyboard::None } else { Keyboard::Exclusive };
            let spec = LayerSpec::cover(&screen, Layer::Overlay, -1).keyboard(keyboard).input(Input::Whole);
            let layered = window::layer(ctx, id, spec);
            let builder = ViewportBuilder::default()
                .with_title(title.clone())
                .with_app_id(APP_ID)
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(!held)
                .with_position(rect.min)
                .with_inner_size(rect.size());
            ctx.show_viewport_immediate(id, builder, |ui, _| frame(ui, Vec2::ZERO));
            if !layered {
                window::shown(ctx, &title, None, false);
                let r = rect;
                let place = (r.min.x as i32, r.min.y as i32, r.width() as i32, r.height() as i32);
                window::placer(ctx).cover(&title, place);
            }
        }
        self.open = (!cancelled).then_some(open);
        if clicked && !held {
            self.click();
        }
    }

    /// A click on a ring in the ring goes into it; on anything else it is the choice.
    fn click(&mut self) {
        let size = self.options.size;
        if let Some(open) = self.open.as_mut()
            && let Some(i) = open.picked
            && let Some(item) = open.items(&self.options.items).get(i)
            && item.is_ring()
            && !item.items.is_empty()
        {
            open.path.push(i);
            open.centre = keep_on(open.mouse, open.screen.rect.size(), size);
            open.from = open.mouse;
            open.picked = None;
            return;
        }
        self.choose();
    }
}

impl Module for RingModule {
    fn key(&self) -> &'static str {
        "ring"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.options = Options::read(cx.settings);
        self.refused = false;
        self.running = true;
        Ok(())
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.open = None;
        self.start(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.open = None;
        self.editor.close();
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("edit", "Choose what is on the quick ring\u{2026}", || Cmd::Edit),
            self.inbox.action("open", "Open the quick ring at the mouse", || Cmd::Open),
        ]
    }
}

impl UiModule for RingModule {
    fn binds(&self) -> Vec<Bind> {
        let mut binds = vec![Bind { setting: "open_hotkey", id: "open", label: "open the quick ring" }];
        if self.refused {
            binds.push(Bind { setting: "hotkey", id: "open", label: "open the quick ring" });
        }
        binds
    }

    fn hold_setting(&self) -> Option<&'static str> {
        Some("hotkey")
    }

    fn hold_event(&mut self, event: HoldEvent) {
        match event {
            HoldEvent::Down => self.holds.push(true),
            HoldEvent::Up => self.holds.push(false),
            HoldEvent::Refused(_) => {
                self.refused = true;
                return;
            }
            HoldEvent::Interrupted(_) => return,
        }
        self.services.wake();
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "open" {
            self.inbox.push(Cmd::Open);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Open if self.open.take().is_some() => {}
                Cmd::Open => self.show_ring(cx.ctx, false),
                Cmd::Edit => self.editor.open(&self.services),
            }
        }
        for down in std::mem::take(&mut self.holds) {
            if down {
                self.show_ring(cx.ctx, true);
            } else if self.open.as_ref().is_some_and(|o| o.held) {
                self.choose();
            }
        }
        self.draw_open(cx.ctx);
        self.editor.show(cx, &self.options, &self.services, &mut self.icons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn item(name: &str) -> Item {
        Item { id: format!("act:{name}"), label: name.into(), kind: "action".into(), ..Item::default() }
    }

    #[test]
    fn the_direction_chooses_and_the_middle_does_not() {
        let still = 30.0;
        assert_eq!(towards(vec2(0.0, -100.0), 4, still), Some(0), "up is the first");
        assert_eq!(towards(vec2(100.0, 0.0), 4, still), Some(1), "then clockwise");
        assert_eq!(towards(vec2(-5.0, 400.0), 4, still), Some(2));
        assert_eq!(
            towards(vec2(-10.0, -100.0), 4, still),
            Some(0),
            "a little past the top is still the first"
        );
        assert_eq!(towards(vec2(10.0, 10.0), 4, still), None);
        assert_eq!(towards(vec2(100.0, 0.0), 0, still), None);
        for n in 1..=MOST {
            for i in 0..n {
                assert_eq!(towards(direction(i, n) * 90.0, n, still), Some(i));
            }
        }
    }

    #[test]
    fn a_ring_in_the_ring_opens_when_the_mouse_goes_past_it() {
        let mut inner = Item::ring("More");
        inner.items = vec![item("a"), item("b")];
        let all = vec![item("up"), inner, item("down")];
        let screen = Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)));
        let at = pos2(1900.0, 500.0);
        let mut open = Open {
            centre: keep_on(at, vec2(1920.0, 1080.0), 100.0),
            from: at,
            mouse: at,
            path: Vec::new(),
            picked: None,
            held: true,
            since: 0.0,
            number: 1,
            screen,
        };
        assert_eq!(open.centre, pos2(1766.0, 500.0), "all of it is on the screen");
        let right_down = direction(1, 3);
        open.moved(at + right_down * 60.0, &all, 100.0);
        assert_eq!(
            (open.picked, open.path.len()),
            (Some(1), 0),
            "measured from the mouse, not from the ring"
        );
        open.moved(at + right_down * 130.0, &all, 100.0);
        assert_eq!((open.picked, open.path.as_slice()), (None, [1].as_slice()));
        let from = open.from;
        open.moved(from + vec2(0.0, 80.0), &all, 100.0);
        assert_eq!(open.items(&all)[open.picked.expect("one")].label, "b");
    }

    #[test]
    fn what_is_on_the_ring_is_kept_with_what_a_newer_version_added() {
        let v = json!([{"id": "page:notes", "label": "Notes", "kind": "page", "colour": "red"},
            {"id": "ring", "label": "More", "kind": "ring", "items": [{"id": "act:a", "label": "A", "kind": "action"}]},
            {"label": "no id"}, 3]);
        let items = read_all(&v, 0);
        assert_eq!(items.len(), 2);
        let back: Vec<Value> = items.iter().map(Item::write).collect();
        assert_eq!(back[0], v[0]);
        assert_eq!(back[1], v[1]);
        assert!(read_all(&json!(vec![v[0].clone(); 20]), 0).len() == MOST);
    }
}
