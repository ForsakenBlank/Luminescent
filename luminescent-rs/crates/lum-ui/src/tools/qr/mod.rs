//! QR Code: the text or link on the clipboard as a QR code you can scan with a phone. The text box under the
//! code can be changed and the code follows; Copy image puts it on the clipboard as a picture, Save as writes a
//! PNG or an SVG. It also makes the code a phone joins a Wi-Fi network from (the password stays in the panel and is
//! never saved), and reads the codes that are on the screen. The code itself comes from `lum_core::qr`.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Color32, Id, Rect, Role, Sense, UiBuilder, WidgetInfo, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::qr::{self, Inks, Qr, QrError};
use lum_platform::{clipboard, dialogs};
use lum_theme::colour::Rgb;

use crate::dialog::{AskDialog, DialogWindow};
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::tools::edit::cursor_screen_rect;
use crate::tools::{dialog_id, dialog_window, frozen};
use crate::widgets::{Button, Checkbox, EmptyState, IconShape, TextArea, TextInput, segmented};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

const SIZE: (f32, f32) = (380.0, 580.0);
const MIN_SIZE: (f32, f32) = (340.0, 500.0);
/// How long after the last keystroke the code is made again.
const TYPING_PAUSE: Duration = Duration::from_millis(250);
const TITLE: &str = "QR Code";
/// The card while the screens are searched.
const CARD: &str = "qr-scan";

enum Cmd {
    /// The hotkey or the action: shows the panel with what is on the clipboard, or hides it.
    Show,
    /// Reads the codes on the screens.
    Scan,
    Scanned(Result<Vec<String>, String>),
    OpenLink,
    FromClipboard,
    ClipboardText(String),
    CopyImage,
    SaveAs,
    Copied(Result<(), String>),
    Saved(Result<PathBuf, String>),
}

/// The network a phone is to join.
#[derive(Default)]
struct Wifi {
    on: bool,
    name: String,
    password: String,
    hidden: bool,
}

pub struct QrModule {
    inbox: Inbox<Cmd>,
    services: Services,
    /// `ui.tools_hide_overlay`.
    clears_screen: bool,
    /// The screens are being read.
    scanning: bool,
    wifi: Wifi,
    /// `qr.scale`, `qr.dark` and `qr.light`.
    scale: usize,
    inks: Inks,
    running: bool,
    panel: FloatingPanel,
    placed: bool,
    text: String,
    code: Result<Qr, QrError>,
    /// When the text last changed and the code has not been made from it yet.
    typed_at: Option<f64>,
    info: Option<String>,
    dialog: Option<DialogWindow>,
}

impl std::fmt::Debug for QrModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl QrModule {
    pub fn new(services: &Services) -> QrModule {
        let geometry = Geometry { x: 100.0, y: 100.0, w: SIZE.0, h: SIZE.1 };
        let mut panel = FloatingPanel::new("qr", TITLE, geometry)
            .min_size(vec2(MIN_SIZE.0, MIN_SIZE.1))
            .drag_needs_edit_mode(false);
        panel.opacity = 0.97;
        QrModule {
            inbox: Inbox::new(services),
            services: services.clone(),
            clears_screen: true,
            scanning: false,
            wifi: Wifi::default(),
            scale: 10,
            inks: Inks::default(),
            running: false,
            panel,
            placed: false,
            text: String::new(),
            code: Err(QrError::Empty),
            typed_at: None,
            info: None,
            dialog: None,
        }
    }

    fn render(&mut self) {
        self.typed_at = None;
        self.code = Qr::make(&self.said());
        self.info = None;
    }

    /// What the code says: the text, or the network.
    fn said(&self) -> String {
        match &self.wifi {
            Wifi { on: false, .. } => self.text.clone(),
            w if w.name.trim().is_empty() => String::new(),
            w => qr::wifi(&w.name, &w.password, w.hidden),
        }
    }

