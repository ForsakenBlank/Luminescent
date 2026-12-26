//! Hotkeys as Hyprland binds. Wayland gives no program a global keyboard hook, so every hotkey is a bind added
//! at runtime through our Lua table; when it fires, Hyprland writes the bind's id into our FIFO. Binds are put
//! back after a config reload, which throws away everything added at runtime.
//!
//! Hold keys are a press bind plus a release bind, both non-consuming so the key still reaches the focused
//! app. While one is down, the worker asks Hyprland every 100 ms whether it really still is.

use super::{Backend, Options, Signal, Wake, keys};
use crate::desktop::DesktopEvent;
use crossbeam_channel::{Receiver, Sender};
use lum_hypr::Hypr;
use lum_hypr::lua::BindOptions;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
enum Target {
    Combo(String),
    HoldPress(String),
    HoldRelease(String),
    /// Another modifier (or Tab) went down while this hold key is.
    OnTop {
        hold: String,
        name: &'static str,
    },
}

#[derive(Debug, Clone)]
struct Bind {
    keys: String,
    opts: BindOptions,
    target: Target,
}

enum Cmd {
    /// Binds these (all for one combo or hold key); `clash` asks to check the user's own binds first.
    Bind {
        binds: Vec<(String, Bind)>,
        clash: Option<(String, Vec<String>)>,
    },
    Unbind(Vec<String>),
    UnbindAll,
    Reinstall(Vec<(String, Bind)>),
    Watch(String),
    Unwatch(String),
    ResetWatches,
    WatchRelease(Option<String>),
    Send(String),
    Stop,
}

pub struct HyprKeys {
    tx: Sender<Cmd>,
    signals: Sender<Signal>,
    wake: Wake,
    binds: BTreeMap<String, Bind>,
    seq: u64,
    suspended: bool,
    held: Vec<String>,
}

impl HyprKeys {
    pub fn start(hypr: Hypr, signals: Sender<Signal>, wake: Wake) -> HyprKeys {
        let (tx, rx) = crossbeam_channel::unbounded();
        let worker = Worker {
            hypr,
            signals: signals.clone(),
            wake: wake.clone(),
            trusted: false,
            foreign: None,
            watches: HashMap::new(),
            release: None,
        };
        std::thread::Builder::new()
            .name("hypr-keys".into())
            .spawn(move || worker.run(rx))
            .expect("a thread can be started at launch");
        HyprKeys { tx, signals, wake, binds: BTreeMap::new(), seq: 0, suspended: false, held: Vec::new() }
    }

    fn signal(&self, s: Signal) {
        let _ = self.signals.send(s);
        (self.wake)();
    }

    fn new_bind(&mut self, keys: String, opts: BindOptions, target: Target) -> (String, Bind) {
        self.seq += 1;
        let id = format!("k{}", self.seq);
        let bind = Bind { keys, opts, target };
        self.binds.insert(id.clone(), bind.clone());
        (id, bind)
    }

    fn drop_where(&mut self, pred: impl Fn(&Target) -> bool) {
        let ids: Vec<String> =
            self.binds.iter().filter(|(_, b)| pred(&b.target)).map(|(id, _)| id.clone()).collect();
        for id in &ids {
            self.binds.remove(id);
        }
        if !ids.is_empty() && !self.suspended {
            let _ = self.tx.send(Cmd::Unbind(ids));
        }
    }

    fn bind(&self, binds: Vec<(String, Bind)>, clash: Option<(String, Vec<String>)>) {
        if !self.suspended {
            let _ = self.tx.send(Cmd::Bind { binds, clash });
        }
    }
}

/// What may go down while a lone modifier is held that means it is not held for itself: its name, its keys and the
/// modifier it is.
const ON_TOP: &[(&str, &[&str], Option<&str>)] = &[
    ("ctrl", &["Control_L", "Control_R"], Some("CTRL")),
    ("shift", &["Shift_L", "Shift_R"], Some("SHIFT")),
    ("windows", &["Super_L", "Super_R"], Some("SUPER")),
    ("alt", &["Alt_L", "Alt_R"], Some("ALT")),
    ("tab", &["Tab"], None),
];

const fn opts(release: bool, non_consuming: bool, ignore_mods: bool) -> BindOptions {
    BindOptions { release, non_consuming, ignore_mods, own_mods: 0 }
}

