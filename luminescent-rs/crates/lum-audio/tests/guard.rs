//! The guard against Python's own `HearingModule`, tick by tick (fixtures/hearing_cases.json): the same
//! readings into the same pretend sound server must give the same levels, dose, volumes and messages.

use indexmap::IndexMap;
use lum_audio::guard::{self, Guard, GuardSettings, LocalTime, Mode, Notice, Own};
use lum_audio::output::{CubicOutput, Device, Output, Reading, Server, SinkState, Source, StreamVolume};
use serde_json::{Value, json};

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v["float"].as_str().and_then(|s| s.parse().ok()))
}

#[derive(Debug)]
struct Fake {
    master: Vec<f64>,
    streams: Vec<(String, Vec<f64>)>,
}

impl Server for Fake {
    fn sink(&mut self, index: u32) -> Result<SinkState, String> {
        Ok(SinkState { index, volumes: self.master.clone(), muted: false, running: true })
    }

    fn streams(&mut self, _sink: u32) -> Result<Vec<StreamVolume>, String> {
        self.all_streams()
    }

    fn all_streams(&mut self) -> Result<Vec<StreamVolume>, String> {
        let one = |(k, v): &(String, Vec<f64>)| StreamVolume {
            key: k.clone(),
            values: v.clone(),
            app: String::new(),
        };
        Ok(self.streams.iter().map(one).collect())
    }

    fn set_stream(&mut self, key: &str, values: &[f64]) -> Result<(), String> {
        let s = self.streams.iter_mut().find(|s| s.0 == key).ok_or("no such stream")?;
        s.1 = values.to_vec();
        Ok(())
    }

    fn set_sink(&mut self, _index: u32, value: f64, channels: usize) -> Result<(), String> {
        self.master = vec![value; channels];
        Ok(())
    }
}

