//! Metadata Stripper (Python's `modules/metadata.py`): shows the metadata of a picture or video and makes a
//! clean copy, to the clipboard or the save folder. A whole folder can be cleaned at once, into copies in the
//! save folder or in place after a confirm, and several files at once are a list with what became of each. The reading and stripping are lum-metadata's, on a short-lived
//! thread per job (as Python's worker), so the panel never waits on a big file or on ffmpeg.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align, Align2, Color32, CursorIcon, Layout, Rect, ScrollArea, Sense, TextureHandle, Ui, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_metadata::personal::{Row, Sorted};
use lum_metadata::{Options, Table};

use crate::dialog::{AskDialog, Outcome};
use crate::fonts::Weight;
use crate::panel::{FloatingPanel, Geometry};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::Button;
use crate::{Bind, Inbox, Services, UiCx, UiModule};

pub const DROP_HINT: &str = "Drop images, videos or a whole folder here, or click to browse";
pub const PLACEHOLDER: &str = "Metadata will appear here after loading a file…";
pub const FOLDER_BUTTON: &str = "Strip a whole folder…";
pub const COPY_BUTTON: &str = "Strip & copy to clipboard";
pub const SAVE_BUTTON: &str = "Strip & save file";
pub const AGAIN_BUTTON: &str = "← Load another file";
pub const COPY_TEXT_BUTTON: &str = "Copy as text";
pub const OPEN_FOLDER_BUTTON: &str = "Open folder";
/// In the temp folder: the clean files the clipboard points at.
const CLIPBOARD_DIR: &str = "UsefulScripts-meta";
const PREVIEW_HEIGHT: f32 = 130.0;
/// Between the frame of the preview and the picture.
const PREVIEW_INSET: f32 = 8.0;
/// The column with the names of the fields.
const NAMES: f32 = 170.0;
const PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Debug)]
enum Cmd {
    Toggle,
    /// Files or folders picked or dropped.
    Load(Vec<PathBuf>),
    /// The pictures and videos that were in them.
    Listed(Vec<PathBuf>),
    /// One of the list is through: how many fields it had and has, or why not.
    Done(usize, Result<(usize, usize), String>),
    /// A folder picked with "Strip a whole folder…".
    Folder(PathBuf),
    Loaded(Box<Loaded>),
    Counted(PathBuf, usize),
    /// How many files of how many are through.
    Progress(usize, usize),
    /// The metadata was copied as text; anything still running goes on.
    Copied(String),
    Finished {
        text: String,
        error: bool,
        /// The folder the clean copies went to.
        folder: Option<PathBuf>,
    },
}

/// One of several files that are cleaned together.
#[derive(Debug)]
struct Item {
    path: PathBuf,
    result: Option<Result<(usize, usize), String>>,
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
    Cancel,
    StripCopy,
    StripSave,
    OpenFolder,
}

pub struct MetadataModule {
    services: Services,
    inbox: Inbox<Cmd>,
    live: bool,
    panel: Option<FloatingPanel>,
    file: Option<PathBuf>,
    /// More than one file: this list in place of one file's metadata.
    batch: Vec<Item>,
    /// Where the last clean copy went.
    saved: Option<PathBuf>,
    label: String,
    table: Table,
    sorted: Sorted,
    /// The file facts are unfolded, from `metadata.show_technical` for every new file.
    facts_open: bool,
    show_facts: bool,
    preview: Option<TextureHandle>,
    status: String,
    error: bool,
    busy: bool,
    /// How far a folder is, and what stops it.
    progress: Option<(usize, usize)>,
    cancel: Arc<AtomicBool>,
    ask: Option<Ask>,
    save_dir: PathBuf,
    options: Options,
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
pub(crate) fn size_text(bytes: u64) -> String {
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

/// The picture the right way up, scaled to fit `width` by the preview's height, as the panel shows it.
fn preview_of(path: &Path, width: u32) -> Option<egui::ColorImage> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    let height = (PREVIEW_HEIGHT - 2.0 * PREVIEW_INSET) as u32;
    let small = picture.resize(width.max(1), height, image::imageops::FilterType::Triangle);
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
            batch: Vec::new(),
            saved: None,
            label: "No file loaded".into(),
            table: Table::new(),
            sorted: Sorted::default(),
            facts_open: false,
            show_facts: false,
            preview: None,
            status: String::new(),
            error: false,
            busy: false,
            progress: None,
            cancel: Arc::default(),
            ask: None,
            save_dir: PathBuf::new(),
            options: Options::default(),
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
        self.batch.clear();
        self.saved = None;
        self.label = "No file loaded".into();
        self.table.clear();
        self.sorted = Sorted::default();
        self.preview = None;
        self.set_status("", false);
    }

