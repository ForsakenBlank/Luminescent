//! Videos go through `ffprobe` and `ffmpeg` when they are on PATH, as in the Python app.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{Error, Table, pyfmt};

pub const FFMPEG_HOW: &str = if cfg!(windows) { "winget install ffmpeg" } else { "sudo pacman -S ffmpeg" };

/// Runs a command to the end, or kills it after `limit`. Output is read on threads so a chatty program can
/// not fill its pipe and hang.
fn run(mut command: Command, limit: Duration) -> std::io::Result<Output> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        })
    };
    let stdout = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out"));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

pub fn video_table(path: &Path) -> Table {
    let mut meta = Table::new();
    let Some(mut command) = lum_platform::frame::tool_command("ffprobe") else {
        meta.insert("_error".into(), format!("ffprobe not found. Install ffmpeg: {FFMPEG_HOW}"));
        return meta;
    };
    command.args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"]).arg(path);
    let out = match run(command, Duration::from_secs(15)) {
        Ok(out) => out,
        Err(e) => {
            meta.insert("_error".into(), e.to_string());
            return meta;
        }
    };
    if !out.status.success() {
        meta.insert(
            "_error".into(),
            format!("ffprobe failed. Install ffmpeg ({FFMPEG_HOW}) for video metadata."),
        );
        return meta;
    }
    match serde_json::from_slice::<Value>(&out.stdout) {
        Ok(data) => probe_rows(&data, &mut meta),
        Err(e) => {
            meta.insert("_error".into(), e.to_string());
        }
    }
    meta
}

/// The rows from ffprobe's answer.
pub fn probe_rows(data: &Value, meta: &mut Table) {
    let empty = Value::Object(Default::default());
    let format = data.get("format").unwrap_or(&empty);
    for key in ["format_name", "duration", "size", "bit_rate"] {
        meta.insert(format!("Format:{key}"), format.get(key).map(pyfmt::json_str).unwrap_or_default());
    }
    if let Some(Value::Object(tags)) = format.get("tags") {
        for (k, v) in tags {
            meta.insert(format!("Format:tag:{k}"), pyfmt::json_str(v));
        }
    }
    let streams = data.get("streams").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for (i, stream) in streams.iter().enumerate() {
        let Some(stream) = stream.as_object() else {
            continue;
        };
        for (k, v) in stream {
            if k != "tags" {
                meta.insert(format!("Stream{i}:{k}"), pyfmt::cut(&pyfmt::json_str(v), 200));
            }
        }
        if let Some(Value::Object(tags)) = stream.get("tags") {
            for (k, v) in tags {
                meta.insert(format!("Stream{i}:tag:{k}"), pyfmt::json_str(v));
            }
        }
    }
}

/// How many sound and subtitle tracks a video has, `None` when ffprobe can not say.
fn tracks(path: &Path) -> Option<(usize, usize)> {
    let mut command = lum_platform::frame::tool_command("ffprobe")?;
    command.args(["-v", "quiet", "-print_format", "json", "-show_streams"]).arg(path);
    let out = run(command, Duration::from_secs(15)).ok().filter(|o| o.status.success())?;
    let data: Value = serde_json::from_slice(&out.stdout).ok()?;
    let streams = data.get("streams")?.as_array()?;
    let count = |kind: &str| streams.iter().filter(|s| s["codec_type"] == kind).count();
    Some((count("audio"), count("subtitle")))
}

/// A copy without the container's metadata and chapters; the streams are copied, not re-encoded.
pub fn strip_video(src: &Path, dst: &Path) -> Result<(), Error> {
    let Some(mut command) = lum_platform::frame::tool_command("ffmpeg") else {
        return Err(Error::Tool(format!("ffmpeg not found. Install ffmpeg: {FFMPEG_HOW}")));
    };
    command
        .args(["-y", "-i"])
        .arg(src)
        // every track: on its own ffmpeg keeps one of each kind, and a recording with the game and the microphone
        // apart lost one of them. `V` leaves out cover pictures, which are metadata too
        .args(["-map", "0:V", "-map", "0:a?", "-map", "0:s?"])
        .args(["-map_metadata", "-1", "-map_chapters", "-1", "-c", "copy"])
        .arg(dst);
    // five minutes, and more for a big file on a slow disk
    let size = std::fs::metadata(src)?.len();
    let out = run(command, Duration::from_secs(300 + size / 5_000_000))?;
    if out.status.success() {
        // the original may be replaced by this copy
        return match (tracks(src), tracks(dst)) {
            (Some(before), Some(after)) if before != after => {
                Err(Error::Tool("a sound or subtitle track would be lost, so it was left alone".into()))
            }
            _ => Ok(()),
        };
    }
    let text = String::from_utf8_lossy(&out.stderr);
    let chars: Vec<char> = text.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(400)..].iter().collect();
    Err(Error::Tool(if tail.is_empty() { "ffmpeg failed".into() } else { tail }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_answers_become_rows() {
        let data = serde_json::json!({
            "streams": [{"index": 0, "codec_name": "h264", "disposition": {"default": 1}, "tags": {"language": "und"}}],
            "format": {"format_name": "mov,mp4", "duration": "1.000000", "size": "1234",
                       "tags": {"creation_time": "2024-01-01T00:00:00.000000Z", "location": "+52.5+013.4/"}}
        });
        let mut meta = Table::new();
        probe_rows(&data, &mut meta);
        assert_eq!(meta["Format:format_name"], "mov,mp4");
        assert_eq!(meta["Format:bit_rate"], "");
        assert_eq!(meta["Format:tag:location"], "+52.5+013.4/");
        assert_eq!(meta["Stream0:index"], "0");
        assert_eq!(meta["Stream0:disposition"], "{'default': 1}");
        assert_eq!(meta["Stream0:tag:language"], "und");
        assert!(!meta.contains_key("Stream0:tags"));
    }

    /// Needs ffmpeg, as the tool itself does.
    #[test]
    fn every_sound_track_stays() {
        let Some(mut make) = lum_platform::frame::tool_command("ffmpeg") else { return };
        let dir = tempfile::tempdir().expect("a folder");
        let (src, dst) = (dir.path().join("in.mkv"), dir.path().join("out.mkv"));
        make.args(["-v", "error", "-f", "lavfi", "-i", "color=size=64x64:duration=0.2"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=440:duration=0.2",
                "-f",
                "lavfi",
                "-i",
                "sine=880:duration=0.2",
            ])
            .args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "mpeg4", "-c:a", "pcm_s16le"])
            .args(["-metadata", "title=secret"])
            .arg(&src);
        assert!(run(make, Duration::from_secs(30)).expect("ffmpeg runs").status.success());
        strip_video(&src, &dst).expect("stripped");
        assert_eq!(tracks(&dst), Some((2, 0)));
        assert!(!video_table(&dst).values().any(|v| v == "secret"));
    }

    #[test]
    fn a_stuck_program_is_stopped() {
        if cfg!(windows) {
            return;
        }
        let mut command = Command::new("sleep");
        command.arg("5");
        let start = Instant::now();
        assert!(run(command, Duration::from_millis(200)).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
