//! How long the computer has not been used, from the compositor (`ext-idle-notify-v1`, which Hyprland, Sway, KDE and
//! others have). It sees keys and the mouse, which no ordinary Wayland program can.
//!
//! A thread of its own waits for the compositor's word; nothing polls.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{
    self, ExtIdleNotificationV1,
};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

/// The compositor speaks up after this long without input, and again at the next input.
const AFTER: Duration = Duration::from_secs(2);

/// Since when nothing was used, by what counts: with a playing video counting as being here (what the desktop's
/// own screen lock goes by), and by keys and mouse alone.
#[derive(Debug, Default)]
struct Since {
    respecting: Option<Instant>,
    input_only: Option<Instant>,
    /// The compositor has no version 2 of this, so only the first is known.
    only_respecting: bool,
}

type Shared = Arc<Mutex<Since>>;

/// Which of the two a notification is for.
#[derive(Debug, Clone, Copy)]
enum Which {
    Respecting,
    InputOnly,
}

struct Listener(Shared);

impl Dispatch<ExtIdleNotificationV1, Which> for Listener {
    fn event(
        state: &mut Listener,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        which: &Which,
        _: &Connection,
        _: &QueueHandle<Listener>,
    ) {
        let since = match event {
            ext_idle_notification_v1::Event::Idled => Instant::now().checked_sub(AFTER),
            ext_idle_notification_v1::Event::Resumed => None,
            _ => return,
        };
        if let Ok(mut s) = state.0.lock() {
            match which {
                Which::Respecting => s.respecting = since,
                Which::InputOnly => s.input_only = since,
            }
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Listener {
    fn event(
        _: &mut Listener,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Listener>,
    ) {
    }
}

wayland_client::delegate_noop!(Listener: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(Listener: ignore ExtIdleNotifierV1);

/// Starts listening. `None` when this desktop does not have the protocol.
fn start() -> Option<Shared> {
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Listener>(&connection).ok()?;
    let handle = queue.handle();
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 1..=2, ()).ok()?;
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
    let after = AFTER.as_millis() as u32;
    let version_2 = wayland_client::Proxy::version(&notifier) >= 2;
    let since = Shared::default();
    notifier.get_idle_notification(after, &seat, &handle, Which::Respecting);
    if version_2 {
        notifier.get_input_idle_notification(after, &seat, &handle, Which::InputOnly);
    }
    if let Ok(mut s) = since.lock() {
        s.only_respecting = !version_2;
    }
    let mut listener = Listener(since.clone());
    let spawned = std::thread::Builder::new().name("lum-idle".into()).spawn(move || {
        while queue.blocking_dispatch(&mut listener).is_ok() {}
        tracing::debug!("the desktop stopped telling how long nothing was used");
        // whoever asks now is told the computer is in use: locking it by mistake is the worse error
        if let Ok(mut s) = listener.0.lock() {
            (s.respecting, s.input_only) = (None, None);
        }
    });
    spawned.ok().map(|_| since)
}

/// Seconds without a key press or a move of the mouse, `None` when the desktop does not say. The first call starts
/// listening.
pub fn seconds(respect_inhibitors: bool) -> Option<f64> {
    static SINCE: OnceLock<Option<Shared>> = OnceLock::new();
    let shared = SINCE.get_or_init(start).as_ref()?;
    let s = shared.lock().ok()?;
    let since = if respect_inhibitors || s.only_respecting { s.respecting } else { s.input_only };
    Some(since.map_or(0.0, |at| at.elapsed().as_secs_f64()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test -p lum-platform idle -- --ignored` on a desktop, with the hands off for five seconds.
    #[test]
    #[ignore = "needs a Wayland desktop"]
    fn the_desktop_says_how_long_nothing_was_used() {
        assert!(seconds(true).is_some(), "this desktop has no ext-idle-notify");
        std::thread::sleep(Duration::from_secs(5));
        println!("respecting a video {:?} s, keys and mouse only {:?} s", seconds(true), seconds(false));
    }
}
