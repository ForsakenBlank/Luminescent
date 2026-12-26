//! When the day theme and the night theme take over: at two times, or when the sun rises and sets at a place that was typed
//! in. Nothing is looked up.

use jiff::ToSpan;
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Schedule {
    /// The day begins and ends at these times.
    Times(Time, Time),
    /// Latitude and longitude, north and east above zero.
    Sun(f64, f64),
}

/// The last change before now and the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub day: bool,
    pub since: DateTime,
    pub until: DateTime,
}

impl Schedule {
    pub fn turn(self, now: DateTime, zone: &TimeZone) -> Option<Turn> {
        let mut changes: Vec<(DateTime, bool)> = Vec::new();
        for day in -1..=1_i64 {
            let Ok(date) = now.date().checked_add(day.days()) else { continue };
            let both = match self {
                Schedule::Times(up, down) if up == down => None,
                Schedule::Times(up, down) => Some((date.to_datetime(up), date.to_datetime(down))),
                Schedule::Sun(lat, lon) => crate::sun::times(date, lat, lon, zone),
            };
            if let Some((up, down)) = both {
                changes.extend([(up, true), (down, false)]);
            }
        }
        changes.sort();
        let next = changes.iter().position(|(at, _)| *at > now)?;
        let (since, day) = *changes.get(next.checked_sub(1)?)?;
        Some(Turn { day, since, until: changes[next].0 })
    }
}

/// "52.4, 4.9" or "52.4 4.9", with N, S, E and W where someone likes those.
pub fn place(text: &str) -> Option<(f64, f64)> {
    let text = text.trim().to_uppercase().replace('\u{b0}', "");
    let parts: Vec<&str> = text.split([',', ';', ' ']).filter(|p| !p.is_empty()).collect();
    let number = |part: &str, minus: char, plus: char| -> Option<f64> {
        let n: f64 = part.trim_end_matches([minus, plus]).parse().ok()?;
        Some(if part.ends_with(minus) { -n } else { n })
    };
    let [lat, lon] = parts.as_slice() else { return None };
    let (lat, lon) = (number(lat, 'S', 'N')?, number(lon, 'W', 'E')?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, time};

    #[test]
    fn two_times_make_a_day_also_over_midnight() {
        let usual = Schedule::Times(time(7, 30, 0, 0), time(20, 0, 0, 0));
        let at =
            |s: Schedule, h, m| s.turn(date(2026, 12, 25).at(h, m, 0, 0), &TimeZone::UTC).expect("a turn");
        assert!(at(usual, 12, 0).day);
        assert_eq!(at(usual, 12, 0).until, date(2026, 12, 25).at(20, 0, 0, 0));
        assert!(at(usual, 7, 30).day, "from that minute on");
        let night = at(usual, 3, 0);
        assert_eq!((night.day, night.since), (false, date(2026, 12, 24).at(20, 0, 0, 0)));
        assert_eq!(night.until, date(2026, 12, 25).at(7, 30, 0, 0));
        let owl = Schedule::Times(time(12, 0, 0, 0), time(2, 0, 0, 0));
        assert!(at(owl, 1, 0).day && !at(owl, 3, 0).day);
        let never = Schedule::Times(time(7, 0, 0, 0), time(7, 0, 0, 0));
        assert_eq!(never.turn(date(2026, 1, 1).at(8, 0, 0, 0), &TimeZone::UTC), None);
    }

    #[test]
    fn the_sun_over_amsterdam_and_the_pole() {
        let here = Schedule::Sun(52.4, 4.9);
        let noon = here.turn(date(2026, 6, 21).at(12, 0, 0, 0), &TimeZone::UTC).expect("a turn");
        assert!(noon.day);
        assert_eq!((noon.since.hour(), noon.until.hour()), (3, 20));
        assert_eq!(Schedule::Sun(89.0, 0.0).turn(date(2026, 6, 21).at(12, 0, 0, 0), &TimeZone::UTC), None);
    }

    #[test]
    fn a_place_is_two_numbers() {
        assert_eq!(place("52.4, 4.9"), Some((52.4, 4.9)));
        assert_eq!(place("33.9\u{b0}S 151.2\u{b0}E"), Some((-33.9, 151.2)));
        assert_eq!(place("40.7;-74"), Some((40.7, -74.0)));
        for wrong in ["", "Amsterdam", "52.4", "95, 4", "1, 2, 3"] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }
}