/// `keys` with these modifiers, and with each set of the other modifiers on top.
fn with_any_mods(mods: &[&str], key: &str) -> Vec<String> {
    let others: Vec<&str> = keys::HYPR_MODS.iter().copied().filter(|m| !mods.contains(m)).collect();
    (0..1_usize << others.len())
        .map(|set| {
            let more = others.iter().enumerate().filter(|(i, _)| set & (1 << i) != 0).map(|(_, m)| *m);
            mods.iter().copied().chain(more).chain([key]).collect::<Vec<_>>().join(" + ")
        })
        .collect()
}

/// How long after a config reload the binds that failed are tried once more.
const REINSTALL_WAIT: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 1 });

impl Backend for HyprKeys {
    fn add(&mut self, combo: &str, o: Options, check_clash: bool) {
        let mut keys_list = keys::to_hyprland(combo);
        let (mods, key) = keys::split(combo);
        // a bare modifier (the cheat sheet on "alt") fires on release, or it would eat every Alt shortcut
        let bare_mod = keys::is_modifier(combo);
        // hotkeys also reach the focused app, as the Windows hook does, unless Settings says to keep them
        let passes = bare_mod || o.non_consuming || o.always || (super::pass_keys() && !o.keep);
        let hmods: Vec<&str> = mods.iter().filter_map(|m| keys::hypr_modifier(m)).collect();
        let ks = keys::keysym(&key, keys::Os::Linux);
        let mut options = opts(bare_mod, passes, o.always && !bare_mod && hmods.is_empty());
        if o.always && !hmods.is_empty() && !ks.is_empty() {
            // Hyprland's ignore_mods drops the combo's own modifiers too, and it can not always say whether a
            // modifier is down: a plain F set off Ctrl+F. A bind for each set of modifiers matches exactly.
            keys_list = with_any_mods(&hmods, &ks);
            options.own_mods = keys::mask(&hmods);
        }
        let binds: Vec<(String, Bind)> = keys_list
            .iter()
            .map(|k| self.new_bind(k.clone(), options, Target::Combo(combo.to_owned())))
            .collect();
        let clash = check_clash.then(|| (combo.to_owned(), keys_list));
        self.bind(binds, clash);
    }

    fn remove(&mut self, combo: &str) {
        self.drop_where(|t| matches!(t, Target::Combo(c) if c == combo));
    }

    fn add_hold(&mut self, key: &str) {
        let mut binds = Vec::new();
        let press = || Target::HoldPress(key.to_owned());
        let release = || Target::HoldRelease(key.to_owned());
        for ks in keys::keysyms_of(key, keys::Os::Linux) {
            match keys::hypr_modifier(key) {
                // depending on timing Hyprland sees the modifier itself as held or not: bind both
                Some(m) => {
                    binds.push(self.new_bind(ks.clone(), opts(false, true, false), press()));
                    binds.push(self.new_bind(format!("{m} + {ks}"), opts(false, true, false), press()));
                    binds.push(self.new_bind(format!("{m} + {ks}"), opts(true, true, false), release()));
                    binds.push(self.new_bind(ks, opts(true, true, false), release()));
                }
                None => {
                    binds.push(self.new_bind(ks.clone(), opts(false, true, false), press()));
                    binds.push(self.new_bind(ks, opts(true, true, false), release()));
                }
            }
        }
        // Hyprland can not say whether another modifier is down, so it tells when one goes down on top of this one, and
        // Tab: Alt+Tab and Ctrl+Alt+… started drawing
        if let Some(m) = keys::hypr_modifier(key) {
            for (name, syms, other) in ON_TOP.iter().filter(|(_, _, other)| *other != Some(m)) {
                for ks in *syms {
                    // depending on timing the new one counts as held already
                    let mods = [Some(m.to_owned()), other.map(|o| format!("{m} + {o}"))];
                    for mods in mods.into_iter().flatten() {
                        let target = Target::OnTop { hold: key.to_owned(), name };
                        binds.push(self.new_bind(format!("{mods} + {ks}"), opts(false, true, false), target));
                    }
                }
            }
        }
        self.bind(binds, None);
    }

