//! What the app does for the everyday tools: hotkeys they own, the requests they make, their overlay pages,
//! their rows in the palette and their lines in the tray's tooltip.

use std::time::{Duration, Instant};

use lum_core::APP_NAME;
use lum_core::dashboard::MODULE_ICONS;
use lum_core::module::Notifier;
use lum_platform::hotkeys;
use lum_platform::tray::MenuItem;
use lum_ui::Request;

use super::App;

/// How often the tray's tooltip is made again while a timer runs.
const TOOLTIP_EVERY: Duration = Duration::from_secs(15);

impl App {
    /// Registers the hotkeys of every module that runs, as its `binds` say.
    pub(super) fn register_module_hotkeys(&mut self) {
        for key in self.host.keys() {
            self.hotkeys.unregister_all(key);
        }
        self.hotkeys.unregister_all(lum_ui::MY_KEYS);
        let mut refused = Vec::new();
        let holds: Vec<_> = self
            .host
            .running_refs()
            .filter_map(|m| Some((m.key(), m.title(), m.hold_setting()?)))
            .map(|(key, title, setting)| {
                let combo = self.settings.get_str(&format!("{key}.{setting}")).unwrap_or_default().to_owned();
                (key, title, combo)
            })
            .collect();
        for (owner, title, combo) in holds {
            if let Err(e) = self.hotkeys.register_hold(owner, &combo, true) {
                self.notifier.notify(
                    title,
                    &format!("Hold key '{combo}' not usable ({e}); using toggle mode instead."),
                    4000,
                );
                self.note_refused(&format!("{title}: hold {combo}"), &e);
                refused.push((owner, e));
            }
        }
        for (owner, reason) in refused {
            self.host.each_running("refusing a hold key", |m| {
                if m.key() == owner {
                    m.hold_event(lum_ui::HoldEvent::Refused(reason.clone()));
                }
            });
        }
        let mut wanted = Vec::new();
        let mut fixed = Vec::new();
        let mut custom = Vec::new();
        for module in self.host.running_refs() {
            fixed.extend(module.fixed_binds().into_iter().map(|b| (module.key(), b)));
            custom.extend(module.custom_binds());
            for bind in module.binds() {
                let combo =
                    self.settings.get_str(&format!("{}.{}", module.key(), bind.setting)).unwrap_or_default();
                wanted.push((module.key(), module.title(), bind, combo.to_owned()));
            }
        }
        for (owner, bind) in fixed {
            let options =
                hotkeys::Options { non_consuming: bind.non_consuming, ..hotkeys::Options::default() };
            if let Err(e) = self.hotkeys.register(owner, &bind.combo, bind.id, bind.label, options) {
                tracing::warn!("{owner}: {} not registered: {e}", bind.combo);
            }
        }
        for (owner, title, bind, combo) in wanted {
            let result =
                self.hotkeys.register(owner, &combo, bind.id, bind.label, hotkeys::Options::default());
            if let Err(e) = result
                && !combo.is_empty()
            {
                self.notifier.notify(title, &format!("{} hotkey not registered: {e}", bind.label), 4000);
                self.note_refused(&format!("{title}: {}", bind.label), &e);
            }
        }
        // your own keybinds come last, so they never take keys from a module
        for bind in custom {
            let label = if bind.always {
                format!("{}  (works while other keys are held)", bind.name)
            } else {
                bind.name.clone()
            };
            let options = hotkeys::Options { always: bind.always, ..hotkeys::Options::default() };
            let result = self.hotkeys.register(lum_ui::MY_KEYS, &bind.combo, &bind.id, &label, options);
            if let Err(e) = result
                && !bind.combo.is_empty()
            {
                let keys = hotkeys::pretty(&bind.combo, hotkeys::Os::current());
                let text = format!("{keys} ({}) not bound: {e}", bind.name);
                self.notifier.notify(lum_ui::keybinds::TITLE, &text, 4000);
                self.note_refused(&format!("your keybind {}", bind.name), &e);
            }
        }
    }

