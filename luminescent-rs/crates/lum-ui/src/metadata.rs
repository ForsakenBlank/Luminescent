//! Metadata Stripper (Python's `modules/metadata.py`): shows the metadata of a picture or video and makes a
//! clean copy, to the clipboard or the save folder. A whole folder can be cleaned at once, into copies in the
//! save folder or in place after a confirm. The reading and stripping are lum-metadata's, on a short-lived
//! thread per job (as Python's worker), so the panel never waits on a big file or on ffmpeg.

use std::path::{Path, PathBuf};

use egui::{Align, Align2, Color32, CursorIcon, Layout, Rect, ScrollArea, Sense, TextureHandle, Ui, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_metadata::Table;

use crate::dialog::{AskDialog, Outcome};
use crate::fonts::Weight;
use crate::panel::{FloatingPanel, Geometry};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::Button;
use crate::{Bind, Inbox, Services, UiCx, UiModule};

pub const DROP_HINT: &str = "Drop an image, video or a whole folder here, or click to browse";
pub const PLACEHOLDER: &str = "Metadata will appear here after loading a file…";
pub const FOLDER_BUTTON: &str = "📁 Strip a whole folder…";
pub const COPY_BUTTON: &str = "✨ Strip & copy to clipboard";
pub const SAVE_BUTTON: &str = "💾 Strip & save file";
pub const AGAIN_BUTTON: &str = "← Load another file";
pub const COPY_TEXT_BUTTON: &str = "📋 Copy as text";
const PREVIEW_HEIGHT: f32 = 130.0;

#[derive(Debug)]
enum Cmd {
    Toggle,
    /// A file or folder picked or dropped.
    Load(PathBuf),
    /// A folder picked with "Strip a whole folder…".
    Folder(PathBuf),
    Loaded(Box<Loaded>),
    Counted(PathBuf, usize),
    Finished {
        text: String,
        error: bool,
    },
}

#[derive(Debug)]
struct Loaded {
    path: PathBuf,
    label: String,
    table: Table,
    preview: Option<egui::ColorImage>,
}

/// The folder questions: how to strip, then (for in place) are you sure.
enum Ask {
    How(AskDialog, PathBuf, usize),
    Replace(AskDialog, PathBuf, usize),
}

/// What the panel's buttons asked for this frame.
enum Act {
    Browse,
    PickFolder,
    Again,
    CopyText,
    StripCopy,
    StripSave,
}

pub struct MetadataModule {
    services: Services,
    inbox: Inbox<Cmd>,
    live: bool,
    panel: Option<FloatingPanel>,
    file: Option<PathBuf>,
    label: String,
    table: Table,
    text: String,
    preview: Option<TextureHandle>,
    status: String,
    error: bool,
    busy: bool,
    ask: Option<Ask>,
    save_dir: PathBuf,
    jpeg_quality: u8,
}

impl std::fmt::Debug for MetadataModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetadataModule").field("file", &self.file).finish_non_exhaustive()
    }
}

/// `n image(s) and video(s)` with Python's plural rule for each word.
fn plural(n: usize, word: &str) -> String {
    if n == 1 { word.to_owned() } else { format!("{word}s") }
}

