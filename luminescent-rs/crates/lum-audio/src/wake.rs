//! How the UI wakes the audio thread out of a sleep. On Linux the thread sleeps in `poll` on the sound server's
//! socket and one end of a socket pair, so a command and a change on the server both end the sleep at once and
//! nothing ticks while all is quiet. Elsewhere it sleeps on a channel.

use std::time::Duration;

#[cfg(unix)]
use std::os::fd::{AsRawFd, RawFd};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::sync::Arc;

pub struct Wake {
    #[cfg(unix)]
    read: UnixStream,
    #[cfg(not(unix))]
    rx: crossbeam_channel::Receiver<()>,
}

/// The sending end, cheap to clone into any thread.
#[derive(Clone)]
pub struct Waker {
    #[cfg(unix)]
    write: Arc<UnixStream>,
    #[cfg(not(unix))]
    tx: crossbeam_channel::Sender<()>,
}

impl std::fmt::Debug for Wake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wake")
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

impl Wake {
    #[cfg(unix)]
    pub fn pair() -> std::io::Result<(Wake, Waker)> {
        let (read, write) = UnixStream::pair()?;
        read.set_nonblocking(true)?;
        write.set_nonblocking(true)?;
        Ok((Wake { read }, Waker { write: Arc::new(write) }))
    }

    #[cfg(not(unix))]
    pub fn pair() -> std::io::Result<(Wake, Waker)> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        Ok((Wake { rx }, Waker { tx }))
    }

    /// Sleeps until woken, `also` (a socket) has something to read, or `timeout` (`None`: no limit). True
    /// when `also` is readable.
    #[cfg(unix)]
    pub fn sleep(&self, timeout: Option<Duration>, also: Option<RawFd>) -> bool {
        let mut fds = [
            libc::pollfd { fd: self.read.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: also.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
        ];
        let ms = timeout.map_or(-1, |t| i32::try_from(t.as_millis()).unwrap_or(i32::MAX));
        // SAFETY: `fds` is a valid array of two pollfd for the length given; a negative fd is ignored by poll.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        if n <= 0 {
            return false;
        }
        if fds[0].revents != 0 {
            self.drain();
        }
        fds[1].revents != 0
    }

    #[cfg(not(unix))]
    pub fn sleep(&self, timeout: Option<Duration>) {
        match timeout {
            Some(t) => {
                let _ = self.rx.recv_timeout(t);
            }
            None => {
                let _ = self.rx.recv();
            }
        }
    }

    #[cfg(unix)]
    fn drain(&self) {
        use std::io::Read;
        let mut buf = [0u8; 64];
        while matches!((&self.read).read(&mut buf), Ok(n) if n > 0) {}
    }
}

impl Waker {
    pub fn wake(&self) {
        #[cfg(unix)]
        {
            use std::io::Write;
            // a full pipe already holds a wake-up
            let _ = (&*self.write).write(&[1]);
        }
        #[cfg(not(unix))]
        {
            let _ = self.tx.try_send(());
        }
    }
}
