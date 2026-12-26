//! When the sun rises and sets, worked out from the date and the place (the equations of the NOAA calculator, right to
//! a minute or two). Nothing is looked up.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

/// Below the horizon by the sun's own half width and what the air bends.
const HORIZON: f64 = 90.833;

/// Sunrise and sunset on `day` at the place (north and east count up), in the time of `zone`. `None` where the sun stays
/// up or down that day.
pub fn times(day: Date, lat: f64, lon: f64, zone: &TimeZone) -> Option<(DateTime, DateTime)> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let midnight = day.at(0, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).ok()?.timestamp().as_second() as f64;
    let at = |rising: bool| {
        // the sun moves on during the day, so the first answer says where to look again
        let mut minutes = 720.0 - 4.0 * lon;
        for _ in 0..3 {
            let (declination, equation) = sun(midnight + minutes * 60.0);
            let (lat, down) = (lat.to_radians(), declination.to_radians());
            let hour = (HORIZON.to_radians().cos() / (lat.cos() * down.cos())) - lat.tan() * down.tan();
            if !(-1.0..=1.0).contains(&hour) {
                return None;
            }
            let hour = hour.acos().to_degrees() * if rising { 1.0 } else { -1.0 };
            minutes = 720.0 - 4.0 * (lon + hour) - equation;
        }
        let stamp = Timestamp::from_second((midnight + minutes * 60.0).round() as i64).ok()?;
        Some(zone.to_datetime(stamp))
    };
    Some((at(true)?, at(false)?))
}

/// The sun's declination in degrees and the equation of time in minutes.
fn sun(unix: f64) -> (f64, f64) {
    let t = (unix / 86400.0 + 2_440_587.5 - 2_451_545.0) / 36525.0;
    let long = (280.46646 + t * (36000.76983 + t * 0.000_303_2)).rem_euclid(360.0);
    let anomaly = (357.52911 + t * (35999.05029 - 0.000_153_7 * t)).to_radians();
    let ecc = 0.016_708_634 - t * (0.000_042_037 + 0.000_000_126_7 * t);
    let centre = anomaly.sin() * (1.914_602 - t * (0.004_817 + 0.000_014 * t))
        + (2.0 * anomaly).sin() * (0.019_993 - 0.000_101 * t)
        + (3.0 * anomaly).sin() * 0.000_289;
    let omega = (125.04 - 1934.136 * t).to_radians();
    let apparent = (long + centre - 0.00569 - 0.00478 * omega.sin()).to_radians();
    let tilt = 23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001_813))) / 60.0) / 60.0;
    let tilt = (tilt + 0.00256 * omega.cos()).to_radians();
    let declination = (tilt.sin() * apparent.sin()).asin().to_degrees();
    let y = (tilt / 2.0).tan().powi(2);
    let long = long.to_radians();
    let equation = y * (2.0 * long).sin() - 2.0 * ecc * anomaly.sin()
        + 4.0 * ecc * y * anomaly.sin() * (2.0 * long).cos()
        - 0.5 * y * y * (4.0 * long).sin()
        - 1.25 * ecc * ecc * (2.0 * anomaly).sin();
    (declination, 4.0 * equation.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    /// Hours and minutes in UTC.
    fn hm(day: Date, lat: f64, lon: f64) -> Option<(i32, i32)> {
        let minutes = |t: DateTime| i32::from(t.hour()) * 60 + i32::from(t.minute());
        times(day, lat, lon, &TimeZone::UTC).map(|(up, down)| (minutes(up), minutes(down)))
    }

    #[test]
    fn known_days_are_right_to_a_few_minutes() {
        let near = |got: Option<(i32, i32)>, up: (i32, i32), down: (i32, i32)| {
            let (a, b) = got.expect("the sun rises there");
            assert!((a - up.0 * 60 - up.1).abs() <= 3 && (b - down.0 * 60 - down.1).abs() <= 3, "{a} {b}");
        };
        // London at midsummer (04:43 and 21:21 summer time) and midwinter
        near(hm(date(2026, 6, 21), 51.507, -0.128), (3, 43), (20, 21));
        near(hm(date(2026, 12, 21), 51.507, -0.128), (8, 4), (15, 53));
        // on the equator a day is about twelve hours
        let (up, down) = hm(date(2026, 3, 20), 0.0, 0.0).expect("it rises");
        assert!((down - up - 727).abs() <= 3, "{up} {down}");
        assert_eq!(hm(date(2026, 6, 21), 78.2, 15.6), None, "the sun does not set on Svalbard then");
        assert_eq!(hm(date(2026, 6, 21), 200.0, 0.0), None);
    }
}
