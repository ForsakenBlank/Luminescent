//! The Dashboard's side of the app: running items and groups, their hotkeys, the tray and palette entries, and
//! what the page asks for after a frame (`DashboardStore` and the parts of `Launcher.py` that touch it).

use std::collections::HashMap;
use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant};

use lum_core::dashboard::{MODULE_ICONS, ToolSource};
use lum_core::module::Notifier;
use lum_platform::hotkeys::{self, Os};
use lum_platform::runner;
use lum_platform::tray::MenuItem;
use lum_ui::dashboard::{Hints, Out};
use serde_json::Value;

use super::App;

/// How long the overlay has to finish hiding before an item it launched starts (as the Python app waits).
const AFTER_HIDING: Duration = Duration::from_millis(150);
/// How often running items are checked while any are left.
const CHECK_EVERY: Duration = Duration::from_millis(1500);
/// After this many uses the tips of a toolbar go behind a "?".
const HINT_KNOWN: i64 = 6;

/// "Run 12 times, last Tue 14:30", with the date once that is a week ago.
fn runs_in_words(n: i64, last: &str, now: jiff::civil::DateTime) -> String {
    let times = if n == 1 { "Run once".to_owned() } else { format!("Run {n} times") };
    let Ok(at) = last.parse::<jiff::civil::DateTime>() else { return times };
    let days = at.date().until(now.date()).map_or(0, |span| span.get_days());
    let when = match days {
        0 => at.strftime("today %H:%M"),
        1..=6 => at.strftime("%a %H:%M"),
        _ => at.strftime("%-d %B"),
    };
    format!("{times}, last {when}")
}

#[derive(Debug)]
struct Due {
    at: Instant,
    id: String,
    args: Option<String>,
    /// One of a group: it waits while another one of it is asking for its arguments.
    of_group: bool,
}

/// The processes the dashboard started and the runs that wait for their turn (a group's next item).
#[derive(Debug, Default)]
pub struct Running {
    procs: HashMap<String, Vec<Child>>,
    due: Vec<Due>,
    check_at: Option<Instant>,
    /// An item is asking for its arguments.
    asking: bool,
}

impl Running {
    /// Whether the item has a process left. It is looked at every second and a half, so the dot on the row
    /// goes out a moment after the program ends.
    pub fn is_running(&self, id: &str) -> bool {
        self.procs.contains_key(id)
    }

    /// When something has to happen next (a run that is due, or a look at the running processes).
    pub fn deadline(&self) -> Option<Instant> {
        self.due.iter().filter(|d| !(self.asking && d.of_group)).map(|d| d.at).chain(self.check_at).min()
    }

    /// Forgets processes that ended; true if any did.
    fn reap(&mut self) -> bool {
        let before: usize = self.procs.values().map(Vec::len).sum();
        for list in self.procs.values_mut() {
            list.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        }
        self.procs.retain(|_, list| !list.is_empty());
        self.check_at = (!self.procs.is_empty()).then(|| Instant::now() + CHECK_EVERY);
        before != self.procs.values().map(Vec::len).sum::<usize>()
    }
}

impl App {
    /// Each module's actions, for the Tools tab of a new dashboard.
    pub(super) fn tool_sources(&self) -> Vec<ToolSource> {
        let mut sources: Vec<ToolSource> = Vec::new();
        for registered in self.actions.all() {
            let icon = MODULE_ICONS.iter().find(|(k, _)| *k == registered.owner).map_or("", |(_, i)| *i);
            let entry = (registered.action.id.clone(), registered.action.label.clone());
            match sources.iter_mut().find(|s| s.key == registered.owner) {
                Some(s) => s.actions.push(entry),
                None => sources.push(ToolSource {
                    key: registered.owner.clone(),
                    icon: icon.to_owned(),
                    actions: vec![entry],
                }),
            }
        }
        sources
    }