    /// What the line under the code says.
    fn line(&self) -> String {
        if let Some(info) = &self.info {
            return info.clone();
        }
        match &self.code {
            Ok(_) if self.wifi.on => "Point a phone camera at it to join the network.".to_owned(),
            Err(QrError::Empty) if self.wifi.on => "Type the network's name.".to_owned(),
            Ok(_) => qr::describe(&self.text),
            Err(e) => e.to_string(),
        }
    }

    fn show_panel(&mut self) {
        if self.panel.is_open() {
            self.close_panel();
            return;
        }
        self.open_panel();
        self.inbox.push(Cmd::FromClipboard);
    }

    /// The panel with this text in it, whatever is on the clipboard.
    pub fn open_with(&mut self, text: &str) {
        self.open_panel();
        text.clone_into(&mut self.text);
        self.render();
    }

    fn close_panel(&mut self) {
        self.panel.close();
        self.wifi = Wifi::default();
    }

    fn open_panel(&mut self) {
        if !self.placed {
            let screen =
                cursor_screen_rect().unwrap_or(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0)));
            let at = centred_on(vec2(SIZE.0, SIZE.1), screen);
            self.panel.geometry = Geometry { x: at.x, y: at.y, w: SIZE.0, h: SIZE.1 };
            self.placed = true;
        }
        self.panel.open();
    }

    fn scan(&mut self, ctx: &egui::Context) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let inbox = self.inbox.clone();
        let clear = self.clears_screen.then_some(&self.services);
        // on the grab's own thread: reading takes a moment on a big screen
        frozen::grab(ctx, clear, move |got| {
            let found = got.map(|got| {
                let shots = got.shots.iter();
                let read = |s: &frozen::Shot| {
                    qr::read(s.frame.width as usize, s.frame.height as usize, &s.frame.rgba)
                };
                shots.flat_map(read).collect::<Vec<String>>()
            });
            inbox.push(Cmd::Scanned(found));
        });
        let (title, text) = (TITLE.to_owned(), "Looking for codes…".to_owned());
        self.services.send(Request::Working { key: CARD, title, text, ms: 10_000 });
    }

    fn scanned(&mut self, got: Result<Vec<String>, String>) {
        self.scanning = false;
        self.services.send(Request::WorkDone(CARD));
        let say = |text: String| Request::Notify { title: TITLE.into(), text, ms: 4000 };
        let texts = match got {
            Ok(texts) if texts.is_empty() => {
                self.services.send(say("There is no QR code on the screen that can be read.".into()));
                return;
            }
            Ok(texts) => texts,
            Err(e) => {
                self.services.send(say(format!("Could not grab the screen: {e}")));
                return;
            }
        };
        self.wifi = Wifi::default();
        self.text = texts.join("\n");
        crate::tools::clip::copy(self.text.clone());
        self.open_panel();
        self.render();
        self.info = Some(match texts.len() {
            1 => "Read from the screen and copied.".to_owned(),
            n => format!("{n} codes read from the screen and copied, one on each line."),
        });
    }

    fn on_thread(&self, name: &str, work: impl FnOnce() + Send + 'static) {
        if let Err(e) = std::thread::Builder::new().name(name.to_owned()).spawn(work) {
            tracing::warn!("could not start the {name} thread: {e}");
        }
    }

    fn take_commands(&mut self, ctx: &egui::Context) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Show => self.show_panel(),
                Cmd::Scan => self.scan(ctx),
                Cmd::Scanned(got) => self.scanned(got),
                Cmd::OpenLink => {
                    let link = self.text.trim().to_owned();
                    if qr::is_link(&link)
                        && let Err(e) = lum_platform::runner::open_path(&link)
                    {
                        self.info = Some(format!("Could not open it: {e}"));
                    }
                }
                Cmd::FromClipboard => {
                    let inbox = self.inbox.clone();
                    self.on_thread("qr-clipboard", move || {
                        let text = clipboard::text().unwrap_or_default().trim().to_owned();
                        inbox.push(Cmd::ClipboardText(text));
                    });
                }
                Cmd::ClipboardText(text) => {
                    self.text = text;
                    self.render();
                }
                Cmd::CopyImage => self.copy_image(),
                Cmd::SaveAs => self.save_as(),
                Cmd::Copied(Ok(())) => self.info = Some("QR code copied as a picture.".into()),
                Cmd::Copied(Err(e)) => self.info = Some(format!("Could not copy the picture: {e}")),
                Cmd::Saved(Ok(path)) => self.info = Some(format!("Saved {}", path.display())),
                Cmd::Saved(Err(e)) => {
                    let dialog = AskDialog::error(dialog_id("qr-save"), "Save QR code", &e);
                    self.dialog = Some(dialog_window(dialog));
                }
            }
        }
    }

    fn copy_image(&mut self) {
        let Ok(code) = &self.code else { return };
        let (code, inbox) = (code.clone(), self.inbox.clone());
        let (scale, inks) = (self.scale, self.inks);
        self.on_thread("qr-copy", move || {
            let (side, rgba) = code.rgba(scale, inks);
            let picture = clipboard::Picture { width: side, height: side, rgba };
            inbox.push(Cmd::Copied(clipboard::set_picture(&picture)));
        });
    }

    fn save_as(&mut self) {
        let Ok(code) = &self.code else { return };
        let (code, inbox) = (code.clone(), self.inbox.clone());
        let (scale, inks) = (self.scale, self.inks);
        let pictures = lum_core::paths::user_home().join("Pictures");
        let folder = if pictures.is_dir() { pictures } else { lum_core::paths::user_home() };
        let request = dialogs::Request::new("Save the QR code")
            .folder(Some(folder))
            .file_name("qr-code.png")
            .filter("PNG image", &["png"])
            .filter("SVG", &["svg"]);
        dialogs::save_file(request, move |path| {
            let Some(path) = path else { return };
            inbox.push(Cmd::Saved(write_code(&code, path, scale, inks)));
        });
    }

    fn draw_panel(&mut self, cx: &mut UiCx<'_>) {
        let line = self.line();
        let now = cx.ctx.input(|i| i.time);
        let mut edited = false;
        let mut wanted = None;
        let link = !self.wifi.on && qr::is_link(&self.text);
        let (text, code, wifi, inks) = (&mut self.text, &self.code, &mut self.wifi, self.inks);
        let response = self.panel.show(cx.ctx, |ui| {
            let rect = ui.max_rect();
            let inner = Rect::from_min_max(rect.min + vec2(16.0, 14.0), rect.max - vec2(16.0, 16.0));
            let row = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 32.0), inner.max);
            let box_ = Rect::from_min_max(
                pos2(inner.min.x, row.min.y - 10.0 - 70.0),
                pos2(inner.max.x, row.min.y - 10.0),
            );
            let kind = Rect::from_min_max(
                pos2(inner.min.x, box_.min.y - 8.0 - 32.0),
                pos2(inner.max.x, box_.min.y - 8.0),
            );
            let info = Rect::from_min_max(
                pos2(inner.min.x, kind.min.y - 8.0 - 30.0),
                pos2(inner.max.x, kind.min.y - 8.0),
            );
            let area = Rect::from_min_max(inner.min, pos2(inner.max.x, info.min.y - 10.0));
            paint_code(ui, area, code.as_ref().ok(), inks);

            let mut at = ui.new_child(UiBuilder::new().max_rect(info));
            at.add(Text::new(line.clone()).px(11.0).tone(Tone::Help).wrap());

            let row_layout = egui::Layout::left_to_right(egui::Align::Center);
            let mut kinds = ui.new_child(UiBuilder::new().max_rect(kind).layout(row_layout));
            if let Some(n) = segmented(&mut kinds, &["Text or link", "Wi-Fi"], usize::from(wifi.on)) {
                (wifi.on, edited) = (n == 1, true);
            }
            if link {
                kinds.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::ghost("Open link")).clicked() {
                        wanted = Some(Cmd::OpenLink);
                    }
                });
            }

            let mut field = ui.new_child(UiBuilder::new().max_rect(box_));
            if wifi.on {
                edited |= wifi_fields(&mut field, wifi);
            } else {
                let edit = field.add(
                    TextArea::new(text)
                        .hint("Text or a link to turn into a QR code")
                        .rows(3)
                        // its own: the empty picture above has more in it than a code, which would shift a counted one
                        .id(Id::unique("lum-qr-text")),
                );
                edited |= edit.changed();
            }

            let mut buttons = ui.new_child(
                UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            buttons.spacing_mut().item_spacing.x = 8.0;
            if !wifi.on && buttons.add(Button::ghost("From clipboard")).clicked() {
                wanted = Some(Cmd::FromClipboard);
            }
            buttons.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let there = code.is_ok();
                if ui.add_enabled(there, Button::new("Save as…")).clicked() {
                    wanted = Some(Cmd::SaveAs);
                }
                if ui.add_enabled(there, Button::primary("Copy image")).clicked() {
                    wanted = Some(Cmd::CopyImage);
                }
            });
        });
        if edited {
            self.typed_at = Some(now);
            self.info = None;
        }
        if let Some(cmd) = wanted {
            self.inbox.push(cmd);
        }
        if let Some(at) = self.typed_at {
            let waited = Duration::from_secs_f64((now - at).max(0.0));
            if waited >= TYPING_PAUSE {
                self.render();
            } else {
                cx.ctx.request_repaint_after(TYPING_PAUSE - waited);
            }
        }
        if response.closed || response.escape {
            self.close_panel();
        }
    }
}

