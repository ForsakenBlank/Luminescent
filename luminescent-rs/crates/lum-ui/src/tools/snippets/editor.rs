//! The window that writes a new text snippet or changes one, so nothing has to be copied somewhere else first.

use std::path::{Path, PathBuf};

use egui::{Context, Id, vec2};
use jiff::ZonedDateTime;
use lum_core::snippets;

use crate::dialog;
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, TextArea, TextInput};
use crate::window::Screen;

/// A text longer than this is a file for an editor, not a snippet.
pub const LONGEST: u64 = 512 * 1024;
const WIDTH: f32 = 620.0;

#[derive(Debug)]
pub struct Editor {
    /// The file that is changed; none for a new one.
    path: Option<PathBuf>,
    folder: PathBuf,
    name: String,
    text: String,
    was: String,
    pub error: String,
    screen: Option<Screen>,
    fresh: bool,
    focused: bool,
    /// It is being written: the answer decides whether the window closes.
    pub saving: bool,
}

/// What to write, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    /// The file it was in, when that had another name.
    pub from: Option<PathBuf>,
    pub to: PathBuf,
    pub text: String,
}

pub enum Did {
    Nothing,
    Closed,
    Save(Save),
}

impl Editor {
    pub fn new(folder: &Path, screen: Option<Screen>) -> Editor {
        Editor {
            path: None,
            folder: folder.to_owned(),
            name: String::new(),
            text: String::new(),
            was: String::new(),
            error: String::new(),
            screen,
            fresh: true,
            focused: false,
            saving: false,
        }
    }

    pub fn of(path: &Path, text: String, screen: Option<Screen>) -> Editor {
        let folder = path.parent().unwrap_or(Path::new("")).to_owned();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Editor { path: Some(path.to_owned()), name, was: text.clone(), text, ..Editor::new(&folder, screen) }
    }

    pub fn is_new(&self) -> bool {
        self.path.is_none()
    }

