//! Numbers as the Performance pages print them.

use std::sync::atomic::{AtomicU8, Ordering};

/// How sizes are written (`performance.units`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    /// 1024 bytes a step, and called KB, MB and GB, as most apps do.
    #[default]
    Usual,
    /// The same numbers with their proper names: KiB, MiB, GiB.
    Binary,
    /// 1000 bytes a step, as on the box of a drive.
    Thousands,
}

static UNITS: AtomicU8 = AtomicU8::new(0);

impl Units {
    pub fn from_key(key: &str) -> Units {
        match key {
            "gib" => Units::Binary,
            "thousands" => Units::Thousands,
            _ => Units::Usual,
        }
    }

    fn now() -> Units {
        match UNITS.load(Ordering::Relaxed) {
            1 => Units::Binary,
            2 => Units::Thousands,
            _ => Units::Usual,
        }
    }

    fn step(self) -> f64 {
        if self == Units::Thousands { 1000.0 } else { 1024.0 }
    }

    fn names(self) -> [&'static str; 5] {
        if self == Units::Binary { ["B", "KiB", "MiB", "GiB", "TiB"] } else { ["B", "KB", "MB", "GB", "TB"] }
    }

    fn size(self, mut n: f64, digits: usize) -> String {
        let names = self.names();
        let mut at = 0;
        while n.abs() >= self.step() && at + 1 < names.len() {
            n /= self.step();
            at += 1;
        }
        let digits = if at < 2 { 0 } else { digits };
        format!("{n:.digits$} {}", names[at])
    }

    /// `3.1 / 12.0 GB`: both in the unit of the second.
    fn of(self, used: f64, total: f64) -> String {
        let mut unit = 1.0;
        let mut at = 0;
        while total / unit >= self.step() && at + 1 < self.names().len() {
            unit *= self.step();
            at += 1;
        }
        format!("{:.1} / {:.1} {}", used / unit, total / unit, self.names()[at])
    }
}

pub fn set_units(units: Units) {
    UNITS.store(units as u8, Ordering::Relaxed);
}

/// `512 B`, `3 KB`, `1.4 GB`; `–` when there is no number.
pub fn human_bytes(n: Option<f64>, digits: usize) -> String {
    n.map_or_else(|| "–".to_owned(), |n| Units::now().size(n, digits))
}

/// `3.1 / 12.0 GB`.
pub fn used_of(used: u64, total: u64) -> String {
    Units::now().of(used as f64, total as f64)
}

pub fn bytes(n: u64) -> String {
    human_bytes(Some(n as f64), 1)
}

pub fn human_rate(n: Option<f64>) -> String {
    match n {
        None => "–".to_owned(),
        Some(_) => human_bytes(n, 1) + "/s",
    }
}

/// `3d 4h 5m`, `4h 5m` or `5m`.
pub fn duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (d, s) = (s / 86_400, s % 86_400);
    let (h, s) = (s / 3600, s % 3600);
    let m = s / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_units() {
        let gib = 12.0 * 1_073_741_824.0;
        assert_eq!(Units::Binary.size(gib, 1), "12.0 GiB");
        assert_eq!(Units::Thousands.size(gib, 1), "12.9 GB");
        assert_eq!(Units::Usual.of(3.1 * 1_073_741_824.0, gib), "3.1 / 12.0 GB");
        assert_eq!(Units::Binary.of(536_870_912.0, gib), "0.5 / 12.0 GiB");
        assert_eq!(Units::Thousands.of(500e6, 2e9), "0.5 / 2.0 GB");
        assert_eq!(Units::from_key("gib"), Units::Binary);
    }

    #[test]
    fn like_perfstats() {
        assert_eq!(human_bytes(None, 1), "–");
        assert_eq!(human_bytes(Some(512.0), 1), "512 B");
        assert_eq!(human_bytes(Some(3000.0), 1), "3 KB");
        assert_eq!(human_bytes(Some(1.5 * 1_048_576.0), 1), "1.5 MB");
        assert_eq!(human_bytes(Some(8.0 * 1_073_741_824.0), 0), "8 GB");
        assert_eq!(human_bytes(Some(3.0 * 1024f64.powi(5)), 1), "3072.0 TB");
        assert_eq!(human_rate(Some(2048.0)), "2 KB/s");
        assert_eq!(duration(59.0), "0m");
        assert_eq!(duration(3_725.0), "1h 2m");
        assert_eq!(duration(90_061.0), "1d 1h 1m");
    }
}