/// The size as the panel shows it: "12.3 KB".
fn size_text(bytes: u64) -> String {
    let mut size = bytes as f64;
    let mut unit = "B";
    for u in ["B", "KB", "MB", "GB"] {
        unit = u;
        if size < 1024.0 {
            break;
        }
        size /= 1024.0;
    }
    format!("{size:.1} {unit}")
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The picture scaled to fit `width` by the preview's height, as the panel shows it.
fn preview_of(path: &Path, width: u32) -> Option<egui::ColorImage> {
    let picture = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = picture.resize(width.max(1), PREVIEW_HEIGHT as u32, image::imageops::FilterType::Triangle);
    let rgba = small.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

impl MetadataModule {
    /// With `live` off (`--smoke`, tests) clean copies go to a stand-in folder in the data folder.
    pub fn new(services: &Services, live: bool) -> MetadataModule {
        MetadataModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            live,
            panel: None,
            file: None,
            label: "No file loaded".into(),
            table: Table::new(),
            text: String::new(),
            preview: None,
            status: String::new(),
            error: false,
            busy: false,
            ask: None,
            save_dir: PathBuf::new(),
            jpeg_quality: 95,
        }
    }

    pub fn is_open(&self) -> bool {
        self.panel.as_ref().is_some_and(FloatingPanel::is_open)
    }

    /// The file shown, if any.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn status(&self) -> (&str, bool) {
        (&self.status, self.error)
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }

    fn toggle(&mut self, ctx: &egui::Context) {
        if let Some(panel) = &mut self.panel {
            panel.toggle();
            return;
        }
        let screens = crate::window::screens();
        let screen = crate::window::cursor_screen(&screens)
            .and_then(|i| screens.get(i).cloned())
            .unwrap_or_else(|| crate::window::fallback_screen(ctx));
        let at = crate::panel::centred_on(vec2(640.0, 680.0), screen.work);
        let mut panel = FloatingPanel::new(
            "metadata",
            "Metadata Stripper",
            Geometry { x: at.x, y: at.y, w: 640.0, h: 680.0 },
        )
        .min_size(vec2(520.0, 560.0))
        .drag_needs_edit_mode(false);
        panel.opacity = 0.96;
        panel.open();
        self.panel = Some(panel);
    }

    /// Runs `job` on a thread of its own; what it gives back arrives in the inbox.
    fn spawn(&self, name: &str, job: impl FnOnce() -> Cmd + Send + 'static) {
        let inbox = self.inbox.clone();
        let started = std::thread::Builder::new().name(name.into()).spawn(move || inbox.push(job()));
        if let Err(e) = started {
            tracing::warn!("could not start the {name} thread: {e}");
        }
    }

    fn reset(&mut self) {
        self.file = None;
        self.label = "No file loaded".into();
        self.table.clear();
        self.text.clear();
        self.preview = None;
        self.set_status("", false);
    }

    fn load(&mut self, path: PathBuf, width: f32) {
        if path.is_dir() {
            self.count_folder(path);
            return;
        }
        if !lum_metadata::is_media(&path) {
            let ext = lum_metadata::extension(&path);
            let shown = if ext.is_empty() { "(none)".to_owned() } else { ext };
            self.set_status(format!("Unsupported file type: {shown}"), true);
            return;
        }
        self.reset();
        self.file = Some(path.clone());
        self.label = name_of(&path);
        self.set_status("Reading metadata…", false);
        let width = (width - 40.0).max(1.0) as u32;
        self.spawn("metadata-read", move || {
            let video = lum_metadata::is_video(&path);
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let icon = if video { "🎬" } else { "🖼" };
            let label = format!("{icon}  {}  ({})", name_of(&path), size_text(size));
            let table = lum_metadata::table(&path);
            let preview = if video { None } else { preview_of(&path, width) };
            Cmd::Loaded(Box::new(Loaded { path, label, table, preview }))
        });
    }

    fn loaded(&mut self, ctx: &egui::Context, loaded: Loaded) {
        if self.file.as_deref() != Some(loaded.path.as_path()) {
            return;
        }
        self.label = loaded.label;
        self.text = if loaded.table.is_empty() {
            "No metadata found.".into()
        } else {
            lum_metadata::as_text(&loaded.table)
        };
        self.preview = loaded
            .preview
            .map(|image| ctx.load_texture("metadata-preview", image, egui::TextureOptions::LINEAR));
        match loaded.table.get("_error") {
            Some(e) => self.set_status(e.clone(), true),
            None => {
                let n = lum_metadata::field_count(&loaded.table);
                self.set_status(format!("{n} metadata fields found."), false);
            }
        }
        self.table = loaded.table;
    }

    fn count_folder(&mut self, folder: PathBuf) {
        self.spawn("metadata-count", move || {
            let n = lum_metadata::media_in(&folder).len();
            Cmd::Counted(folder, n)
        });
    }

    fn counted(&mut self, folder: PathBuf, n: usize) {
        if n == 0 {
            self.set_status(format!("No images or videos in {}.", name_of(&folder)), true);
            return;
        }
        let out = self.save_dir.join(name_of(&folder));
        let text = format!(
            "{n} {} and {} in “{}” (sub-folders too).\n\nSave clean copies to {}, or replace the originals?",
            plural(n, "image"),
            plural(n, "video"),
            name_of(&folder),
            out.display()
        );
        let dialog = AskDialog::choose(
            egui::Id::unique("metadata-how"),
            "Strip a folder",
            &text,
            &["Save clean copies", "Replace the originals"],
            "Cancel",
        );
        self.ask = Some(Ask::How(dialog, folder, n));
    }

    /// Strips the folder into the save folder (`copies`) or in place.
    fn strip_folder(&mut self, folder: PathBuf, n: usize, copies: bool) {
        self.busy = true;
        self.set_status(format!("Stripping {n} files…"), false);
        let target = copies.then(|| self.save_dir.clone());
        let quality = self.jpeg_quality;
        self.spawn("metadata-strip", move || {
            if let Some(target) = &target
                && let Err(e) = std::fs::create_dir_all(target)
            {
                return Cmd::Finished { text: format!("Error: {e}"), error: true };
            }
            let (done, errors) =
                lum_metadata::strip_folder(&folder, target.as_deref(), quality, &mut |_, _| {});
            let place = match &target {
                None => "in place".to_owned(),
                Some(t) => format!("into {}", t.join(name_of(&folder)).display()),
            };
            let mut text = format!("Cleaned {done} {} {place}.", plural(done, "file"));
            if !errors.is_empty() {
                let first: Vec<&str> = errors.iter().take(3).map(String::as_str).collect();
                text.push_str(&format!(" {} failed: {}", errors.len(), first.join("; ")));
            }
            Cmd::Finished { text, error: !errors.is_empty() }
        });
    }

    fn strip_file(&mut self, to_clipboard: bool) {
        let Some(src) = self.file.clone() else { return };
        self.busy = true;
        let quality = self.jpeg_quality;
        let save_dir = self.save_dir.clone();
        let label = if to_clipboard { "Stripping metadata…" } else { "Stripping and saving…" };
        self.set_status(label, false);
        self.spawn("metadata-strip", move || {
            let result = if to_clipboard {
                let dir = std::env::temp_dir().join("UsefulScripts-meta");
                let dst = dir.join(name_of(&src));
                std::fs::create_dir_all(&dir)
                    .map_err(lum_metadata::Error::from)
                    .and_then(|()| lum_metadata::strip_one(&src, &dst, quality))
                    .map_err(|e| e.to_string())
                    .and_then(|()| lum_platform::clipboard::set_files(&[&dst]))
                    .map(|()| "Clean file copied to clipboard: paste it anywhere.".to_owned())
            } else {
                std::fs::create_dir_all(&save_dir)
                    .map_err(lum_metadata::Error::from)
                    .and_then(|()| {
                        let dst = lum_metadata::free_path(&save_dir.join(name_of(&src)));
                        lum_metadata::strip_one(&src, &dst, quality).map(|()| dst)
                    })
                    .map(|dst| format!("Saved clean file to: {}", dst.display()))
                    .map_err(|e| e.to_string())
            };
            match result {
                Ok(text) => Cmd::Finished { text, error: false },
                Err(e) => Cmd::Finished { text: format!("Error: {e}"), error: true },
            }
        });
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Browse => {
                let inbox = self.inbox.clone();
                let mut extensions: Vec<&str> =
                    lum_metadata::IMAGES.iter().chain(&lum_metadata::VIDEOS).map(|e| &e[1..]).collect();
                extensions.sort_unstable();
                let request = lum_platform::dialogs::Request::new("Select file")
                    .filter("Media files", &extensions)
                    .filter("All files", &["*"]);
                lum_platform::dialogs::open_file(request, move |path| {
                    if let Some(path) = path {
                        inbox.push(Cmd::Load(path));
                    }
                });
            }
            Act::PickFolder => {
                let inbox = self.inbox.clone();
                let request = lum_platform::dialogs::Request::new("Strip every image and video in…")
                    .folder(Some(lum_core::paths::user_home()));
                lum_platform::dialogs::pick_folder(request, move |path| {
                    if let Some(path) = path {
                        inbox.push(Cmd::Folder(path));
                    }
                });
            }
            Act::Again => self.reset(),
            Act::CopyText => {
                let text = lum_metadata::as_text(&self.table);
                self.spawn("metadata-copy", move || {
                    if let Err(e) = lum_platform::clipboard::set_text(&text) {
                        tracing::warn!("could not copy the metadata: {e}");
                    }
                    Cmd::Finished { text: "Metadata copied to clipboard as text.".into(), error: false }
                });
            }
            Act::StripCopy => self.strip_file(true),
            Act::StripSave => self.strip_file(false),
        }
    }

    fn body(&mut self, ui: &mut Ui, tokens: &Tokens, acts: &mut Vec<Act>) {
        let rect = ui.max_rect();
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 12.0), rect.max - vec2(14.0, 14.0));
        let mut ui =
            ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        let loaded = self.file.is_some();

        if !loaded && drop_zone(ui, tokens).clicked() {
            acts.push(Act::Browse);
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                if ui.add_enabled(!self.busy, Button::ghost(FOLDER_BUTTON)).clicked() {
                    acts.push(Act::PickFolder);
                }
            },
        );
        if let Some(preview) = &self.preview {
            let (frame, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), PREVIEW_HEIGHT), Sense::hover());
            ui.painter().rect_filled(frame, tokens.r(), tokens.p.bg_card);
            ui.painter().rect_stroke(
                frame,
                tokens.r(),
                egui::Stroke::new(1.0, tokens.p.border),
                egui::StrokeKind::Inside,
            );
            let size = preview.size_vec2();
            let scale = (frame.width() / size.x).min(frame.height() / size.y).min(1.0);
            let picture = Rect::from_center_size(frame.center(), size * scale);
            ui.painter().image(
                preview.id(),
                picture,
                Rect::from_min_max([0.0, 0.0].into(), [1.0, 1.0].into()),
                Color32::WHITE,
            );
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if loaded {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::new(AGAIN_BUTTON)).clicked() {
                            acts.push(Act::Again);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Text::new(self.label.as_str()).tone(Tone::Secondary).elide());
                        });
                    });
                } else {
                    ui.add(Text::new(self.label.as_str()).tone(Tone::Secondary));
                }
            },
        );
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(Text::new("Metadata").px(11.0).semibold());
                if loaded {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::new(COPY_TEXT_BUTTON)).clicked() {
                            acts.push(Act::CopyText);
                        }
                    });
                }
            },
        );

        // the table takes what the status line and the buttons leave
        let below = if loaded { 34.0 + 10.0 } else { 0.0 } + 18.0 + 10.0;
        let height = (ui.available_height() - below).max(60.0);
        let (view, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect_filled(view, tokens.r(), tokens.p.bg_frame);
        ui.painter().rect_stroke(
            view,
            tokens.r(),
            egui::Stroke::new(1.0, tokens.p.border),
            egui::StrokeKind::Inside,
        );
        let mut view_ui = ui.new_child(
            egui::UiBuilder::new().max_rect(view.shrink(8.0)).layout(Layout::top_down(Align::Min)),
        );
        ScrollArea::both().id_salt("metadata-view").auto_shrink([false, false]).show(&mut view_ui, |ui| {
            if self.text.is_empty() {
                ui.add(Text::new(PLACEHOLDER).mono().px(11.0).tone(Tone::Muted));
            } else {
                let job = Text::new(self.text.as_str()).mono().px(11.0).job(tokens);
                ui.add(egui::Label::new(job).selectable(true));
            }
        });

        let tone = if self.error { Tone::Danger } else { Tone::Muted };
        ui.add(Text::new(self.status.as_str()).tone(tone).wrap());
        if loaded {
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.busy, Button::primary(COPY_BUTTON)).clicked() {
                    acts.push(Act::StripCopy);
                }
                if ui.add_enabled(!self.busy, Button::new(SAVE_BUTTON)).clicked() {
                    acts.push(Act::StripSave);
                }
            });
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ask.take() else { return };
        self.ask = match ask {
            Ask::How(mut dialog, folder, n) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::How(dialog, folder, n)),
                Outcome::Accepted(choice) if choice.starts_with("Replace") => {
                    let text = format!(
                        "Overwrite {n} files with metadata-free versions? Their EXIF, GPS and other metadata is \
                         gone for good."
                    );
                    let confirm = AskDialog::confirm(
                        egui::Id::unique("metadata-replace"),
                        "Replace the originals",
                        &text,
                        "Replace",
                        "Cancel",
                        true,
                    );
                    Some(Ask::Replace(confirm, folder, n))
                }
                Outcome::Accepted(_) => {
                    self.strip_folder(folder, n, true);
                    None
                }
                Outcome::Cancelled => None,
            },
            Ask::Replace(mut dialog, folder, n) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Replace(dialog, folder, n)),
                Outcome::Accepted(_) => {
                    self.strip_folder(folder, n, false);
                    None
                }
                Outcome::Cancelled => None,
            },
        };
    }

    fn read_settings(&mut self, cx: &ModuleCx<'_>) {
        self.jpeg_quality = cx.settings.get_i64("metadata.jpeg_quality").unwrap_or(95).clamp(50, 100) as u8;
        self.save_dir = if self.live {
            let dir = cx.settings.get_str("metadata.save_dir").unwrap_or_default();
            PathBuf::from(lum_platform::runner::expand(dir))
        } else {
            self.services.data_file("smoke-metadata")
        };
    }
}

