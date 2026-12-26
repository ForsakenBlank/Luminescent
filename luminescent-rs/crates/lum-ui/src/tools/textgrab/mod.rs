//! Text Grab (OCR): drag a box around text anywhere on screen and it is copied. The screens are grabbed once
//! when the hotkey is pressed, dimmed, and you drag a rectangle (Esc or right-click cancels). Recognition runs
//! on a worker thread (Tesseract on Linux, Windows' own engine on Windows, see `lum_platform::ocr`).
//!
//! With "Show the text in an editable box" on, the result opens in a small panel first: fix what OCR got
//! wrong, then Copy (Ctrl+Enter). Esc throws it away.

use std::time::Instant;

use egui::{Color32, Context, CursorIcon, Key, Rect, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_platform::capture::Frame;
use lum_platform::ocr::Reading;
use lum_screen::{IRect, Point, ocr};

use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::tools::edit::cursor_screen_rect;
use crate::tools::frozen::{self, FrozenScreens, Grabbed};
use crate::tools::hint_bar;
use crate::widgets::{Button, TextArea};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

const TITLE: &str = "Text Grab";
/// The card while the text is being read.
const CARD: &str = "textgrab";
/// It is gone long before this: the reader gives up at half a minute.
const CARD_MS: u32 = 35_000;

/// What reads the text: the system's OCR, or a stand-in in tests.
pub type Recogniser = std::sync::Arc<dyn Fn(&Frame, &Reading) -> Result<String, String> + Send + Sync>;

enum Cmd {
    Grab(Instant),
    Grabbed(Result<Grabbed, String>, Instant),
    /// The same area as last time.
    Again,
    GrabbedAgain(Result<Grabbed, String>),
    Recognised(Result<String, String>),
}

/// One screen's drag, as each of Python's selector windows kept its own.
#[derive(Debug, Clone, Copy, Default)]
struct Drag {
    a: Option<Point>,
    b: Option<Point>,
}

impl Drag {
    fn selection(&self) -> Option<IRect> {
        Some(IRect::spanning(self.a?, self.b?))
    }
}

struct Selecting {
    screens: FrozenScreens,
    drags: Vec<Drag>,
}

/// The editable box with the recognised text.
struct Review {
    panel: FloatingPanel,
    text: String,
    focused: bool,
}

pub struct TextGrabModule {
    inbox: Inbox<Cmd>,
    services: Services,
    running: bool,
    reading: Reading,
    upscale: bool,
    /// `textgrab.invert_dark`.
    invert_dark: bool,
    review: bool,
    /// The area read last: its monitor and the box on it in real pixels.
    last: Option<(String, IRect)>,
    selecting: Option<Selecting>,
    grabbing: bool,
    /// `ui.tools_hide_overlay`.
    clears_screen: bool,
    /// Recognition is running.
    busy: bool,
    open_review: Option<Review>,
    recogniser: Recogniser,
}

impl std::fmt::Debug for TextGrabModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextGrabModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl TextGrabModule {
    pub fn new(services: &Services) -> TextGrabModule {
        TextGrabModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            running: false,
            reading: Reading { keep_lines: true, languages: String::new() },
            upscale: true,
            invert_dark: true,
            review: false,
            last: None,
            selecting: None,
            grabbing: false,
            clears_screen: true,
            busy: false,
            open_review: None,
            recogniser: std::sync::Arc::new(lum_platform::ocr::recognise),
        }
    }

    /// Reads text with `recogniser` instead of the system's OCR (tests).
    pub fn set_recogniser(&mut self, recogniser: Recogniser) {
        self.recogniser = recogniser;
    }

    pub fn is_selecting(&self) -> bool {
        self.selecting.is_some()
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// The text in the review panel, while it is open.
    pub fn review_text(&self) -> Option<&str> {
        self.open_review.as_ref().filter(|r| r.panel.is_open()).map(|r| r.text.as_str())
    }

    fn notify(&self, text: &str, ms: u32) {
        self.services.send(Request::Notify { title: TITLE.into(), text: text.into(), ms });
    }

    fn take_commands(&mut self, ctx: &Context) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Grab(asked) => {
                    // the same hotkey again puts it away
                    if self.selecting.take().is_some() || self.grabbing || self.still_reading() {
                        continue;
                    }
                    self.grabbing = true;
                    let inbox = self.inbox.clone();
                    let clear = self.clears_screen.then_some(&self.services);
                    frozen::grab(ctx, clear, move |got| inbox.push(Cmd::Grabbed(got, asked)));
                }
                Cmd::Grabbed(got, asked) => {
                    self.grabbing = false;
                    match got {
                        Ok(got) => {
                            if let Some(text) = got.complaint() {
                                self.notify(&text, 5000);
                            }
                            let drags = vec![Drag::default(); got.shots.len()];
                            let screens = FrozenScreens::new(ctx, frozen::TEXT_GRAB, &got, asked);
                            self.selecting = Some(Selecting { screens, drags });
                        }
                        Err(e) => self.notify(&format!("Could not grab the screen: {e}"), 4000),
                    }
                }
                Cmd::Again => {
                    if self.selecting.is_some() || self.grabbing || self.still_reading() {
                        continue;
                    }
                    if self.last.is_none() {
                        self.notify("Drag a box once first: this reads the same area again.", 3500);
                        continue;
                    }
                    self.grabbing = true;
                    let inbox = self.inbox.clone();
                    let clear = self.clears_screen.then_some(&self.services);
                    frozen::grab(ctx, clear, move |got| inbox.push(Cmd::GrabbedAgain(got)));
                }
                Cmd::GrabbedAgain(got) => {
                    self.grabbing = false;
                    let Some((name, area)) = self.last.clone() else { continue };
                    match got {
                        Ok(got) => match got.shots.iter().find(|s| s.screen.name == name) {
                            Some(shot) => self.recognise(shot.frame.crop(area)),
                            None => self.notify(&format!("{name}, where the area was, is not there."), 3500),
                        },
                        Err(e) => self.notify(&format!("Could not grab the screen: {e}"), 4000),
                    }
                }
                Cmd::Recognised(result) => self.finished(result),
            }
        }
    }

    /// Whether the last grab is still being read; it says so.
    fn still_reading(&self) -> bool {
        if self.busy {
            self.say_reading("Still reading the last one…");
        }
        self.busy
    }

    fn say_reading(&self, text: &str) {
        let (title, text) = (TITLE.to_owned(), text.to_owned());
        self.services.send(Request::Working { key: CARD, title, text, ms: CARD_MS });
    }

    /// Recognises the cut-out part of a screen on a worker thread.
    fn recognise(&mut self, cut: Frame) {
        self.busy = true;
        self.say_reading("Reading the text…");
        let (upscale, invert, inbox) = (self.upscale, self.invert_dark, self.inbox.clone());
        let reading = self.reading.clone();
        let recogniser = self.recogniser.clone();
        let spawned = std::thread::Builder::new().name("ocr".into()).spawn(move || {
            let prepared = ocr::prepare(&cut, upscale, invert);
            inbox.push(Cmd::Recognised(recogniser(&prepared, &reading)));
        });
        if let Err(e) = spawned {
            self.busy = false;
            self.services.send(Request::WorkDone(CARD));
            self.notify(&format!("Could not start text recognition: {e}"), 4000);
        }
    }

    fn finished(&mut self, result: Result<String, String>) {
        self.busy = false;
        self.services.send(Request::WorkDone(CARD));
        let text = match result {
            Ok(text) => text,
            Err(e) => {
                self.services.send(Request::Toast { title: TITLE.into(), text: e, ms: 6000 });
                return;
            }
        };
        if text.trim().is_empty() {
            self.notify("No text found in that area.", 2500);
            return;
        }
        if self.review {
            self.open_review = Some(review_panel(text.trim()));
            return;
        }
        crate::tools::clip::copy(text.clone());
        self.notify(&ocr::copied_message(&text), 3000);
    }

    fn draw_screens(&mut self, ctx: &Context) {
        let Some(Selecting { screens, drags }) = self.selecting.as_mut() else { return };
        let mut cancelled = false;
        let mut cut = None;
        screens.show(ctx, |ui, cx, _response| {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let tokens = Tokens::of(ui.ctx());
            let drag = &mut drags[cx.index];
            let (hover, latest, press, secondary, released) = ui.input(|i| {
                (
                    i.pointer.hover_pos().filter(|p| cx.area.contains(*p)),
                    i.pointer.latest_pos(),
                    i.pointer.primary_pressed(),
                    i.pointer.secondary_pressed(),
                    i.pointer.primary_released(),
                )
            });
            if let Some(p) = hover {
                if secondary {
                    cancelled = true;
                } else if press {
                    (drag.a, drag.b) = (Some(cx.local(p)), Some(cx.local(p)));
                }
            }
            if drag.a.is_some()
                && !press
                && let Some(p) = latest
            {
                // also from beyond the edge, where a quick drag ends up
                drag.b = Some(cx.local_within(p));
            }
            if released && let Some(sel) = drag.selection() {
                *drag = Drag::default();
                if sel.w >= ocr::MIN_SIDE && sel.h >= ocr::MIN_SIDE {
                    let k = cx.ratio();
                    let real = |v: i32| (f64::from(v) * k).round() as i32;
                    let area = IRect::new(real(sel.x), real(sel.y), real(sel.w), real(sel.h));
                    cut = Some((cx.shot.screen.name.clone(), area, cx.shot.frame.crop(area)));
                }
            }
            if cx.has_keys && ui.input(|i| i.key_pressed(Key::Escape)) {
                cancelled = true;
            }

            let painter = ui.painter();
            painter.rect_filled(cx.area, 0.0, Color32::from_black_alpha(110));
            match drag.selection() {
                Some(sel) => {
                    let r = cx.rect(sel);
                    // the selected part shows undimmed
                    let uv = Rect::from_min_max(
                        pos2(
                            (r.min.x - cx.area.min.x) / cx.area.width(),
                            (r.min.y - cx.area.min.y) / cx.area.height(),
                        ),
                        pos2(
                            (r.max.x - cx.area.min.x) / cx.area.width(),
                            (r.max.y - cx.area.min.y) / cx.area.height(),
                        ),
                    );
                    painter.image(cx.texture, r, uv, Color32::WHITE);
                    painter.rect_stroke(r, 0.0, Stroke::new(2.0, tokens.p.primary), StrokeKind::Inside);
                }
                None if cx.hints => {
                    let keys = [("Drag", "a box around the text"), ("Esc", "closes")];
                    hint_bar::show(ui, cx.area, cx.area.min.y + hint_bar::TOP, &keys);
                }
                None => {}
            }
        });
        if let Some((screen, area, cut)) = cut {
            self.selecting = None;
            self.last = Some((screen, area));
            self.recognise(cut);
        } else if cancelled {
            self.selecting = None;
        }
    }

    fn draw_review(&mut self, ctx: &Context) {
        let Some(review) = self.open_review.as_mut() else { return };
        if !review.panel.is_open() {
            self.open_review = None;
            return;
        }
        let mut copy = false;
        let mut close = false;
        let (text, focused) = (&mut review.text, &mut review.focused);
        let response = review.panel.show(ctx, |ui| {
            let rect = ui.max_rect();
            let row = Rect::from_min_max(
                pos2(rect.min.x + 12.0, rect.max.y - 44.0),
                pos2(rect.max.x - 12.0, rect.max.y - 12.0),
            );
            let field =
                Rect::from_min_max(rect.min + vec2(10.0, 8.0), pos2(rect.max.x - 10.0, row.min.y - 6.0));
            let rows = ((field.height() - 16.0) / 20.0).floor().max(2.0) as usize;
            let mut box_ = ui.new_child(UiBuilder::new().max_rect(field));
            let edit = box_.add(TextArea::new(text).rows(rows).name("Recognised text"));
            if !*focused {
                edit.request_focus();
                *focused = true;
            }
            let ctrl_enter = ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
            if ctrl_enter {
                copy = true;
            }
            let mut buttons = ui.new_child(
                UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            buttons.add(Text::new("Ctrl+Enter copies · Esc closes").px(11.0).tone(Tone::Muted));
            buttons.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(Button::primary("Copy")).clicked() {
                    copy = true;
                }
                if ui.add(Button::ghost("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if copy {
            let text = review.text.clone();
            if !text.trim().is_empty() {
                crate::tools::clip::copy(text);
                self.notify("Copied.", 1500);
            }
            close = true;
        }
        if (close || response.escape || response.closed)
            && let Some(r) = self.open_review.as_mut()
        {
            r.panel.close();
        }
    }
}

fn review_panel(text: &str) -> Review {
    let (w, h) = ocr::review_size(text);
    let screen = cursor_screen_rect().unwrap_or(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0)));
    let at = centred_on(vec2(w, h), screen);
    let mut panel = FloatingPanel::new("textgrab", TITLE, Geometry { x: at.x, y: at.y, w, h })
        .min_size(vec2(320.0, 180.0))
        .drag_needs_edit_mode(false);
    panel.opacity = 0.96;
    panel.set_title(TITLE, "check the text");
    panel.open();
    Review { panel, text: text.to_owned(), focused: false }
}

impl Module for TextGrabModule {
    fn key(&self) -> &'static str {
        "textgrab"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.reading = Reading {
            keep_lines: cx.settings.get_bool("textgrab.keep_lines", true),
            languages: cx.settings.get_str("textgrab.languages").unwrap_or_default().to_owned(),
        };
        self.invert_dark = cx.settings.get_bool("textgrab.invert_dark", true);
        self.upscale = cx.settings.get_bool("textgrab.upscale", true);
        self.review = cx.settings.get_bool("textgrab.review", false);
        self.running = true;
        Ok(())
    }

    /// An open review box keeps its text.
    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.start(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.selecting = None;
        self.open_review = None;
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("grab", "Grab text from the screen (OCR)", || Cmd::Grab(Instant::now())),
            self.inbox.action("again", "Grab text from the same area again", || Cmd::Again),
        ]
    }
}

impl UiModule for TextGrabModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "grab", label: "grab text" },
            Bind { setting: "last_hotkey", id: "again", label: "grab the same area again" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "grab" {
            self.inbox.push(Cmd::Grab(Instant::now()));
        } else if id == "again" {
            self.inbox.push(Cmd::Again);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        let ctx = cx.ctx.clone();
        self.clears_screen = cx.settings.get_bool("ui.tools_hide_overlay", true);
        hint_bar::read(&ctx, cx.settings);
        self.take_commands(&ctx);
        if let Some(picture) = crate::tools::handed(&ctx, "textgrab")
            && !self.still_reading()
        {
            self.recognise(std::sync::Arc::unwrap_or_clone(picture));
        }
        if self.selecting.as_ref().is_some_and(|s| s.screens.superseded(&ctx)) {
            self.selecting = None;
        }
        if self.selecting.is_some() {
            self.draw_screens(&ctx);
        }
        if self.open_review.is_some() {
            self.draw_review(&ctx);
        }
    }
}
