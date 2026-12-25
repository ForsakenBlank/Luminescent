//! The Reminders page: a box to type a new one into, what is coming up by day, and what is done or switched off.
//! Editing uses the form of Settings → Reminders.

use egui::{Align, Layout, Rect, Ui, UiBuilder, vec2};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};
use lum_calc::reminder::{Edit, describe, new_reminder, next_due, parse_quick};
use lum_platform::dialogs;
use serde_json::{Value, json};

use super::{Cmd, RemindersModule, items, now, uuid_hex, whole};
use crate::overlay::PageFrame;
use crate::settings::reminders::{flag, form, id_of, text};
use crate::text::{Text, caps};
use crate::theme::Tone;
use crate::widgets::{Button, EmptyState, IconButton, IconShape, Switch, TextInput, page_area, page_header};
use crate::{Request, UiCx};

#[derive(Debug, Default)]
pub(super) struct Page {
    typed: String,
    /// The one in the form, and whether it is new.
    editing: Option<(Value, bool)>,
    /// Deleted a moment ago, to bring back.
    deleted: Option<(Value, std::time::Instant)>,
}

const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(8);

/// What a button of a row asks for.
enum Act {
    Edit(Value),
    On(Value, bool),
    Later(Value, DateTime),
    Skip(Value, DateTime),
    Delete(Value),
}

/// "Today", "Tomorrow", "Friday 27 November".
fn day_name(day: Date, today: Date) -> String {
    if day == today {
        return "Today".to_owned();
    }
    if today.tomorrow().is_ok_and(|t| t == day) {
        return "Tomorrow".to_owned();
    }
    let year = if day.year() == today.year() { "" } else { " %Y" };
    day.strftime(&format!("%A %-d %B{year}")).to_string()
}

impl Page {
    pub fn choose_sound(&mut self, id: &str, path: &std::path::Path) {
        if let Some((rem, _)) = self.editing.as_mut().filter(|(rem, _)| id_of(rem) == id) {
            rem["actions"]["sound_file"] = json!(path.display().to_string());
        }
    }

    pub fn start_new(&mut self, day: Option<Date>) {
        let mut rem = new_reminder(now().date(), &uuid_hex());
        if let Some(day) = day {
            rem["schedule"]["type"] = json!("once");
            rem["schedule"]["date"] = json!(day.to_string());
        }
        self.editing = Some((rem, true));
    }
}

impl RemindersModule {
    pub(super) fn draw_page(&mut self, ui: &mut Ui, rect: Rect, cx: &UiCx<'_>) -> PageFrame {
        if self.state.is_none() {
            return PageFrame::default();
        }
        let mut page =
            ui.new_child(UiBuilder::new().max_rect(page_area(rect)).layout(Layout::top_down(Align::Min)));
        page.spacing_mut().item_spacing.y = 8.0;
        if self.page.editing.is_some() {
            self.edit(&mut page, cx);
            return PageFrame { busy: true };
        }
        let mut new = false;
        page_header(&mut page, "Reminders", "", |ui| {
            new = ui.add(Button::primary("+ New reminder")).clicked();
            if ui.add(Button::ghost("Options…")).on_hover_text("Sounds, where pop-ups are, snooze").clicked()
            {
                self.services.send(Request::OpenSettings("reminders".into()));
            }
        });
        if new {
            self.page.start_new(None);
        }
        self.quick_add(&mut page);
        self.offer_undo(&mut page);
        let mut acts = Vec::new();
        self.lists(&mut page, cx, &mut acts);
        for act in acts {
            self.act(act);
        }
        PageFrame::default()
    }

    /// "in 20m tea", "at 17:30 call mum", and what that comes to while it is typed.
    fn quick_add(&mut self, page: &mut Ui) {
        let width = page.available_width();
        let box_id = egui::Id::unique("reminders-quick");
        let response = page.add(
            TextInput::new(&mut self.page.typed)
                .id(box_id)
                .hint("in 20m take the bread out, at 17:30 call the garage, tomorrow at 9 …   (Enter)")
                .name("New reminder")
                .width(width),
        );
        let typed = self.page.typed.trim();
        if typed.is_empty() {
            return;
        }
        // the palette's words are not needed here
        let read = parse_quick(typed, now()).or_else(|| parse_quick(&format!("remind me {typed}"), now()));
        let words = match &read {
            Some((when, title)) => {
                let day = day_name(when.date(), now().date());
                format!("{title}: {day} at {}", when.strftime("%H:%M"))
            }
            None => "Say when and what: “in 1h 30m stretch” or “at 9:15 stand-up”.".to_owned(),
        };
        page.add(Text::new(words).px(12.0).tone(if read.is_some() { Tone::Accent } else { Tone::Muted }));
        let enter = response.lost_focus() && page.input(|i| i.key_pressed(egui::Key::Enter));
        if enter {
            response.request_focus();
            if let Some((when, title)) = read {
                self.add_quick(&title, "", when, "");
                self.page.typed.clear();
            }
        }
    }