    fn load_all(&mut self, paths: Vec<PathBuf>, width: f32) {
        if self.busy {
            return;
        }
        if let [one] = &paths[..] {
            self.load(one.clone(), width);
            return;
        }
        self.busy = true;
        self.set_status("Counting files…", false);
        self.spawn("metadata-count", move || {
            let one = |p: &PathBuf| if p.is_dir() { lum_metadata::media_in(p) } else { vec![p.clone()] };
            let mut files: Vec<PathBuf> = paths.iter().flat_map(one).collect();
            files.retain(|p| lum_metadata::is_media(p));
            Cmd::Listed(files)
        });
    }

    fn listed(&mut self, files: Vec<PathBuf>, width: f32) {
        self.busy = false;
        match &files[..] {
            [] => self.set_status("None of these is an image or a video.", true),
            [one] => self.load(one.clone(), width),
            _ => {
                self.reset();
                self.label = format!("{} files", files.len());
                self.batch = files.into_iter().map(|path| Item { path, result: None }).collect();
            }
        }
    }

    fn load(&mut self, path: PathBuf, width: f32) {
        if self.busy {
            return;
        }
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
        self.sorted = lum_metadata::personal::sort(&loaded.table);
        self.facts_open = self.show_facts;
        self.preview = loaded
            .preview
            .map(|image| ctx.load_texture("metadata-preview", image, egui::TextureOptions::LINEAR));
        match loaded.table.get("_error") {
            Some(e) => self.set_status(e.clone(), true),
            None => self.set_status(self.sorted.summary(), false),
        }
        self.table = loaded.table;
    }