/// The dashed box that takes drops and opens the file dialog on a click.
fn drop_zone(ui: &mut Ui, tokens: &Tokens) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
    let r = ui
        .interact(rect, ui.scope_id().with("metadata-drop"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, DROP_HINT));
    let hover = r.hovered() || ui.input(|i| !i.raw.hovered_files.is_empty());
    let p = ui.painter();
    p.rect_filled(rect, tokens.r(), if hover { tokens.p.primary_muted } else { tokens.p.bg_card });
    crate::vault::window::dashed(p, rect, tokens.r(), if hover { tokens.p.primary } else { tokens.p.border });
    p.text(
        rect.center() - vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        "⬆",
        tokens.font(30.0, Weight::Regular, false),
        tokens.p.text_muted,
    );
    p.text(
        rect.center() + vec2(0.0, 26.0),
        Align2::CENTER_CENTER,
        DROP_HINT,
        tokens.font(11.0, Weight::Regular, false),
        tokens.p.text_muted,
    );
    r
}

impl Module for MetadataModule {
    fn key(&self) -> &'static str {
        "metadata"
    }

    fn title(&self) -> &'static str {
        "Metadata Stripper"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.panel = None;
        self.ask = None;
        self.reset();
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("toggle", "Metadata Stripper", || Cmd::Toggle)]
    }
}