    fn offer_undo(&mut self, page: &mut Ui) {
        let Some((rem, at)) = &self.page.deleted else { return };
        let gone = at.elapsed();
        if gone >= UNDO_FOR {
            self.page.deleted = None;
            return;
        }
        page.ctx().request_repaint_after(UNDO_FOR - gone);
        let title = text(rem, "title", "").to_owned();
        let back = page.horizontal(|ui| {
            ui.add(Text::new(format!("Deleted “{title}”.")).px(12.0).tone(Tone::Muted));
            ui.add(Button::ghost("Undo")).clicked()
        });
        if back.inner
            && let Some((rem, _)) = self.page.deleted.take()
        {
            self.services.send(Request::ReminderEdit(Edit::Add(rem)));
        }
    }

    fn lists(&mut self, page: &mut Ui, cx: &UiCx<'_>, acts: &mut Vec<Act>) {
        let list = items(cx.settings);
        let at = now();
        let Some(state) = self.state.as_ref() else { return };
        if list.is_empty() {
            let mut room = page.new_child(UiBuilder::new().max_rect(page.available_rect_before_wrap()));
            let empty = EmptyState::new(IconShape::Alarm, "No reminders yet")
                .text("Type one above, or make one that comes back every day or week.")
                .button(Button::primary("New reminder"));
            if empty.show(&mut room).is_some() {
                self.page.start_new(None);
            }
            return;
        }
        let mut coming: Vec<(DateTime, &Value)> =
            list.iter().filter_map(|rem| Some((state.due_of(rem, at)?, rem))).collect();
        coming.sort_by_key(|(due, _)| *due);
        let snooze = whole(cx.settings, "snooze_minutes", 10);
        egui::ScrollArea::vertical().id_salt("reminders-page").auto_shrink([false, false]).show(page, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let mut day = None;
            for (due, rem) in &coming {
                if day.replace(due.date()) != Some(due.date()) {
                    heading(ui, &day_name(due.date(), at.date()));
                }
                let mut notes = vec![describe(rem)];
                if state.snoozed_until(&id_of(rem)).is_some() {
                    notes.push("put off".to_owned());
                }
                if state.skipped(&id_of(rem)).is_some_and(|skip| skip > at) {
                    notes.push("one left out".to_owned());
                }
                row(
                    ui,
                    rem,
                    &due.strftime("%H:%M").to_string(),
                    &notes.join(" · "),
                    Some((*due, snooze)),
                    acts,
                );
            }
            let rest: Vec<&Value> =
                list.iter().filter(|rem| !coming.iter().any(|(_, c)| id_of(c) == id_of(rem))).collect();
            if !rest.is_empty() {
                heading(ui, "Done, switched off or without a time");
            }
            for rem in rest {
                let last = state.last(&id_of(rem)).filter(|_| !flag(rem, "enabled", true));
                let mut words = describe(rem);
                if let Some(last) = last.filter(|_| flag(rem, "quick", false)) {
                    words = format!("{words} · went off {}", last.strftime("%-d %b %H:%M"));
                }
                row(ui, rem, "", &words, None, acts);
            }
            ui.add_space(16.0);
        });
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Edit(rem) => self.page.editing = Some((rem, false)),
            Act::On(mut rem, on) => {
                rem["enabled"] = json!(on);
                self.services.send(Request::ReminderEdit(Edit::Add(rem)));
            }
            Act::Later(rem, until) => {
                let minutes = (until - now()).total(jiff::Unit::Minute).unwrap_or(10.0).ceil() as i64;
                if let Some(state) = self.state.as_mut() {
                    state.snooze(&rem, now(), minutes.max(1));
                    state.save();
                }
            }
            Act::Skip(rem, due) => {
                if next_due(&rem, due).is_none() {
                    // there is no later one to wait for
                    self.act(Act::On(rem, false));
                    return;
                }
                if let Some(state) = self.state.as_mut() {
                    state.skip(&rem, due);
                    state.save();
                }
            }
            Act::Delete(rem) => {
                self.services.send(Request::ReminderEdit(Edit::Remove(id_of(&rem))));
                self.page.deleted = Some((rem, std::time::Instant::now()));
            }
        }
        self.check_at = std::time::Instant::now();
    }

    /// The form of one reminder in place of the lists.
    fn edit(&mut self, page: &mut Ui, cx: &UiCx<'_>) {
        let Some((rem, new)) = self.page.editing.clone() else { return };
        let (mut save, mut cancel) = (false, false);
        let title = if new { "New reminder" } else { "Edit reminder" };
        page_header(page, title, "", |ui| {
            save = ui.add(Button::primary("Save")).clicked();
            cancel = ui.add(Button::ghost("Cancel")).clicked();
        });
        let (mut preview, mut browse) = (None, None);
        let mut list = [rem];
        let id = id_of(&list[0]);
        egui::ScrollArea::vertical().id_salt("reminders-form").auto_shrink([false, false]).show(page, |ui| {
            ui.set_max_width(620.0);
            form(ui, &mut list, Some(&id), &cx.choices, now(), &mut preview, &mut browse);
            ui.add_space(16.0);
        });
        if let Some(rem) = preview {
            self.inbox.push(Cmd::Preview(rem));
        }
        if let Some(id) = browse {
            let request = dialogs::Request::new("Choose a sound")
                .folder(Some(lum_core::paths::user_home()))
                .filter("Audio", &["wav", "mp3", "ogg", "flac", "m4a"]);
            let inbox = self.inbox.clone();
            dialogs::open_file(request, move |path| {
                if let Some(path) = path {
                    inbox.push(Cmd::Sound(id, path));
                }
            });
        }
        let keys = page.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        save |= crate::dialog::enter_saves(page.ctx());
        let [rem] = list;
        if cancel || (keys && !save) {
            self.page.editing = None;
        } else if save {
            self.services.send(Request::ReminderEdit(Edit::Add(rem)));
            self.check_at = std::time::Instant::now();
            self.page.editing = None;
        } else {
            self.page.editing = Some((rem, new));
        }
    }
}

