//! The memory inside gaming mice: how fast they are (DPI), how often they report, and what their extra buttons
//! do, through ratbagd (the service behind Piper, package `libratbag`).
//!
//! The DPI buttons of such a mouse change its speed inside the mouse. Nothing reaches the desktop, so no setting
//! there can stop them: the mouse itself has to be told. "One speed only" writes the same speed into every slot
//! those buttons step through, which also helps on mice that can not switch a slot off.
//!
//! ratbagd writes to the mouse some time after it was asked and reads the old values back in when that failed, so
//! every change is read again afterwards. All of this takes a moment: use it on a worker thread.

// ratbagd is a Linux service: elsewhere only the types are used
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use serde_json::{Map, Value, json};

/// How to get ratbagd on Arch and its relatives.
pub const INSTALL: &str = "sudo pacman -S libratbag && sudo systemctl enable --now ratbagd";
pub const START: &str = "sudo systemctl enable --now ratbagd";

/// What a button does. The numbers are ratbagd's (`ratbag_button_action_type`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mapping {
    Nothing,
    /// A plain mouse button, counted from 1 (left).
    Button(u32),
    /// Something the mouse does itself: a wheel click, a change of speed.
    Special(u32),
    Key(u32),
    Macro(Vec<(u32, u32)>),
    /// ratbagd does not know it either: never written back.
    Unknown,
}

/// `RATBAG_BUTTON_ACTION_SPECIAL_UNKNOWN`; the others count up from it.
const SPECIAL: u32 = 1 << 30;
/// From "resolution cycle up" to "resolution default", and the four profile switches after them.
const SPEED: std::ops::RangeInclusive<u32> = SPECIAL + 7..=SPECIAL + 12;
const PROFILE: std::ops::RangeInclusive<u32> = SPECIAL + 13..=SPECIAL + 16;

impl Mapping {
    /// The button changes the speed or the whole profile inside the mouse.
    pub fn is_switch(&self) -> bool {
        matches!(self, Mapping::Special(n) if SPEED.contains(n) || PROFILE.contains(n))
    }

    /// What it does, for a list.
    pub fn text(&self) -> String {
        let special = |n: u32| match n.wrapping_sub(SPECIAL) {
            1 => "Double click",
            2 => "Wheel left",
            3 => "Wheel right",
            4 => "Wheel up",
            5 => "Wheel down",
            6 => "Free-spinning wheel",
            7 => "Next speed, round and round",
            8 => "Previous speed, round and round",
            9 => "Faster",
            10 => "Slower",
            11 => "Another speed while held",
            12 => "Usual speed",
            13 | 15 => "Next profile",
            14 | 16 => "Previous profile",
            17 => "Second function of the other buttons",
            18 => "Battery level",
            _ => "Something of its own",
        };
        match self {
            Mapping::Nothing => "Nothing".into(),
            Mapping::Button(n) => format!("Mouse button {n}"),
            Mapping::Special(n) => special(*n).into(),
            Mapping::Key(n) => format!("Key {n}"),
            Mapping::Macro(_) => "A macro".into(),
            Mapping::Unknown => "Unknown".into(),
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Mapping::Nothing => json!([0, 0]),
            Mapping::Button(n) => json!([1, n]),
            Mapping::Special(n) => json!([2, n]),
            Mapping::Key(n) => json!([3, n]),
            Mapping::Macro(steps) => json!([4, steps]),
            Mapping::Unknown => json!([1000, 0]),
        }
    }

    fn from_json(v: &Value) -> Option<Mapping> {
        let number = || v[1].as_u64().and_then(|n| u32::try_from(n).ok());
        Some(match v[0].as_u64()? {
            0 => Mapping::Nothing,
            1 => Mapping::Button(number()?),
            2 => Mapping::Special(number()?),
            3 => Mapping::Key(number()?),
            4 => {
                let step = |s: &Value| Some((s[0].as_u64()? as u32, s[1].as_u64()? as u32));
                Mapping::Macro(v[1].as_array()?.iter().filter_map(step).collect())
            }
            _ => Mapping::Unknown,
        })
    }
}

/// One of the speeds the DPI buttons step through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub path: String,
    pub dpi: u32,
    /// The mouse has a speed of its own for up and down.
    pub dpi_y: Option<u32>,
    pub active: bool,
    pub disabled: bool,
    /// The speeds it can have.
    pub choices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub path: String,
    pub index: u32,
    pub mapping: Mapping,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub path: String,
    pub index: u32,
    pub active: bool,
    pub disabled: bool,
    pub rate: u32,
    pub rates: Vec<u32>,
    pub slots: Vec<Slot>,
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mouse {
    pub path: String,
    pub name: String,
    /// `usb:046d:c08b:0`: the same for the same kind of mouse, which its path is not.
    pub model: String,
    pub profiles: Vec<Profile>,
}

