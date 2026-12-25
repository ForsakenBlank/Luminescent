//! The last notifications, for the Notifications page: what came while you were away, in a game or on Do not disturb.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::pyjson::{self, Style};
use crate::store::{self, Writer};

const KEPT: usize = 100;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// Milliseconds since 1970.
    pub at: i64,
    /// Not looked at yet.
    pub new: bool,
    /// No card showed it.
    pub quiet: bool,
    /// How often it came one after the other.
    pub times: u32,
    extra: Map<String, Value>,
}

impl Notice {
    fn read(v: &Value) -> Option<Notice> {
        let mut m = v.as_object()?.clone();
        let mut take = |key: &str| m.shift_remove(key).unwrap_or_default();
        let words = |v: Value| v.as_str().unwrap_or_default().to_owned();
        Some(Notice {
            title: words(take("title")),
            text: words(take("text")),
            at: take("at").as_i64()?,
            new: take("new") == json!(true),
            quiet: take("quiet") == json!(true),
            times: take("times").as_u64().unwrap_or(1).clamp(1, 9999) as u32,
            extra: m,
        })
    }

    fn write(&self) -> Value {
        let mut m = self.extra.clone();
        m.insert("title".into(), json!(self.title));
        m.insert("text".into(), json!(self.text));
        m.insert("at".into(), json!(self.at));
        m.insert("new".into(), json!(self.new));
        m.insert("quiet".into(), json!(self.quiet));
        m.insert("times".into(), json!(self.times));
        Value::Object(m)
    }

    pub fn when(&self) -> Option<jiff::ZonedDateTime> {
        let at = jiff::Timestamp::from_millisecond(self.at).ok()?;
        Some(at.to_zoned_datetime(jiff::tz::TimeZone::system()))
    }
}

pub struct Notices {
    /// The newest first.
    list: Vec<Notice>,
    path: PathBuf,
    writer: Writer,
}

impl std::fmt::Debug for Notices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notices").field("kept", &self.list.len()).finish()
    }
}

impl Notices {
    pub fn load(path: &Path) -> Notices {
        let file = store::load_json(path);
        let list = file.as_ref().and_then(|v| v.get("notices")).and_then(Value::as_array);
        let list = list.into_iter().flatten().filter_map(Notice::read).take(KEPT).collect();
        Notices { list, path: path.to_owned(), writer: Writer::new("notices-save") }
    }

    pub fn list(&self) -> &[Notice] {
        &self.list
    }

    pub fn unread(&self) -> usize {
        self.list.iter().filter(|n| n.new).count()
    }

    pub fn add(&mut self, title: &str, text: &str, quiet: bool, now: i64) {
        // what was copied is often private, and there is the clipboard's own history for it
        let text = if text.starts_with("Copied: ") { "Copied." } else { text };
        match self.list.first_mut().filter(|n| n.title == title && n.text == text) {
            Some(last) => {
                (last.at, last.new) = (now, true);
                last.quiet &= quiet;
                last.times += 1;
            }
            None => {
                let text = text.chars().take(4000).collect();
                let notice = Notice {
                    title: title.into(),
                    text,
                    at: now,
                    new: true,
                    quiet,
                    times: 1,
                    ..Notice::default()
                };
                self.list.insert(0, notice);
                self.list.truncate(KEPT);
            }
        }
        self.save();
    }

    /// The page showed them all.
    pub fn read_all(&mut self) {
        if self.unread() > 0 {
            self.list.iter_mut().for_each(|n| n.new = false);
            self.save();
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
            self.save();
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.save();
    }

    fn save(&self) {
        let list: Vec<Value> = self.list.iter().map(Notice::write).collect();
        self.writer.save(&self.path, pyjson::to_string(&json!({"notices": list}), Style::indented(2)));
    }

    pub fn flush(&self) {
        self.writer.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_hundred_are_kept_and_read_again() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("notifications.json");
        let mut n = Notices::load(&path);
        for i in 0..120 {
            n.add("Timer", &format!("number {i}"), i % 2 == 0, i);
        }
        n.add("Timer", "number 119", true, 500);
        n.add("Vault", "Copied: hunter2", false, 501);
        assert_eq!((n.list().len(), n.unread()), (KEPT, KEPT));
        n.flush();
        assert!(!std::fs::read_to_string(&path).expect("written").contains("hunter2"));
        let mut again = Notices::load(&path);
        assert_eq!(again.list(), n.list());
        assert_eq!((again.list()[1].times, again.list()[1].at, again.list()[1].quiet), (2, 500, false));
        again.read_all();
        again.remove(0);
        assert_eq!((again.unread(), again.list()[0].text.as_str()), (0, "number 119"));
        again.flush();
        std::fs::write(
            &path,
            r#"{"notices": [{"at": 5, "title": "x", "later": 1}, 7, {"title": "no time"}]}"#,
        )
        .expect("written");
        assert_eq!(Notices::load(&path).list().len(), 1);
    }
}
