//! Reading text out loud for the automation node "Say it out loud".
//!
//! Linux talks to speech-dispatcher over its own socket (SSIP), the daemon `spd-say` would start; Windows asks
//! SAPI, the voice Python reached through PowerShell. Both wait until the words are said, so the node's `done`
//! comes after them.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Nothing here speaks (no speech-dispatcher running), so the caller can try a program instead.
    #[error("speech-dispatcher is not running")]
    Unreachable,
    #[error("{0}")]
    Failed(String),
}

/// Reads `text` out loud and returns once it was said.
pub fn say(text: &str) -> Result<(), Error> {
    imp::say(text)
}

/// SSIP sends text in lines ending in CR LF, ended by a line with a single dot; a line of the text that starts
/// with a dot gets a second one.
pub fn ssip_text(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str(".\r\n");
    out
}

#[cfg(unix)]
mod imp {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;

    use super::{Error, ssip_text};

    /// Long texts take a while to say; past this the node gives up waiting and carries on.
    const LONGEST: Duration = Duration::from_secs(300);

    /// `SPEECHD_ADDRESS` (`unix_socket:/path`) when set, else the socket in the runtime folder.
    fn socket() -> Option<PathBuf> {
        if let Some(address) = std::env::var_os("SPEECHD_ADDRESS") {
            let address = address.to_string_lossy().into_owned();
            return address.strip_prefix("unix_socket:").map(PathBuf::from);
        }
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        Some(PathBuf::from(runtime).join("speech-dispatcher/speechd.sock"))
    }

    /// One reply: lines `NNN-text` go on, `NNN text` ends it. Gives the last line's code.
    fn reply(reader: &mut impl BufRead) -> Result<u16, Error> {
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).map_err(|e| Error::Failed(e.to_string()))? == 0 {
                return Err(Error::Failed("speech-dispatcher hung up".into()));
            }
            let code = line.get(..3).and_then(|c| c.parse().ok()).unwrap_or(0);
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(code);
            }
        }
    }

    fn ask(stream: &mut UnixStream, reader: &mut impl BufRead, line: &str) -> Result<u16, Error> {
        stream.write_all(line.as_bytes()).map_err(|e| Error::Failed(e.to_string()))?;
        let code = reply(reader)?;
        if (200..300).contains(&code) {
            Ok(code)
        } else {
            Err(Error::Failed(format!("speech-dispatcher said {code} to {}", line.trim_end())))
        }
    }

    pub fn say(text: &str) -> Result<(), Error> {
        let path = socket().ok_or(Error::Unreachable)?;
        let mut stream = UnixStream::connect(&path).map_err(|_| Error::Unreachable)?;
        stream.set_read_timeout(Some(LONGEST)).map_err(|e| Error::Failed(e.to_string()))?;
        let mut reader = BufReader::new(stream.try_clone().map_err(|e| Error::Failed(e.to_string()))?);
        ask(&mut stream, &mut reader, &format!("SET self CLIENT_NAME {}:luminescent:say\r\n", user()))?;
        ask(&mut stream, &mut reader, "SET self NOTIFICATION end on\r\n")?;
        ask(&mut stream, &mut reader, "SET self NOTIFICATION cancel on\r\n")?;
        ask(&mut stream, &mut reader, "SPEAK\r\n")?;
        ask(&mut stream, &mut reader, &ssip_text(text))?;
        // the words are said when the END (702) or a stop or cancel (703, 704) event comes
        loop {
            match reply(&mut reader)? {
                702..=704 => break,
                _ => continue,
            }
        }
        let _ = stream.write_all(b"QUIT\r\n");
        Ok(())
    }

    fn user() -> String {
        std::env::var("USER")
            .ok()
            .filter(|u| !u.is_empty() && !u.contains(char::is_whitespace))
            .unwrap_or("user".into())
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Speech::{ISpVoice, SPF_DEFAULT, SpVoice};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::core::HSTRING;

    use super::Error;

    pub fn say(text: &str) -> Result<(), Error> {
        // SAFETY: COM is started for this call on this thread and stopped again below when this started it.
        let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        // SAFETY: SpVoice is the system's own voice object; Speak without SPF_ASYNC returns once it is said.
        let spoken = unsafe {
            CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL)
                .and_then(|voice| voice.Speak(&HSTRING::from(text), SPF_DEFAULT.0 as u32, None))
        };
        if started {
            // SAFETY: pairs the CoInitializeEx above; the voice was dropped at the end of the block.
            unsafe { CoUninitialize() };
        }
        spoken.map_err(|e| Error::Failed(e.to_string()))
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use super::Error;

    pub fn say(_text: &str) -> Result<(), Error> {
        Err(Error::Unreachable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_sent_as_ssip_lines() {
        assert_eq!(ssip_text("hello"), "hello\r\n.\r\n");
        assert_eq!(ssip_text("one\n.two"), "one\r\n..two\r\n.\r\n");
        assert_eq!(ssip_text(""), ".\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_pretend_speech_dispatcher_hears_the_words() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("speechd.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut heard = Vec::new();
            let mut line = String::new();
            let mut speaking = false;
            while reader.read_line(&mut line).expect("read") > 0 {
                let got = line.trim_end().to_owned();
                line.clear();
                heard.push(got.clone());
                let answer: &[u8] = match got.as_str() {
                    "SPEAK" => {
                        speaking = true;
                        b"230 OK RECEIVING DATA\r\n"
                    }
                    "." if speaking => {
                        speaking = false;
                        b"225-21\r\n225 OK MESSAGE QUEUED\r\n701-21\r\n701-1\r\n701 BEGIN\r\n702-21\r\n702-1\r\n702 END\r\n"
                    }
                    _ if speaking => continue,
                    "QUIT" => break,
                    _ => b"208 OK\r\n",
                };
                stream.write_all(answer).expect("write");
            }
            heard
        });
        // SAFETY: no other test in this process reads or writes SPEECHD_ADDRESS
        unsafe { std::env::set_var("SPEECHD_ADDRESS", format!("unix_socket:{}", path.display())) };
        say("hello\n.world").expect("said");
        let heard = server.join().expect("server");
        assert!(heard[0].starts_with("SET self CLIENT_NAME "));
        assert_eq!(heard[3..], ["SPEAK", "hello", "..world", ".", "QUIT"]);
    }
}
