//! Sleep: a clock that keeps counting through it, and hearing about it and about the screen being locked.

use std::time::{Duration, Instant};

/// How long the computer has been asleep since it started. `Instant` stands still during sleep on Linux, so a
/// timer lost every minute the lid was shut.
#[cfg(target_os = "linux")]
fn slept() -> Duration {
    let read = |clock| {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: the clock is one Linux has and `t` is a timespec to write to.
        let ok = unsafe { libc::clock_gettime(clock, &mut t) } == 0;
        ok.then(|| Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec as u32))
    };
    match (read(libc::CLOCK_MONOTONIC), read(libc::CLOCK_BOOTTIME)) {
        (Some(awake), Some(all)) => all.saturating_sub(awake),
        _ => Duration::ZERO,
    }
}

/// Windows' `Instant` counts sleep already.
#[cfg(not(target_os = "linux"))]
fn slept() -> Duration {
    Duration::ZERO
}

/// `Instant::now()` that also moves on while the computer sleeps. Compare it only with others from here.
pub fn now() -> Instant {
    Instant::now() + slept()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    /// The computer is about to sleep.
    Sleeping,
    Woke,
    /// The session was locked (`loginctl lock-session`, a lock screen that says so to logind).
    Locked,
}

/// Tells `sink` about sleep and locking for as long as the app runs. Nothing polls: logind sends signals.
#[cfg(target_os = "linux")]
pub fn watch(sink: impl Fn(PowerEvent) + Send + 'static) {
    let spawned = std::thread::Builder::new().name("lum-power".into()).spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => return tracing::warn!("can not hear about sleep: {e}"),
        };
        if let Err(e) = runtime.block_on(listen(sink)) {
            tracing::info!("can not hear about sleep and locking (no logind?): {e}");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("can not hear about sleep: {e}");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn watch(_sink: impl Fn(PowerEvent) + Send + 'static) {}

#[cfg(target_os = "linux")]
async fn listen(sink: impl Fn(PowerEvent)) -> zbus::Result<()> {
    use zbus::zvariant::OwnedObjectPath;

    const LOGIND: &str = "org.freedesktop.login1";
    let bus = zbus::Connection::system().await?;
    // our own session, so another user locking theirs is not taken for us
    let session: Option<OwnedObjectPath> = bus
        .call_method(
            Some(LOGIND),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "GetSessionByPID",
            &(0u32),
        )
        .await
        .ok()
        .and_then(|m| m.body().deserialize().ok());
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(LOGIND)?.build();
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut messages = zbus::MessageStream::from(&bus);
    dbus.add_match_rule(rule).await?;
    while let Some(message) = next(&mut messages).await {
        let Ok(message) = message else { continue };
        if let Some(event) = event_of(&message, session.as_ref().map(|s| s.as_str())) {
            sink(event);
        }
    }
    Ok(())
}

/// The next message, without a crate of stream helpers for one call.
#[cfg(target_os = "linux")]
async fn next(stream: &mut zbus::MessageStream) -> Option<zbus::Result<zbus::Message>> {
    use zbus::export::futures_core::Stream;
    std::future::poll_fn(|cx| std::pin::Pin::new(&mut *stream).poll_next(cx)).await
}

#[cfg(target_os = "linux")]
fn event_of(message: &zbus::Message, session: Option<&str>) -> Option<PowerEvent> {
    let header = message.header();
    let member = header.member()?.as_str();
    match (header.interface()?.as_str(), member) {
        ("org.freedesktop.login1.Manager", "PrepareForSleep") => {
            let going: bool = message.body().deserialize().ok()?;
            Some(if going { PowerEvent::Sleeping } else { PowerEvent::Woke })
        }
        ("org.freedesktop.login1.Session", "Lock") => {
            let ours = session.is_none_or(|s| header.path().is_some_and(|p| p.as_str() == s));
            ours.then_some(PowerEvent::Locked)
        }
        _ => None,
    }
}

/// Whether a lock screen covers the desktop now, where the desktop can say. Lock screens of Hyprland (hyprlock,
/// Caelestia's) do not tell logind, so whoever has to know asks this. Blocks on the compositor.
pub fn screen_locked() -> Option<bool> {
    #[cfg(unix)]
    return lum_hypr::Hypr::from_env()?.query("locked")?.get("locked")?.as_bool();
    #[cfg(not(unix))]
    None
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn signal(path: &str, interface: &str, name: &str, body: bool) -> zbus::Message {
        let m = zbus::Message::signal(path, interface, name).expect("a signal");
        if body { m.build(&(true,)) } else { m.build(&()) }.expect("a message")
    }

    #[test]
    fn logind_signals_become_events() {
        let sleep =
            signal("/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", true);
        assert_eq!(event_of(&sleep, None), Some(PowerEvent::Sleeping));
        let lock = signal("/s/_31", "org.freedesktop.login1.Session", "Lock", false);
        assert_eq!(event_of(&lock, Some("/s/_31")), Some(PowerEvent::Locked));
        assert_eq!(event_of(&lock, Some("/s/_32")), None, "someone else's session");
        let other = signal("/org/freedesktop/login1", "org.freedesktop.login1.Manager", "UserNew", false);
        assert_eq!(event_of(&other, None), None);
    }

    #[test]
    fn the_clock_never_goes_back() {
        let first = now();
        assert!(now() >= first && first >= Instant::now() - Duration::from_secs(1));
    }
}