fn flat(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn notes(list: &[Notice]) -> Value {
    Value::Array(
        list.iter()
            .map(|n| match n {
                Notice::Notify(m) => json!(["notify", m]),
                Notice::Toast(m) => json!(["toast", m]),
                Notice::Event { name, text } => json!(["event", name, text]),
            })
            .collect(),
    )
}

#[test]
fn the_guard_does_what_python_does() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    let local = LocalTime { date: "2026-11-23".into(), minute: 14 * 60 + 30 };
    for sc in cases["guard"].as_array().expect("scenarios") {
        let name = sc["name"].as_str().expect("name");
        let settings = sc["settings"].clone();
        let mut guard = Guard::new(
            GuardSettings::from_section(|k| match k {
                // Python said it again every 30 seconds
                "warn_every_minutes" => Some(json!(0.5)),
                _ => settings.get(k).cloned(),
            }),
            &local.date,
        );
        let master = num(&sc["master"]).expect("master");
        let streams: Vec<(String, Vec<f64>)> = sc["streams"]
            .as_object()
            .expect("streams")
            .iter()
            .map(|(k, v)| (k.clone(), vec![num(v).expect("volume"); 2]))
            .collect();
        let device =
            Device { id: "alsa_output.test".into(), name: "Test headphones".into(), ..Device::default() };
        let fake = Fake { master: vec![master; 2], streams };
        let sink = SinkState { index: 1, volumes: fake.master.clone(), muted: false, running: true };
        let mut out = CubicOutput::new(fake, device.clone(), sink);
        let mut file = json!({});
        if let Some(cal) = sc.get("calibration") {
            let mut entry = cal.clone();
            entry["name"] = json!(device.name);
            file["calibrations"] = json!({ device.id.clone(): entry });
        }
        guard.load(Some(file), &local.date);
        let mut clock = 1000.0f64;
        let mut last_tick = clock;
        let mut ticks = sc["ticks"].as_array().expect("ticks").iter();
        let mut i = 0;
        for step in sc["steps"].as_array().expect("steps") {
            let count = step[0].as_u64().expect("count");
            let signal = num(&step[1]);
            match step[2].as_array().map(|a| a[0].as_str().unwrap_or_default()) {
                Some("master") => {
                    let v = num(&step[2][1]).expect("volume");
                    out.server.master = vec![v; 2];
                }
                Some("stream") => {
                    let key = step[2][1].to_string();
                    let v = num(&step[2][2]).expect("volume");
                    out.server.set_stream(&key, &[v, v]).expect("stream");
                }
                Some("stop") => {
                    guard.stop(clock, Some(&mut out));
                    out.reset_dip(clock).expect("reset");
                }
                _ => {}
            }
            for _ in 0..count {
                clock += 0.2;
                let dt = (clock - last_tick).clamp(0.0, 1.0);
                last_tick = clock;
                out.refresh(clock).expect("refresh");
                let reading = Reading {
                    level: signal,
                    secs: dt,
                    source: if signal.is_some() { Source::Loopback } else { Source::Silence },
                    volume_db: out.volume_db(),
                    volume_pct: out.volume_linear() * 100.0,
                    muted: false,
                    dip_db: out.dip_db(),
                };
                let said = guard.tick(clock, &local, Some(reading), &mut out);
                let want = ticks.next().expect("a tick from Python");
                let at = format!("{name}, tick {i}");
                match (guard.display_level, num(&want["display"])) {
                    (Some(a), Some(b)) => assert!(close(a, b, 1e-3), "{at}: display {a} against {b}"),
                    (a, b) => assert_eq!(a.is_some(), b.is_some(), "{at}: display {a:?} against {b:?}"),
                }
                assert!(
                    close(guard.dose, num(&want["dose"]).expect("dose"), 1e-8),
                    "{at}: dose {}",
                    guard.dose
                );
                assert!(
                    close(guard.listen_seconds, num(&want["listen"]).expect("listen"), 1e-3),
                    "{at}: listen"
                );
                match (guard.restore_to, num(&want["restore_to"])) {
                    (Some(a), Some(b)) => assert!(close(a, b, 1e-3), "{at}: restore_to {a} against {b}"),
                    (a, b) => assert_eq!(a.is_some(), b.is_some(), "{at}: restore_to {a:?} against {b:?}"),
                }
                let m = flat(&out.server.master);
                assert!(close(m, num(&want["master"]).expect("master"), 1e-5), "{at}: master {m}");
                assert!(
                    close(out.dip_db(), num(&want["dip"]).expect("dip"), 1e-3),
                    "{at}: dip {}",
                    out.dip_db()
                );
                for (k, v) in want["streams"].as_object().expect("streams") {
                    let got =
                        out.server.streams.iter().find(|s| &s.0 == k).map(|s| flat(&s.1)).expect("stream");
                    assert!(close(got, num(v).expect("volume"), 1e-5), "{at}: stream {k} {got} against {v}");
                }
                assert_eq!(notes(&said), want["notes"], "{at}");
                i += 1;
            }
        }
        let end = &sc["end"];
        let m = flat(&out.server.master);
        assert!(close(m, num(&end["master"]).expect("master"), 1e-5), "{name} at the end: master {m}");
        for (k, v) in end["streams"].as_object().expect("streams") {
            let got = out.server.streams.iter().find(|s| &s.0 == k).map(|s| flat(&s.1)).expect("stream");
            assert!(close(got, num(v).expect("volume"), 1e-5), "{name} at the end: stream {k} {got}");
        }
        assert!(ticks.next().is_none(), "{name}: Python ticked more");
    }
}

