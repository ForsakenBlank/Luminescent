//! The Themes page of the overlay (the theme cards), the colour dialog it shares with the theme editor, and the
//! editor itself. The page draws into the overlay's panel; the editor and the colour dialog are windows of
//! their own, drawn whether the overlay is up or not.

use std::path::PathBuf;

use egui::Context;
use lum_theme::ThemeStore;

use crate::picker::{ColourDialog, PickerEvent};
use crate::themes::editor::ThemeEditor;
use crate::themes::page::{FileAsk, FileJob, PageCx, PageOut, ThemesPage};

pub mod demo;
pub mod editor;
pub mod looks;
pub mod page;
pub mod pictures;
pub mod previews;

/// Every module with a look of its own in a theme: key, icon and title (the same list as the modules of the
/// Python app, in the same order).
pub const MODULES: &[(&str, &str, &str)] = &[
    ("atlas_sync", "🌐", "Atlas Sync"),
    ("caelestia", "◐", "Caelestia & Glass"),
    ("calculator", "🧮", "Calculator"),
    ("hearing", "🎧", "Hearing Guard"),
    ("keybinds", "⌨", "Keybinds"),
    ("media", "♪", "Media Controls"),
    ("metadata", "✂", "Metadata Stripper"),
    ("notes", "📝", "Notes"),
    ("performance", "📊", "Performance"),
    ("promptlog", "⌨", "Prompt Log"),
    ("qr", "▦", "QR Code"),
    ("reminders", "⏰", "Reminders"),
    ("ring", "🎯", "Quick ring"),
    ("screenshot", "📷", "Screenshot"),
    ("wallpapers", "🖼", "Wallpapers"),
    ("snippets", "📋", "Snippets"),
    ("syscontrol", "🖥", "System Settings"),
    ("sysmon", "📈", "System Monitor"),
    ("textgrab", "🔤", "Text Grab"),
    ("timer", "⏱", "Timer / Stopwatch"),
    ("vault", "🔒", "Ghost Vault"),
];

/// What the window needs to know about the rest of the app.
pub struct Env<'a> {
    /// The settings profile's name for its id.
    pub profile_name: &'a dyn Fn(&str) -> String,
    /// The settings profiles besides the default: (id, name).
    pub profiles: Vec<(String, String)>,
    /// What else uses a hotkey, if anything (themes' own keys excluded).
    pub key_owner: &'a dyn Fn(&str) -> Option<String>,
    /// How notification cards are styled (`general.toast_style`), for the preview.
    pub toast_style: String,
    pub hyprland: bool,
    pub caelestia: bool,
    /// `appearance.editor_markers`
    pub markers: bool,
    /// `appearance.editor_preview_all`: the rest of the app below the picture of what is edited.
    pub previews_all: bool,
    /// `appearance.editor_live`: Luminescent takes the edited theme's look while it is edited.
    pub live: bool,
    /// `appearance.contrast_warnings`
    pub contrast: bool,
    /// `appearance.drag_reorder`: a theme card can be dropped between two others.
    pub reorder: bool,
    /// `appearance.looks`: the looks are at the top of the page.
    pub looks: bool,
    /// The settings the desktop pages show as what there is now, and their defaults for every theme.
    pub desktop: DesktopSettings,
    /// What the desktop has now, once the desktop thread has read it.
    pub now: Option<&'a lum_desktop::DesktopNow>,
}

/// Settings the editor's desktop pages need (what a theme leaves alone stays as these say).
#[derive(Debug, Clone, PartialEq)]
pub struct DesktopSettings {
    /// Caelestia & Glass is switched on.
    pub caelestia_running: bool,
    /// `caelestia.extras`: the patched copy of the shell is in place.
    pub extras: bool,
    pub glow: bool,
    pub panel_glass: bool,
    pub glass_parts: Vec<String>,
    pub glass_amount: f64,
    pub all_active: f64,
    pub all_inactive: f64,
    pub blur_size: i64,
    pub blur_passes: i64,
    pub own_terminal: bool,
    pub performance_mode: bool,
    pub gif_speed: f64,
    pub gif_speed_desktop: bool,
    pub theme_cursor: bool,
    pub theme_cava: bool,
    pub theme_cmatrix: bool,
}

impl Default for DesktopSettings {
    fn default() -> DesktopSettings {
        DesktopSettings {
            caelestia_running: false,
            extras: false,
            glow: true,
            panel_glass: false,
            glass_parts: crate::glass::DEFAULT_PARTS.iter().map(|p| (*p).to_owned()).collect(),
            glass_amount: 0.82,
            all_active: 0.0,
            all_inactive: 0.0,
            blur_size: 0,
            blur_passes: 0,
            own_terminal: false,
            performance_mode: false,
            gif_speed: 1.0,
            gif_speed_desktop: false,
            theme_cursor: true,
            theme_cava: true,
            theme_cmatrix: true,
        }
    }
}

