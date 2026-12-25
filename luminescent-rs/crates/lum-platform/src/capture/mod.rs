//! Screenshots of whole monitors at their real pixels, for the tools that freeze the screen (colour picker,
//! ruler, text grab) and the doodle's copy of the screen.
//!
//! On Hyprland (and other wlroots desktops) the screencopy protocol hands over each monitor straight from the
//! compositor; `grim` is the fallback when that fails, as it was the Python app's only way. Windows copies the
//! screen with GDI, which is what Qt's `grabWindow` did there. Every monitor is grabbed on its own thread, so
//! two screens take as long as the slower one.

use std::sync::Arc;
use std::time::Instant;

pub use lum_screen::Frame;

use crate::desktop::Monitor;

#[cfg(windows)]
mod gdi;
#[cfg(any(target_os = "linux", test))]
mod ppm;
#[cfg(target_os = "linux")]
mod screencopy;

/// How long a monitor may take. One that is switched off (DPMS) never answers at all.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const NO_ANSWER: &str = "the screen did not answer";

/// Something that can take a picture of a monitor. The system's own is [`system`]; tests hand the tools a
/// [`Fake`].
pub trait Capture: Send + Sync {
    /// Every monitor in `monitors`, in the same order. A monitor that could not be grabbed is an error.
    fn grab(&self, monitors: &[Monitor]) -> Vec<Result<Frame, String>>;

    /// The same with the mouse pointer in the picture, where the system can do that.
    fn grab_with_pointer(&self, monitors: &[Monitor]) -> Vec<Result<Frame, String>> {
        self.grab(monitors)
    }
}

/// The capture this system has.
pub fn system() -> Arc<dyn Capture> {
    Arc::new(System)
}

struct System;

impl System {
    fn take(monitors: &[Monitor], pointer: bool) -> Vec<Result<Frame, String>> {
        let started = Instant::now();
        let shots = imp::grab(monitors, pointer);
        tracing::debug!(
            "grabbed {} screen(s) in {:.0} ms",
            shots.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        shots
    }
}

impl Capture for System {
    fn grab(&self, monitors: &[Monitor]) -> Vec<Result<Frame, String>> {
        System::take(monitors, false)
    }

    fn grab_with_pointer(&self, monitors: &[Monitor]) -> Vec<Result<Frame, String>> {
        System::take(monitors, true)
    }
}

/// Stand-in screens for tests: each monitor is a picture of its size times its scale, a grid of coloured
/// squares so a test can tell where it read a pixel.
#[derive(Debug, Default)]
pub struct Fake {
    /// When set, every grab fails with this.
    pub fail: Option<String>,
    /// When set, only this monitor fails (with `fail`, or a reason of its own).
    pub fail_only: Option<String>,
    /// How long it takes.
    pub delay: std::time::Duration,
}

impl Fake {
    /// The colour the fake puts at a real pixel: red counts columns of 16 pixels, green rows, blue is the
    /// monitor's place in the list with a checkerboard on top (so a loupe shows it). Its squares are two pixels
    /// wide: a monitor at 2x is drawn at half size, exactly between two pixels, and each graphics driver picks its
    /// own one of the two.
    pub fn colour_at(index: usize, x: u32, y: u32) -> [u8; 3] {
        let checker = if (x / 2 + y / 2).is_multiple_of(2) { 0 } else { 40 };
        [(x / 16 % 256) as u8, (y / 16 % 256) as u8, ((index * 60 + checker) % 256) as u8]
    }

    pub fn frame(index: usize, m: &Monitor) -> Frame {
        let (w, h) = real_size(m);
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = Fake::colour_at(index, x, y);
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Frame { width: w, height: h, rgba }
    }
}

impl Capture for Fake {
    fn grab(&self, monitors: &[Monitor]) -> Vec<Result<Frame, String>> {
        std::thread::sleep(self.delay);
        monitors
            .iter()
            .enumerate()
            .map(|(i, m)| match (&self.fail, &self.fail_only) {
                (Some(e), None) => Err(e.clone()),
                (why, Some(name)) if *name == m.name => Err(why.clone().unwrap_or_else(|| "refused".into())),
                _ => Ok(Fake::frame(i, m)),
            })
            .collect()
    }
}

/// A monitor's size in real pixels. Hyprland lists monitors in layout pixels and a scale; Windows lists them
/// in real pixels already.
pub fn real_size(m: &Monitor) -> (u32, u32) {
    if cfg!(windows) {
        return (m.width, m.height);
    }
    let scale = f64::from(m.scale.max(0.1));
    ((f64::from(m.width) * scale).round() as u32, (f64::from(m.height) * scale).round() as u32)
}

/// Runs `grab_one` for each monitor on a thread of its own and collects the results in order.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn each_on_a_thread(
    monitors: &[Monitor],
    grab_one: impl Fn(&Monitor) -> Result<Frame, String> + Sync,
) -> Vec<Result<Frame, String>> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = monitors.iter().map(|m| scope.spawn(|| grab_one(m))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("the screenshot thread failed".to_owned())))
            .collect()
    })
}

#[cfg(target_os = "linux")]
mod imp {
    use super::screencopy::{self, Refused};
    use super::{Frame, Monitor, each_on_a_thread, ppm};

    pub fn grab(monitors: &[Monitor], pointer: bool) -> Vec<Result<Frame, String>> {
        let names: Vec<&str> = monitors.iter().map(|m| m.name.as_str()).collect();
        let grim = |m: &Monitor| grim(m, pointer);
        match screencopy::grab(&names, pointer) {
            Ok(frames) => fill_in(monitors, frames, grim),
            Err(e) => {
                tracing::info!("screencopy is not available ({e}); using grim");
                each_on_a_thread(monitors, grim)
            }
        }
    }

