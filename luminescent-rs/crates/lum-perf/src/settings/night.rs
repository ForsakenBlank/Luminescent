//! Night light: warmer colours in the evening. hyprsunset, gammastep or wlsunset on Linux (one copy kept
//! running while it is on), the screen's gamma ramp on Windows. 6500 K is normal, 2500 K very warm.

/// Roughly the colour of light at `kelvin`, as 0..1 multipliers for red, green and blue (Tanner Helland's fit).
pub fn kelvin_rgb(kelvin: u32) -> (f64, f64, f64) {
    let t = f64::from(kelvin) / 100.0;
    let r = if t <= 66.0 {
        1.0
    } else {
        (329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2) / 255.0).clamp(0.0, 1.0)
    };
    let g = if t <= 66.0 {
        (99.470_802_586_1 * t.ln() - 161.119_568_166_1) / 255.0
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2) / 255.0
    };
    let b = if t >= 66.0 {
        1.0
    } else if t <= 19.0 {
        0.0
    } else {
        (138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7) / 255.0
    };
    (r, g.clamp(0.0, 1.0), b.clamp(0.0, 1.0))
}

/// The 3 × 256 gamma ramp for `kelvin`, as `SetDeviceGammaRamp` takes it.
pub fn gamma_ramp(kelvin: u32) -> Vec<u16> {
    let (r, g, b) = kelvin_rgb(kelvin);
    let mut ramp = vec![0u16; 768];
    for (c, mul) in [r, g, b].into_iter().enumerate() {
        for i in 0..256 {
            ramp[c * 256 + i] = ((i as f64) * 257.0 * mul).min(65535.0) as u16;
        }
    }
    ramp
}

/// The tool that does it here: "hyprsunset", "gammastep", "wlsunset", "windows" or "".
pub fn tool() -> &'static str {
    if cfg!(windows) {
        return "windows";
    }
    ["hyprsunset", "gammastep", "wlsunset"].into_iter().find(|t| super::program(t).is_some()).unwrap_or("")
}

/// The command line that keeps `kelvin` on screen with `tool`.
pub fn command(tool: &str, kelvin: u32) -> Option<Vec<String>> {
    let k = kelvin.to_string();
    let args: Vec<String> = match tool {
        "hyprsunset" => vec!["-t".into(), k],
        "gammastep" => vec!["-P".into(), "-O".into(), k],
        "wlsunset" => vec!["-t".into(), k, "-T".into(), (kelvin + 1).to_string()],
        _ => return None,
    };
    Some(std::iter::once(tool.to_owned()).chain(args).collect())
}

/// What is on now. Keep one for the whole run and switch it off when the app stops.
#[derive(Debug)]
pub struct NightLight {
    pub kelvin: u32,
    child: Option<std::process::Child>,
}

impl Default for NightLight {
    fn default() -> NightLight {
        NightLight { kelvin: 6500, child: None }
    }
}

impl NightLight {
    pub fn on(&self) -> bool {
        self.kelvin < 6500
    }

    /// 6500 or more switches it off.
    pub fn set(&mut self, kelvin: u32) -> Result<(), String> {
        let kelvin = kelvin.clamp(1500, 6500);
        self.kelvin = kelvin;
        #[cfg(windows)]
        return set_gamma(kelvin);
        #[cfg(not(windows))]
        {
            self.stop_proc();
            if kelvin >= 6500 {
                return Ok(());
            }
            let cmd = command(tool(), kelvin)
                .ok_or("Needs hyprsunset, gammastep or wlsunset (sudo pacman -S hyprsunset).")?;
            let mut run = std::process::Command::new(&cmd[0]);
            run.args(&cmd[1..])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                run.process_group(0);
            }
            let mut child = run.spawn().map_err(|e| e.to_string())?;
            // a tool that can not do it here says so by ending at once
            std::thread::sleep(std::time::Duration::from_millis(250));
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!(
                    "{} ended at once ({status}). Another night light may be running.",
                    cmd[0]
                ));
            }
            self.child = Some(child);
            Ok(())
        }
    }

    pub fn stop_proc(&mut self) {
        let Some(mut child) = self.child.take() else { return };
        #[cfg(target_os = "linux")]
        {
            // ask nicely first, so the tool can put the colours back itself
            // SAFETY: a plain signal to a child of ours that has not been reaped yet.
            unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
            let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while std::time::Instant::now() < end {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    pub fn off(&mut self) {
        let _ = self.set(6500);
    }
}

impl Drop for NightLight {
    fn drop(&mut self) {
        self.stop_proc();
    }
}

#[cfg(windows)]
fn set_gamma(kelvin: u32) -> Result<(), String> {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows_sys::Win32::UI::ColorSystem::SetDeviceGammaRamp;
    let ramp = gamma_ramp(kelvin);
    // SAFETY: the screen's DC is released below; the ramp is 768 u16 values as the call wants.
    let ok = unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let ok = SetDeviceGammaRamp(dc, ramp.as_ptr().cast());
        ReleaseDC(std::ptr::null_mut(), dc);
        ok
    };
    if ok != 0 { Ok(()) } else { Err("the display driver does not allow colour changes".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_light_has_less_blue() {
        assert_eq!(kelvin_rgb(6600), (1.0, 1.0, 1.0));
        let (r, g, b) = kelvin_rgb(3500);
        assert!(r == 1.0 && g < 1.0 && b < g);
        assert_eq!(kelvin_rgb(1500).2, 0.0);
        let ramp = gamma_ramp(6500);
        assert_eq!(ramp.len(), 768);
        assert_eq!(ramp[255], 65535);
        assert!(gamma_ramp(3000)[512 + 255] < 40000);
    }

    #[test]
    fn tool_commands() {
        assert_eq!(command("hyprsunset", 4000).expect("known"), ["hyprsunset", "-t", "4000"]);
        assert_eq!(command("wlsunset", 4000).expect("known"), ["wlsunset", "-t", "4000", "-T", "4001"]);
        assert_eq!(command("", 4000), None);
    }
}
