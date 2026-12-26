//! Films of the screen, made by gpu-screen-recorder or wf-recorder, whichever is installed. What they write goes to a file
//! beside the real one first, and only a whole film gets its name: a full disk or a crash leaves no half one behind.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MISSING: &str = "Recording needs gpu-screen-recorder or wf-recorder. On Arch: sudo pacman -S wf-recorder, or \
                           gpu-screen-recorder, which is easier on the processor.";
/// With less room than this the film is ended while it can still be finished.
const LEAST_ROOM: u64 = 200 << 20;
/// A GIF of more is enormous.
const LONGEST_GIF: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Off,
    Desktop,
    Microphone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Film {
    /// The monitor it is on.
    pub monitor: String,
    /// A part of the desktop as (x, y, width, height) in its own coordinates; `None` is all of the monitor.
    pub area: Option<(i32, i32, i32, i32)>,
    pub sound: Sound,
    pub fps: u32,
    pub pointer: bool,
    pub gif: bool,
    /// Where it goes, without its ending.
    pub to: PathBuf,
    /// Something that takes wf-recorder's words in its place (tests).
    pub stand_in: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Program {
    Gpu,
    Wf,
}

impl Program {
    fn name(self) -> &'static str {
        match self {
            Program::Gpu => "gpu-screen-recorder",
            Program::Wf => "wf-recorder",
        }
    }

    /// The one on the graphics card first: it hardly costs anything in a game.
    fn found() -> Option<(Program, PathBuf)> {
        [Program::Gpu, Program::Wf].into_iter().find_map(|p| Some((p, crate::terminal::which(p.name())?)))
    }

    fn args(self, film: &Film, to: &Path) -> Vec<String> {
        // the usual film formats take even sizes only
        let area = film.area.map(|(x, y, w, h)| (x, y, (w & !1).max(2), (h & !1).max(2)));
        let mut out: Vec<String> = Vec::new();
        let mut add = |list: &[&str]| out.extend(list.iter().map(|s| (*s).to_owned()));
        let (fps, to) = (film.fps.to_string(), to.to_string_lossy().into_owned());
        match self {
            Program::Gpu => {
                match area {
                    Some((x, y, w, h)) => add(&["-w", "region", "-region", &format!("{w}x{h}+{x}+{y}")]),
                    None => add(&["-w", &film.monitor]),
                }
                add(&["-f", &fps, "-cursor", if film.pointer { "yes" } else { "no" }]);
                match film.sound {
                    Sound::Off => {}
                    Sound::Desktop => add(&["-a", "default_output"]),
                    Sound::Microphone => add(&["-a", "default_input"]),
                }
                add(&["-o", &to]);
            }
            Program::Wf => {
                add(&["-y", "-r", &fps]);
                match area {
                    Some((x, y, w, h)) => add(&["-g", &format!("{x},{y} {w}x{h}")]),
                    None => add(&["-o", &film.monitor]),
                }
                match film.sound {
                    Sound::Off => {}
                    Sound::Desktop => add(&["--audio=@DEFAULT_MONITOR@"]),
                    Sound::Microphone => add(&["--audio=@DEFAULT_SOURCE@"]),
                }
                if !film.pointer {
                    add(&["--no-cursor"]);
                }
                add(&["-f", &to]);
            }
        }
        out
    }
}

/// Whether there is something to record with.
pub fn available() -> bool {
    Program::found().is_some()
}

/// How a recording ended well: the file, and what there is to say about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub path: PathBuf,
    pub note: Option<String>,
}

/// Records until `stop` says so, and finishes the file. Blocks for as long as that takes.
pub fn record(film: &Film, stop: &Arc<AtomicBool>) -> Result<Done, String> {
    let own = film.stand_in.clone().map(|exe| (Program::Wf, exe));
    let (program, exe) = own.or_else(Program::found).ok_or(MISSING)?;
    record_with(film, stop, program, &exe)
}