    /// Item hotkeys, for every board whether or not the overlay is open.
    pub(super) fn register_dashboard_hotkeys(&mut self) {
        self.hotkeys.unregister_all("dashboard");
        let mut problems = Vec::new();
        let items: Vec<(String, String, String)> = self
            .dashboard
            .all_tabs()
            .flat_map(|(_, t)| {
                t.items()
                    .filter(|i| i.runnable() && !i.hotkey().is_empty())
                    .map(|i| (i.id().to_owned(), i.name().to_owned(), i.hotkey().to_owned()))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (id, name, combo) in items {
            let label = format!("run {name}");
            if let Err(e) =
                self.hotkeys.register("dashboard", &combo, &id, &label, hotkeys::Options::default())
            {
                problems.push(format!("{name}: {e}"));
            }
        }
        if !problems.is_empty() {
            self.notifier.notify("Dashboard hotkeys", &problems.join("\n"), 4000);
        }
        self.dashboard.take_hotkeys_stale();
        // the Settings page checks its hotkeys against these without touching the store it is drawn from
        self.dashboard_keys = self.dashboard.hotkey_users("", &|c| hotkeys::keys::normalize(c));
        self.refresh_tray();
    }

    /// Runs an item: a program, file, folder, link or command, a Luminescent action, or every item of a group.
    pub fn run_dashboard_item(&mut self, iid: &str, args: Option<String>) {
        if self.dashboard.find_item(iid).is_none_or(|(_, item)| !item.runnable()) {
            return;
        }
        if let Err((title, why)) = self.try_dashboard_item(iid, args) {
            self.notifier.notify(&title, &why, 4000);
        }
    }

    /// The same without a card: gives back a title and why it did not work.
    pub(super) fn try_dashboard_item(
        &mut self,
        iid: &str,
        args: Option<String>,
    ) -> Result<(), (String, String)> {
        let Some((_, item)) = self.dashboard.find_item(iid) else {
            return Err(("Dashboard".into(), "that item is gone".into()));
        };
        if !item.runnable() {
            return Err((item.name().to_owned(), "that is not something to run".into()));
        }
        let (name, path, action, cwd) =
            (item.name().to_owned(), item.path().to_owned(), item.action().to_owned(), item.cwd().to_owned());
        let (kind, ask, admin, terminal) =
            (item.kind().to_owned(), item.ask_args(), item.admin(), item.terminal());
        let (own_args, group) =
            (item.args().to_owned(), item.group().iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        self.usage.record("items", iid, &name);
        if self.overlay.is_open() {
            self.count_runs();
        }
        self.usage.activity(
            "run",
            if name.is_empty() { if path.is_empty() { "item" } else { &path } } else { &name },
            None,
            None,
        );
        self.emit("dashboard.item_run", &name);
        if kind == "group" {
            return self.run_group(iid, &name, group);
        }
        if !action.is_empty() {
            let answer = self.run_action(&action);
            return answer.strip_prefix("error: ").map_or(Ok(()), |e| Err((name, e.to_owned())));
        }
        if args.is_none() && ask {
            self.ask_arguments(iid, if name.is_empty() { &path } else { &name }, &own_args);
            return Ok(());
        }
        let args = args.unwrap_or(own_args);
        let title = if name.is_empty() { "Dashboard".to_owned() } else { name.clone() };
        let terminal_setting = self.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned();
        let expanded = runner::expand(&path);
        if terminal && !path.trim().is_empty() && !Path::new(&expanded).exists() && !path.contains("://") {
            let line = format!("{} {args}", path.trim()).trim().to_owned();
            let home = if cwd.is_empty() { "~".to_owned() } else { cwd };
            let result =
                runner::open_terminal(Path::new(&runner::expand(&home)), &line, "", &terminal_setting);
            runner::log_command(&self.paths.data_file("command_log.txt"), &line);
            return result.map(|_| ()).map_err(|e| (title, e));
        }
        let options = runner::Options {
            use_terminal: self.settings.get_bool("dashboard.use_terminal", true),
            keep_open: self.settings.get_bool("dashboard.keep_open", true),
            python: self.settings.get_str("dashboard.python_path").unwrap_or_default().to_owned(),
            terminal: String::new(),
            preferred_terminal: terminal_setting,
            cwd,
            admin,
            no_shell: false,
        };
        match runner::launch(&path, &args, &name, &options, &self.paths.data_file("command_log.txt")) {
            Err(e) => return Err((title, e)),
            Ok(Some(child)) => {
                self.dash.procs.entry(iid.to_owned()).or_default().push(child);
                self.dash.check_at.get_or_insert_with(|| Instant::now() + CHECK_EVERY);
                self.waker.wake();
            }
            Ok(None) => {}
        }
        Ok(())
    }

    fn run_group(&mut self, own: &str, name: &str, ids: Vec<String>) -> Result<(), (String, String)> {
        let title = if name.is_empty() { "Group" } else { name }.to_owned();
        let ids: Vec<String> = ids.into_iter().filter(|i| i != own).collect();
        let had = ids.len();
        let ids: Vec<String> = ids.into_iter().filter(|i| self.dashboard.find_item(i).is_some()).collect();
        if ids.is_empty() && had > 0 {
            return Err((
                title,
                "The items of this group are gone (right-click → Edit… to pick others).".into(),
            ));
        }
        if ids.is_empty() {
            return Err((title, "This group has no items yet (right-click → Edit…).".into()));
        }
        let delay = self.group_delay();
        let now = Instant::now();
        for (n, id) in ids.into_iter().enumerate() {
            self.dash.due.push(Due { at: now + delay * n as u32, id, args: None, of_group: true });
        }
        self.waker.wake();
        Ok(())
    }

    /// An item that wants its arguments each time asks in a dialog of its own, since the overlay may be closed.
    fn ask_arguments(&mut self, iid: &str, name: &str, default: &str) {
        if self.ask_args.is_some() {
            self.ask_next.push_back((iid.to_owned(), name.to_owned(), default.to_owned()));
            return;
        }
        self.dash.asking = true;
        let dialog = lum_ui::dialog::AskDialog::ask_text(
            egui::Id::unique("lum-ask-args"),
            name,
            &format!("Arguments for {name}:"),
            default,
        );
        let screens = lum_ui::window::screens();
        let screen = lum_ui::window::cursor_screen(&screens)
            .or((!screens.is_empty()).then_some(0))
            .map(|i| screens[i].clone());
        self.ask_args = Some((iid.to_owned(), lum_ui::dialog::DialogWindow::new(dialog, screen)));
        self.waker.wake();
    }

    pub fn stop_dashboard_item(&mut self, iid: &str) {
        let mut stopped = 0;
        for child in self.dash.procs.get_mut(iid).into_iter().flatten() {
            stopped += usize::from(runner::stop(child));
        }
        if stopped > 0 {
            let name = self.dashboard.find_item(iid).map(|(_, i)| i.name().to_owned()).unwrap_or_default();
            self.notifier.notify(if name.is_empty() { "Dashboard" } else { &name }, "Stopped.", 1500);
        }
        self.dash.check_at = Some(Instant::now() + Duration::from_millis(500));
    }

    /// Starts what is due (a group's next item, an item the overlay hid for) and drops finished processes.
    pub(super) fn dashboard_tick(&mut self) {
        let now = Instant::now();
        // one at a time: an item of a group that asks for its arguments holds up the ones after it
        while let Some(i) =
            self.dash.due.iter().position(|d| d.at <= now && !(self.dash.asking && d.of_group))
        {
            let due = self.dash.due.remove(i);
            self.run_dashboard_item(&due.id, due.args);
        }
        if self.dash.check_at.is_some_and(|at| at <= now) && self.dash.reap() {
            self.waker.wake();
        }
        if self.dashboard.take_hotkeys_stale() {
            self.register_dashboard_hotkeys();
        }
    }

    /// The dialog for an item that asks for its arguments.
    pub(super) fn show_ask_args(&mut self, ctx: &egui::Context) {
        let Some((id, dialog)) = &mut self.ask_args else { return };
        match dialog.show(ctx) {
            lum_ui::dialog::Outcome::Open => {}
            lum_ui::dialog::Outcome::Accepted(_) => {
                let (id, text) = (id.clone(), dialog.dialog.text().to_owned());
                self.ask_args = None;
                self.run_dashboard_item(&id, Some(text));
                self.asked();
            }
            lum_ui::dialog::Outcome::Cancelled => {
                self.ask_args = None;
                self.asked();
            }
        }
    }

    /// A question about arguments was answered: the next one, or the rest of the group with its delay again.
    fn asked(&mut self) {
        if let Some((id, name, default)) = self.ask_next.pop_front() {
            self.ask_arguments(&id, &name, &default);
            return;
        }
        self.dash.asking = false;
        let delay = self.group_delay();
        let now = Instant::now();
        if let Some(late) = self.dash.due.iter().filter(|d| d.of_group).map(|d| d.at).min()
            && late < now + delay
        {
            let by = now + delay - late;
            for due in self.dash.due.iter_mut().filter(|d| d.of_group) {
                due.at += by;
            }
        }
        self.waker.wake();
    }

    fn group_delay(&self) -> Duration {
        let ms = self.settings.get_f64("dashboard.group_delay_ms").unwrap_or(400.0);
        Duration::from_millis(ms.max(0.0) as u64)
    }

    // ── the page ──────────────────────────────────────────────────────────

    /// The settings the page reads each frame.
    pub(super) fn dashboard_env_values(&self) -> (i64, String, String, bool) {
        (
            self.settings.get_f64("dashboard.snap").unwrap_or(8.0) as i64,
            self.settings.get_str("dashboard.tidy_style").unwrap_or("columns").to_owned(),
            self.settings.get_str("dashboard.tidy_order").unwrap_or("position").to_owned(),
            self.settings.get_bool("dashboard.show_icons", true),
        )
    }

    /// How often each item was run and when last, for the tips of the rows.
    pub(super) fn count_runs(&mut self) {
        self.run_stats.clear();
        if !self.settings.get_bool("dashboard.run_stats", true) {
            return;
        }
        let ids: Vec<String> = self
            .dashboard
            .all_tabs()
            .flat_map(|(_, tab)| tab.items().map(|i| i.id().to_owned()).collect::<Vec<_>>())
            .collect();
        let now = lum_core::clock::Clock::now(&lum_core::clock::SystemClock);
        for id in ids {
            if let Some((n, last)) = self.usage.used("items", &id) {
                self.run_stats.insert(id, runs_in_words(n, &last, now));
            }
        }
    }

    /// `ui.dock_hints`: the tips at the end of a toolbar are written out until the things they are about were done
    /// a few times.
    pub(super) fn dock_hints(&self, dock: &str) -> Hints {
        match self.settings.get_str("ui.dock_hints").unwrap_or("learn") {
            "always" => Hints::Shown,
            "never" => Hints::Never,
            _ if self.hints_used(dock) >= HINT_KNOWN => Hints::Folded,
            _ => Hints::Shown,
        }
    }

    fn hints_used(&self, dock: &str) -> i64 {
        self.settings.get("ui.dock_hints_used").and_then(|v| v.get(dock)).and_then(Value::as_i64).unwrap_or(0)
    }

    pub(super) fn hint_used(&mut self, dock: &str) {
        let n = self.hints_used(dock);
        if n >= HINT_KNOWN {
            return;
        }
        let mut used =
            self.settings.get("ui.dock_hints_used").and_then(Value::as_object).cloned().unwrap_or_default();
        used.insert(dock.to_owned(), (n + 1).into());
        self.settings.set("ui.dock_hints_used", Value::Object(used));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not save the toolbar's tips: {e}");
        }
    }

    /// What the page decided on the last frame: runs, stops, terminals, settings it changed.
    pub(super) fn dashboard_out(&mut self, out: Out) {
        let locks = out.lock_screen || out.power.is_some();
        if let Some(action) = out.power {
            let services = self.services.clone();
            std::thread::spawn(move || {
                std::thread::sleep(AFTER_HIDING);
                if let Err(text) = lum_platform::control::power(action) {
                    services.send(lum_ui::Request::Notify { title: "Dashboard".into(), text, ms: 5000 });
                }
            });
        }
        if out.lock_screen {
            // once the overlay has faded out: Caelestia blurs what is on screen behind its lock screen
            let services = self.services.clone();
            std::thread::spawn(move || {
                std::thread::sleep(AFTER_HIDING);
                services.send(lum_ui::Request::Caelestia(lum_ui::CaelestiaAsk::LockScreen));
            });
        }
        for (id, args) in out.run {
            self.dash.due.push(Due { at: Instant::now() + AFTER_HIDING, id, args, of_group: false });
        }
        for (id, args) in out.run_now {
            self.run_dashboard_item(&id, args);
        }
        for id in out.stop {
            self.stop_dashboard_item(&id);
        }
        for folder in out.terminal_here {
            let terminal = self.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned();
            if let Err(e) = runner::open_terminal(Path::new(&folder), "", "", &terminal) {
                self.notifier.notify("Terminal", &e, 4000);
            }
        }
        for path in out.reveal {
            let services = self.services.clone();
            lum_platform::apps::reveal_soon(path, move |text| {
                services.send(lum_ui::Request::Notify { title: "Dashboard".into(), text, ms: 4000 });
            });
        }
        for (title, text) in out.notify {
            self.notifier.notify(&title, &text, 2500);
        }
        if !out.settings.is_empty() {
            for (key, value) in out.settings {
                self.settings.set(&key, value);
            }
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not save the dashboard's settings: {e}");
            }
            self.overlay_config.snap = self.settings.get_f64("dashboard.snap").unwrap_or(8.0).max(1.0) as f32;
        }
        if let Some(on) = out.suspend_keys {
            self.hotkeys.set_suspended(on);
        }
        if let Some(name) = out.switched {
            self.emit("dashboard.switched", &name);
        }
        if let Some(page) = out.open_page {
            self.open_overlay(&page);
        }
        if out.hint_used {
            self.hint_used("dashboard");
        }
        // locking the screen needs the overlay gone whatever the setting says
        if out.hide_overlay && (locks || self.settings.get_bool("dashboard.close_after_run", true)) {
            self.hide_overlay();
        }
        if self.dashboard.take_hotkeys_stale() {
            self.register_dashboard_hotkeys();
        }
    }

    // ── palette and tray ───────────────────────────────────────────────────

    /// Every item that runs, for the palette (a Luminescent action is already listed by its module).
    pub(crate) fn dashboard_palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        let several = self.dashboard.board_count() > 1;
        let mut out = Vec::new();
        for (board, tab) in self.dashboard.all_tabs() {
            for item in tab.items().filter(|i| i.runnable() && i.action().is_empty()) {
                let place = if several {
                    format!("{} › {}", board.name(), tab.title())
                } else {
                    tab.title().to_owned()
                };
                let hint = if item.hotkey().is_empty() {
                    place
                } else {
                    format!("{place} · {}", hotkeys::pretty(item.hotkey(), Os::current()))
                };
                out.push(lum_ui::palette::Entry::new(
                    format!("item:{}", item.id()),
                    item.name(),
                    hint,
                    "item",
                ));
            }
        }
        out
    }