/// The network's name, its password and whether it hides itself. Says when something changed.
fn wifi_fields(ui: &mut egui::Ui, wifi: &mut Wifi) -> bool {
    ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
    let wide = ui.available_width();
    let mut changed = false;
    let name = TextInput::new(&mut wifi.name).hint("Network name").name("Network name").width(wide);
    changed |= ui.add(name.id(Id::unique("lum-qr-wifi-name"))).changed();
    ui.horizontal(|ui| {
        let password = TextInput::new(&mut wifi.password).hint("Password").name("Password").password();
        changed |= ui.add(password.width(wide - 96.0).id(Id::unique("lum-qr-wifi-password"))).changed();
        changed |= ui.add(Checkbox::new(&mut wifi.hidden, "Hidden")).changed();
    });
    changed
}

/// The code on a light card, as big as the room allows, drawn module by module.
fn paint_code(ui: &mut egui::Ui, area: Rect, code: Option<&Qr>, inks: Inks) {
    let tokens = Tokens::of(ui.ctx());
    let Some(code) = code else {
        let mut outline = crate::paint::rounded_outline(area.shrink(0.5), 8.0);
        outline.extend(outline.first().copied());
        let line = tokens.p.line();
        ui.painter().add(egui::Shape::dashed_line(&outline, line, 5.0, 4.0));
        let mut room = ui.new_child(UiBuilder::new().max_rect(area));
        EmptyState::new(IconShape::Qr, "No code yet").show(&mut room);
        return;
    };
    let response = ui.interact(area, Id::unique("lum-qr-code"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "QR code"));
    let ink = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let (dark, light) = (ink(inks.dark), ink(inks.light));
    ui.painter().rect_filled(area, tokens.p.chip(8.0), light);
    let side = (area.width().min(area.height()) - 16.0).max(40.0);
    let modules = (code.width() + 2 * qr::BORDER) as f32;
    let each = side / modules;
    let origin = area.center() - vec2(side, side) / 2.0;
    let edge = |v: f32| (v * each).round();
    for y in 0..code.width() {
        let mut x = 0;
        while x < code.width() {
            if !code.is_dark(x as isize, y as isize) {
                x += 1;
                continue;
            }
            let start = x;
            while x < code.width() && code.is_dark(x as isize, y as isize) {
                x += 1;
            }
            let (left, right) = (edge((start + qr::BORDER) as f32), edge((x + qr::BORDER) as f32));
            let (top, bottom) = (edge((y + qr::BORDER) as f32), edge((y + qr::BORDER + 1) as f32));
            let run = Rect::from_min_max(origin + vec2(left, top), origin + vec2(right, bottom));
            ui.painter().rect_filled(run, 0.0, dark);
        }
    }
}