fn record_with(film: &Film, stop: &AtomicBool, program: Program, exe: &Path) -> Result<Done, String> {
    let folder = film.to.parent().ok_or("There is no folder to save it in.")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if room_in(folder).is_some_and(|room| room < LEAST_ROOM) {
        return Err(format!("There is hardly any room left in {}.", folder.display()));
    }
    let part = beside(&film.to, "part.mp4");
    let _tidy = Gone(part.clone());
    let mut command = Command::new(exe);
    command.args(program.args(film, &part)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: signal() may be called between fork and exec, and nothing else is done there.
        unsafe {
            command.pre_exec(|| {
                // a program started with & from a script ignores Ctrl+C and hands that on, and this is stopped with it
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                Ok(())
            });
        }
    }
    let mut child = command.spawn().map_err(|e| format!("{} did not start: {e}", program.name()))?;
    let said = last_words(&mut child);
    let mut full = false;
    let mut looked = Instant::now();
    let by_itself = loop {
        if stop.load(Ordering::Relaxed) {
            break false;
        }
        if looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            full = room_in(folder).is_some_and(|room| room < LEAST_ROOM);
            if full {
                break false;
            }
        }
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            _ => break true,
        }
    };
    end(&mut child);
    if !whole(&part) {
        let why = said.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
        let why = if why.is_empty() { "nothing was recorded".to_owned() } else { why };
        return Err(format!("{}: {why}", program.name()));
    }
    let mut note = match (full, by_itself) {
        (true, _) => Some("The disk is nearly full, so it was stopped.".to_owned()),
        (_, true) => Some(format!("{} stopped by itself.", program.name())),
        _ => None,
    };
    if film.gif {
        let to = free(&film.to, "gif");
        match gif(&part, &to) {
            Ok(()) => return Ok(Done { path: to, note }),
            // the film itself is there, which is better than nothing
            Err(e) => note = Some(e),
        }
    }
    let to = free(&film.to, "mp4");
    std::fs::rename(&part, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(Done { path: to, note })
}

/// The file that is written first goes, whatever happens.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn beside(to: &Path, ending: &str) -> PathBuf {
    let mut name = to.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    name.into()
}

/// This name, or with a number when there is one already.
fn free(to: &Path, ending: &str) -> PathBuf {
    let first = beside(to, ending);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| {
            let mut name = to.as_os_str().to_owned();
            name.push(format!(" ({n}).{ending}"));
            PathBuf::from(name)
        })
        .find(|p| !p.exists())
        .expect("there are more numbers than files")
}

/// The last line the program said, which is the error when there is one.
fn last_words(child: &mut Child) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || {
            use std::io::BufRead;
            // it goes on talking all the time: only the last line is kept
            let lines = std::io::BufReader::new(err).split(b'\n').map_while(Result::ok);
            let last = lines
                .map(|l| String::from_utf8_lossy(&l).trim().chars().take(200).collect::<String>())
                .filter(|l| !l.is_empty())
                .last();
            let _ = tx.send(last.unwrap_or_default());
        });
    }
    rx
}

/// Asks it to finish the file, as Ctrl+C does, and only makes it go when it does not.
fn end(child: &mut Child) {
    #[cfg(unix)]
    if matches!(child.try_wait(), Ok(None)) {
        // SAFETY: a plain syscall on a child that was not waited for, so the number is still its own.
        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) };
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// An MP4 with its index (`moov`), without which nothing plays it: that is written at the very end.
fn whole(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let mut at = 0u64;
    loop {
        let mut head = [0u8; 16];
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut head[..8]).is_err() {
            return false;
        }
        if &head[4..8] == b"moov" {
            return true;
        }
        let small = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        let size = if small == 1 {
            if file.read_exact(&mut head[8..]).is_err() {
                return false;
            }
            u64::from_be_bytes(head[8..].try_into().expect("eight bytes"))
        } else {
            u64::from(small)
        };
        if size < 8 {
            return false;
        }
        at = at.saturating_add(size);
    }
}

fn gif(film: &Path, to: &Path) -> Result<(), String> {
    let exe = crate::terminal::which("ffmpeg").ok_or("A GIF needs ffmpeg, so it is a video.")?;
    let part = beside(to, "part.gif");
    let _tidy = Gone(part.clone());
    let done = Command::new(exe)
        .args(["-v", "error", "-y", "-t", &LONGEST_GIF.to_string(), "-i"])
        .arg(film)
        .args([
            "-vf",
            "fps=15,scale='min(iw,960)':-2:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
        ])
        .arg(&part)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("ffmpeg did not start, so it is a video: {e}"))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr).trim().lines().last().unwrap_or_default().to_owned();
        return Err(format!("It could not be made a GIF, so it is a video: {said}"));
    }
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

#[cfg(unix)]
fn room_in(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs only fills the zeroed struct and reads the nul-terminated path.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: as above; the struct is only read when it says that it worked.
    (unsafe { libc::statvfs(path.as_ptr(), &mut st) } == 0).then(|| st.f_bavail as u64 * st.f_frsize as u64)
}