/// What the editor asks of the rest of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorAsk {
    /// The Caelestia extras on or off (asked first); Caelestia restarts once.
    Extras(bool),
    LockScreen,
    /// A setting changed from the editor ("Make these the default for every theme").
    Setting(String, serde_json::Value),
    Notify(String, String),
    /// "Make them follow" or "Put it right": your own terminal follows the theme, kitty.conf included.
    LinkOwnTerminal,
    /// Read what the desktop has now again (after the extras were switched).
    ReadNow,
}

/// What the app has to do after a frame of the window.
#[derive(Debug, Default)]
pub struct Out {
    pub files: Vec<FileAsk>,
    /// Desktop notifications: (title, text).
    pub notify: Vec<(String, String)>,
    /// Hotkeys must not fire while the editor records a key (`Some(true)`), and may again afterwards.
    pub suspend_keys: Option<bool>,
    pub asks: Vec<EditorAsk>,
    /// Show Luminescent in this theme for now, or (`Some(None)`) in the active one again.
    pub live: Option<Option<lum_theme::Theme>>,
    pub looks: Vec<looks::LookAsk>,
}

impl Out {
    /// Adds what a later frame asked for; every field is named so none is dropped.
    pub fn merge(&mut self, later: Out) {
        let Out { files, notify, suspend_keys, asks, live, looks } = later;
        self.looks.extend(looks);
        self.live = live.or(self.live.take());
        self.files.extend(files);
        self.notify.extend(notify);
        self.suspend_keys = suspend_keys.or(self.suspend_keys);
        self.asks.extend(asks);
    }

    fn take_looks(&mut self, strip: looks::Out) {
        self.files.extend(strip.files);
        self.notify.extend(strip.notify);
        self.looks.extend(strip.asks);
    }

    fn take(&mut self, page: PageOut) -> Option<String> {
        self.files.extend(page.files);
        self.notify.extend(page.notify);
        page.edit
    }
}

#[derive(Debug)]
pub struct ThemesUi {
    page: ThemesPage,
    strip: looks::Strip,
    picker: ColourDialog,
    editor: Option<ThemeEditor>,
    /// Where the page was drawn last, in desktop coordinates: the editor and dialogs open in front of it.
    near: egui::Rect,
    /// An editor that was recording a key went: hotkeys may fire again.
    resume_keys: bool,
    /// The edited theme Luminescent is shown in.
    live: Option<lum_theme::Theme>,
    /// A theme to be made from this picture, once there is a frame to open its editor in.
    from_picture: Option<PathBuf>,
}

impl ThemesUi {
    /// `picker_file` is `picker.json`, `eyedropper_file` the screen colour picker's `colours.json`.
    pub fn new(picker_file: PathBuf, eyedropper_file: PathBuf) -> ThemesUi {
        ThemesUi {
            page: ThemesPage::new(),
            strip: looks::Strip::new(&picker_file.with_file_name("looks.json")),
            picker: ColourDialog::new(picker_file, eyedropper_file),
            editor: None,
            near: egui::Rect::from_min_size(egui::pos2(160.0, 90.0), egui::vec2(1040.0, 720.0)),
            resume_keys: false,
            live: None,
            from_picture: None,
        }
    }

    /// The editor or the colour dialog is open, so there is something to draw even with the overlay hidden.
    pub fn has_windows(&self) -> bool {
        self.editor.is_some()
            || self.picker.is_open()
            || self.page.is_working()
            || self.strip.is_working()
            || self.live.is_some()
            || self.from_picture.is_some()
    }

    /// Something of the page's own uses the keyboard right now (a dialog, the colour dialog, the editor), so Esc
    /// and typing are not the overlay's.
    pub fn busy(&self) -> bool {
        self.page.has_dialog() || self.strip.has_dialog() || self.editor.is_some() || self.picker.is_open()
    }

    /// Throws the page's state away (it failed while drawing); the next frame builds it afresh.
    pub fn reset_page(&mut self) {
        self.page = ThemesPage::new();
    }

    /// The looks that are kept.
    pub fn strip(&mut self) -> &mut looks::Strip {
        &mut self.strip
    }

    pub fn picker(&mut self) -> &mut ColourDialog {
        &mut self.picker
    }

    pub fn editor(&mut self) -> Option<&mut ThemeEditor> {
        self.editor.as_mut()
    }

    /// Opens the editor on a theme, as big as the screen the page is on allows.
    pub fn edit(&mut self, ctx: &Context, store: &ThemeStore, id: &str) {
        if let Some(editor) = &mut self.editor {
            if editor.theme_id() == id {
                editor.raise();
                return;
            }
            if !editor.leave_for(id) {
                return;
            }
            self.resume_keys |= editor.is_recording();
        }
        if let Some(theme) = store.get(id) {
            let area = work_area(ctx, self.near);
            self.editor = Some(ThemeEditor::new(theme, store.recent_changes(id), area));
        }
    }

