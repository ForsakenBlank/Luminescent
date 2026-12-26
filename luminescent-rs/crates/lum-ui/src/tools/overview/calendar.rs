//! The Calendar page: a month with a dot on every day that has something, and the chosen day's events and tasks
//! from Atlas (as of the last sync) with Luminescent's own reminders. Events and tasks are made in Atlas.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CursorIcon, Id, Key, Rect, Role, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use lum_calc::calendar::{self, Calendar, Item, Kind};
use serde_json::Value;

use super::{Env, Out, page_key, returning};
use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::theme::Tokens;
use crate::tools::draw;
use crate::widgets::{Button, EmptyState, IconButton, IconShape};

const NARROW: f32 = 760.0;
const CELL: (f32, f32) = (56.0, 50.0);

/// A day button is 56 px wide, narrower when the room is.
fn cell_width(room: f32) -> f32 {
    ((room - 6.0 * 4.0) / 7.0).min(CELL.0).max(30.0)
}
const WEEKDAYS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];

/// What was worked out for the month and day on show; made again when either changes or the page comes back.
#[derive(Debug)]
struct Cache {
    month: Date,
    day: Date,
    weeks: Vec<[Date; 7]>,
    /// What is on each day of the grid, up to three: a colour of its own, and what it is.
    dots: Vec<Vec<(Option<String>, Kind)>>,
    agenda: Vec<Item>,
    /// The days of the chosen week with what is on them, for the week view.
    week: Vec<(Date, Vec<Item>)>,
    events: usize,
    tasks: usize,
    last_sync_ms: i64,
}

/// Atlas's calendar as it was read, with the time of its file.
type Kept = Arc<Mutex<Option<(SystemTime, Arc<Calendar>)>>>;

#[derive(Debug, Default)]
pub struct CalendarPage {
    /// The month and day picked; none follows today, so the page does not open on yesterday tomorrow.
    month: Option<Date>,
    day: Option<Date>,
    cache: Option<Cache>,
    /// Something changed, so the cache has to be made again. What it holds is shown until then.
    stale: bool,
    coming: Option<Receiver<Cache>>,
    kept: Kept,
    pass: Option<u64>,
}

/// The stored calendar, read again only when the file changed.
fn read(file: &Path, kept: &Kept) -> Arc<Calendar> {
    let time = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(time), Some((of, calendar))) = (time, kept.as_ref())
        && time == *of
    {
        return calendar.clone();
    }
    let calendar = Arc::new(Calendar::load(file));
    *kept = time.map(|time| (time, calendar.clone()));
    calendar
}

fn work_out(
    month: Date,
    day: Date,
    calendar: &Calendar,
    reminders: Option<&[Value]>,
    daily_dots: bool,
) -> Cache {
    let tz = TimeZone::system();
    let weeks = calendar::month_weeks(month);
    let busy = |d: &Date| {
        // one that comes every half hour, or every day, would put a dot on every day there is
        calendar::items_on(*d, calendar, reminders, &tz)
            .into_iter()
            .filter(|i| !i.is_constant() && (daily_dots || !i.daily))
            .map(|i| (i.colour, i.kind))
            .take(3)
            .collect()
    };
    Cache {
        month,
        day,
        dots: weeks.iter().flatten().map(busy).collect(),
        weeks,
        week: calendar::week_of(day)
            .into_iter()
            .map(|d| {
                let mut items = calendar::items_on(d, calendar, reminders, &tz);
                items.retain(|i| !i.is_constant());
                (d, items)
            })
            .collect(),
        agenda: calendar::items_on(day, calendar, reminders, &tz),
        events: calendar.events.len(),
        tasks: calendar.tasks.len(),
        last_sync_ms: calendar.last_sync_ms,
    }
}