#[cfg(not(unix))]
fn room_in(_folder: &Path) -> Option<u64> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn film(to: PathBuf) -> Film {
        Film {
            monitor: "DP-1".into(),
            area: Some((1930, 20, 301, 200)),
            sound: Sound::Desktop,
            fps: 60,
            pointer: false,
            gif: false,
            to,
            stand_in: None,
        }
    }

    #[test]
    fn each_program_gets_its_own_words() {
        let mut f = film("/v/film".into());
        let to = Path::new("/v/film.part.mp4");
        let line = |p: Program, f: &Film| p.args(f, to).join(" ");
        assert_eq!(
            line(Program::Gpu, &f),
            "-w region -region 300x200+1930+20 -f 60 -cursor no -a default_output -o /v/film.part.mp4"
        );
        assert_eq!(
            line(Program::Wf, &f),
            "-y -r 60 -g 1930,20 300x200 --audio=@DEFAULT_MONITOR@ --no-cursor -f /v/film.part.mp4"
        );
        (f.area, f.sound, f.pointer) = (None, Sound::Off, true);
        assert_eq!(line(Program::Gpu, &f), "-w DP-1 -f 60 -cursor yes -o /v/film.part.mp4");
        assert_eq!(line(Program::Wf, &f), "-y -r 60 -o DP-1 -f /v/film.part.mp4");
    }

    /// A stand-in that writes its last argument when it is stopped, the way the real ones do.
    fn stand_in(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("recorder");
        std::fs::write(&path, format!("#!/bin/bash\nfor to; do :; done\n{body}\n")).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
        path
    }

    const FILM: &str = r"printf '\0\0\0\010ftyp\0\0\0\014mdat\1\2\3\4\0\0\0\010moov' > $to";

    #[test]
    fn a_stopped_film_is_whole_and_has_its_name() {
        let dir = tempfile::tempdir().expect("a folder");
        let body = format!(
            "film() {{ {FILM}; }}\ntrap 'film; exit 0' INT\n> $0.ready\nwhile :; do sleep 0.02; done"
        );
        let exe = stand_in(dir.path(), &body);
        for name in ["film.mp4", "film (2).mp4"] {
            let stop = Arc::new(AtomicBool::new(false));
            let (later, ready) = (stop.clone(), dir.path().join("recorder.ready"));
            let _ = std::fs::remove_file(&ready);
            let waits = std::thread::spawn(move || {
                while !ready.exists() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                later.store(true, Ordering::Relaxed);
            });
            let done =
                record_with(&film(dir.path().join("new/film")), &stop, Program::Wf, &exe).expect("a film");
            waits.join().expect("it ran");
            assert_eq!(done, Done { path: dir.path().join("new").join(name), note: None });
        }
        assert_eq!(
            std::fs::read_dir(dir.path().join("new")).expect("made").count(),
            2,
            "nothing else is left"
        );
    }

    #[test]
    fn half_a_film_is_not_kept_and_the_reason_is_said() {
        let dir = tempfile::tempdir().expect("a folder");
        let exe = stand_in(
            dir.path(),
            r"printf '\0\0\0\010ftyp' > $to; echo working >&2; echo 'no such output' >&2; exit 1",
        );
        let stop = AtomicBool::new(false);
        let to = dir.path().join("new/film");
        let failed = record_with(&film(to), &stop, Program::Wf, &exe).unwrap_err();
        assert_eq!(failed, "wf-recorder: no such output");
        assert_eq!(std::fs::read_dir(dir.path().join("new")).expect("made").count(), 0);
    }

    #[test]
    fn a_gif_is_made_of_a_film() {
        let Some(ffmpeg) = crate::terminal::which("ffmpeg") else { return };
        let dir = tempfile::tempdir().expect("a folder");
        let film = dir.path().join("film.mp4");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=1200x300:rate=30:duration=0.5"])
            .args(["-c:v", "mpeg4"])
            .arg(&film)
            .status()
            .is_ok_and(|s| s.success());
        assert!(made && whole(&film));
        let to = dir.path().join("film.gif");
        gif(&film, &to).expect("a GIF");
        assert_eq!(image::image_dimensions(&to).expect("a picture"), (960, 240));
        std::fs::write(&film, "x").expect("written");
        assert!(gif(&film, &dir.path().join("b.gif")).unwrap_err().contains("so it is a video"));
        assert!(!whole(&film) && std::fs::read_dir(dir.path()).expect("there").count() == 2);
    }
}