    /// Every hotkey registered, with who owns it, for the Keybinds panel.
    fn hotkey_rows(&self) -> Vec<lum_ui::HotkeyRow> {
        let mut rows: Vec<lum_ui::HotkeyRow> = self
            .hotkeys
            .listing()
            .into_iter()
            .map(|l| {
                let owner = hotkeys::in_use_of(&l.owner).unwrap_or(&l.owner);
                let owner_title = match owner {
                    "launcher" => APP_NAME.to_owned(),
                    "dashboard" => "Dashboard".to_owned(),
                    "automation" => "Automation".to_owned(),
                    "themes" => "Themes".to_owned(),
                    lum_ui::MY_KEYS => "My keybinds".to_owned(),
                    other => self.host.title(other).unwrap_or(other).to_owned(),
                };
                lum_ui::HotkeyRow {
                    combo: l.combo,
                    owner: l.owner,
                    label: l.label,
                    owner_title,
                    refused: String::new(),
                }
            })
            .collect();
        // your own ones that were refused: without them in the list there was no way to change or remove them
        let refused = self.refused_keys.borrow();
        for bind in self.host.running_refs().flat_map(|m| m.custom_binds()) {
            let combo = hotkeys::normalize(&bind.combo);
            let listed =
                rows.iter().any(|r| r.owner == lum_ui::MY_KEYS && hotkeys::normalize(&r.combo) == combo);
            if listed || combo.is_empty() {
                continue;
            }
            let names =
                [format!("your keybind {}", bind.name), hotkeys::pretty(&combo, hotkeys::Os::current())];
            let why = refused.iter().rev().find(|(what, _)| names.contains(what)).map(|(_, why)| why.clone());
            rows.push(lum_ui::HotkeyRow {
                combo,
                owner: lum_ui::MY_KEYS.to_owned(),
                label: bind.name,
                owner_title: "My keybinds".to_owned(),
                refused: why.unwrap_or_else(|| "something else has these keys".to_owned()),
            });
        }
        rows
    }

    /// Every running module's actions, as ("notes:new", "Notes: New note").
    fn tool_rows(&self) -> Vec<(String, String)> {
        self.actions
            .all()
            .iter()
            .filter_map(|r| {
                let title = self.host.title(&r.owner)?;
                Some((r.full_id(), format!("{title}: {}", r.action.label)))
            })
            .collect()
    }

    /// A key a module owns was pressed.
    pub(super) fn module_hotkey(&mut self, owner: &str, id: &str) {
        let failed = self.host.each_running("handling a hotkey", |m| {
            if m.key() == owner {
                m.bind_pressed(id);
            }
        });
        for key in failed {
            self.module_failed(key);
        }
    }

    /// A module's hold key went down, came up or was interrupted.
    pub(super) fn module_hold(&mut self, owner: &str, event: lum_ui::HoldEvent) {
        let failed = self.host.each_running("handling a hold key", |m| {
            if m.key() == owner {
                m.hold_event(event.clone());
            }
        });
        for key in failed {
            self.module_failed(key);
        }
    }

    pub(super) fn module_released(&mut self, owner: &str, combo: &str, known: bool) {
        let failed = self.host.each_running("handling let-go keys", |m| {
            if m.key() == owner {
                m.keys_released(combo, known);
            }
        });
        for key in failed {
            self.module_failed(key);
        }
    }

    pub(super) fn module_failed(&mut self, key: &'static str) {
        if let Some(text) = self.with_modules(|host, cx, actions| host.report_fault(key, cx, actions)) {
            self.notifier.toast("Luminescent error", &text, 6000);
        }
    }