    fn count_folder(&mut self, folder: PathBuf) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.set_status("Counting files…", false);
        self.spawn("metadata-count", move || {
            let n = lum_metadata::media_in(&folder).len();
            Cmd::Counted(folder, n)
        });
    }

    fn counted(&mut self, folder: PathBuf, n: usize) {
        self.busy = false;
        self.set_status("", false);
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
        self.progress = Some((0, n));
        self.set_status(format!("Stripping {n} {}…", plural(n, "file")), false);
        let target = copies.then(|| self.save_dir.clone());
        let options = self.options;
        self.cancel = Arc::default();
        let (cancel, inbox) = (self.cancel.clone(), self.inbox.clone());
        self.spawn("metadata-strip", move || {
            if let Some(target) = &target
                && let Err(e) = std::fs::create_dir_all(target)
            {
                return Cmd::Finished { text: format!("Error: {e}"), error: true, folder: None };
            }
            let (mut stopped, mut said) = (false, std::time::Instant::now());
            let (done, errors) =
                lum_metadata::strip_folder(&folder, target.as_deref(), &options, &mut |i, n| {
                    // small pictures take a millisecond each
                    if said.elapsed() >= PROGRESS_EVERY {
                        said = std::time::Instant::now();
                        inbox.push(Cmd::Progress(i, n));
                    }
                    stopped = i < n && cancel.load(Ordering::Relaxed);
                    !stopped
                });
            let place = match &target {
                None => "in place".to_owned(),
                Some(t) => format!("into {}", t.join(name_of(&folder)).display()),
            };
            let start = if stopped { "Stopped. " } else { "" };
            let mut text = format!("{start}Cleaned {done} {} {place}.", plural(done, "file"));
            if !errors.is_empty() {
                let first: Vec<&str> = errors.iter().take(3).map(String::as_str).collect();
                text.push_str(&format!(" {} failed: {}", errors.len(), first.join("; ")));
            }
            Cmd::Finished { text, error: !errors.is_empty(), folder: target }
        });
    }

    /// Cleans the list into the save folder, or into a hidden one and onto the clipboard.
    fn strip_batch(&mut self, to_clipboard: bool) {
        let files: Vec<PathBuf> = self.batch.iter().map(|i| i.path.clone()).collect();
        for item in &mut self.batch {
            item.result = None;
        }
        let n = files.len();
        self.busy = true;
        self.progress = Some((0, n));
        self.set_status(format!("Stripping {n} files…"), false);
        let out = if to_clipboard { std::env::temp_dir().join(CLIPBOARD_DIR) } else { self.save_dir.clone() };
        let (options, inbox) = (self.options, self.inbox.clone());
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        self.spawn("metadata-strip", move || {
            if let Err(e) = std::fs::create_dir_all(&out) {
                return Cmd::Finished { text: format!("Error: {e}"), error: true, folder: None };
            }
            let (mut made, mut failed) = (Vec::new(), 0);
            for (i, src) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let dst = lum_metadata::free_path(&out.join(name_of(src)));
                let result = cleaned(src, &dst, &options);
                match &result {
                    Ok(_) => made.push(dst),
                    Err(_) => failed += 1,
                }
                inbox.push(Cmd::Done(i, result));
                inbox.push(Cmd::Progress(i + 1, n));
            }
            let start = if made.len() + failed < n { "Stopped. " } else { "" };
            let end = if failed > 0 { format!(" {failed} failed.") } else { String::new() };
            let count = format!("{} {}", made.len(), plural(made.len(), "clean file"));
            if to_clipboard {
                let refs: Vec<&Path> = made.iter().map(PathBuf::as_path).collect();
                return match lum_platform::clipboard::set_files(&refs) {
                    Ok(()) => {
                        let text = format!("{start}{count} copied to clipboard: paste them anywhere.{end}");
                        Cmd::Finished { text, error: failed > 0, folder: None }
                    }
                    Err(e) => Cmd::Finished { text: format!("Error: {e}"), error: true, folder: None },
                };
            }
            let text = format!("{start}Saved {count} to: {}.{end}", out.display());
            Cmd::Finished { text, error: failed > 0, folder: Some(out) }
        });
    }

    fn strip_file(&mut self, to_clipboard: bool) {
        if !self.batch.is_empty() {
            self.strip_batch(to_clipboard);
            return;
        }
        let Some(src) = self.file.clone() else { return };
        self.busy = true;
        let options = self.options;
        let save_dir = self.save_dir.clone();
        let label = if to_clipboard { "Stripping metadata…" } else { "Stripping and saving…" };
        self.set_status(label, false);
        self.spawn("metadata-strip", move || {
            let mut folder = None;
            let counts = |(before, after): (usize, usize)| format!("{before} fields before, {after} left.");
            let result = if to_clipboard {
                let dir = std::env::temp_dir().join(CLIPBOARD_DIR);
                let dst = dir.join(name_of(&src));
                std::fs::create_dir_all(&dir)
                    .map_err(|e| e.to_string())
                    .and_then(|()| cleaned(&src, &dst, &options))
                    .and_then(|n| lum_platform::clipboard::set_files(&[&dst]).map(|()| n))
                    .map(|n| format!("Clean file copied to clipboard: paste it anywhere.\n{}", counts(n)))
            } else {
                std::fs::create_dir_all(&save_dir)
                    .map_err(|e| e.to_string())
                    .and_then(|()| {
                        let dst = lum_metadata::free_path(&save_dir.join(name_of(&src)));
                        cleaned(&src, &dst, &options).map(|n| (dst, n))
                    })
                    .map(|(dst, n)| {
                        folder = Some(save_dir);
                        format!("Saved clean file to: {}\n{}", dst.display(), counts(n))
                    })
            };
            match result {
                Ok(text) => Cmd::Finished { text, error: false, folder },
                Err(e) => Cmd::Finished { text: format!("Error: {e}"), error: true, folder: None },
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
                let request = lum_platform::dialogs::Request::new("Select files")
                    .filter("Media files", &extensions)
                    .filter("All files", &["*"]);
                lum_platform::dialogs::open_files(request, move |paths| {
                    if !paths.is_empty() {
                        inbox.push(Cmd::Load(paths));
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
                    Cmd::Copied(match lum_platform::clipboard::set_text(&text) {
                        Ok(()) => "Metadata copied to clipboard as text.".into(),
                        Err(e) => format!("Could not copy the metadata: {e}"),
                    })
                });
            }
            Act::Cancel => {
                self.cancel.store(true, Ordering::Relaxed);
                self.set_status("Stopping after this file…", false);
            }
            Act::OpenFolder => {
                if let Some(folder) = &self.saved
                    && let Err(e) = lum_platform::runner::open_path(&folder.to_string_lossy())
                {
                    self.set_status(format!("Could not open the folder: {e}"), true);
                }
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
        let many = !self.batch.is_empty();
        let loaded = self.file.is_some() || many;

        if !loaded && drop_zone(ui, tokens).clicked() {
            acts.push(Act::Browse);
        }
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
            let room = frame.shrink(PREVIEW_INSET);
            let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
            let picture = Rect::from_center_size(frame.center(), size * scale);
            let whole = Rect::from_min_max([0.0, 0.0].into(), [1.0, 1.0].into());
            let round = (tokens.r() - 4.0).max(0.0);
            crate::paint::image_rounded(
                ui.painter(),
                preview.id(),
                picture,
                whole,
                Color32::WHITE,
                picture,
                round,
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
                ui.add(Text::new(if many { "Files" } else { "Metadata" }).px(11.0).semibold());
                if self.sorted.place {
                    ui.add(Text::new("Contains location").px(11.0).semibold().tone(Tone::Danger))
                        .on_hover_text("Anyone who gets this file can see where it was taken.");
                }
                if loaded && !many {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::new(COPY_TEXT_BUTTON)).clicked() {
                            acts.push(Act::CopyText);
                        }
                    });
                }
            },
        );

        // the table takes what the status line and the buttons leave
        let below = 34.0 + 10.0 + if self.progress.is_some() { 30.0 + 10.0 } else { 0.0 } + 34.0 + 10.0;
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
        let (sorted, facts_open) = (&self.sorted, &mut self.facts_open);
        ScrollArea::vertical().id_salt("metadata-view").auto_shrink([false, false]).show(
            &mut view_ui,
            |ui| {
                if many {
                    batch_rows(ui, &self.batch);
                } else if self.table.is_empty() {
                    ui.add(Text::new(PLACEHOLDER).px(12.0).tone(Tone::Muted));
                } else {
                    fields(ui, tokens, sorted, facts_open);
                }
            },
        );

        let tone = if self.error { Tone::Danger } else { Tone::Muted };
        ui.add(Text::new(self.status.as_str()).tone(tone).wrap());
        if let Some((done, of)) = self.progress
            && progress_row(ui, tokens, done, of).clicked()
        {
            acts.push(Act::Cancel);
        }
        ui.horizontal(|ui| {
            if loaded {
                if ui.add_enabled(!self.busy, Button::primary(COPY_BUTTON)).clicked() {
                    acts.push(Act::StripCopy);
                }
                if ui.add_enabled(!self.busy, Button::new(SAVE_BUTTON)).clicked() {
                    acts.push(Act::StripSave);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.saved.is_some() {
                    if ui.add(Button::ghost(OPEN_FOLDER_BUTTON)).clicked() {
                        acts.push(Act::OpenFolder);
                    }
                } else if ui.add_enabled(!self.busy, Button::ghost(FOLDER_BUTTON)).clicked() {
                    acts.push(Act::PickFolder);
                }
            });
        });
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
        self.options = Options {
            jpeg_quality: cx.settings.get_i64("metadata.jpeg_quality").unwrap_or(95).clamp(50, 100) as u8,
            keep_dates: cx.settings.get_bool("metadata.keep_dates", true),
            lossless: cx.settings.get_bool("metadata.lossless", true),
            keep_profile: cx.settings.get_bool("metadata.keep_colour_profile", true),
        };
        self.show_facts = cx.settings.get_bool("metadata.show_technical", false);
        self.save_dir = if self.live {
            let dir = cx.settings.get_str("metadata.save_dir").unwrap_or_default();
            PathBuf::from(lum_platform::runner::expand(dir))
        } else {
            self.services.data_file("smoke-metadata")
        };
    }
}