impl Mouse {
    /// The profile in use, or the first one.
    pub fn now(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.active).or(self.profiles.first())
    }

    pub fn dpi(&self) -> Option<u32> {
        let slots = &self.now()?.slots;
        slots.iter().find(|s| s.active).or(slots.first()).map(|s| s.dpi)
    }

    /// The speeds it can have, in order.
    pub fn speeds(&self) -> Vec<u32> {
        let slots = self.now().map(|p| p.slots.as_slice()).unwrap_or_default();
        let mut all: Vec<u32> = slots.iter().flat_map(|s| s.choices.iter().copied()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Every slot has the same speed, so the DPI buttons change nothing.
    pub fn has_one_speed(&self) -> bool {
        self.used().all(|p| {
            let mut speeds = p.slots.iter().filter(|s| !s.disabled).map(|s| (s.dpi, s.dpi_y));
            let first = speeds.next();
            speeds.all(|s| Some(s) == first)
        })
    }

    /// The profiles a button could switch to: the ones that are on.
    fn used(&self) -> impl Iterator<Item = &Profile> {
        let none_on = self.profiles.iter().all(|p| p.disabled);
        self.profiles.iter().filter(move |p| p.active || !p.disabled || none_on)
    }
}

/// What a DPI or profile button should become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Nothing,
    /// A plain button no other one is, so it can be bound in Keybinds.
    Plain,
}

/// What you asked for. `None` and buttons that are not listed stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Want {
    pub dpi: Option<u32>,
    pub one_speed: bool,
    pub rate: Option<u32>,
    /// By the button's index.
    pub buttons: Vec<(u32, Turn)>,
}

impl Want {
    pub fn to_json(&self) -> Value {
        let buttons: Map<String, Value> = self
            .buttons
            .iter()
            .map(|(i, turn)| (i.to_string(), json!(if *turn == Turn::Plain { "plain" } else { "nothing" })))
            .collect();
        json!({"dpi": self.dpi, "one_speed": self.one_speed, "rate": self.rate, "buttons": buttons})
    }

    pub fn from_json(v: &Value) -> Option<Want> {
        let number = |key: &str| v[key].as_u64().and_then(|n| u32::try_from(n).ok());
        let mut buttons: Vec<(u32, Turn)> = v
            .as_object()?
            .get("buttons")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(i, turn)| {
                let turn = if turn.as_str()? == "plain" { Turn::Plain } else { Turn::Nothing };
                Some((i.parse().ok()?, turn))
            })
            .collect();
        buttons.sort_unstable_by_key(|b| b.0);
        Some(Want {
            dpi: number("dpi"),
            one_speed: v["one_speed"].as_bool().unwrap_or(false),
            rate: number("rate"),
            buttons,
        })
    }
}

/// One write to the mouse.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    Speed { slot: String, dpi: u32, dpi_y: Option<u32> },
    Rate { profile: String, hz: u32 },
    Map { button: String, to: Mapping },
}

/// The speed the slot can have that is nearest to `dpi`.
fn nearest(choices: &[u32], dpi: u32) -> u32 {
    choices.iter().copied().min_by_key(|c| c.abs_diff(dpi)).unwrap_or(dpi)
}

/// What has to be written for `want`; nothing when the mouse is like that already.
fn plan(mouse: &Mouse, want: &Want) -> Vec<Change> {
    let mut out = Vec::new();
    for p in mouse.used() {
        for slot in p.slots.iter().filter(|s| !s.disabled) {
            let Some(dpi) = want.dpi else { continue };
            if !(want.one_speed || (p.active && slot.active)) {
                continue;
            }
            let dpi = nearest(&slot.choices, dpi);
            let dpi_y = slot.dpi_y.map(|_| dpi);
            if (slot.dpi, slot.dpi_y) != (dpi, dpi_y) {
                out.push(Change::Speed { slot: slot.path.clone(), dpi, dpi_y });
            }
        }
        if let Some(hz) = want.rate.filter(|hz| *hz != p.rate && p.rates.contains(hz)) {
            out.push(Change::Rate { profile: p.path.clone(), hz });
        }
        let mut taken: Vec<u32> = p
            .buttons
            .iter()
            .filter_map(|b| if let Mapping::Button(n) = b.mapping { Some(n) } else { None })
            .collect();
        for button in &p.buttons {
            let Some((_, turn)) = want.buttons.iter().find(|(i, _)| *i == button.index) else { continue };
            let done = match turn {
                Turn::Nothing => button.mapping == Mapping::Nothing,
                Turn::Plain => matches!(button.mapping, Mapping::Button(_)),
            };
            // one that is something else by now was given that job on purpose
            if done || !(button.mapping.is_switch() || button.mapping == Mapping::Nothing) {
                continue;
            }
            let to = match turn {
                Turn::Nothing => Mapping::Nothing,
                Turn::Plain => {
                    // 1 to 5 are left, right, middle, back and forward
                    let Some(free) = (6..=16).find(|n| !taken.contains(n)) else { continue };
                    taken.push(free);
                    Mapping::Button(free)
                }
            };
            out.push(Change::Map { button: button.path.clone(), to });
        }
    }
    out
}