    /// Draws the page into `ui`, which sits at `on_desktop` on the screen.
    pub fn page_ui(
        &mut self,
        ui: &mut egui::Ui,
        on_desktop: egui::Rect,
        store: &mut ThemeStore,
        env: &Env<'_>,
    ) -> Out {
        self.near = on_desktop;
        let mut out = Out::default();
        let mut cx = PageCx {
            store: &mut *store,
            picker: &mut self.picker,
            near: on_desktop,
            profile_name: env.profile_name,
            reorder: env.reorder,
        };
        let strip = &mut self.strip;
        let page = self.page.ui(ui, &mut cx, |ui, active| {
            if env.looks {
                strip.ui(ui, active);
                ui.add_space(2.0);
            }
        });
        self.strip.files_done();
        self.strip.dialogs(ui.ctx());
        out.take_looks(self.strip.take_out());
        if let Some(id) = out.take(page) {
            self.edit(ui.ctx(), store, &id);
        }
        out
    }

    /// Draws the editor and the colour dialog, when they are open.
    pub fn show_windows(&mut self, ctx: &Context, store: &mut ThemeStore, env: &Env<'_>) -> Out {
        let mut out = Out::default();
        if let Some(picture) = self.from_picture.take() {
            let name = picture.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let id = store.new_theme(&name, None, "").id().to_owned();
            self.edit(ctx, store, &id);
            if let Some(editor) = self.editor.as_mut().filter(|e| e.theme_id() == id) {
                editor.show_page("colours");
                editor.start_from_picture(picture);
            }
        }
        if let Some(editor) = &mut self.editor {
            let result = editor.show(ctx, store, &mut self.picker, env);
            out.files.extend(result.files);
            out.suspend_keys = result.suspend_keys.or(out.suspend_keys);
            out.asks.extend(result.asks);
            if let Some(id) = result.apply {
                store.apply(&id);
            }
            if editor.finished {
                let next = editor.next.take();
                self.editor = None;
                if let Some(id) = next {
                    self.edit(ctx, store, &id);
                }
            } else if self.picker.is_open() {
                self.picker.set_palette(Some(editor.live_palette()));
            }
        }
        let live = self.editor.as_ref().filter(|e| env.live && !e.finished).map(ThemeEditor::as_it_is);
        if live != self.live {
            self.live = live.clone();
            out.live = Some(live);
        }
        if std::mem::take(&mut self.resume_keys) {
            out.suspend_keys = out.suspend_keys.or(Some(false));
        }
        let near = self.near;
        if self.page.is_working() {
            // also with the page closed meanwhile, or nobody hears that the file was saved
            let mut page_out = PageOut::default();
            let mut cx = PageCx {
                store,
                picker: &mut self.picker,
                near,
                profile_name: env.profile_name,
                reorder: env.reorder,
            };
            self.page.files_done(&mut cx, &mut page_out);
            out.take(page_out);
        }
        if self.strip.is_working() {
            self.strip.files_done();
            out.take_looks(self.strip.take_out());
        }
        for event in self.picker.show(ctx) {
            self.picked(&event, store, env, near);
        }
        out
    }

    fn picked(&mut self, event: &PickerEvent, store: &mut ThemeStore, env: &Env<'_>, near: egui::Rect) {
        if self.editor.as_mut().is_some_and(|editor| editor.picked(event)) {
            return;
        }
        let mut cx = PageCx {
            store,
            picker: &mut self.picker,
            near,
            profile_name: env.profile_name,
            reorder: env.reorder,
        };
        self.page.picked(event, &mut cx);
    }

    /// A file dialog the page or the editor asked for came back.
    pub fn file_chosen(
        &mut self,
        job: &FileJob,
        path: Option<PathBuf>,
        store: &mut ThemeStore,
        env: &Env<'_>,
    ) -> Out {
        let out = Out::default();
        let near = self.near;
        if *job == FileJob::FromPicture {
            self.from_picture = path;
            return out;
        }
        if let (FileJob::ImportLook | FileJob::ExportLook(_), Some(path)) = (job, &path) {
            self.strip.file_chosen(job, path.clone(), store);
            return out;
        }
        if let (FileJob::Browse(field), Some(editor)) = (job, &mut self.editor) {
            editor.file_chosen(field, path, near);
            return out;
        }
        let mut cx = PageCx {
            store,
            picker: &mut self.picker,
            near,
            profile_name: env.profile_name,
            reorder: env.reorder,
        };
        self.page.file_chosen(job, path, &mut cx);
        out
    }
}

/// The screen a window is on, or the window itself where the system does not say.
fn work_area(ctx: &Context, near: egui::Rect) -> egui::Rect {
    if ctx.embed_viewports() {
        return ctx.content_rect();
    }
    crate::window::screens()
        .into_iter()
        .map(|s| s.rect)
        .find(|r| r.contains(near.center()))
        .unwrap_or_else(|| egui::Rect::from_center_size(near.center(), egui::vec2(1600.0, 1000.0)))
}