#[test]
fn hearing_json_loads_and_saves_like_python() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    let dates: Vec<String> = (17..=23).map(|d| format!("2026-11-{d}")).collect();
    for case in cases["files"].as_array().expect("files") {
        let name = case["name"].as_str().expect("name");
        let mut g = Guard::new(GuardSettings::default(), "2026-11-23");
        g.load(Some(case["file"].clone()), "2026-11-23");
        assert!(close(g.dose, num(&case["dose"]).expect("dose"), 1e-9), "{name}: dose {}", g.dose);
        assert!(close(g.listen_seconds, num(&case["listen"]).expect("listen"), 1e-9), "{name}: listen");
        let minutes: Value = g
            .minutes
            .iter()
            .map(|(m, [e, s])| (m.to_string(), json!([guard::round_to(*e, 3), s])))
            .collect::<serde_json::Map<_, _>>()
            .into();
        let mut want_minutes = case["minutes"].clone();
        if let Some(obj) = want_minutes.as_object_mut() {
            for v in obj.values_mut() {
                v[0] = json!(num(&v[0]).expect("energy"));
                v[1] = json!(num(&v[1]).expect("secs"));
            }
        }
        let mut sorted: Vec<_> = minutes.as_object().expect("map").iter().collect();
        sorted.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0));
        for (k, v) in sorted {
            let w = &want_minutes[k];
            assert!(
                close(
                    v[0].as_f64().unwrap_or(0.0),
                    w[0].as_f64().unwrap_or(-1.0),
                    1e-3 * w[0].as_f64().unwrap_or(1.0).abs().max(1.0)
                ),
                "{name}: minute {k}"
            );
            assert_eq!(v[1], w[1], "{name}: minute {k}");
        }
        assert_eq!(g.minutes.len(), want_minutes.as_object().map_or(0, |m| m.len()), "{name}");
        let week = g.week(&dates);
        for (got, want) in week.iter().zip(case["week"].as_array().expect("week")) {
            assert_eq!(got.0, want[0].as_str().expect("date"), "{name}");
            match (got.1, num(&want[1])) {
                (Some(a), Some(b)) => assert!(close(a, b, 1e-5), "{name} {}: avg {a} against {b}", got.0),
                (a, b) => assert_eq!(a.is_some(), b.is_some(), "{name} {}", got.0),
            }
            assert!(close(got.2, num(&want[2]).expect("dose"), 1e-6), "{name} {}: dose", got.0);
        }
        let saved = g.save_value(0.0);
        let text = lum_core::pyjson::to_string(&saved, lum_core::pyjson::Style::COMPACT);
        let want = lum_core::pyjson::to_string(&case["saved"], lum_core::pyjson::Style::COMPACT);
        assert_eq!(text, want, "{name}");
    }
}

#[test]
fn today_bars_like_the_python_chart() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    for case in cases["today"].as_array().expect("today") {
        let name = case["name"].as_str().expect("name");
        let raw: IndexMap<u32, [f64; 2]> = case["raw"]
            .as_object()
            .expect("raw")
            .iter()
            .map(|(k, v)| (k.parse().expect("minute"), [num(&v[0]).expect("e"), num(&v[1]).expect("s")]))
            .collect();
        let got = guard::today_bars(&raw, 14 * 60 + 30);
        assert_eq!(json!([got.span.0, got.span.1]), case["span"], "{name}");
        assert_eq!(json!(got.bucket), case["bucket"], "{name}");
        let want = case["bars"].as_array().expect("bars");
        assert_eq!(got.bars.len(), want.len(), "{name}");
        for (g, w) in got.bars.iter().zip(want) {
            assert_eq!(json!(g.0), w[0], "{name}");
            match (g.1, num(&w[1])) {
                (Some(a), Some(b)) => assert!(close(a, b, 1e-9), "{name}: {a} against {b}"),
                (a, b) => assert_eq!(a.is_some(), b.is_some(), "{name}"),
            }
            assert!(close(g.2, num(&w[2]).expect("secs"), 1e-9), "{name}");
        }
    }
}

/// A device with some music on it, and a guard that listens for `secs`.
fn listen(guard: &mut Guard, device: &Device, clock: &mut f64, secs: f64) -> Vec<Notice> {
    let local = LocalTime { date: "2026-11-23".into(), minute: 14 * 60 + 30 };
    let fake = Fake { master: vec![1.0; 2], streams: Vec::new() };
    let sink = SinkState { index: 1, volumes: vec![1.0; 2], muted: false, running: true };
    let mut out = CubicOutput::new(fake, device.clone(), sink);
    let mut said = Vec::new();
    for _ in 0..(secs / 0.2) as usize {
        *clock += 0.2;
        let reading = Reading {
            level: Some(-15.0),
            secs: 0.2,
            source: Source::Loopback,
            volume_db: 0.0,
            volume_pct: 100.0,
            muted: false,
            dip_db: 0.0,
        };
        said.extend(guard.tick(*clock, &local, Some(reading), &mut out));
    }
    said
}