impl CalendarPage {
    /// Works out the page on a thread: the stored calendar can be large, and a month is 43 lists of what is on.
    fn refresh(&mut self, ctx: &egui::Context, env: &Env<'_>) {
        let month = self.month.unwrap_or(env.today.first_of_month());
        let day = self.day.unwrap_or(env.today);
        let reminders = env.reminders.map(<[Value]>::to_vec);
        let (file, kept) = (env.atlas_on.then(|| env.atlas_file.clone()), self.kept.clone());
        let daily = env.daily_dots;
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("calendar".into()).spawn(move || {
            let calendar = file.map_or_else(Default::default, |file| read(&file, &kept));
            if tx.send(work_out(month, day, &calendar, reminders.as_deref(), daily)).is_ok() {
                ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start the calendar thread: {e}");
        }
        // nearly always it is there at once, and then nothing flickers
        match rx.recv_timeout(Duration::from_millis(4)) {
            Ok(cache) => (self.cache, self.coming) = (Some(cache), None),
            Err(_) => self.coming = Some(rx),
        }
    }

    pub(super) fn is_reading(&self) -> bool {
        self.stale || self.coming.is_some()
    }

    fn arrived(&mut self) {
        if let Some(cache) = self.coming.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.cache = Some(cache);
            self.coming = None;
        }
    }

    fn step_month(&mut self, months: i32, today: Date) {
        let month = self.month.unwrap_or(today.first_of_month());
        self.month =
            month.checked_add(i64::from(months).months()).ok().map(Date::first_of_month).or(Some(month));
        self.stale = true;
    }

    fn pick(&mut self, day: Date) {
        self.day = Some(day);
        if self.month.is_none_or(|m| m.month() != day.month() || m.year() != day.year()) {
            self.month = Some(day.first_of_month());
        }
        self.stale = true;
    }

    fn step_day(&mut self, days: i64, today: Date) {
        let day = self.day.unwrap_or(today);
        self.pick(day.checked_add(days.days()).unwrap_or(day));
    }

    fn back_to_today(&mut self) {
        (self.month, self.day) = (None, None);
        self.stale = true;
    }

    /// The arrows move the day, Page Up and Page Down the month, and T goes back to today.
    fn keys(&mut self, ui: &Ui, today: Date) {
        let ours = [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::PageUp,
            Key::PageDown,
            Key::T,
        ];
        let Some(key) = page_key(ui, &ours) else { return };
        match key {
            Key::ArrowLeft => self.step_day(-1, today),
            Key::ArrowRight => self.step_day(1, today),
            Key::ArrowUp => self.step_day(-7, today),
            Key::ArrowDown => self.step_day(7, today),
            Key::PageUp | Key::PageDown => {
                let day = self.day.unwrap_or(today);
                let month = if key == Key::PageUp { -1i64 } else { 1 };
                self.pick(day.checked_add(month.months()).unwrap_or(day));
            }
            _ => self.back_to_today(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rect: Rect, env: &mut Env<'_>, out: &mut Out) -> PageFrame {
        if returning(ui.ctx(), &mut self.pass) {
            if !env.remember_day {
                (self.month, self.day) = (None, None);
            }
            self.stale = true;
        }
        self.keys(ui, env.today);
        if std::mem::take(&mut self.stale) {
            self.refresh(ui.ctx(), env);
        }
        self.arrived();
        let tokens = Tokens::of(ui.ctx());
        let p = &tokens.p;
        let today = env.today;
        let narrow = rect.width() < NARROW;
        let pad = if narrow { 12.0 } else { 24.0 };
        let area = Rect::from_min_max(rect.min + vec2(pad, 16.0), rect.max - vec2(pad, 18.0));
        let shown = self.cache.as_ref();
        let month = shown.map_or(today.first_of_month(), |c| c.month);
        let day = shown.map_or(today, |c| c.day);

        let title = if env.week_view {
            format!("Week {}, {}", day.iso_week_date().week(), day.strftime("%B %Y"))
        } else {
            month.strftime("%B %Y").to_string()
        };
        let controls_w = if narrow { area.width() } else { 480.0 };
        let title_room = if narrow { area.width() } else { area.width() - controls_w };
        let size = if narrow { crate::theme::scale::SECTION } else { crate::theme::scale::TITLE };
        let galley = draw::line(ui, &title, size, Weight::SemiBold, false, p.text_primary, title_room);
        ui.painter().galley(
            pos2(area.min.x, area.min.y + if narrow { 7.0 } else { 3.0 }),
            galley,
            p.text_primary,
        );
        // in a small box the buttons go on a line of their own under the month
        let controls = if narrow {
            Rect::from_min_max(pos2(area.min.x, area.min.y + 34.0), pos2(area.max.x, area.min.y + 68.0))
        } else {
            Rect::from_min_max(pos2(area.max.x - controls_w, area.min.y), pos2(area.max.x, area.min.y + 34.0))
        };
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(controls).layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        bar.spacing_mut().item_spacing.x = 8.0;
        let sync = if env.atlas_on {
            Button::primary("Sync with Atlas")
        } else {
            Button::ghost("Set up Atlas Sync…")
        };
        if bar.add(sync).clicked() {
            out.open_settings = Some("atlas_sync".to_owned());
        }
        let (after, before) =
            if env.week_view { ("Week after", "Week before") } else { ("Month after", "Month before") };
        if bar.add(IconButton::new("›").size(30.0).font_px(14.0).tooltip(after)).clicked() {
            if env.week_view { self.step_day(7, today) } else { self.step_month(1, today) }
        }
        if bar.add(Button::ghost("Today")).clicked() {
            self.back_to_today();
        }
        if bar.add(IconButton::new("‹").size(30.0).font_px(14.0).tooltip(before)).clicked() {
            if env.week_view { self.step_day(-7, today) } else { self.step_month(-1, today) }
        }
        let views = if narrow { ["M", "W"] } else { ["Month", "Week"] };
        if let Some(view) = crate::widgets::segmented(&mut bar, &views, usize::from(env.week_view)) {
            out.save = Some(("ui.calendar_view", ["month", "week"][view].to_owned()));
        }

        let body_top = area.min.y + if narrow { 80.0 } else { 48.0 };
        let body = Rect::from_min_max(pos2(area.min.x, body_top), area.max);
        let numbers = if env.week_numbers { WEEK_W } else { 0.0 };
        let cell_w = cell_width(body.width() - 8.0 - numbers);
        let grid_w = (cell_w + 4.0) * 7.0 - 4.0;
        let (mut picked, mut remind) = (None, false);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let Some(cache) = self.cache.as_ref() else { return PageFrame::default() };
        if env.week_view {
            picked = week(&mut child, body, cache, day, today, &tokens);
        } else if narrow {
            egui::ScrollArea::vertical().id_salt("lum-calendar-stacked").auto_shrink([false, false]).show(
                &mut child,
                |ui| {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(body.width() - 8.0, self.left_height(cache, grid_w, env)),
                        Sense::hover(),
                    );
                    picked = self.left(ui, r, cache, month, day, today, env, cell_w, &tokens);
                    let (agenda, _) = ui.allocate_exact_size(
                        vec2(body.width() - 8.0, agenda_height(cache, day, today) + 8.0),
                        Sense::hover(),
                    );
                    remind |= paint_agenda(ui, agenda, cache, day, today, env.reminders.is_some(), &tokens);
                },
            );
        } else {
            let left = Rect::from_min_size(body.min, vec2((grid_w + numbers).max(420.0), body.height()));
            picked = self.left(&mut child, left, cache, month, day, today, env, cell_w, &tokens);
            let right = Rect::from_min_max(pos2(left.max.x + 24.0, body.min.y), body.max);
            let mut agenda_ui = ui.new_child(UiBuilder::new().max_rect(right));
            agenda_ui.set_clip_rect(right.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical().id_salt("lum-calendar-agenda").auto_shrink([false, false]).show(
                &mut agenda_ui,
                |ui| {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(right.width() - 8.0, agenda_height(cache, day, today)),
                        Sense::hover(),
                    );
                    remind |= paint_agenda(ui, r, cache, day, today, env.reminders.is_some(), &tokens);
                },
            );
        }
        if remind {
            out.new_reminder = Some(day);
        }
        if let Some(day) = picked {
            self.pick(day);
        }
        PageFrame::default()
    }

    fn left_height(&self, cache: &Cache, _grid_w: f32, _env: &Env<'_>) -> f32 {
        20.0 + cache.weeks.len() as f32 * (CELL.1 + 4.0) + 20.0 + 40.0
    }

    #[allow(clippy::too_many_arguments)]
    fn left(
        &self,
        ui: &mut Ui,
        rect: Rect,
        cache: &Cache,
        month: Date,
        day: Date,
        today: Date,
        env: &Env<'_>,
        cell_w: f32,
        tokens: &Tokens,
    ) -> Option<Date> {
        let p = &tokens.p;
        let mut picked = None;
        let grid_w = (cell_w + 4.0) * 7.0 - 4.0;
        let left = rect.min.x + if env.week_numbers { WEEK_W } else { 0.0 };
        for (i, name) in WEEKDAYS.iter().enumerate() {
            let g = draw::caps(ui, name, 9.5, p.text_muted);
            let cx = left + i as f32 * (cell_w + 4.0) + cell_w / 2.0;
            ui.painter().galley(pos2(cx - g.size().x / 2.0, rect.min.y + 4.0), g, p.text_muted);
        }
        let mut n = 0;
        for (r, week) in cache.weeks.iter().enumerate() {
            if env.week_numbers {
                let number = week[0].iso_week_date().week().to_string();
                let g = ui.painter().layout_no_wrap(
                    number,
                    tokens.font(10.5, Weight::Regular, true),
                    p.text_muted,
                );
                let y = rect.min.y + 20.0 + r as f32 * (CELL.1 + 4.0) + 10.0;
                ui.painter().galley(pos2(rect.min.x, y), g, p.text_muted);
            }
            for (c, d) in week.iter().enumerate() {
                let cell = Rect::from_min_size(
                    pos2(left + c as f32 * (cell_w + 4.0), rect.min.y + 20.0 + r as f32 * (CELL.1 + 4.0)),
                    vec2(cell_w, CELL.1),
                );
                let dots = cache.dots.get(n).map(Vec::as_slice).unwrap_or_default();
                n += 1;
                let (selected, is_today, other) = (*d == day, *d == today, d.month() != month.month());
                let name = format!("{}", d.strftime("%A %-d %B"));
                let response = ui.interact(
                    cell,
                    Id::unique(("lum-calendar-day", cell.min.x as i32, cell.min.y as i32)),
                    Sense::click(),
                );
                response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name.clone()));
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let fill = if selected {
                    p.primary_muted
                } else if response.hovered() {
                    p.bg_card_hover
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(cell, tokens.p.chip(10.0), fill);
                if is_today {
                    ui.painter().rect_stroke(
                        cell,
                        10.0,
                        Stroke::new(1.0, p.primary),
                        egui::StrokeKind::Inside,
                    );
                }
                let colour = if selected || is_today {
                    p.primary_text
                } else if other {
                    p.text_muted
                } else {
                    p.text_primary
                };
                let weight = if is_today { Weight::SemiBold } else { Weight::Regular };
                let number = ui.painter().layout_no_wrap(
                    d.day().to_string(),
                    tokens.font(14.0, weight, false),
                    colour,
                );
                ui.painter().galley(
                    pos2(cell.center().x - number.size().x / 2.0, cell.min.y + 8.0),
                    number,
                    colour,
                );
                let first = cell.center().x - (dots.len().saturating_sub(1)) as f32 * 3.5;
                for (i, (own, kind)) in dots.iter().enumerate() {
                    let at = pos2(first + i as f32 * 7.0, cell.max.y - 11.0);
                    let dot = item_colour(own.as_deref(), *kind, p);
                    if *kind == Kind::Done {
                        ui.painter().circle_stroke(at, 2.2, Stroke::new(1.0, dot));
                    } else {
                        ui.painter().circle_filled(at, 2.5, dot);
                    }
                }
                if response.clicked() {
                    picked = Some(*d);
                }
            }
        }
        let y = rect.min.y + 20.0 + cache.weeks.len() as f32 * (CELL.1 + 4.0) + 8.0;
        let line = if !env.atlas_on {
            "Turn on Atlas Sync (Settings → Atlas Sync) to see Atlas's calendar here.".to_owned()
        } else if cache.last_sync_ms > 0 {
            let at = jiff::Timestamp::from_millisecond(cache.last_sync_ms)
                .map(|t| {
                    t.to_zoned_datetime(TimeZone::system()).datetime().strftime("%d %b %H:%M").to_string()
                })
                .unwrap_or_default();
            format!("{} events and {} tasks from Atlas · last synced {at}", cache.events, cache.tasks)
        } else {
            "Not synced with Atlas yet. Press Sync with Atlas, then connect from Atlas → Sync.".to_owned()
        };
        let galley = draw::wrapped(ui, &line, 11.0, p.text_muted, grid_w.max(rect.width().min(420.0)));
        ui.painter().galley(pos2(rect.min.x, y), galley, p.text_muted);
        picked
    }
}

/// Seven days beside each other with everything on them, or under each other where there is no room.
fn week(ui: &mut Ui, body: Rect, cache: &Cache, day: Date, today: Date, tokens: &Tokens) -> Option<Date> {
    let stacked = body.width() < 620.0;
    let mut picked = None;
    egui::ScrollArea::vertical().id_salt("lum-calendar-week").auto_shrink([false, false]).show(ui, |ui| {
        let room = body.width() - 10.0;
        let gap = 8.0;
        let width = if stacked { room } else { (room - 6.0 * gap) / 7.0 };
        let height = |items: &[Item]| WEEK_HEAD + items.len().max(1) as f32 * WEEK_ROW + 8.0;
        let all = if stacked {
            cache.week.iter().map(|(_, items)| height(items) + gap).sum()
        } else {
            cache.week.iter().map(|(_, items)| height(items)).fold(body.height() - 4.0, f32::max)
        };
        let (area, _) = ui.allocate_exact_size(vec2(room, all), Sense::hover());
        let mut y = area.min.y;
        for (i, (d, items)) in cache.week.iter().enumerate() {
            let column = if stacked {
                let r = Rect::from_min_size(pos2(area.min.x, y), vec2(width, height(items)));
                y = r.max.y + gap;
                r
            } else {
                Rect::from_min_size(area.min + vec2(i as f32 * (width + gap), 0.0), vec2(width, all))
            };
            if week_day(ui, column, *d, items, (*d == day, *d == today), tokens) {
                picked = Some(*d);
            }
        }
    });
    picked
}

const WEEK_W: f32 = 26.0;
const WEEK_HEAD: f32 = 44.0;
const WEEK_ROW: f32 = 40.0;

fn week_day(
    ui: &mut Ui,
    rect: Rect,
    d: Date,
    items: &[Item],
    (selected, is_today): (bool, bool),
    tokens: &Tokens,
) -> bool {
    let p = &tokens.p;
    let response = ui.interact(rect, Id::unique(("lum-calendar-week-day", d.to_string())), Sense::click());
    let name = d.strftime("%A %-d %B").to_string();
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name.clone()));
    let fill = if selected { p.primary_muted } else { p.bg_card };
    ui.painter().rect_filled(rect, tokens.rs(), fill);
    let edge = if is_today { p.primary } else { p.border };
    ui.painter().rect_stroke(rect, tokens.rs(), Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let tone = if is_today { p.primary_text } else { p.text_primary };
    let head = draw::caps(ui, &d.strftime("%a").to_string().to_uppercase(), 9.5, p.text_muted);
    let at = rect.min + vec2(10.0, 12.0);
    let number_x = at.x + head.size().x + 8.0;
    ui.painter().galley(at + vec2(0.0, 3.0), head, p.text_muted);
    let number =
        ui.painter().layout_no_wrap(d.day().to_string(), tokens.font(15.0, Weight::SemiBold, false), tone);
    ui.painter().galley(pos2(number_x, at.y - 2.0), number, tone);
    for (i, item) in items.iter().enumerate() {
        let top = rect.min.y + WEEK_HEAD + i as f32 * WEEK_ROW;
        let colour = item_colour(item.colour.as_deref(), item.kind, p);
        let bar = Rect::from_min_size(pos2(rect.min.x + 10.0, top), vec2(3.0, WEEK_ROW - 8.0));
        ui.painter().rect_filled(bar, 1.5, colour);
        let room = rect.width() - 28.0;
        let when = draw::line(ui, &item.when, 10.0, Weight::Regular, true, p.text_muted, room);
        ui.painter().galley(pos2(rect.min.x + 19.0, top), when, p.text_muted);
        let done = if item.kind == Kind::Done { p.text_muted } else { p.text_primary };
        let title = draw::line(ui, &item.title, 12.0, Weight::Regular, false, done, room);
        ui.painter().galley(pos2(rect.min.x + 19.0, top + 14.0), title, done);
        let row = Rect::from_min_size(pos2(rect.min.x, top), vec2(rect.width(), WEEK_ROW));
        ui.interact(row, response.id.with(i), Sense::hover())
            .on_hover_text(format!("{}  {}", item.when, item.title));
    }
    response.clicked()
}