    /// The tray's Dashboard submenu: every board's boxes and their items, then "Edit the dashboard…".
    pub(super) fn dashboard_tray_menu(&self) -> Option<MenuItem> {
        let shown = self.settings.get_str_list("general.tray_items");
        if !self.settings.get_bool("dashboard.show_in_tray", true) || !shown.iter().any(|s| s == "dashboard")
        {
            return None;
        }
        let several = self.dashboard.board_count() > 1;
        let mut items = Vec::new();
        for board in self.dashboard.boards() {
            let mut boxes = Vec::new();
            for tab in board.tabs() {
                let mut rows: Vec<MenuItem> = tab
                    .items()
                    .filter(|i| i.kind() != "separator" && i.kind() != "heading")
                    .map(|i| {
                        let hint = if i.hotkey().is_empty() {
                            String::new()
                        } else {
                            format!("   ({})", hotkeys::pretty(i.hotkey(), Os::current()))
                        };
                        MenuItem::action(&format!("dash:{}", i.id()), format!("{}{hint}", i.name()))
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(MenuItem::Action {
                        id: "dash-empty".into(),
                        text: "(empty)".into(),
                        enabled: false,
                    });
                }
                boxes.push(MenuItem::Sub { text: tab.title().to_owned(), items: rows });
            }
            if several {
                items.push(MenuItem::Sub { text: board.name().to_owned(), items: boxes });
            } else {
                items.extend(boxes);
            }
        }
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("dash-edit", "Edit the dashboard…"));
        Some(MenuItem::Sub { text: "▦  Dashboard".to_owned(), items })
    }

