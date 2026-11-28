//! Numbers as the Performance pages print them.

/// `512 B`, `3 KB`, `1.4 GB`; `–` when there is no number.
pub fn human_bytes(n: Option<f64>, digits: usize) -> String {
    let Some(mut n) = n else { return "–".to_owned() };
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if n.abs() < 1024.0 || unit == "TB" {
            return if matches!(unit, "B" | "KB") {
                format!("{n:.0} {unit}")
            } else {
                format!("{n:.digits$} {unit}")
            };
        }
        n /= 1024.0;
    }
    String::new()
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