    fn remove_hold(&mut self, key: &str) {
        self.drop_where(|t| {
            matches!(t, Target::HoldPress(k) | Target::HoldRelease(k) | Target::OnTop { hold: k, .. } if k == key)
        });
        self.held.retain(|k| k != key);
        let _ = self.tx.send(Cmd::Unwatch(key.to_owned()));
    }

    fn suspend(&mut self, on: bool) {
        self.suspended = on;
        let _ = self.tx.send(if on {
            Cmd::UnbindAll
        } else {
            Cmd::Reinstall(self.binds.iter().map(|(id, b)| (id.clone(), b.clone())).collect())
        });
    }

    fn reset(&mut self) {
        self.held.clear();
        let _ = self.tx.send(Cmd::ResetWatches);
    }

    fn send(&self, combo: &str) {
        let _ = self.tx.send(Cmd::Send(combo.to_owned()));
    }

    fn release_modifiers(&self) {}

    fn watch_release(&mut self, combo: Option<&str>) {
        let _ = self.tx.send(Cmd::WatchRelease(combo.map(str::to_owned)));
    }

    fn desktop_event(&mut self, event: &DesktopEvent) {
        match event {
            DesktopEvent::Bind { id, at } => {
                let Some(bind) = self.binds.get(id) else { return };
                match bind.target.clone() {
                    Target::Combo(combo) => {
                        let by = combo.rsplit('+').next().unwrap_or(&combo).to_owned();
                        for hold in &self.held {
                            self.signal(Signal::Interrupt {
                                hold: hold.clone(),
                                by: by.clone(),
                                by_combo: Some(combo.clone()),
                            });
                        }
                        self.signal(Signal::Pressed { combo, at: *at });
                    }
                    Target::HoldPress(key) => {
                        if !self.held.contains(&key) {
                            self.held.push(key.clone());
                        }
                        let _ = self.tx.send(Cmd::Watch(key.clone()));
                        self.signal(Signal::HoldDown { key });
                    }
                    Target::OnTop { hold, name } => {
                        self.signal(Signal::Interrupt { hold, by: name.to_owned(), by_combo: None });
                    }
                    Target::HoldRelease(key) => {
                        self.held.retain(|k| *k != key);
                        let _ = self.tx.send(Cmd::Unwatch(key.clone()));
                        self.signal(Signal::HoldUp { key, missed: false });
                    }
                }
            }
            DesktopEvent::Reloaded if !self.suspended => {
                let all = self.binds.iter().map(|(id, b)| (id.clone(), b.clone())).collect();
                let _ = self.tx.send(Cmd::Reinstall(all));
            }
            _ => {}
        }
    }

    fn shutdown(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

struct Worker {
    hypr: Hypr,
    signals: Sender<Signal>,
    wake: Wake,
    /// Hyprland's `is_key_down()` answers "up" for keys it does not track (Alt, at least, on 0.56). Only once
    /// it has said "down" for something is an "up" believed; until then the answer is "don't know".
    trusted: bool,
    foreign: Option<(Instant, Vec<Value>)>,
    watches: HashMap<String, Instant>,
    /// A combo to report once its keys are let go, and whether it has been checked yet.
    release: Option<(String, bool)>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            let cmd = if self.watches.is_empty() && self.release.is_none() {
                rx.recv().ok()
            } else {
                // the cheat sheet's keys are checked every 50 ms, hold keys every 40 ms; only while watched.
                // Hyprland seldom sends the release bind of a lone modifier once a mouse button went down in
                // between (which is what drawing with Alt held does), so for Alt this check is how the release
                // is noticed, and it has to be quick for drawing to stop when the key comes up
                let every = if self.release.is_some() { 50 } else { 40 };
                match rx.recv_timeout(Duration::from_millis(every)) {
                    Ok(cmd) => Some(cmd),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                        if !self.watches.is_empty() {
                            self.check_holds();
                        }
                        self.check_release();
                        continue;
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => None,
                }
            };
            match cmd {
                None | Some(Cmd::Stop) => return,
                Some(cmd) => self.handle(cmd),
            }
        }
    }

