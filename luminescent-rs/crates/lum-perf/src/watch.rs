//! What Performance does with each sample in the background (`modules/performance.py`): the alerts, the
//! priority rules for new processes and the apps that start Game mode by themselves. The settings are the
//! `alerts` and `rules` parts of `performance.json`, read as JSON so unknown keys stay where they are.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::format::bytes;
use crate::names::matches;
use crate::sample::{Priority, Proc, Sample};

/// Each alert waits this long before it tells you again.
const QUIET: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Alerts {
    over_since: HashMap<String, Instant>,
    alerted: HashMap<String, Instant>,
    /// Drives that were told about and have not been emptied since.
    full: HashSet<String>,
}

/// A JSON number as Python prints it: `30`, not `30.0`.
fn num(v: &Value) -> String {
    match v.as_i64() {
        Some(n) => n.to_string(),
        None => v.as_f64().map_or_else(|| v.to_string(), |f| f.to_string()),
    }
}

fn limit(rule: &Value, key: &str, default: f64) -> f64 {
    rule[key].as_f64().unwrap_or(default)
}

/// An app's CPU % as Options → CPU % for apps says: of one core, or of the whole CPU.
pub fn proc_cpu(p: &Proc, per_core: bool, logical: usize) -> f64 {
    if per_core { p.cpu } else { p.cpu / logical.max(1) as f64 }
}

impl Alerts {
    fn alert(
        &mut self,
        key: String,
        over: bool,
        secs: f64,
        now: Instant,
        title: &str,
        text: impl FnOnce() -> String,
    ) -> Option<Alert> {
        if !over {
            self.over_since.remove(&key);
            return None;
        }
        let since = *self.over_since.entry(key.clone()).or_insert(now);
        let recently = self.alerted.get(&key).is_some_and(|t| now.duration_since(*t) < QUIET);
        if now.duration_since(since).as_secs_f64() < secs || recently {
            return None;
        }
        self.alerted.insert(key, now);
        Some(Alert { title: title.to_owned(), text: text() })
    }

