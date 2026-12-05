//! The default output's master volume, for the volume actions and the automation nodes: a connection per call
//! to the sound server, so nothing is spawned.

use crate::pulse::{self, Conn, Error};

/// The volume in percent (100 = 0 dB on the cubic scale, as pactl shows it) and whether it is muted.
pub fn get() -> Result<(f64, bool), Error> {
    let mut conn = Conn::connect("Luminescent")?;
    let sink = conn.default_sink()?;
    Ok((pulse::flat(&sink.cvolume) * 100.0, sink.muted))
}

/// `set` (to `amount` %), `up` / `down` (by `amount` %, every channel), `mute`, `unmute` or `toggle_mute`.
/// The volume stays within 0 to 150 %.
pub fn set(mode: &str, amount: f64) -> Result<(), Error> {
    let mut conn = Conn::connect("Luminescent")?;
    let sink = conn.default_sink()?;
    let mute = match mode {
        "mute" => Some(true),
        "unmute" => Some(false),
        "toggle_mute" => Some(!sink.muted),
        _ => None,
    };
    if let Some(m) = mute {
        return conn.set_sink_mute(sink.index, m);
    }
    let step = amount / 100.0;
    let values: Vec<f64> = pulse::values(&sink.cvolume)
        .into_iter()
        .map(|v| match mode {
            "up" => v + step,
            "down" => v - step,
            _ => step,
        })
        .map(|v| v.clamp(0.0, 1.5))
        .collect();
    conn.set_sink_volume(sink.index, pulse::per_channel(&values))
}