    fn signal(&self, s: Signal) {
        let _ = self.signals.send(s);
        (self.wake)();
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Bind { binds, clash } => {
                if let Some((combo, keys_list)) = clash
                    && let Some(reason) = keys_list.iter().find_map(|k| self.conflict(k))
                {
                    self.signal(Signal::Refused { combo, reason });
                    return;
                }
                for (i, (id, b)) in binds.iter().enumerate() {
                    if let Err(e) = self.hypr.bind(id, &b.keys, b.opts) {
                        for (done, _) in &binds[..i] {
                            let _ = self.hypr.unbind(done);
                        }
                        let what = match &b.target {
                            Target::Combo(combo) => combo.clone(),
                            Target::HoldPress(k) | Target::HoldRelease(k) | Target::OnTop { hold: k, .. } => {
                                k.clone()
                            }
                        };
                        tracing::warn!("could not bind {what:?}: {e}");
                        self.signal(Signal::Refused { combo: what, reason: e });
                        return;
                    }
                }
            }
            Cmd::Unbind(ids) => {
                for id in ids {
                    let _ = self.hypr.unbind(&id);
                }
            }
            Cmd::UnbindAll => {
                let _ = self.hypr.unbind_all();
            }
            Cmd::Reinstall(binds) => {
                let bind = |b: &(String, Bind)| self.hypr.bind(&b.0, &b.1.keys, b.1.opts);
                let mut failed: Vec<(String, Bind)> =
                    binds.into_iter().filter(|b| bind(b).is_err()).collect();
                if failed.is_empty() {
                    return;
                }
                // Hyprland may still be busy with its config
                std::thread::sleep(REINSTALL_WAIT);
                let mut reason = String::new();
                failed.retain(|b| bind(b).map_err(|e| reason = e).is_err());
                let mut combos: Vec<String> = Vec::new();
                for (_, b) in &failed {
                    let (Target::Combo(what)
                    | Target::HoldPress(what)
                    | Target::HoldRelease(what)
                    | Target::OnTop { hold: what, .. }) = &b.target;
                    if !combos.contains(what) {
                        combos.push(what.clone());
                    }
                }
                if !combos.is_empty() {
                    self.signal(Signal::NotBack { combos, reason });
                }
            }
            Cmd::Watch(key) => {
                self.watches.entry(key).or_insert_with(Instant::now);
            }
            Cmd::Unwatch(key) => {
                self.watches.remove(&key);
            }
            Cmd::ResetWatches => self.watches.clear(),
            Cmd::WatchRelease(combo) => self.release = combo.map(|c| (c, false)),
            Cmd::Send(combo) => {
                let (mods, key) = keys::split(&combo);
                let hmods: Vec<&str> = mods.iter().filter_map(|m| keys::hypr_modifier(m)).collect();
                let ks = keys::keysym(&key, keys::Os::Linux);
                let _ = self.hypr.send_shortcut(&hmods.join(" "), if ks.is_empty() { &key } else { &ks });
            }
            Cmd::Stop => {}
        }
    }

    /// Reports the watched combo once its keys are up. Where Hyprland can not tell at the first check, it says so
    /// and stops; later "can not tell" answers count as still held, so nothing goes away wrongly.
    fn check_release(&mut self) {
        let Some((combo, checked)) = self.release.clone() else { return };
        match self.key_state(&combo) {
            Some(false) => {
                self.release = None;
                self.signal(Signal::Released { combo, unknown: false });
            }
            None if !checked => {
                self.release = None;
                self.signal(Signal::Released { combo, unknown: true });
            }
            _ => self.release = Some((combo, true)),
        }
    }

    /// True if every key in `combo` is held, False if one is not, None if Hyprland can not tell.
    fn key_state(&mut self, combo: &str) -> Option<bool> {
        let mut result = Some(true);
        for part in keys::parts(&keys::normalize(combo)) {
            let syms = keys::keysyms_of(part, keys::Os::Linux);
            let syms: Vec<&str> = syms.iter().map(String::as_str).collect();
            match self.hypr.key_down(&syms) {
                Some(true) => {
                    if !self.trusted {
                        tracing::info!("Hyprland reports held keys: key-state checks are on");
                    }
                    self.trusted = true;
                }
                Some(false) if self.trusted => return Some(false),
                _ => result = None,
            }
        }
        result
    }

    fn check_holds(&mut self) {
        let now = Instant::now();
        let due: Vec<String> = self
            .watches
            .iter()
            .filter(|(_, since)| now.duration_since(**since) > Duration::from_millis(150))
            .map(|(k, _)| k.clone())
            .collect();
        for key in due {
            // never cut a hold short on an untrusted "up"
            if self.key_state(&key) == Some(false) {
                self.watches.remove(&key);
                self.signal(Signal::HoldUp { key, missed: true });
            }
        }
    }

    /// The user's own Hyprland bind on `keys`, described, if there is one. Their binds are read at most every
    /// 5 s.
    fn conflict(&mut self, keys: &str) -> Option<String> {
        let fresh = self.foreign.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(5));
        if !fresh {
            self.foreign = Some((Instant::now(), self.hypr.foreign_binds()));
        }
        let binds = &self.foreign.as_ref()?.1;
        let parts: Vec<&str> = keys.split('+').map(str::trim).collect();
        let (key, hmods) = parts.split_last()?;
        let key = key.to_lowercase();
        let mask = i64::from(keys::mask(hmods));
        binds.iter().find_map(|b| {
            let code = b.get("keycode").and_then(Value::as_i64).unwrap_or(0);
            // a bind on "code:10" has no key name, but it is the 1 key all the same
            let named = b.get("key").and_then(Value::as_str).filter(|k| !k.is_empty());
            let named = named.or_else(|| lum_hypr::hyprbinds::keysym_of_code(code)).unwrap_or("");
            let same_key = named.to_lowercase() == key;
            let same_mods = b.get("modmask").and_then(Value::as_i64).unwrap_or(-1) == mask;
            let release = b.get("release").and_then(Value::as_bool).unwrap_or(false);
            (same_key && same_mods && !release).then(|| {
                if b.get("description").and_then(Value::as_str) == Some(lum_hypr::lua::WORKSPACES_DESC) {
                    return format!(
                        "{keys} is already used by the workspace sets (System Settings, Workspaces)"
                    );
                }
                let what = b.get("dispatcher").and_then(Value::as_str).unwrap_or("");
                let mut text = format!("{keys} is already bound in your Hyprland config");
                if !what.is_empty() {
                    text += &format!(" ({what})");
                }
                text
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HotkeyEvent, HotkeyManager};
    use super::*;
    use lum_hypr::fake::FakeHyprland;
    use std::sync::Arc;

    fn manager(fake: &FakeHyprland) -> HotkeyManager {
        let (tx, rx) = crossbeam_channel::unbounded();
        let backend = HyprKeys::start(fake.hypr(), tx, Arc::new(|| {}));
        HotkeyManager::testing(Box::new(backend), rx, keys::Os::Linux)
    }

    fn poll_until(m: &mut HotkeyManager, n: usize) -> Vec<HotkeyEvent> {
        let end = Instant::now() + Duration::from_secs(3);
        let mut got = Vec::new();
        while got.len() < n && Instant::now() < end {
            got.extend(m.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        got
    }

    fn bind(id: &str) -> DesktopEvent {
        DesktopEvent::Bind { id: id.to_owned(), at: Instant::now() }
    }

    #[test]
    fn a_hotkey_becomes_a_bind_and_fires_through_the_fifo() {
        let fake = FakeHyprland::start();
        let mut m = manager(&fake);
        m.register("overlay", "ctrl+shift+space", "open", "Open", Default::default()).expect("ok");
        let sent = fake.wait_for(|c| c.contains("LUMRS.bind")).expect("bound");
        assert_eq!(
            sent,
            "eval LUMRS.bind(\"CTRL + SHIFT + space|0|1\", \"k1\", \"CTRL + SHIFT + space\", { description = \"Luminescent\", non_consuming = true })"
        );
        m.desktop_event(&bind("k1"));
        m.desktop_event(&bind("k99"));
        assert_eq!(
            poll_until(&mut m, 1),
            [HotkeyEvent::Fired {
                owner: "overlay".into(),
                id: "open".into(),
                label: "Open".into(),
                combo: "ctrl+shift+space".into()
            }]
        );
    }

    #[test]
    fn your_own_hyprland_bind_wins() {
        let fake = FakeHyprland::start();
        fake.answer(|c| {
            (c == "j/binds").then(|| {
                r#"[{"key": "space", "modmask": 64, "dispatcher": "exec", "description": ""}]"#.into()
            })
        });
        let mut m = manager(&fake);
        m.register("overlay", "super+space", "open", "", Default::default()).expect("ok for now");
        assert_eq!(
            poll_until(&mut m, 1),
            [HotkeyEvent::Refused {
                owner: "overlay".into(),
                combo: "windows+space".into(),
                reason: "SUPER + space is already bound in your Hyprland config (exec)".into()
            }]
        );
        assert!(!fake.sent().iter().any(|c| c.contains("LUMRS.bind")));
    }

    #[test]
    fn binds_come_back_after_a_reload_and_lift_while_suspended() {
        let fake = FakeHyprland::start();
        let mut m = manager(&fake);
        m.register("overlay", "ctrl+k", "open", "", Default::default()).expect("ok");
        fake.wait_for(|c| c.contains("LUMRS.bind")).expect("bound");
        fake.clear();
        m.desktop_event(&DesktopEvent::Reloaded);
        fake.wait_for(|c| c.contains("LUMRS.bind(\"CTRL + k|0|1\", \"k1\"")).expect("bound again");
        m.set_suspended(true);
        fake.wait_for(|c| c == "eval LUMRS.unbind_all()").expect("lifted");
        m.desktop_event(&bind("k1"));
        assert!(poll_until(&mut m, 1).is_empty());
    }

    #[test]
    fn another_modifier_or_tab_on_top_of_a_hold_key_is_told() {
        let fake = FakeHyprland::start();
        let mut m = manager(&fake);
        m.register_hold("doodle", "alt", true).expect("ok");
        let on_top = |c: &String| c.contains("LUMRS.bind") && !c.contains("+ Alt_") && !c.contains("\"Alt_");
        let end = Instant::now() + Duration::from_secs(3);
        while fake.sent().iter().filter(|c| on_top(c)).count() < 13 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        let binds: Vec<String> = fake.sent().into_iter().filter(on_top).collect();
        assert_eq!(binds.len(), 13, "Ctrl, Shift and Super on both sides, each held already or not, and Tab");
        assert!(binds.iter().any(|b| b.contains("\"ALT + CTRL + Control_L|0|1\"")), "{binds:?}");
        m.desktop_event(&bind("k1"));
        // the eight of Alt itself come first, then Ctrl
        m.desktop_event(&bind("k9"));
        m.desktop_event(&bind("k21"));
        let told = |key: &str| HotkeyEvent::Interrupted { owner: "doodle".into(), key: key.into() };
        assert_eq!(poll_until(&mut m, 3)[1..], [told("ctrl"), told("tab")]);
    }

    #[test]
    fn a_hold_key_is_four_binds_and_a_missed_release_is_caught() {
        let fake = FakeHyprland::start();
        // Hyprland says Alt is down at first (so "up" is trusted), then up
        let down = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let d = down.clone();
        fake.answer(move |c| {
            c.starts_with("repl return").then(|| d.load(std::sync::atomic::Ordering::SeqCst).to_string())
        });
        let mut m = manager(&fake);
        m.register_hold("doodle", "alt", true).expect("ok");
        let end = Instant::now() + Duration::from_secs(3);
        while fake.sent().iter().filter(|c| c.contains("LUMRS.bind")).count() < 8 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        let binds: Vec<String> = fake.sent().into_iter().filter(|c| c.contains("LUMRS.bind")).collect();
        let own = binds.iter().filter(|b| b.contains("Alt_L") || b.contains("Alt_R")).count();
        assert_eq!(own, 8, "four for each Alt key");
        assert!(binds[1].contains("\"ALT + Alt_L|0|1\""));
        assert!(binds[2].contains("\"ALT + Alt_L|1|1\""));
        m.desktop_event(&bind("k1"));
        assert_eq!(
            poll_until(&mut m, 1),
            [HotkeyEvent::HoldDown { owner: "doodle".into(), key: "alt".into() }]
        );
        // trusted "down" first, then the key goes up without a release bind firing
        std::thread::sleep(Duration::from_millis(300));
        down.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            poll_until(&mut m, 1),
            [HotkeyEvent::HoldUp { owner: "doodle".into(), key: "alt".into() }]
        );
    }

    #[test]
    fn a_hotkey_that_works_with_other_keys_held_still_needs_its_own_modifiers() {
        let fake = FakeHyprland::start();
        let mut m = manager(&fake);
        let always = Options { always: true, ..Default::default() };
        m.register("mine", "ctrl+f", "one", "", always).expect("ok");
        m.register("mine", "shift+f", "two", "", always).expect("ok");
        fake.wait_for(|c| c.contains("\"k16\"")).expect("eight binds each");
        let binds: Vec<String> = fake.sent().into_iter().filter(|c| c.contains("LUMRS.bind(")).collect();
        assert_eq!(binds.len(), 16);
        assert!(
            binds.iter().all(|b| !b.contains("ignore_mods") && !b.contains("(\"f|")),
            "never the bare key"
        );
        assert!(
            binds[..8].iter().all(|b| b.contains("CTRL")) && binds[8..].iter().all(|b| b.contains("SHIFT"))
        );
        let slots: std::collections::BTreeSet<&str> =
            binds.iter().filter_map(|b| b.split('"').nth(1)).collect();
        assert_eq!(slots.len(), 16, "where the two meet each has its own slot");
        m.desktop_event(&bind("k3"));
        m.desktop_event(&bind("k9"));
        let ids: Vec<String> = poll_until(&mut m, 2)
            .into_iter()
            .filter_map(|e| if let HotkeyEvent::Fired { id, .. } = e { Some(id) } else { None })
            .collect();
        assert_eq!(ids, ["one", "two"]);
    }

    #[test]
    fn your_bind_by_key_code_is_seen_as_the_digit_it_is() {
        let fake = FakeHyprland::start();
        fake.answer(|c| {
            (c == "j/binds").then(|| {
                r#"[{"key": "", "keycode": 10, "modmask": 72, "dispatcher": "workspace", "description": ""},
                    {"key": "Left", "modmask": 68, "description": "Luminescent workspaces"}]"#
                    .into()
            })
        });
        let mut m = manager(&fake);
        m.register("overlay", "super+alt+1", "a", "", Default::default()).expect("ok for now");
        m.register("overlay", "super+ctrl+left", "b", "", Default::default()).expect("ok for now");
        let reasons: Vec<String> = poll_until(&mut m, 2)
            .into_iter()
            .filter_map(|e| if let HotkeyEvent::Refused { reason, .. } = e { Some(reason) } else { None })
            .collect();
        assert_eq!(reasons.len(), 2, "{reasons:?}");
        assert!(reasons[0].contains("already bound in your Hyprland config (workspace)"), "{reasons:?}");
        assert!(reasons[1].contains("workspace sets"), "{reasons:?}");
    }

    #[test]
    fn hotkeys_that_do_not_come_back_after_a_reload_are_told_once() {
        let fake = FakeHyprland::start();
        let mut m = manager(&fake);
        m.register("overlay", "ctrl+k", "open", "", Default::default()).expect("ok");
        m.register("overlay", "ctrl+j", "other", "", Default::default()).expect("ok");
        fake.wait_for(|c| c.contains("\"k2\"")).expect("bound");
        fake.answer(|c| match c {
            c if c.contains("LUMRS.bind(") => Some("error: LUMRS config is broken".into()),
            "repl return type(LUMRS)" => Some("table".into()),
            _ => None,
        });
        fake.clear();
        m.desktop_event(&DesktopEvent::Reloaded);
        let got = poll_until(&mut m, 1);
        assert!(
            matches!(&got[..], [HotkeyEvent::NotBack { combos, reason }]
                if combos.len() == 2 && reason.contains("broken")),
            "{got:?}"
        );
        assert_eq!(m.owner_of("ctrl+k"), Some("overlay"), "they are tried again at the next reload");
        let booted = fake.sent().iter().any(|c| c.starts_with("eval LUMRS = LUMRS or {}"));
        assert!(!booted, "the table is there: a bootstrap would switch every other bind off");
    }

    #[test]
    fn send_names_its_modifiers() {
        let fake = FakeHyprland::start();
        let m = manager(&fake);
        m.send("ctrl+v");
        fake.wait_for(|c| c == format!("eval {}", lum_hypr::lua::send_shortcut("CTRL", "v"))).expect("sent");
    }
}