    /// The alerts that are due with this sample. `alerts` is `performance.json`'s `alerts`.
    pub fn check(&mut self, s: &Sample, alerts: &Value, per_core: bool, now: Instant) -> Vec<Alert> {
        let mut out = Vec::new();
        if alerts["on"].as_bool() != Some(true) {
            return out;
        }
        let on = |k: &str| alerts[k]["on"].as_bool() == Some(true);
        let r = &alerts["cpu"];
        if on("cpu") {
            let usage = s.cpu.usage;
            out.extend(self.alert(
                "cpu".into(),
                usage >= limit(r, "over", 90.0),
                limit(r, "for", 30.0),
                now,
                "Processor busy",
                || format!("The CPU has been at {usage:.0} % for {} s.", num(&r["for"])),
            ));
        }
        let r = &alerts["mem"];
        if on("mem") {
            let m = &s.mem;
            out.extend(self.alert(
                "mem".into(),
                m.percent >= limit(r, "over", 90.0),
                limit(r, "for", 20.0),
                now,
                "Memory nearly full",
                || format!("{} of {} in use ({:.0} %).", bytes(m.used), bytes(m.total), m.percent),
            ));
        }
        let r = &alerts["cpu_temp"];
        if on("cpu_temp")
            && let Some(t) = s.cpu.temp
        {
            out.extend(self.alert(
                "cpu_temp".into(),
                t >= limit(r, "over", 90.0),
                limit(r, "for", 10.0),
                now,
                "Processor hot",
                || format!("The CPU is at {t:.0} °C."),
            ));
        }
        for g in &s.gpus {
            let r = &alerts["gpu_temp"];
            if on("gpu_temp")
                && let Some(t) = g.temp
            {
                let key = format!("gpu_temp:{}", g.id);
                out.extend(self.alert(
                    key,
                    t >= limit(r, "over", 85.0),
                    limit(r, "for", 10.0),
                    now,
                    "GPU hot",
                    || format!("{} is at {t:.0} °C.", g.name),
                ));
            }
            let r = &alerts["vram"];
            if on("vram")
                && !g.integrated
                && let Some(total) = g.vram_total.filter(|t| *t > 0)
            {
                let used = g.vram_used.unwrap_or(0);
                let pct = 100.0 * used as f64 / total as f64;
                let key = format!("vram:{}", g.id);
                out.extend(self.alert(
                    key,
                    pct >= limit(r, "over", 95.0),
                    limit(r, "for", 20.0),
                    now,
                    "VRAM nearly full",
                    || {
                        format!(
                            "{}: {} of {} ({pct:.0} %). Games may stutter.",
                            g.name,
                            bytes(used),
                            bytes(total)
                        )
                    },
                ));
            }
        }
        let r = &alerts["disk_full"];
        if on("disk_full") {
            let skip = names(&r["skip"]);
            for d in s.disk.drives.iter().filter(|d| !skip.contains(&d.mount)) {
                let over = limit(r, "over", 95.0);
                if d.percent < over - 2.0 {
                    self.full.remove(&d.mount);
                }
                // once: a drive full of games stays full, and it was told every ten minutes
                if d.percent < over || !self.full.insert(d.mount.clone()) {
                    continue;
                }
                let key = format!("disk:{}", d.mount);
                out.extend(self.alert(key, true, 0.0, now, "Drive nearly full", || {
                    format!(
                        "{} is {:.0} % full ({} free).",
                        d.mount,
                        d.percent,
                        bytes(d.total.saturating_sub(d.used))
                    )
                }));
            }
        }
        let r = &alerts["battery"];
        if on("battery")
            && let Some(b) = &s.battery
        {
            let low = b.percent <= limit(r, "under", 15.0) && !b.plugged;
            out.extend(self.alert("battery".into(), low, 0.0, now, "Battery low", || {
                format!("{:.0} % left.", b.percent)
            }));
        }
        let r = &alerts["app_cpu"];
        if on("app_cpu")
            && let Some(procs) = &s.procs
        {
            let mut hot = HashSet::new();
            for p in procs {
                let cpu = proc_cpu(p, per_core, s.cpu.logical);
                if cpu >= limit(r, "over", 60.0) {
                    hot.insert(p.pid);
                    let key = format!("app:{}", p.pid);
                    out.extend(self.alert(
                        key,
                        true,
                        limit(r, "for", 60.0),
                        now,
                        "An app is using a lot of CPU",
                        || {
                            format!(
                                "{} (PID {}) has used {cpu:.0} % of the CPU for over {} s.",
                                p.name(),
                                p.pid,
                                num(&r["for"])
                            )
                        },
                    ));
                }
            }
            self.over_since.retain(|k, _| {
                k.strip_prefix("app:")
                    .and_then(|pid| pid.parse().ok())
                    .is_none_or(|pid: u32| hot.contains(&pid))
            });
        }
        out
    }
}

/// What a rule asks for one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleAction {
    pub pid: u32,
    pub rule: String,
    pub priority: Option<Priority>,
    pub cores: Vec<usize>,
}

/// Remembers which (process, rule) pairs were already applied, so a rule acts once on each new process.
#[derive(Debug, Default)]
pub struct Rules {
    done: HashSet<(u32, usize)>,
}

impl Rules {
    /// Applies the rules again from scratch (after one was edited).
    pub fn forget(&mut self) {
        self.done.clear();
    }

    /// What the rules ask for the processes they have not acted on yet. `rules` is `performance.json`'s list.
    pub fn due(&mut self, procs: &[Proc], rules: &Value) -> Vec<RuleAction> {
        let Some(rules) = rules.as_array().filter(|r| !r.is_empty()) else { return Vec::new() };
        let alive: HashSet<u32> = procs.iter().map(|p| p.pid).collect();
        self.done.retain(|(pid, _)| alive.contains(pid));
        let mut out = Vec::new();
        for p in procs {
            for (i, rule) in rules.iter().enumerate() {
                let name = rule["match"].as_str().unwrap_or("").to_owned();
                if self.done.contains(&(p.pid, i)) || !matches(&p.meta, std::slice::from_ref(&name)) {
                    continue;
                }
                self.done.insert((p.pid, i));
                let priority =
                    rule["priority"].as_str().and_then(Priority::from_key).filter(|p| *p != Priority::Normal);
                let cores: Vec<usize> = rule["cores"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.as_u64())
                    .map(|c| c as usize)
                    .collect();
                if priority.is_some() || !cores.is_empty() {
                    out.push(RuleAction { pid: p.pid, rule: name, priority, cores });
                }
            }
        }
        out
    }
}