    /// The monitors screencopy would not hand over (a format it can not read, say), taken another way. One that did
    /// not answer in time would keep that waiting as well.
    pub(super) fn fill_in(
        monitors: &[Monitor],
        frames: Vec<Result<Frame, Refused>>,
        other: impl Fn(&Monitor) -> Result<Frame, String> + Sync,
    ) -> Vec<Result<Frame, String>> {
        let again: Vec<Monitor> = monitors
            .iter()
            .zip(&frames)
            .filter(|(_, f)| matches!(f, Err(Refused::Would(_))))
            .map(|(m, _)| m.clone())
            .collect();
        let mut second = each_on_a_thread(&again, other).into_iter();
        frames
            .into_iter()
            .map(|frame| match frame {
                Ok(frame) => Ok(frame),
                Err(Refused::NoAnswer) => Err(super::NO_ANSWER.to_owned()),
                Err(Refused::Would(why)) => {
                    second.next().unwrap_or_else(|| Err(why.clone())).map_err(|e| format!("{why}; {e}"))
                }
            })
            .collect()
    }

    /// One monitor through `grim`, as PPM (no compression to wait for).
    fn grim(m: &Monitor, pointer: bool) -> Result<Frame, String> {
        let mut child = std::process::Command::new("grim")
            .args(pointer.then_some("-c"))
            .args(["-o", &m.name, "-t", "ppm", "-"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run grim ({e}); install grim"))?;
        let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::Read;
            let (mut picture, mut why) = (Vec::new(), String::new());
            if let Some(out) = &mut stdout {
                let _ = out.read_to_end(&mut picture);
            }
            if let Some(err) = &mut stderr {
                let _ = err.read_to_string(&mut why);
            }
            let _ = tx.send((picture, why));
        });
        let said = rx.recv_timeout(super::DEADLINE);
        if said.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let (picture, why) = said.map_err(|_| super::NO_ANSWER.to_owned())?;
        if !status.success() {
            return Err(format!("grim failed: {}", why.trim()));
        }
        ppm::read(&picture)
    }
}

#[cfg(windows)]
mod imp {
    use super::{Frame, Monitor, each_on_a_thread, gdi};

    pub fn grab(monitors: &[Monitor], _pointer: bool) -> Vec<Result<Frame, String>> {
        each_on_a_thread(monitors, gdi::grab)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::{Frame, Monitor};

    pub fn grab(monitors: &[Monitor], _pointer: bool) -> Vec<Result<Frame, String>> {
        monitors.iter().map(|_| Err("screenshots are not supported here".to_owned())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, w: u32, h: u32, scale: f32) -> Monitor {
        Monitor {
            name: name.into(),
            x: 0,
            y: 0,
            width: w,
            height: h,
            scale,
            primary: false,
            top_inset: 0,
            bottom_inset: 0,
            left_inset: 0,
            right_inset: 0,
        }
    }

    #[test]
    fn the_fake_grabs_each_monitor_at_its_real_size() {
        let monitors = [monitor("DP-1", 200, 100, 1.0), monitor("DP-2", 200, 100, 1.5)];
        let shots = Fake::default().grab(&monitors);
        let sizes: Vec<_> = shots.iter().map(|s| s.as_ref().map(|f| (f.width, f.height))).collect();
        if cfg!(windows) {
            assert_eq!(sizes, [Ok((200, 100)), Ok((200, 100))]);
        } else {
            assert_eq!(sizes, [Ok((200, 100)), Ok((300, 150))]);
        }
        let second = shots[1].as_ref().expect("a frame");
        let px = second.get(40, 20).expect("inside");
        assert_eq!([px.r, px.g, px.b], Fake::colour_at(1, 40, 20));
        let failing = Fake { fail: Some("no".into()), ..Fake::default() }.grab(&monitors);
        assert!(failing.iter().all(Result::is_err));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_monitor_that_was_refused_is_taken_another_way() {
        use screencopy::Refused;
        let monitors = [monitor("a", 10, 10, 1.0), monitor("b", 20, 10, 1.0), monitor("c", 30, 10, 1.0)];
        let frames =
            vec![Ok(Fake::frame(0, &monitors[0])), Err(Refused::Would("no".into())), Err(Refused::NoAnswer)];
        let got = imp::fill_in(&monitors, frames, |m| {
            assert_eq!(m.name, "b", "only the refused one");
            Ok(Fake::frame(1, m))
        });
        let widths: Vec<_> = got.into_iter().map(|s| s.map(|f| f.width)).collect();
        assert_eq!(widths, [Ok(10), Ok(20), Err(NO_ANSWER.to_owned())]);
        let got =
            imp::fill_in(&monitors[..1], vec![Err(Refused::Would("no".into()))], |_| Err("nor I".into()));
        assert_eq!(got, [Err("no; nor I".to_owned())]);
    }

    #[test]
    fn threads_keep_the_order() {
        let monitors = [monitor("a", 10, 10, 1.0), monitor("b", 20, 10, 1.0), monitor("c", 30, 10, 1.0)];
        let shots = each_on_a_thread(&monitors, |m| {
            Frame::new(m.width, 1, vec![0; m.width as usize * 4]).ok_or_else(String::new)
        });
        let widths: Vec<_> = shots.into_iter().map(|s| s.map(|f| f.width)).collect();
        assert_eq!(widths, [Ok(10), Ok(20), Ok(30)]);
    }
}
