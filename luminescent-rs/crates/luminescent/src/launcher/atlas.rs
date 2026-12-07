//! What the app does for Atlas Sync's host thread: it hands over the notes, the activity log and the theme, and
//! makes the changes a sync brings, on the UI thread where Notes keeps them (as Python hops to the Qt thread).

use std::fs;
use std::io::Write;

use lum_atlas::{Applied, Change, Snapshot, records};
use lum_core::pyjson::{self, Style};
use lum_ui::module::{AtlasCall, AtlasJob};
use serde_json::{Map, Value};

use super::App;

fn parse_lines(bytes: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(bytes).lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

impl App {
    pub(super) fn atlas_call(&mut self, call: &AtlasCall) {
        match call.take() {
            Some(AtlasJob::Read(answer)) => {
                let snapshot = self.atlas_snapshot();
                let _ = answer.send(snapshot);
            }
            Some(AtlasJob::Write(change, done)) => {
                self.atlas_write(change);
                let _ = done.send(());
            }
            None => {}
        }
    }

    fn notes_from_file(&self) -> Map<String, Value> {
        match lum_core::store::load_json(&self.paths.data_file("notes.json")) {
            Some(Value::Object(root)) => root,
            _ => Map::new(),
        }
    }

    fn atlas_snapshot(&mut self) -> Snapshot {
        let mut notes = None;
        self.host.each_running("handing the notes to Atlas", |m| {
            if notes.is_none() {
                notes = m.notes_raw();
            }
        });
        let notes = notes.unwrap_or_else(|| {
            let root = self.notes_from_file();
            let list = root.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
            list.into_iter().filter(Value::is_object).collect()
        });
        self.usage.flush();
        let activity = fs::read(self.paths.activity_file()).map(|b| parse_lines(&b)).unwrap_or_default();
        Snapshot { notes, activity, theme: self.atlas_theme() }
    }

    /// The theme Luminescent is using, for Atlas (Settings → Atlas Sync → Send my theme to Atlas).
    fn atlas_theme(&self) -> Option<Value> {
        if !self.settings.get_bool("atlas_sync.share_theme", true) {
            return None;
        }
        let theme = self.themes.active();
        let colours = theme.colours();
        let background = colours.get("bg_base").and_then(Value::as_str).and_then(lum_theme::Rgb::parse);
        let dark = background.is_none_or(|bg| bg.luminance() <= 140.0);
        Some(records::atlas_theme(theme.name(), &colours, dark))
    }

    fn atlas_write(&mut self, change: Change) {
        let mut slot = Some(change);
        let mut applied = Applied::default();
        let mut run = |notes: &mut Vec<Value>| {
            if let Some(change) = slot.take() {
                applied = change(notes);
            }
        };
        let mut done = false;
        self.host.each_running("saving what Atlas sent", |m| {
            if !done {
                done = m.change_notes(&mut run);
            }
        });
        if !done {
            // Notes is off: its file is changed where it lies, as Python does
            let mut root = self.notes_from_file();
            let mut list = root.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
            run(&mut list);
            root.insert("notes".into(), Value::Array(list));
            let path = self.paths.data_file("notes.json");
            if let Err(e) = lum_core::store::save_json(&path, &Value::Object(root), Style::indented(2)) {
                tracing::warn!("could not save what Atlas sent to notes.json: {e}");
            }
        }
        if !applied.lines.is_empty() {
            self.usage.flush();
            let text: String = applied
                .lines
                .iter()
                .map(|line| pyjson::to_string(line, Style { indent: None, ensure_ascii: false }) + "\n")
                .collect();
            let written = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.paths.activity_file())
                .and_then(|mut f| f.write_all(text.as_bytes()));
            if let Err(e) = written {
                tracing::warn!("could not add Atlas's timer time to activity.jsonl: {e}");
            }
        }
        self.atlas_themes(&applied.themes);
    }

    /// Atlas themes that came with a sync become Luminescent themes ("Atlas: name").
    fn atlas_themes(&mut self, themes: &[Value]) {
        if themes.is_empty() || !self.settings.get_bool("atlas_sync.take_themes", true) {
            return;
        }
        for record in themes {
            let Some(fields) = records::fields_of(record) else { continue };
            let name =
                fields.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("Theme");
            self.themes.from_colours(&format!("Atlas: {name}"), &records::theme_roles(fields));
        }
        self.theme_events();
    }
}