/// Everything that can be put back, by index: paths change from one start of ratbagd to the next.
fn snapshot(mouse: &Mouse) -> Value {
    let profiles: Vec<Value> = mouse
        .profiles
        .iter()
        .map(|p| {
            let slots: Vec<Value> = p.slots.iter().map(|s| json!([s.dpi, s.dpi_y])).collect();
            let buttons: Map<String, Value> =
                p.buttons.iter().map(|b| (b.index.to_string(), b.mapping.to_json())).collect();
            json!({"index": p.index, "rate": p.rate, "slots": slots, "buttons": buttons})
        })
        .collect();
    json!({"name": mouse.name, "profiles": profiles})
}

/// What has to be written to get back to `saved`.
fn plan_back(mouse: &Mouse, saved: &Value) -> Vec<Change> {
    let mut out = Vec::new();
    for p in &mouse.profiles {
        let find = |v: &&Value| v["index"].as_u64() == Some(u64::from(p.index));
        let Some(old) = saved["profiles"].as_array().and_then(|l| l.iter().find(find)) else { continue };
        for (i, slot) in p.slots.iter().enumerate().filter(|(_, s)| !s.disabled) {
            let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
            let Some(dpi) = number(&old["slots"][i][0]) else { continue };
            let dpi_y = slot.dpi_y.map(|_| number(&old["slots"][i][1]).unwrap_or(dpi));
            if (slot.dpi, slot.dpi_y) != (dpi, dpi_y) {
                out.push(Change::Speed { slot: slot.path.clone(), dpi, dpi_y });
            }
        }
        if let Some(hz) = old["rate"].as_u64().map(|n| n as u32).filter(|hz| *hz != p.rate && *hz > 0) {
            out.push(Change::Rate { profile: p.path.clone(), hz });
        }
        for b in &p.buttons {
            if let Some(to) = Mapping::from_json(&old["buttons"][b.index.to_string()])
                && to != b.mapping
                && to != Mapping::Unknown
            {
                out.push(Change::Map { button: b.path.clone(), to });
            }
        }
    }
    out
}

/// What there is to work with.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// ratbagd is not installed.
    Missing,
    /// It is installed, but does not answer.
    NotRunning(String),
    /// It answers, but not to this user.
    Refused(String),
    /// It knows no mouse here.
    NoMouse,
    Mice(Vec<Mouse>),
}

#[cfg(target_os = "linux")]
pub use linux::{apply, look, restore};

#[cfg(not(target_os = "linux"))]
pub fn look() -> Found {
    Found::Missing
}

#[cfg(not(target_os = "linux"))]
pub fn apply(_model: &str, _want: &Want, _backup: &std::path::Path) -> Result<bool, String> {
    Err("Only on Linux".into())
}