    /// Answers what the modules asked for since the last pass.
    pub(super) fn handle_requests(&mut self) {
        for request in self.services.take() {
            match request {
                Request::HideOverlay => self.hide_overlay(),
                Request::ClearScreen => {
                    self.overlay.hide_at_once();
                    self.palette.close();
                    self.waker.wake();
                }
                Request::OpenSettings(section) => self.open_settings(&section),
                Request::Notify { title, text, ms } => self.notifier.notify(&title, &text, ms),
                Request::Toast { title, text, ms } => self.notifier.toast(&title, &text, ms),
                Request::ToastWith { title, text, ms, actions } => {
                    let actions: Vec<(&str, &str)> =
                        actions.iter().map(|(w, a)| (w.as_str(), a.as_str())).collect();
                    if actions.is_empty() {
                        self.notifier.toast(&title, &text, ms);
                    } else {
                        self.notifier.offer(true, &title, &text, ms, &actions);
                    }
                }
                Request::Emit { name, text } => self.emit(&name, &text),
                Request::Usage { kind, key, label } => self.usage.record(&kind, &key, &label),
                Request::Activity { kind, label, secs } => self.usage.activity(&kind, &label, secs, None),
                Request::StatusChanged => self.refresh_tray(),
                Request::TodoReminder(sync) => self.todo_reminder(&sync),
                Request::OpenPage(page) => self.open_overlay(&page),
                Request::ReminderEdit(edit) => self.edit_reminders(&edit),
                Request::ApplyTheme(id) => self.apply_theme(&id),
                Request::RunItem(id) => self.run_dashboard_item(&id, None),
                Request::OpenNote(id) => {
                    self.host.each_running("opening a note", |m| {
                        m.show_note(&id);
                    });
                }
                Request::StartTimer { ms, label } => {
                    self.host.each_running("starting a timer", |m| {
                        m.start_timer(ms, &label);
                    });
                }
                Request::SystemNotice { title, text, ms } => {
                    lum_platform::notify::show(&title, &text, ms, None)
                }
                Request::SendKeys { combo, release_modifiers } => {
                    if release_modifiers {
                        self.hotkeys.release_modifiers();
                    }
                    self.hotkeys.send(&combo);
                }
                Request::Entries(reply) => reply.send(self.ring_entries()),
                Request::RunEntry(entry) => self.run_ring_entry(&entry),
                Request::Wallpaper { path, monitor } => self.put_wallpaper(path, monitor),
                Request::WallpaperMonitors(reply) => {
                    let walls = self.theme_desktop.as_ref().map(lum_desktop::ThemeDesktop::wallpapers);
                    std::thread::spawn(move || {
                        // the page is on screen: its next frame finds the answer
                        reply.send(walls.is_some_and(|w| w.can_pick_monitor()));
                    });
                }
                Request::ThemeWallpaper(path) => {
                    let mut theme = self.themes.active().clone();
                    theme.set("wallpaper", serde_json::json!(path));
                    let text = format!("{} brings this wallpaper from now on.", theme.name());
                    self.themes.update_theme(theme);
                    self.theme_events();
                    self.notifier.notify("Wallpapers", &text, 3000);
                }
                Request::ThemeFromPicture { name, roles, wallpaper } => {
                    if let Some(id) = self.themes.from_colours(&name, &roles) {
                        if let Some(mut theme) = self.themes.get(&id).cloned() {
                            theme.set("wallpaper", serde_json::json!(wallpaper));
                            self.themes.update_theme(theme);
                        }
                        self.apply_theme(&id);
                        let text =
                            format!("New theme \u{201c}{name}\u{201d} (Themes page to rename or change it).");
                        self.notifier.notify("Wallpapers", &text, 3000);
                    }
                }
                Request::KeepOption { key, value } => {
                    self.host.each_running("keeping an option", |m| m.keep_option(&key, &value));
                }
                Request::SetSetting { key, value } => {
                    self.settings.set(&key, value);
                    if let Err(e) = self.settings.save_quiet() {
                        tracing::warn!("could not save {key}: {e}");
                    }
                }
                Request::ThemeAccent(colour) => self.accent_from_colour(&colour),
                Request::ThemeFromColour { colour, light } => self.theme_from_colour(&colour, light),
                Request::Atlas(call) => self.atlas_call(&call),
                Request::DashboardBoxes(reply) => {
                    let boxes = self
                        .dashboard
                        .tabs()
                        .iter()
                        .filter(|t| !t.is_tools() && t.kind() == "items")
                        .map(|t| (t.id().to_owned(), t.title().to_owned()))
                        .collect();
                    reply.send(boxes);
                }
                Request::DashboardAdd { tab, item } => self.dashboard_add(tab, item),
                Request::Hotkeys(reply) => reply.send(self.hotkey_rows()),
                Request::Tools(reply) => reply.send(self.tool_rows()),
                Request::RunAction(id) => {
                    let answer = self.run_action(&id);
                    if let Some(error) = answer.strip_prefix("error: ") {
                        self.notifier.notify(APP_NAME, error, 4000);
                    }
                }
                Request::SuspendKeys(on) => self.hotkeys.set_suspended(on),
                Request::Level { key, title, text, level } => {
                    self.notifier.progress(key, &title, &text, Some(level));
                }
                Request::Working { key, title, text, ms } => {
                    self.notifier.keyed(key, &title, &text, None, ms);
                }
                Request::WorkDone(key) => self.notifier.finish(key),
                Request::GameMode(on) => self.game_mode_changed(on),
                Request::ToolKeys { owner, binds } => self.tool_keys(owner, binds),
                Request::WatchRelease { owner, combo: Some(combo) } => {
                    self.release_watcher = Some(owner);
                    self.hotkeys.watch_release(Some(&combo));
                }
                Request::WatchRelease { owner, combo: None } => {
                    if self.release_watcher == Some(owner) {
                        self.release_watcher = None;
                        self.hotkeys.watch_release(None);
                    }
                }
                Request::Caelestia(ask) => self.caelestia_ask(ask),
                Request::SaveSetting { key, value } => {
                    self.settings.set(&key, value);
                    if let Err(e) = self.settings.save_quiet() {
                        tracing::warn!("could not save {key}: {e}");
                    }
                    let section = key.split('.').next().unwrap_or_default().to_owned();
                    self.settings_saved(&[section]);
                }
            }
        }
    }