    /// The file name: what was typed, or the start of the text, with `.txt` when it has no ending.
    fn file_name(&self) -> String {
        let typed = self.name.trim();
        if typed.is_empty() {
            let first = self.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Snippet");
            let safe: String = first.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).take(40).collect();
            let safe = safe.trim().trim_start_matches('.').trim();
            return format!("{}.txt", if safe.is_empty() { "Snippet" } else { safe });
        }
        // a name with a dot in the middle of a sentence has no ending either
        let has_ending = Path::new(typed)
            .extension()
            .is_some_and(|e| e.len() <= 5 && e.to_string_lossy().chars().all(char::is_alphanumeric));
        if has_ending { typed.to_owned() } else { format!("{typed}.txt") }
    }

    fn save(&mut self) -> Did {
        if self.text.trim().is_empty() {
            self.error = "Write something first.".into();
            return Did::Nothing;
        }
        let name = self.file_name();
        if let Some(why) = super::bad_name(&name) {
            self.error = why.into();
            return Did::Nothing;
        }
        self.error.clear();
        self.saving = true;
        let to = self.folder.join(name);
        let from = self.path.clone().filter(|p| *p != to);
        Did::Save(Save { from, to, text: self.text.clone() })
    }

    pub fn show(&mut self, ctx: &Context, placeholders: bool) -> Did {
        let mut fresh = self.fresh;
        let screen = self.screen.clone();
        let id = Id::unique("snippet-editor");
        let did =
            dialog::in_window(ctx, id, screen.as_ref(), &mut fresh, |ctx| self.window(ctx, id, placeholders));
        self.fresh = fresh;
        did
    }

    fn window(&mut self, ctx: &Context, id: Id, placeholders: bool) -> Did {
        let title = if self.path.is_some() { "Edit snippet" } else { "New snippet" };
        let mut did = Did::Nothing;
        let (_, closed) = dialog::rounded(ctx, id, title, WIDTH, |ui| {
            let name = TextInput::new(&mut self.name).id(id.with("name")).name("Name");
            ui.add(name.hint("Name (empty: the start of the text)").width(WIDTH - 32.0));
            let height = (ui.ctx().content_rect().height() * 0.4).clamp(120.0, 320.0);
            egui::ScrollArea::vertical().id_salt("snippet-text").max_height(height).show(ui, |ui| {
                let rows = (height / 18.0) as usize;
                let area = TextArea::new(&mut self.text).id(id.with("text")).rows(rows).height(height);
                let area = ui.add(area.hint("The text to paste").name("Text"));
                if !std::mem::replace(&mut self.focused, true) {
                    area.request_focus();
                }
            });
            let help = if placeholders {
                "{date}, {time}, {datetime}, {weekday} and {clipboard} are filled in when you paste it."
            } else {
                "Settings → Clipboard can fill in {date}, {time} and {clipboard} when you paste it."
            };
            ui.add(Text::new(help).px(11.5).tone(Tone::Muted).wrap());
            if placeholders && self.text.contains('{') {
                let now = ZonedDateTime::now().datetime();
                let filled = snippets::fill_placeholders(&self.text, "(what is copied)", now);
                if filled != self.text {
                    let start: String = filled.chars().take(300).collect();
                    ui.add(Text::new(format!("Pastes: {start}")).px(12.0).tone(Tone::Secondary).wrap());
                }
            }
            if !self.error.is_empty() {
                ui.add(Text::new(self.error.clone()).px(12.0).tone(Tone::Danger).wrap());
            }
            ui.allocate_ui_with_layout(
                vec2(WIDTH - 32.0, 34.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let save = ui.add_enabled_ui(!self.saving, |ui| ui.add(Button::primary("Save"))).inner;
                    if save.clicked() {
                        did = self.save();
                    }
                    if ui.add(Button::ghost("Cancel")).clicked() {
                        did = Did::Closed;
                    }
                    if self.text != self.was {
                        ui.add(Text::new("Ctrl+Enter saves").px(11.0).tone(Tone::Muted));
                    }
                },
            );
            if matches!(did, Did::Nothing) && !self.saving && dialog::enter_saves(ui.ctx()) {
                did = self.save();
            }
        });
        if closed && matches!(did, Did::Nothing) { Did::Closed } else { did }
    }
}

/// Writes it, on a thread. Another file with that name is never written over.
pub fn write(save: &Save, new: bool) -> Result<(), String> {
    if (new || save.from.is_some()) && save.to.exists() {
        let name = save.to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("\"{name}\" is there already. Pick another name."));
    }
    lum_core::store::save_text(&save.to, &save.text).map_err(|e| e.to_string())?;
    match &save.from {
        Some(old) => std::fs::remove_file(old).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_made_from_the_text_and_gets_an_ending() {
        let mut e = Editor::new(Path::new("/clips"), None);
        e.text = "\n  Dear all: hello/there\nbye".into();
        assert_eq!(e.file_name(), "Dear all hellothere.txt");
        e.name = "Greeting to Mr. Smith".into();
        assert_eq!(e.file_name(), "Greeting to Mr. Smith.txt");
        e.name = "tool.py".into();
        assert_eq!(e.file_name(), "tool.py");
    }

    #[test]
    fn a_file_that_is_there_is_not_written_over() {
        let dir = tempfile::tempdir().expect("a folder");
        let at = |name: &str| dir.path().join(name);
        let save = |from: Option<&str>, to: &str, text: &str| Save {
            from: from.map(at),
            to: at(to),
            text: text.into(),
        };
        write(&save(None, "a.txt", "one"), true).expect("written");
        assert!(write(&save(None, "a.txt", "two"), true).is_err());
        write(&save(None, "a.txt", "two"), false).expect("the same file changed");
        write(&save(Some("a.txt"), "b.txt", "three"), false).expect("renamed");
        assert!(!at("a.txt").exists());
        assert_eq!(std::fs::read_to_string(at("b.txt")).expect("read"), "three");
    }
}