impl UiModule for MetadataModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "toggle", label: "metadata stripper" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "toggle" {
            self.inbox.push(Cmd::Toggle);
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "Metadata Stripper".into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        let width = self.panel.as_ref().map_or(640.0, |p| p.geometry.w);
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => self.toggle(cx.ctx),
                Cmd::Load(path) => self.load(path, width),
                Cmd::Folder(path) => self.count_folder(path),
                Cmd::Loaded(loaded) => self.loaded(cx.ctx, *loaded),
                Cmd::Counted(folder, n) => self.counted(folder, n),
                Cmd::Finished { text, error } => {
                    self.busy = false;
                    self.set_status(text, error);
                }
            }
        }
        let Some(mut panel) = self.panel.take() else { return };
        if !panel.is_open() {
            self.panel = Some(panel);
            return;
        }
        let tokens = Tokens::of(cx.ctx);
        let mut acts = Vec::new();
        let mut dropped = None;
        let response = panel.show(cx.ctx, |ui| {
            self.body(ui, &tokens, &mut acts);
            self.dialogs(ui.ctx());
            // a folder is stripped as a whole; only the first of several drops counts, as in Python
            dropped = ui.input(|i| {
                i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| !p.as_os_str().is_empty())
            });
        });
        if response.escape && self.ask.is_none() {
            panel.close();
        }
        self.panel = Some(panel);
        if let Some(path) = dropped
            && self.ask.is_none()
        {
            self.load(path, width);
        }
        for act in acts {
            self.act(act);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_plurals_read_like_python() {
        assert_eq!(size_text(0), "0.0 B");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(plural(1, "image"), "image");
        assert_eq!(plural(2, "video"), "videos");
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(18.0, Weight::Regular, false);
        for glyph in ['📁', '✨', '💾', '←', '📋', '🎬', '🖼', '⬆'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }
}