    /// What can go on the quick ring: all of the palette but every single option of Settings, and your own keybinds.
    fn ring_entries(&self) -> Vec<lum_ui::palette::Entry> {
        let mut out = self.palette_entries();
        out.retain(|e| !e.id.starts_with("set:") && e.kind != "window" && !e.id.starts_with("act:ring:"));
        for bind in self.host.running_refs().flat_map(|m| m.custom_binds()) {
            let hint = hotkeys::pretty(&bind.combo, hotkeys::Os::current());
            out.push(lum_ui::palette::Entry::new(format!("key:{}", bind.id), &bind.name, hint, "key"));
        }
        out
    }

    fn run_ring_entry(&mut self, entry: &lum_ui::palette::Entry) {
        match entry.id.strip_prefix("key:") {
            Some(id) => {
                self.host.each_running("running a keybind", |m| m.bind_pressed(id));
            }
            None => self.run_palette_entry(entry),
        }
    }

    /// The keys a module has while it is in use. A refusal is nothing to interrupt anyone for: it comes back with every
    /// use, and the tool works without them.
    fn tool_keys(&mut self, owner: &str, binds: Vec<lum_ui::FixedBind>) {
        let owner = hotkeys::in_use_owner(owner);
        self.hotkeys.unregister_all(&owner);
        for b in binds {
            let options = hotkeys::Options { keep: true, ..hotkeys::Options::default() };
            if let Err(e) = self.hotkeys.register(&owner, &b.combo, b.id, b.label, options) {
                tracing::debug!("{owner}: {} not registered: {e}", b.combo);
            }
        }
    }

    /// The Prompt Log's "Save to Dashboard…": the item goes into its box, or a new "Commands" box.
    fn dashboard_add(&mut self, tab: Option<String>, item: serde_json::Map<String, serde_json::Value>) {
        // adding saves the dashboard and the boxes draw from the store, so nothing else is needed
        let before = self.dashboard.snapshot();
        let tab = tab.unwrap_or_else(|| self.dashboard.add_tab("Commands", 96, 136, "", ""));
        self.dashboard.add_item(&tab, item, -1);
        let steps = self.settings.get_f64("dashboard.undo_steps").unwrap_or(50.0).max(0.0) as usize;
        self.dashboard.record(before, "Added an item", None, steps);
    }

    /// The colour picker's "Use as the theme's accent".
    fn accent_from_colour(&mut self, colour: &str) {
        let Some(rgb) = lum_theme::Rgb::parse(colour) else { return };
        let id = self.themes.active_id().to_owned();
        self.themes.set_accent(&id, rgb);
        self.theme_events();
        let name = self.themes.active().name().to_owned();
        self.notifier.notify("Colour Picker", &format!("{} is now the accent of {name}.", rgb.hex()), 2500);
    }

    /// The colour picker's "New dark (or light) theme from it": made and switched to.
    fn theme_from_colour(&mut self, colour: &str, light: bool) {
        let Some(rgb) = lum_theme::Rgb::parse(colour) else { return };
        let theme = self.themes.from_accent(rgb, light, &format!("Picked {}", rgb.hex()));
        self.apply_theme(theme.id());
        self.notifier.notify(
            "Colour Picker",
            &format!("New theme “{}” (Themes page to rename or change it).", theme.name()),
            3000,
        );
    }