    // ── apps over the overlay ──────────────────────────────────────────────

    /// An app started while the overlay is up (Super+E, a dashboard item…): it floats on top of the overlay.
    pub(super) fn foreign_opened(&mut self, addr: &str) {
        if !self.overlay.is_visible() || !self.settings.get_bool("ui.apps_over_overlay", true) {
            return;
        }
        if lum_ui::window::overlay_up() {
            // No window can be above a layer of the desktop, so the overlay makes way for the app instead.
            self.made_way_for = Some(addr.to_owned());
            self.hide_overlay();
            return;
        }
        if lum_platform::dialogs::any_open() {
            // our own file dialog: the overlay steps aside for it and comes back after
            return;
        }
        let screens = lum_ui::window::screens();
        let Some(screen) = lum_ui::window::cursor_screen(&screens).and_then(|i| screens.get(i)) else {
            return;
        };
        let r = screen.rect;
        self.desktop
            .float_foreign(addr, [r.min.x as i32, r.min.y as i32, r.width() as i32, r.height() as i32]);
        self.floated.push(addr.to_owned());
    }

    /// The overlay is gone: the windows put on top of it go back into the tiling layout.
    pub(super) fn unfloat_foreign(&mut self) {
        for addr in std::mem::take(&mut self.floated) {
            self.desktop.unfloat_foreign(&addr);
        }
    }

    pub(super) fn dashboard_repair(&mut self) {
        self.dashboard_ui.reset();
    }

    /// Saves the dashboard at quit.
    pub(super) fn dashboard_flush(&self) {
        self.dashboard.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::runs_in_words;

    #[test]
    fn runs_say_how_often_and_when() {
        let now = jiff::civil::date(2026, 12, 23).at(12, 0, 0, 0);
        assert_eq!(runs_in_words(1, "2026-12-23T09:05:00", now), "Run once, last today 09:05");
        assert_eq!(runs_in_words(12, "2026-12-22T14:30:00", now), "Run 12 times, last Tue 14:30");
        assert_eq!(runs_in_words(3, "2026-11-02T14:30:00", now), "Run 3 times, last 2 November");
        assert_eq!(runs_in_words(3, "", now), "Run 3 times");
    }
}
