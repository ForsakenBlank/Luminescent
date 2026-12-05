//! The A-weighting against Python's FIR: the same test signals, read in 200 ms chunks as the Python loopback
//! read them, must give the same level within 1 dB (fixtures/hearing_cases.json). The whole signal agrees within
//! 0.5 dB from 40 Hz up; the FIR reads 0.19 dB under its own curve everywhere (its window), which stays as a
//! difference: a calibration made with the Python app is off by that much at most.

use std::f64::consts::PI;

use lum_audio::dsp::{self, Meter};
use serde_json::Value;

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v["float"].as_str().and_then(|s| s.parse().ok())).expect("a number")
}

fn pink(seed: u32, frames: usize, amp: f64) -> Vec<f64> {
    let (mut s, mut b0, mut b1, mut b2) = (seed, 0.0, 0.0, 0.0);
    (0..frames)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let w = f64::from(s) / 2f64.powi(31) - 1.0;
            b0 = 0.99765 * b0 + w * 0.0990460;
            b1 = 0.96300 * b1 + w * 0.2965164;
            b2 = 0.57000 * b2 + w * 1.0526913;
            amp * (b0 + b1 + b2 + w * 0.1848)
        })
        .collect()
}

fn signal(case: &Value) -> Vec<f64> {
    let rate = num(&case["rate"]);
    let frames = case["frames"].as_u64().expect("frames") as usize;
    let amp = num(&case["amp"]);
    match case["kind"].as_str() {
        Some("sine") => {
            let f = num(&case["freq"]);
            (0..frames).map(|n| amp * (2.0 * PI * f * n as f64 / rate).sin()).collect()
        }
        Some("sweep") => {
            let (f1, f2) = (num(&case["from"]), num(&case["to"]));
            let length = frames as f64 / rate;
            let k = (f2 / f1).ln();
            (0..frames)
                .map(|n| {
                    let t = n as f64 / rate;
                    amp * (2.0 * PI * f1 * length / k * ((t / length * k).exp() - 1.0)).sin()
                })
                .collect()
        }
        _ => pink(case["seed"].as_u64().expect("seed") as u32, frames, amp),
    }
}

#[test]
fn levels_match_the_python_filter() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    let mut worst = (0.0f64, String::new());
    for case in cases["signals"].as_array().expect("signals") {
        let rate = case["rate"].as_u64().expect("rate") as u32;
        let chunk = case["chunk"].as_u64().expect("chunk") as usize;
        let left = signal(case);
        let samples: Vec<f32> = left.iter().flat_map(|&x| [x as f32, (x * 0.5) as f32]).collect();
        let mut meter = Meter::new(rate, 2);
        let mut total = 0.0;
        let name = format!("{} {} {}", case["kind"], rate, case.get("freq").map_or(0.0, num));
        for (i, (part, want)) in
            samples.chunks(chunk * 2).zip(case["levels"].as_array().expect("levels")).enumerate()
        {
            meter.feed(part);
            let m = meter.take();
            total += m.energy;
            let got = 10.0 * (m.energy.max(1e-30) / m.frames as f64).log10() + dsp::SINE_RMS_DB;
            // the first chunk is where both filters start from silence, each in its own way
            if i > 0 && case["freq"].as_f64() != Some(31.5) {
                let diff = (got - num(want)).abs();
                if diff > worst.0 {
                    worst = (diff, format!("{name}, chunk {i}: {got:.2} against {:.2}", num(want)));
                }
            }
        }
        let level = 10.0 * (total / (samples.len() / 2) as f64).log10() + dsp::SINE_RMS_DB;
        let want = num(&case["level"]);
        if case["freq"].as_f64() == Some(31.5) {
            // The Python FIR is 1.2 dB off the IEC curve down here (its docstring promises ~1 dB), so the
            // biquads are held to the curve itself and to Python within 1.5 dB.
            let curve = num(&case["unweighted"]) + dsp::a_weighting_db(31.5);
            assert!((level - curve).abs() < 0.2, "{name}: {level:.2} dBFS, the curve says {curve:.2}");
            assert!((level - want).abs() < 1.5, "{name}: {level:.2} dBFS, Python {want:.2}");
        } else {
            assert!((level - want).abs() < 0.5, "{name}: {level:.2} dBFS, Python {want:.2}");
        }
    }
    assert!(worst.0 < 1.0, "worst chunk: {}", worst.1);
    eprintln!("worst chunk difference: {:.3} dB ({})", worst.0, worst.1);
}

#[test]
fn the_filter_follows_the_python_curve() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    for pair in cases["curve"].as_array().expect("curve") {
        let (f, want) = (num(&pair[0]), num(&pair[1]));
        assert!((dsp::a_weighting_db(f) - want).abs() < 1e-3, "{f} Hz");
        if (31.5..=16000.0).contains(&f) {
            let got = dsp::AWeighting::new(48000, 1).response_db(f, 48000.0);
            assert!((got - want).abs() < 0.5, "{f} Hz: {got:.2}, curve {want:.2}");
        }
    }
}

#[test]
fn helpers_match_python() {
    let cases = lum_fixtures::read_json("hearing_cases.json");
    let h = &cases["helpers"];
    for c in h["safe_seconds"].as_array().expect("cases") {
        let (db, want) = (num(&c[0]), num(&c[1]));
        assert!((dsp::safe_seconds(db) - want).abs() <= want * 1e-12, "{db}");
    }
    for c in h["fmt_duration"].as_array().expect("cases") {
        assert_eq!(dsp::fmt_duration(num(&c[0])), c[1].as_str().expect("text"), "{}", c[0]);
    }
    for c in h["short_duration"].as_array().expect("cases") {
        assert_eq!(dsp::short_duration(num(&c[0])), c[1].as_str().expect("text"), "{}", c[0]);
    }
    for c in h["db"].as_array().expect("cases") {
        let got = dsp::energy_db(num(&c[0]), num(&c[1]));
        match c[2].is_null() {
            true => assert!(got.is_none()),
            false => assert!((got.expect("a level") - num(&c[2])).abs() < 1e-9),
        }
    }
}