/// Writes the code to `path`: an SVG when the name ends in `.svg`, otherwise a PNG (`.png` is added when the
/// name has no extension of that kind).
fn write_code(code: &Qr, mut path: PathBuf, scale: usize, inks: Inks) -> Result<PathBuf, String> {
    let is_svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if is_svg {
        std::fs::write(&path, code.svg(scale, inks)).map_err(|e| e.to_string())?;
        return Ok(path);
    }
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        let mut name = path.clone().into_os_string();
        name.push(".png");
        path = PathBuf::from(name);
    }
    let (side, rgba) = code.rgba(scale, inks);
    let image =
        image::RgbaImage::from_raw(side as u32, side as u32, rgba).ok_or("could not write the file")?;
    image.save_with_format(&path, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(path)
}

impl Module for QrModule {
    fn key(&self) -> &'static str {
        "qr"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        let colour = |key: &str, default: [u8; 3]| {
            cx.settings.get_str(key).and_then(Rgb::parse).map_or(default, |c| [c.r, c.g, c.b])
        };
        self.inks = Inks::readable(colour("qr.dark", [0; 3]), colour("qr.light", [255; 3]));
        self.scale = cx.settings.get_i64("qr.scale").unwrap_or(10).clamp(2, 40) as usize;
        self.running = true;
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.close_panel();
        self.dialog = None;
        self.running = false;
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("clipboard", "QR code of the clipboard", || Cmd::Show),
            self.inbox.action("scan", "Read a QR code on the screen", || Cmd::Scan),
        ]
    }
}