#[cfg(not(target_os = "linux"))]
pub fn restore(_model: &str, _backup: &std::path::Path) -> Result<bool, String> {
    Err("Only on Linux".into())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::time::Duration;

    use serde_json::{Map, Value as Json};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
    use zbus::{Connection, Proxy};

    use super::{Button, Change, Found, Mapping, Mouse, Profile, Slot, Want, plan, plan_back, snapshot};

    const NAME: &str = "org.freedesktop.ratbag1";
    const ROOT: &str = "/org/freedesktop/ratbag1";
    /// Writing to a mouse takes up to a few seconds.
    const PATIENCE: Duration = Duration::from_secs(8);
    const NOT_TAKEN: &str = "The mouse did not take it. Some mice only do when nothing else (Piper, G HUB on \
                             another system) has them open: unplug it, plug it in again and press Apply once more.";

    fn run<T>(job: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        let runtime =
            tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        // a service that hangs must not keep the thread for ever
        runtime.block_on(async {
            tokio::time::timeout(PATIENCE * 3, job)
                .await
                .unwrap_or_else(|_| Err("ratbagd does not answer".to_owned()))
        })
    }

    async fn system_bus() -> Result<Connection, String> {
        Connection::system().await.map_err(|e| e.to_string())
    }

    async fn proxy(bus: &Connection, path: &str, kind: &str) -> zbus::Result<Proxy<'static>> {
        zbus::proxy::Builder::<Proxy<'static>>::new(bus)
            .destination(NAME)?
            .path(path.to_owned())?
            .interface(format!("{NAME}.{kind}"))?
            // read again after every write, so nothing may be remembered
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
    }

    /// The value inside however many variants: `Resolution` is a variant itself.
    fn inner<'a>(mut v: &'a Value<'a>) -> &'a Value<'a> {
        while let Value::Value(inside) = v {
            v = inside;
        }
        v
    }

    fn numbers(v: &Value<'_>) -> Vec<u32> {
        match inner(v) {
            Value::U32(n) => vec![*n],
            Value::Structure(s) => s.fields().iter().flat_map(numbers).collect(),
            Value::Array(a) => a.iter().flat_map(numbers).collect(),
            _ => Vec::new(),
        }
    }

    async fn paths(p: &Proxy<'_>, property: &str) -> zbus::Result<Vec<String>> {
        let list: Vec<OwnedObjectPath> = p.get_property(property).await?;
        Ok(list.iter().map(|p| p.as_str().to_owned()).collect())
    }

    async fn read_slot(bus: &Connection, path: &str) -> zbus::Result<Slot> {
        let p = proxy(bus, path, "Resolution").await?;
        let speed: OwnedValue = p.get_property("Resolution").await?;
        let speed = numbers(&speed);
        let dpi = speed.first().copied().unwrap_or(0);
        Ok(Slot {
            path: path.to_owned(),
            dpi,
            dpi_y: speed.get(1).copied(),
            active: p.get_property("IsActive").await?,
            // older versions do not have it; a slot that is off has no speed there
            disabled: p.get_property("IsDisabled").await.unwrap_or(false) || dpi == 0,
            choices: p.get_property("Resolutions").await.unwrap_or_default(),
        })
    }

    async fn read_button(bus: &Connection, path: &str) -> zbus::Result<Button> {
        let p = proxy(bus, path, "Button").await?;
        let value: OwnedValue = p.get_property("Mapping").await?;
        let all = numbers(&value);
        let n = all.get(1).copied().unwrap_or(0);
        let mapping = match all.first() {
            Some(0) => Mapping::Nothing,
            Some(1) => Mapping::Button(n),
            Some(2) => Mapping::Special(n),
            Some(3) => Mapping::Key(n),
            Some(4) => Mapping::Macro(all[1..].chunks_exact(2).map(|c| (c[0], c[1])).collect()),
            _ => Mapping::Unknown,
        };
        Ok(Button { path: path.to_owned(), index: p.get_property("Index").await?, mapping })
    }

    async fn read_profile(bus: &Connection, path: &str) -> zbus::Result<Profile> {
        let p = proxy(bus, path, "Profile").await?;
        let mut slots = Vec::new();
        for path in paths(&p, "Resolutions").await? {
            slots.push(read_slot(bus, &path).await?);
        }
        let mut buttons = Vec::new();
        for path in paths(&p, "Buttons").await? {
            buttons.push(read_button(bus, &path).await?);
        }
        Ok(Profile {
            path: path.to_owned(),
            index: p.get_property("Index").await?,
            active: p.get_property("IsActive").await?,
            disabled: p.get_property("Disabled").await.unwrap_or(false),
            rate: p.get_property("ReportRate").await.unwrap_or(0),
            rates: p.get_property("ReportRates").await.unwrap_or_default(),
            slots,
            buttons,
        })
    }

    async fn read_mouse(bus: &Connection, path: &str) -> zbus::Result<Mouse> {
        let p = proxy(bus, path, "Device").await?;
        let mut profiles = Vec::new();
        for path in paths(&p, "Profiles").await? {
            profiles.push(read_profile(bus, &path).await?);
        }
        Ok(Mouse {
            path: path.to_owned(),
            name: p.get_property("Name").await?,
            model: p.get_property("Model").await?,
            profiles,
        })
    }

    pub(super) async fn mice(bus: &Connection) -> zbus::Result<Vec<Mouse>> {
        let manager = proxy(bus, ROOT, "Manager").await?;
        let mut out = Vec::new();
        for path in paths(&manager, "Devices").await? {
            match read_mouse(bus, &path).await {
                // ratbagd lists keyboards and mice without any speed as well
                Ok(m) if m.profiles.iter().any(|p| !p.slots.is_empty()) => out.push(m),
                Ok(_) => {}
                Err(e) => tracing::warn!("reading {path} from ratbagd: {e}"),
            }
        }
        Ok(out)
    }

    fn installed() -> bool {
        super::super::program("ratbagd").is_some()
            || Path::new("/usr/share/dbus-1/system-services/org.freedesktop.ratbag1.service").exists()
    }

    /// The mice ratbagd knows, or why there are none.
    pub fn look() -> Found {
        // asking the bus for a service nobody has is an error in its log
        if !installed() {
            return Found::Missing;
        }
        let found = run(async {
            let bus = system_bus().await?;
            Ok(mice(&bus).await)
        });
        match found {
            Ok(Ok(list)) if list.is_empty() => Found::NoMouse,
            Ok(Ok(list)) => Found::Mice(list),
            Ok(Err(e)) => {
                let text = e.to_string();
                if text.contains("AccessDenied") || text.contains("not allowed") {
                    Found::Refused(text)
                } else {
                    Found::NotRunning(text)
                }
            }
            Err(e) => Found::NotRunning(e),
        }
    }

    /// Where a change goes: the object, its interface and property, and the value as ratbagd reads it.
    pub(super) fn as_property(change: &Change) -> Option<(&str, &'static str, &'static str, Value<'static>)> {
        Some(match change {
            Change::Speed { slot, dpi, dpi_y } => {
                let speed = match dpi_y {
                    Some(y) => Value::from((*dpi, *y)),
                    None => Value::U32(*dpi),
                };
                // the property is a variant, so the speed goes in one more
                (slot.as_str(), "Resolution", "Resolution", Value::Value(Box::new(speed)))
            }
            Change::Rate { profile, hz } => (profile.as_str(), "Profile", "ReportRate", Value::U32(*hz)),
            Change::Map { button, to } => {
                let (kind, inside) = match to {
                    Mapping::Nothing => (0u32, Value::U32(0)),
                    Mapping::Button(n) => (1, Value::U32(*n)),
                    Mapping::Special(n) => (2, Value::U32(*n)),
                    Mapping::Key(n) => (3, Value::U32(*n)),
                    Mapping::Macro(steps) => (4, Value::from(steps.clone())),
                    Mapping::Unknown => return None,
                };
                (button.as_str(), "Button", "Mapping", Value::from((kind, inside)))
            }
        })
    }

    async fn write(bus: &Connection, change: &Change) -> zbus::Result<()> {
        let Some((path, kind, property, value)) = as_property(change) else { return Ok(()) };
        bus.call_method(
            Some(NAME),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(format!("{NAME}.{kind}"), property, value),
        )
        .await?;
        Ok(())
    }

    /// Writes `changes`, has ratbagd put them into the mouse, and waits until it did or gave up.
    async fn commit(bus: &Connection, mouse: &Mouse, changes: &[Change]) -> Result<(), String> {
        let say = |e: zbus::Error| e.to_string();
        for change in changes {
            write(bus, change).await.map_err(say)?;
        }
        let device = proxy(bus, &mouse.path, "Device").await.map_err(say)?;
        let _: u32 = device.call("Commit", &()).await.map_err(say)?;
        let started = std::time::Instant::now();
        while started.elapsed() < PATIENCE {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let mut busy = false;
            for p in &mouse.profiles {
                let p = proxy(bus, &p.path, "Profile").await.map_err(say)?;
                busy |= p.get_property::<bool>("IsDirty").await.unwrap_or(false);
            }
            if !busy {
                return Ok(());
            }
        }
        Ok(())
    }

    async fn find(bus: &Connection, model: &str) -> Result<Mouse, String> {
        let list = mice(bus).await.map_err(|e| e.to_string())?;
        list.into_iter()
            .find(|m| m.model == model)
            .ok_or_else(|| "The mouse is not there any more".to_owned())
    }

    fn read_backup(path: &Path) -> Map<String, Json> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        serde_json::from_str::<Json>(&text).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    /// Keeps how the mouse was before anything here changed it; a later change does not replace that.
    fn keep_backup(path: &Path, mouse: &Mouse) -> Result<(), String> {
        let mut all = read_backup(path);
        if all.contains_key(&mouse.model) {
            return Ok(());
        }
        all.insert(mouse.model.clone(), snapshot(mouse));
        super::super::write_atomic(path, &format!("{:#}", Json::Object(all)))
            .map_err(|e| format!("The mouse was left alone, its settings could not be backed up: {e}"))
    }

    pub(super) async fn apply_on(
        bus: &Connection,
        model: &str,
        want: &Want,
        backup: &Path,
    ) -> Result<bool, String> {
        let mouse = find(bus, model).await?;
        let changes = plan(&mouse, want);
        if changes.is_empty() {
            return Ok(false);
        }
        keep_backup(backup, &mouse)?;
        commit(bus, &mouse, &changes).await?;
        if plan(&find(bus, model).await?, want).is_empty() { Ok(true) } else { Err(NOT_TAKEN.into()) }
    }

    pub(super) async fn restore_on(bus: &Connection, model: &str, backup: &Path) -> Result<bool, String> {
        let saved = read_backup(backup).remove(model).ok_or("Nothing was changed on this mouse")?;
        let mouse = find(bus, model).await?;
        let changes = plan_back(&mouse, &saved);
        if changes.is_empty() {
            return Ok(false);
        }
        commit(bus, &mouse, &changes).await?;
        if plan_back(&find(bus, model).await?, &saved).is_empty() { Ok(true) } else { Err(NOT_TAKEN.into()) }
    }

    /// Makes the mouse as `want` says. `false` when it was like that already and nothing was written. How it was
    /// goes into `backup` before the first change.
    pub fn apply(model: &str, want: &Want, backup: &Path) -> Result<bool, String> {
        run(async { apply_on(&system_bus().await?, model, want, backup).await })
    }

    /// Puts back what the mouse had before the first change here.
    pub fn restore(model: &str, backup: &Path) -> Result<bool, String> {
        run(async { restore_on(&system_bus().await?, model, backup).await })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value as V};

    /// The mouse in the fake ratbagd: what was asked for, and what is really in it.
    #[derive(Debug, Clone)]
    struct Inside {
        speeds: Vec<(u32, u32)>,
        maps: Vec<(u32, u32)>,
        rate: u32,
    }

    #[derive(Debug)]
    struct Pretend {
        asked: Inside,
        real: Inside,
        dirty: bool,
        /// The mouse refuses every write, as some G502 do.
        stubborn: bool,
        commits: u32,
    }

    type Shared = Arc<Mutex<Pretend>>;

    fn at(path: &str) -> OwnedObjectPath {
        ObjectPath::try_from(path.to_owned()).expect("a path").into()
    }

    struct Manager;
    #[zbus::interface(name = "org.freedesktop.ratbag1.Manager")]
    impl Manager {
        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![at("/d")]
        }
    }

    struct Device(Shared);
    #[zbus::interface(name = "org.freedesktop.ratbag1.Device")]
    impl Device {
        #[zbus(property)]
        fn name(&self) -> String {
            "Logitech G502 HERO".into()
        }
        #[zbus(property)]
        fn model(&self) -> String {
            "usb:046d:c08b:0".into()
        }
        #[zbus(property)]
        fn profiles(&self) -> Vec<OwnedObjectPath> {
            vec![at("/p0")]
        }
        fn commit(&self) -> u32 {
            let mut s = self.0.lock().expect("the mouse");
            s.commits += 1;
            // ratbagd says yes at once; a mouse that refuses gets its old values read back in
            if s.stubborn {
                s.asked = s.real.clone()
            } else {
                s.real = s.asked.clone()
            }
            s.dirty = false;
            0
        }
    }

    struct ProfileOf(Shared);
    #[zbus::interface(name = "org.freedesktop.ratbag1.Profile")]
    impl ProfileOf {
        #[zbus(property)]
        fn index(&self) -> u32 {
            0
        }
        #[zbus(property)]
        fn is_active(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn is_dirty(&self) -> bool {
            self.0.lock().expect("the mouse").dirty
        }
        #[zbus(property)]
        fn report_rate(&self) -> u32 {
            self.0.lock().expect("the mouse").asked.rate
        }
        #[zbus(property)]
        fn set_report_rate(&mut self, hz: u32) {
            self.0.lock().expect("the mouse").asked.rate = hz;
        }
        #[zbus(property)]
        fn report_rates(&self) -> Vec<u32> {
            vec![125, 250, 500, 1000]
        }
        #[zbus(property)]
        fn resolutions(&self) -> Vec<OwnedObjectPath> {
            (0..self.0.lock().expect("the mouse").asked.speeds.len()).map(|i| at(&format!("/r{i}"))).collect()
        }
        #[zbus(property)]
        fn buttons(&self) -> Vec<OwnedObjectPath> {
            (0..self.0.lock().expect("the mouse").asked.maps.len()).map(|i| at(&format!("/b{i}"))).collect()
        }
    }

    struct SlotOf(Shared, usize);
    #[zbus::interface(name = "org.freedesktop.ratbag1.Resolution")]
    impl SlotOf {
        #[zbus(property)]
        fn is_active(&self) -> bool {
            self.1 == 1
        }
        #[zbus(property)]
        fn resolution(&self) -> OwnedValue {
            let (x, y) = self.0.lock().expect("the mouse").asked.speeds[self.1];
            V::Value(Box::new(V::from((x, y)))).try_into().expect("a value")
        }
        #[zbus(property)]
        fn set_resolution(&mut self, value: V<'_>) -> zbus::fdo::Result<()> {
            let mut v = value;
            while let V::Value(inside) = v {
                v = *inside;
            }
            let (x, y) = <(u32, u32)>::try_from(v)
                .map_err(|e| zbus::fdo::Error::InvalidArgs(format!("not two speeds: {e}")))?;
            let mut s = self.0.lock().expect("the mouse");
            s.asked.speeds[self.1] = (x, y);
            s.dirty = true;
            Ok(())
        }
        #[zbus(property)]
        fn resolutions(&self) -> Vec<u32> {
            (2..=510).map(|n| n * 50).collect()
        }
    }

    struct ButtonOf(Shared, usize);
    #[zbus::interface(name = "org.freedesktop.ratbag1.Button")]
    impl ButtonOf {
        #[zbus(property)]
        fn index(&self) -> u32 {
            self.1 as u32
        }
        #[zbus(property)]
        fn mapping(&self) -> (u32, OwnedValue) {
            let (kind, n) = self.0.lock().expect("the mouse").asked.maps[self.1];
            (kind, V::U32(n).try_into().expect("a value"))
        }
        #[zbus(property)]
        fn set_mapping(&mut self, to: (u32, OwnedValue)) {
            let V::Value(n) = &*to.1 else { panic!("not a variant: {to:?}") };
            let n = u32::try_from(&**n).expect("a number");
            let mut s = self.0.lock().expect("the mouse");
            s.asked.maps[self.1] = (to.0, n);
            s.dirty = true;
        }
    }

    fn g502(stubborn: bool) -> Shared {
        let inside = Inside {
            speeds: vec![(800, 800), (1600, 1600), (2400, 2400), (3200, 3200)],
            // left, right, DPI up, DPI down, DPI shift
            maps: vec![(1, 1), (1, 2), (2, SPECIAL + 9), (2, SPECIAL + 10), (2, SPECIAL + 11)],
            rate: 1000,
        };
        Arc::new(Mutex::new(Pretend {
            asked: inside.clone(),
            real: inside,
            dirty: false,
            stubborn,
            commits: 0,
        }))
    }

    /// Runs `job` against a ratbagd that is only a pair of sockets.
    fn with_ratbagd<T>(mouse: &Shared, job: impl AsyncFnOnce(zbus::Connection) -> T) -> T {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        runtime.block_on(async {
            let (ours, theirs) = tokio::net::UnixStream::pair().expect("sockets");
            let guid = zbus::Guid::generate();
            let server = async {
                let mut b = zbus::connection::Builder::unix_stream(theirs)
                    .server(guid)
                    .expect("a guid")
                    .p2p()
                    .serve_at("/org/freedesktop/ratbag1", Manager)
                    .and_then(|b| b.serve_at("/d", Device(mouse.clone())))
                    .and_then(|b| b.serve_at("/p0", ProfileOf(mouse.clone())))
                    .expect("paths");
                for i in 0..4 {
                    b = b.serve_at(format!("/r{i}"), SlotOf(mouse.clone(), i)).expect("a path");
                }
                for i in 0..5 {
                    b = b.serve_at(format!("/b{i}"), ButtonOf(mouse.clone(), i)).expect("a path");
                }
                b.build().await.expect("a server")
            };
            let client =
                async { zbus::connection::Builder::unix_stream(ours).p2p().build().await.expect("a client") };
            let (_server, client) = tokio::join!(server, client);
            job(client).await
        })
    }

    const MODEL: &str = "usb:046d:c08b:0";

    #[test]
    fn one_speed_goes_into_every_slot_and_comes_out_again() {
        let mouse = g502(false);
        let dir = tempfile::tempdir().expect("a folder");
        let backup = dir.path().join("mouse-backup.json");
        with_ratbagd(&mouse, async |bus| {
            let list = linux::mice(&bus).await.expect("the mouse");
            assert_eq!((list[0].name.as_str(), list[0].dpi()), ("Logitech G502 HERO", Some(1600)));
            assert!(!list[0].has_one_speed());

            let want = Want {
                dpi: Some(1610),
                one_speed: true,
                rate: Some(500),
                buttons: vec![(2, Turn::Plain), (3, Turn::Plain), (4, Turn::Nothing)],
            };
            assert_eq!(linux::apply_on(&bus, MODEL, &want, &backup).await, Ok(true));
            {
                let s = mouse.lock().expect("the mouse");
                assert_eq!(s.real.speeds, [(1600, 1600); 4], "the nearest speed it can have, everywhere");
                assert_eq!(s.real.maps, [(1, 1), (1, 2), (1, 6), (1, 7), (0, 0)]);
                assert_eq!((s.real.rate, s.commits), (500, 1));
            }
            assert!(linux::mice(&bus).await.expect("the mouse")[0].has_one_speed());
            assert_eq!(linux::apply_on(&bus, MODEL, &want, &backup).await, Ok(false), "written once only");
            assert_eq!(mouse.lock().expect("the mouse").commits, 1);

            // another change keeps the first backup, so Restore goes all the way back
            let other = Want { dpi: Some(400), ..want };
            assert_eq!(linux::apply_on(&bus, MODEL, &other, &backup).await, Ok(true));
            assert_eq!(linux::restore_on(&bus, MODEL, &backup).await, Ok(true));
            let s = mouse.lock().expect("the mouse");
            assert_eq!(s.real.speeds, [(800, 800), (1600, 1600), (2400, 2400), (3200, 3200)]);
            assert_eq!((s.real.maps[2], s.real.maps[4]), ((2, SPECIAL + 9), (2, SPECIAL + 11)));
            assert_eq!(s.real.rate, 1000);
        });
    }

    #[test]
    fn a_mouse_that_does_not_take_it_is_said_so() {
        let mouse = g502(true);
        let dir = tempfile::tempdir().expect("a folder");
        with_ratbagd(&mouse, async |bus| {
            let want = Want { dpi: Some(400), one_speed: true, ..Want::default() };
            let said = linux::apply_on(&bus, MODEL, &want, &dir.path().join("b.json")).await;
            assert!(said.is_err_and(|e| e.contains("did not take it")));
        });
    }

    #[test]
    fn without_one_speed_only_the_one_in_use_changes() {
        let mouse = g502(false);
        let dir = tempfile::tempdir().expect("a folder");
        with_ratbagd(&mouse, async |bus| {
            let want = Want { dpi: Some(1000), ..Want::default() };
            assert_eq!(linux::apply_on(&bus, MODEL, &want, &dir.path().join("b.json")).await, Ok(true));
        });
        let s = mouse.lock().expect("the mouse");
        assert_eq!(s.real.speeds, [(800, 800), (1000, 1000), (2400, 2400), (3200, 3200)]);
    }

    /// The bytes on the bus, as `sd_bus_message_read` takes them apart in ratbagd: one variant too many or too few
    /// and it refuses the call.
    #[test]
    fn values_go_out_the_way_ratbagd_reads_them() {
        use zbus::zvariant::{LE, serialized::Context, to_bytes};
        let bytes = |change: &Change| {
            let (.., value) = linux::as_property(change).expect("something to write");
            to_bytes(Context::new_dbus(LE, 0), &value).expect("bytes").to_vec()
        };
        let speed = Change::Speed { slot: "/r0".into(), dpi: 5, dpi_y: None };
        // the property's own variant, the one inside it, the number
        assert_eq!(bytes(&speed), [1, b'v', 0, 1, b'u', 0, 0, 0, 5, 0, 0, 0]);
        let map = Change::Map { button: "/b0".into(), to: Mapping::Button(6) };
        assert_eq!(
            bytes(&map),
            [4, b'(', b'u', b'v', b')', 0, 0, 0, 1, 0, 0, 0, 1, b'u', 0, 0, 6, 0, 0, 0],
            "a pair of the kind and a variant with the number"
        );
    }

    #[test]
    fn what_you_asked_for_is_stored_as_plain_json() {
        let want = Want {
            dpi: Some(800),
            one_speed: true,
            rate: None,
            buttons: vec![(2, Turn::Plain), (10, Turn::Nothing)],
        };
        assert_eq!(Want::from_json(&want.to_json()), Some(want));
        assert_eq!(Want::from_json(&json!({})), Some(Want::default()));
        assert_eq!(Want::from_json(&json!(null)), None);
        assert!(Mapping::Special(SPECIAL + 9).is_switch() && Mapping::Special(SPECIAL + 16).is_switch());
        assert!(!Mapping::Special(SPECIAL + 6).is_switch(), "the wheel's free spin");
    }
}