/// Makes the clean copy and says how many fields there were and how many are left.
fn cleaned(src: &Path, dst: &Path, options: &Options) -> Result<(usize, usize), String> {
    lum_metadata::strip_one(src, dst, options).map_err(|e| e.to_string())?;
    let count = |p: &Path| lum_metadata::field_count(&lum_metadata::table(p));
    Ok((count(src), count(dst)))
}

/// The files that are cleaned together, each with what became of it.
fn batch_rows(ui: &mut Ui, batch: &[Item]) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for item in batch {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        if !ui.is_rect_visible(row) {
            continue;
        }
        let (said, tone) = match &item.result {
            None => (String::new(), Tone::Muted),
            Some(Ok((before, after))) => (format!("✓ {before} fields, now {after}"), Tone::Secondary),
            Some(Err(e)) => (e.clone(), Tone::Danger),
        };
        let right = Layout::right_to_left(Align::Center);
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(right));
        line.add(Text::new(said).px(11.0).tone(tone));
        line.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Text::new(name_of(&item.path)).px(12.0).elide());
        });
    }
}

/// What the file says about you, in the danger tone, and under a fold what it says about itself.
fn fields(ui: &mut Ui, tokens: &Tokens, sorted: &Sorted, facts_open: &mut bool) {
    ui.spacing_mut().item_spacing.y = 5.0;
    if !sorted.personal.is_empty() {
        ui.add(Text::new("Personal").px(11.0).semibold().tone(Tone::Danger));
        for row in &sorted.personal {
            field(ui, tokens, row, Tone::Danger);
        }
        ui.add_space(6.0);
    }
    if sorted.facts.is_empty() {
        return;
    }
    let arrow = if *facts_open { "▾" } else { "▸" };
    let title = Text::new(format!("{arrow}  File facts ({})", sorted.facts.len())).px(11.0).semibold();
    let fold = ui.add(title.tone(Tone::Secondary).sense(Sense::click()));
    fold.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *facts_open, "File facts"));
    if fold.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        *facts_open = !*facts_open;
    }
    if *facts_open {
        for row in &sorted.facts {
            field(ui, tokens, row, Tone::Muted);
        }
    }
}