impl UiModule for QrModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "clipboard", label: "QR code of the clipboard" },
            Bind { setting: "scan_hotkey", id: "scan", label: "read a QR code on the screen" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "clipboard" {
            self.inbox.push(Cmd::Show);
        } else if id == "scan" {
            self.inbox.push(Cmd::Scan);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        if !self.running {
            return;
        }
        self.clears_screen = cx.settings.get_bool("ui.tools_hide_overlay", true);
        self.take_commands(cx.ctx);
        if let Some(picture) = crate::tools::handed(cx.ctx, "qr") {
            let inbox = self.inbox.clone();
            self.on_thread("qr-read", move || {
                let found = qr::read(picture.width as usize, picture.height as usize, &picture.rgba);
                inbox.push(Cmd::Scanned(Ok(found)));
            });
        }
        if let Some(dialog) = self.dialog.as_mut()
            && dialog.show(cx.ctx) != crate::dialog::Outcome::Open
        {
            self.dialog = None;
        }
        if self.panel.is_open() {
            self.draw_panel(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_without_an_extension_gets_png_and_svg_is_kept() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let code = Qr::make("hi").expect("a code");
        let png = write_code(&code, dir.path().join("code"), 10, Inks::default()).expect("written");
        assert_eq!(png.file_name().and_then(|n| n.to_str()), Some("code.png"));
        assert!(image::open(&png).is_ok());
        let svg = write_code(&code, dir.path().join("code.SVG"), 10, Inks::default()).expect("written");
        assert!(std::fs::read_to_string(svg).expect("read").starts_with("<?xml"));
        let jpg_name = write_code(&code, dir.path().join("code.jpg"), 10, Inks::default()).expect("written");
        assert_eq!(jpg_name.file_name().and_then(|n| n.to_str()), Some("code.jpg.png"));
    }
}