/// The colour of something on a day, in the grid and in the list beside it.
fn item_colour(own: Option<&str>, kind: Kind, p: &crate::theme::Palette) -> Color32 {
    own.and_then(draw::hex).unwrap_or(match kind {
        Kind::Event => p.primary,
        Kind::Task | Kind::Done => p.text_secondary,
        Kind::Reminder => p.primary_text,
    })
}

fn day_title(day: Date, today: Date) -> String {
    let relative = if day == today {
        Some("Today")
    } else if today.checked_add(1.day()).is_ok_and(|d| d == day) {
        Some("Tomorrow")
    } else if today.checked_sub(1.day()).is_ok_and(|d| d == day) {
        Some("Yesterday")
    } else {
        None
    };
    let long = day.strftime("%A %d %B").to_string().replace(" 0", " ");
    match relative {
        Some(word) => format!("{word} · {long}"),
        None => long,
    }
}

const AGENDA_ROW: f32 = 46.0;

fn agenda_height(cache: &Cache, _day: Date, _today: Date) -> f32 {
    28.0 + cache.agenda.len().max(1) as f32 * AGENDA_ROW
}

/// `add`: Reminders is on, so one can be made for the day. Gives back whether that was asked for.
fn paint_agenda(
    ui: &mut Ui,
    rect: Rect,
    cache: &Cache,
    day: Date,
    today: Date,
    add: bool,
    tokens: &Tokens,
) -> bool {
    let p = &tokens.p;
    let title =
        draw::line(ui, &day_title(day, today), 13.0, Weight::SemiBold, false, p.text_primary, rect.width());
    ui.painter().galley(rect.min, title, p.text_primary);
    let mut asked = false;
    if add && day >= today {
        let at = Rect::from_min_size(pos2(rect.max.x - 104.0, rect.min.y - 5.0), vec2(104.0, 26.0));
        let button = Button::ghost("+ Reminder");
        asked = ui.put(at, button).on_hover_text("A new reminder on this day").clicked();
    }
    if cache.agenda.is_empty() {
        let below = Rect::from_min_max(rect.min + vec2(0.0, 24.0), rect.max);
        EmptyState::new(IconShape::Calendar, "Nothing on this day")
            .show(&mut ui.new_child(UiBuilder::new().max_rect(below)));
        return asked;
    }
    for (i, item) in cache.agenda.iter().enumerate() {
        let r = Rect::from_min_size(
            rect.min + vec2(0.0, 28.0 + i as f32 * AGENDA_ROW),
            vec2(rect.width(), AGENDA_ROW - 6.0),
        );
        let row =
            ui.interact(r, Id::unique(("lum-calendar-row", r.min.x as i32, r.min.y as i32)), Sense::hover());
        row.widget_info(|| {
            WidgetInfo::labeled(Role::ListItem, true, format!("{} {}", item.when, item.title))
        });
        draw::card(ui, r, tokens);
        let colour = item_colour(item.colour.as_deref(), item.kind, p);
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(r.min.x + 14.0, r.center().y), vec2(4.0, 22.0)),
            2.0,
            colour,
        );
        let when = ui.painter().layout_no_wrap(
            item.when.clone(),
            tokens.font(11.5, Weight::Regular, true),
            p.text_secondary,
        );
        ui.painter().galley(pos2(r.min.x + 28.0, r.center().y - when.size().y / 2.0), when, p.text_secondary);
        let kind = draw::caps(ui, item.kind.label(), 9.0, p.text_muted);
        let kind_x = r.max.x - 12.0 - kind.size().x;
        ui.painter().galley(pos2(kind_x, r.center().y - kind.size().y / 2.0), kind, p.text_muted);
        let left = r.min.x + 28.0 + 64.0 + 12.0;
        let done = item.kind == Kind::Done;
        let mut job = LayoutJob::single_section(
            item.title.clone(),
            TextFormat {
                font_id: tokens.font(13.0, Weight::Regular, false),
                color: if done { p.text_muted } else { p.text_primary },
                strikethrough: if done { Stroke::new(1.0, p.text_muted) } else { Stroke::NONE },
                ..Default::default()
            },
        );
        job.wrap.max_width = (kind_x - left - 8.0).max(8.0);
        job.wrap.max_rows = 1;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(left, r.center().y - galley.size().y / 2.0), galley, p.text_primary);
    }
    asked
}