/// A name and its value side by side; a long value goes on under itself.
fn field(ui: &mut Ui, tokens: &Tokens, row: &Row, tone: Tone) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(NAMES, 16.0), Layout::left_to_right(Align::Min), |ui| {
            ui.set_width(NAMES);
            ui.add(Text::new(row.label.as_str()).px(12.0).tone(tone).elide());
        });
        let job = Text::new(row.value.as_str()).px(12.0).job(tokens);
        ui.add(egui::Label::new(job).wrap().selectable(true));
    });
}

/// `12 of 340`, a bar and a Cancel button, which is given back.
fn progress_row(ui: &mut Ui, tokens: &Tokens, done: usize, of: usize) -> egui::Response {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        let cancel = ui.add(Button::ghost("Cancel"));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Text::new(format!("{done} of {of}")).px(11.0).tone(Tone::Secondary));
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
            ui.painter().rect_filled(row, 2.5, tokens.p.border);
            let share = done as f32 / of.max(1) as f32;
            let filled = Rect::from_min_size(row.min, vec2(row.width() * share, row.height()));
            ui.painter().rect_filled(filled, 2.5, tokens.p.primary);
        });
        cancel
    })
    .inner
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
        self.cancel.store(true, Ordering::Relaxed);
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
                Cmd::Load(paths) => self.load_all(paths, width),
                Cmd::Listed(files) => self.listed(files, width),
                Cmd::Done(i, result) => {
                    if let Some(item) = self.batch.get_mut(i) {
                        item.result = Some(result);
                    }
                }
                Cmd::Folder(path) => self.count_folder(path),
                Cmd::Loaded(loaded) => self.loaded(cx.ctx, *loaded),
                Cmd::Counted(folder, n) => self.counted(folder, n),
                Cmd::Progress(done, of) => self.progress = self.progress.map(|_| (done, of)),
                Cmd::Copied(text) if !self.busy => self.set_status(text, false),
                Cmd::Copied(_) => {}
                Cmd::Finished { text, error, folder } => {
                    self.busy = false;
                    self.saved = folder;
                    self.progress = None;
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
        let mut dropped = Vec::new();
        let response = panel.show(cx.ctx, |ui| {
            self.body(ui, &tokens, &mut acts);
            self.dialogs(ui.ctx());
            dropped = ui.input(|i| {
                let paths = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf());
                paths.filter(|p| !p.as_os_str().is_empty()).collect()
            });
        });
        if response.escape && self.ask.is_none() {
            panel.close();
        }
        self.panel = Some(panel);
        if !dropped.is_empty() && self.ask.is_none() && !self.busy {
            self.load_all(dropped, width);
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
    fn a_portrait_photo_is_shown_upright() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("phone.jpg");
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 20).write_to(&mut jpeg, image::ImageFormat::Jpeg).expect("a jpeg");
        // an EXIF block that only says "turn me by a quarter"
        let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend_from_slice(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
        let mut photo = jpeg.get_ref()[..2].to_vec();
        photo.extend_from_slice(&[0xFF, 0xE1, 0, exif.len() as u8 + 2]);
        photo.extend_from_slice(&exif);
        photo.extend_from_slice(&jpeg.get_ref()[2..]);
        std::fs::write(&path, photo).expect("written");
        let [w, h] = preview_of(&path, 600).expect("a preview").size;
        assert!(h > w, "{w}x{h}");
    }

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
        for glyph in ['←', '🎬', '🖼', '⬆', '▸', '▾', '°'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }
}