fn device(id: &str, speakers: bool) -> Device {
    Device { id: id.into(), name: "Card".into(), hw_volume: false, speakers }
}

#[test]
fn each_jack_has_its_own_calibration_and_starts_with_the_card_s() {
    let mut guard = Guard::new(GuardSettings::default(), "2026-11-23");
    guard
        .load(Some(json!({"calibrations": {"card": {"db": 97.5, "name": "Card", "kept": 1}}})), "2026-11-23");
    assert_eq!(guard.calibration_for("card#headphones"), (97.5, true));
    guard.set_calibration("card#headphones", "Card", Some(110.0), "2026-11-23");
    assert_eq!(guard.calibration_for("card#headphones"), (110.0, true));
    assert_eq!(guard.calibration_for("card#speaker"), (97.5, true));
    // back to the default, not to what the whole card had
    guard.set_calibration("card#headphones", "Card", None, "2026-11-23");
    assert_eq!(guard.calibration_for("card#headphones"), (105.0, false));
    guard.set_calibration("card", "Card", None, "2026-11-23");
    assert_eq!(guard.calibration_for("card#speaker"), (105.0, false));
}

#[test]
fn speakers_are_recorded_but_are_no_dose() {
    let mut guard = Guard::new(GuardSettings { mode: Mode::Monitor, ..Default::default() }, "2026-11-23");
    let mut clock = 1000.0;
    assert!(listen(&mut guard, &device("card#speaker", true), &mut clock, 10.0).is_empty());
    assert_eq!(guard.dose, 0.0);
    assert!(guard.listen_seconds > 9.0 && guard.active.mode == Mode::Record);
    // told that these are headphones after all, with a limit of their own
    let own = Own { speakers: Some(false), limit_db: Some(70.0), ..Default::default() };
    guard.set_own("card#speaker", "Card", &own);
    let said = listen(&mut guard, &device("card#speaker", true), &mut clock, 10.0);
    assert!(guard.dose > 0.0 && guard.active.limit_db == 70.0);
    assert!(
        said.iter().any(|n| matches!(n, Notice::Notify(t) if t.contains("above your 70 dB"))),
        "{said:?}"
    );
    assert_eq!(guard.own("card#speaker"), own);
    // nothing at all on another one
    guard.set_own("tv", "TV", &Own { mode: Some(Mode::Off), ..Default::default() });
    let before = guard.listen_seconds;
    listen(&mut guard, &device("tv", false), &mut clock, 5.0);
    assert_eq!(guard.listen_seconds, before);
}

#[test]
fn a_warning_waits_as_long_as_it_is_told_to_and_can_be_put_off() {
    let settings = GuardSettings { mode: Mode::Monitor, warn_dose: false, ..Default::default() };
    let mut guard = Guard::new(GuardSettings { warn_every: 60.0, ..settings }, "2026-11-23");
    let mut clock = 1000.0;
    let card = device("card", false);
    let warnings = |said: &[Notice]| said.iter().filter(|n| matches!(n, Notice::Notify(_))).count();
    assert_eq!(warnings(&listen(&mut guard, &card, &mut clock, 150.0)), 3);
    guard.snooze(clock, 200.0);
    assert!(guard.snoozed_for(clock).is_some());
    assert_eq!(warnings(&listen(&mut guard, &card, &mut clock, 190.0)), 0);
    assert_eq!(warnings(&listen(&mut guard, &card, &mut clock, 20.0)), 1);
    assert!(guard.csv().starts_with("date,average_dba,dose_percent,listened_minutes\n2026-11-23,"));
}