/// The names in a JSON list of strings.
pub fn names(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The first running process from Game mode's "start by itself" list.
pub fn running_game<'a>(procs: &'a [Proc], auto: &[String]) -> Option<&'a Proc> {
    if auto.is_empty() {
        return None;
    }
    procs.iter().find(|p| matches(&p.meta, auto))
}

/// The processes on Game mode's "lower the priority" list that are not lowered yet, with the priority each had.
pub fn to_lower(
    procs: &[Proc],
    lower: &[String],
    lowered: &HashMap<u32, Option<Priority>>,
) -> Vec<(u32, Option<Priority>)> {
    if lower.is_empty() {
        return Vec::new();
    }
    procs
        .iter()
        .filter(|p| !lowered.contains_key(&p.pid) && matches(&p.meta, lower))
        .map(|p| (p.pid, p.priority))
        .collect()
}

/// The cores in "0,1,2,3" or "0-3", inside 0 to n - 1, sorted (the Alerts page's rule field).
pub fn parse_cores(text: &str, n: usize) -> Vec<usize> {
    let mut out = std::collections::BTreeSet::new();
    for part in text.replace(' ', "").split(',') {
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.parse::<i64>(), b.parse::<i64>()) {
                let hi = b.min(n as i64 - 1);
                for c in a.max(0)..=hi {
                    out.insert(c as usize);
                }
            }
        } else if let Ok(c) = part.parse::<usize>()
            && c < n
        {
            out.insert(c);
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::sample::{Battery, Drive, Gpu, ProcMeta};

    fn proc(pid: u32, name: &str, cpu: f64) -> Proc {
        Proc {
            pid,
            ppid: 1,
            meta: Arc::new(ProcMeta { name: name.into(), proc: name.into(), ..ProcMeta::default() }),
            cpu,
            mem: 0,
            threads: 1,
            priority: Some(Priority::Normal),
            nice: Some(0),
            status: "running",
            disk: None,
            gpu: 0.0,
            vram: 0,
        }
    }

    fn alerts() -> Value {
        json!({
            "on": true,
            "cpu": {"on": true, "over": 90, "for": 30},
            "mem": {"on": true, "over": 90, "for": 20},
            "vram": {"on": true, "over": 95, "for": 20},
            "cpu_temp": {"on": true, "over": 90, "for": 10},
            "gpu_temp": {"on": true, "over": 85, "for": 10},
            "app_cpu": {"on": true, "over": 60, "for": 60},
            "disk_full": {"on": true, "over": 95},
            "battery": {"on": true, "under": 15},
        })
    }

    #[test]
    fn an_alert_waits_its_time_then_keeps_quiet_for_ten_minutes() {
        let mut a = Alerts::default();
        let mut s = Sample::default();
        s.cpu.usage = 95.0;
        s.cpu.logical = 8;
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        assert!(a.check(&s, &alerts(), false, at(0)).is_empty());
        assert!(a.check(&s, &alerts(), false, at(29)).is_empty());
        let due = a.check(&s, &alerts(), false, at(30));
        assert_eq!(
            due,
            [Alert { title: "Processor busy".into(), text: "The CPU has been at 95 % for 30 s.".into() }]
        );
        assert!(a.check(&s, &alerts(), false, at(400)).is_empty(), "quiet for ten minutes");
        s.cpu.usage = 10.0;
        assert!(a.check(&s, &alerts(), false, at(401)).is_empty());
        s.cpu.usage = 95.0;
        assert!(a.check(&s, &alerts(), false, at(631)).is_empty(), "it went under, so the 30 s start again");
        assert_eq!(a.check(&s, &alerts(), false, at(661)).len(), 1);
        let mut off = alerts();
        off["on"] = json!(false);
        assert!(Alerts::default().check(&s, &off, false, at(1000)).is_empty());
    }

    #[test]
    fn a_full_drive_is_told_once_until_it_was_emptied() {
        let mut a = Alerts::default();
        let t0 = Instant::now();
        let mut look = |percent: f64, mins: u64, alerts: &Value| {
            let mut s = Sample::default();
            s.disk.drives = Arc::new(vec![Drive { mount: "/games".into(), percent, ..Drive::default() }]);
            a.check(&s, alerts, false, t0 + Duration::from_secs(60 * mins)).len()
        };
        assert_eq!(look(97.0, 0, &alerts()), 1);
        assert_eq!(look(97.0, 11, &alerts()), 0, "it is meant to be full");
        assert_eq!(look(94.0, 30, &alerts()), 0);
        assert_eq!(look(97.0, 31, &alerts()), 0, "a little less for a moment is not emptied");
        assert_eq!(look(80.0, 60, &alerts()), 0);
        assert_eq!(look(96.0, 90, &alerts()), 1);
        assert_eq!(look(80.0, 100, &alerts()), 0);
        let mut skip = alerts();
        skip["disk_full"]["skip"] = json!(["/games"]);
        assert_eq!(look(99.0, 200, &skip), 0);
    }

    #[test]
    fn the_texts_as_python_writes_them() {
        let mut s = Sample::default();
        s.cpu.logical = 4;
        s.cpu.temp = Some(93.4);
        s.mem.percent = 50.0;
        s.gpus.push(Gpu {
            id: "nv0".into(),
            name: "RTX 4070".into(),
            temp: Some(70.0),
            vram_used: Some(11_811_160_064),
            vram_total: Some(12_884_901_888),
            ..Gpu::default()
        });
        s.disk.drives = Arc::new(vec![Drive {
            mount: "/".into(),
            used: 970 * 1_073_741_824,
            total: 1000 * 1_073_741_824,
            percent: 97.0,
            ..Drive::default()
        }]);
        s.battery = Some(Battery { percent: 9.0, plugged: false, secs_left: None });
        s.procs = Some(vec![proc(77, "blender", 300.0), proc(78, "idle", 1.0)]);
        let mut a = Alerts::default();
        let t0 = Instant::now();
        let first = a.check(&s, &alerts(), false, t0);
        let texts: Vec<&str> = first.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["/ is 97 % full (30.0 GB free).", "9 % left."]);
        let later = a.check(&s, &alerts(), false, t0 + Duration::from_secs(61));
        let texts: Vec<&str> = later.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(
            texts,
            ["The CPU is at 93 °C.", "blender (PID 77) has used 75 % of the CPU for over 60 s."],
            "VRAM at 92 % is under its 95 %, the GPU at 70 °C under its 85"
        );
    }

    #[test]
    fn rules_act_once_on_each_new_process() {
        let mut rules = Rules::default();
        let list = json!([{"match": "discord", "priority": "below", "cores": []}, {"match": "steam", "priority": "normal", "cores": [0, 1]}]);
        let procs = vec![proc(10, "Discord", 1.0), proc(11, "steamwebhelper", 1.0), proc(12, "bash", 0.0)];
        let due = rules.due(&procs, &list);
        assert_eq!(
            due,
            [
                RuleAction {
                    pid: 10,
                    rule: "discord".into(),
                    priority: Some(Priority::Below),
                    cores: vec![]
                },
                RuleAction { pid: 11, rule: "steam".into(), priority: None, cores: vec![0, 1] },
            ]
        );
        assert!(rules.due(&procs, &list).is_empty());
        let restarted = vec![proc(20, "Discord", 1.0)];
        assert_eq!(rules.due(&restarted, &list).len(), 1);
        rules.forget();
        assert_eq!(rules.due(&restarted, &list).len(), 1);
        assert!(rules.due(&restarted, &json!([])).is_empty());
    }

    #[test]
    fn game_lists() {
        let procs = vec![proc(1, "bash", 0.0), proc(2, "cs2", 50.0), proc(3, "firefox", 5.0)];
        assert_eq!(running_game(&procs, &["cs2".to_owned()]).map(|p| p.pid), Some(2));
        assert!(running_game(&procs, &[]).is_none());
        let mut lowered = HashMap::new();
        assert_eq!(to_lower(&procs, &["firefox".to_owned()], &lowered), [(3, Some(Priority::Normal))]);
        lowered.insert(3, Some(Priority::Normal));
        assert!(to_lower(&procs, &["firefox".to_owned()], &lowered).is_empty());
        assert_eq!(names(&json!(["a", 3, "b"])), ["a", "b"]);
    }

    #[test]
    fn cores_like_python() {
        assert_eq!(parse_cores("0,1, 2", 8), [0, 1, 2]);
        assert_eq!(parse_cores("2-5,9,x,7", 8), [2, 3, 4, 5, 7]);
        assert_eq!(parse_cores("6-20", 8), [6, 7]);
        assert!(parse_cores("", 8).is_empty());
    }
}