fn heading(ui: &mut Ui, words: &str) {
    ui.add_space(8.0);
    ui.add(caps(words).px(10.5).spacing(0.12).tone(Tone::Muted));
}

/// `next`: when it goes off, and by how many minutes "Later" puts it off.
fn row(
    ui: &mut Ui,
    rem: &Value,
    time: &str,
    words: &str,
    next: Option<(DateTime, i64)>,
    acts: &mut Vec<Act>,
) {
    let title = match text(rem, "title", "") {
        "" => "(untitled)",
        title => title,
    };
    let mut on = flag(rem, "enabled", true);
    crate::widgets::card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !time.is_empty() {
                ui.add(Text::new(time).px(15.0).mono().medium());
                ui.add_space(4.0);
            }
            let room = (ui.available_width() - 210.0).max(60.0);
            ui.allocate_ui_with_layout(vec2(room, 34.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 2.0;
                let tone = if on || next.is_some() { Tone::Primary } else { Tone::Muted };
                ui.add(Text::new(title).px(13.5).medium().tone(tone).elide());
                ui.add(Text::new(words).px(11.5).tone(Tone::Muted).elide());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let small =
                    |icon: IconShape, tip: String| IconButton::shape(icon).size(28.0).ghost().tooltip(tip);
                if ui.add(Switch::new(&mut on, "").name(format!("{title} is on"))).changed() {
                    acts.push(Act::On(rem.clone(), on));
                }
                ui.add_space(4.0);
                if ui.add(small(IconShape::Bin, format!("Delete {title}"))).clicked() {
                    acts.push(Act::Delete(rem.clone()));
                }
                if ui.add(small(IconShape::Edit, format!("Edit {title}"))).clicked() {
                    acts.push(Act::Edit(rem.clone()));
                }
                let Some((due, minutes)) = next else { return };
                if ui.add(small(IconShape::Next, format!("Leave out {time}: {title}"))).clicked() {
                    acts.push(Act::Skip(rem.clone(), due));
                }
                if ui.add(small(IconShape::Clock, format!("{minutes} minutes later: {title}"))).clicked()
                    && let Ok(until) = due.checked_add(minutes.minutes())
                {
                    acts.push(Act::Later(rem.clone(), until));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_by_name() {
        let today = jiff::civil::date(2026, 12, 31);
        assert_eq!(day_name(today, today), "Today");
        assert_eq!(day_name(jiff::civil::date(2027, 1, 1), today), "Tomorrow");
        assert_eq!(day_name(jiff::civil::date(2027, 1, 2), today), "Saturday 2 January 2027");
    }
}