    /// Another module changed the list of reminders: it is stored where Settings keeps it, and the Settings page
    /// is told so its next save does not put the old list back.
    fn edit_reminders(&mut self, edit: &lum_calc::reminder::Edit) {
        let mut list = self
            .settings
            .get("reminders.items")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        lum_calc::reminder::apply_edit(&mut list, edit, jiff::ZonedDateTime::now().date());
        self.settings.set("reminders.items", serde_json::Value::Array(list));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not save the reminders: {e}");
        }
    }

    /// A to-do item's due date changed: Reminders keeps its reminder in step. With Reminders off there is
    /// nobody to remind, which is said once, when a date that would have reminded is set.
    pub(super) fn todo_reminder(&mut self, sync: &lum_core::notes::TodoSync) {
        let mut handled = false;
        self.host.each_running("setting a to-do reminder", |m| handled |= m.todo_reminder(sync));
        if !handled && matches!(sync, lum_core::notes::TodoSync::Set { .. }) {
            self.notifier.notify(
                "Notes",
                "Reminders is turned off, so this due date will not remind you.",
                4000,
            );
        }
    }

    /// Lines for the tray's tooltip: running timers, unless Settings leaves them out of it.
    pub(crate) fn tooltip_lines(&self) -> Vec<String> {
        if !self.settings.get_bool("ui.tray_timers", true) {
            return Vec::new();
        }
        self.status_lines()
    }

    /// Running timers, for the overlay.
    pub(crate) fn status_lines(&self) -> Vec<String> {
        self.host.running_refs().flat_map(|m| m.status_lines()).collect()
    }

    /// Makes the tooltip again every so often while there is something counting in it.
    pub(super) fn tooltip_deadline(&mut self) -> Option<Instant> {
        if self.tooltip_lines().is_empty() {
            self.tooltip_at = None;
            return None;
        }
        let due = *self.tooltip_at.get_or_insert_with(|| Instant::now() + TOOLTIP_EVERY);
        if Instant::now() >= due {
            self.tooltip_at = Some(Instant::now() + TOOLTIP_EVERY);
            self.refresh_tray();
        }
        self.tooltip_at
    }

    /// The modules' own entries in the tray menu: their actions (`Settings → General → Tray menu → actions`)
    /// and their own submenus, such as the colour picker's recent colours (`colours`).
    pub(super) fn module_tray_items(&self, actions: bool, colours: bool) -> Vec<MenuItem> {
        self.host
            .running_refs()
            .flat_map(|m| {
                let icon = module_icon(m.key());
                let rows = if actions { m.tray_actions() } else { Vec::new() };
                let rows = rows.into_iter().map(move |(id, label)| {
                    MenuItem::action(&format!("act:{}:{id}", m.key()), format!("{icon}  {label}"))
                });
                let extra = if colours { m.tray_menu() } else { Vec::new() };
                rows.chain(extra).collect::<Vec<_>>()
            })
            .collect()
    }

    /// Tray → Modules: every module with an Enabled tick, its hotkeys and a way to its settings (Python's
    /// `_modules_menu`; every module is built in, so none can fail to load).
    pub(super) fn modules_tray_menu(&self) -> MenuItem {
        let schema = self.settings.schema();
        let items: Vec<MenuItem> = self
            .host
            .keys()
            .into_iter()
            .map(|key| {
                let title = self.host.title(key).unwrap_or(key);
                let mut sub = vec![MenuItem::Check {
                    id: format!("mod-on:{key}"),
                    text: "Enabled".to_owned(),
                    checked: self.host.is_running(key),
                }];
                let keys: Vec<MenuItem> = schema
                    .sections
                    .iter()
                    .filter(|s| s.key == key)
                    .flat_map(|s| &s.fields)
                    .filter(|f| f.kind == lum_core::settings::FieldType::Hotkey)
                    .filter_map(|f| {
                        let combo =
                            self.settings.get_str(&format!("{key}.{}", f.key)).filter(|c| !c.is_empty())?;
                        let pretty = hotkeys::pretty(combo, hotkeys::Os::current());
                        Some(MenuItem::Action {
                            id: String::new(),
                            text: format!("{}:  {pretty}", f.label),
                            enabled: false,
                        })
                    })
                    .collect();
                if !keys.is_empty() {
                    sub.push(MenuItem::Separator);
                    sub.extend(keys);
                }
                sub.push(MenuItem::Separator);
                sub.push(MenuItem::action(&format!("mod-settings:{key}"), "Settings…"));
                MenuItem::Sub { text: format!("{}  {title}", module_icon(key)), items: sub }
            })
            .collect();
        MenuItem::Sub { text: "⚙  Modules".to_owned(), items }
    }

    /// The rows the modules add to the palette whatever is typed.
    pub(super) fn module_palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        self.host.running_refs().flat_map(|m| m.palette_entries()).collect()
    }

    /// A row a module made: the module that owns it runs it.
    pub(super) fn run_module_row(&mut self, id: &str) {
        let services = self.services.clone();
        let failed = self.host.each_running("running a palette row", |m| {
            m.run_palette(id, &services);
        });
        for key in failed {
            self.module_failed(key);
        }
    }

    /// A page that failed while drawing: the module's own state for it is dropped.
    pub(super) fn reset_module_page(&mut self, page: &str) {
        self.host.each_running("resetting a page", |m| {
            if m.page_key() == Some(page) {
                m.reset_page();
            }
        });
    }
}

fn module_icon(key: &str) -> &'static str {
    MODULE_ICONS.iter().find(|(k, _)| *k == key).map_or("", |(_, i)| *i)
}
