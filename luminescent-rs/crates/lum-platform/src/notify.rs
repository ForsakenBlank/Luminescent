//! Desktop notifications: D-Bus on Linux (Noctalia, mako, dunst, Caelestia all listen), toasts on Windows.
//! Sending one talks to another process, so it happens on a short-lived thread and never holds anything up.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Shows a desktop notification for `ms` milliseconds, with the app's icon when `icon` exists.
pub fn show(title: &str, message: &str, ms: u32, icon: Option<PathBuf>) {
    let (title, message) = (title.to_owned(), message.to_owned());
    let spawned =
        std::thread::Builder::new().name("notify".into()).spawn(move || show_now(&title, &message, ms, icon));
    if let Err(e) = spawned {
        tracing::warn!("could not show a notification: {e}");
    }
}

/// The numbers of the notifications shown under a key.
static SHOWN: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

/// Like [`show`], in place of the one shown last under the same `key`: progress that counts up is one entry in the
/// history and not a dozen.
pub fn replace(key: &str, title: &str, message: &str, ms: u32) {
    let (key, title, message) = (key.to_owned(), title.to_owned(), message.to_owned());
    let spawned = std::thread::Builder::new().name("notify".into()).spawn(move || {
        // held while it is sent: the next step waits for this one's number
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        let shown = shown.get_or_insert_default();
        let mut n = made(&title, &message, ms, None);
        if let Some(id) = shown.get(&key) {
            n.id(*id);
        }
        match n.show() {
            #[cfg(target_os = "linux")]
            Ok(handle) => {
                shown.insert(key, handle.id());
            }
            #[cfg(not(target_os = "linux"))]
            Ok(_) => {}
            Err(e) => tracing::warn!("could not show the notification {title:?}: {e}"),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("could not show a notification: {e}");
    }
}

/// Takes the one shown last under `key` away again.
pub fn close(key: &str) {
    let key = key.to_owned();
    let spawned = std::thread::Builder::new().name("notify".into()).spawn(move || {
        let id = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().remove(&key);
        #[cfg(target_os = "linux")]
        if let Some(id) = id {
            // there is no call to close by number: an empty one in its place that is gone at once does it
            let mut n = made(lum_core::APP_NAME, "", 1, None);
            if let Ok(shown) = n.id(id).show() {
                shown.close();
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = id;
    });
    if let Err(e) = spawned {
        tracing::warn!("could not close a notification: {e}");
    }
}

fn made(title: &str, message: &str, ms: u32, icon: Option<PathBuf>) -> notify_rust::Notification {
    let mut n = notify_rust::Notification::new();
    n.appname(lum_core::APP_NAME).summary(title).body(message);
    n.timeout(notify_rust::Timeout::Milliseconds(ms));
    if let Some(icon) = icon.filter(|p| p.is_file()) {
        n.icon(&icon.to_string_lossy());
    } else if cfg!(target_os = "linux") {
        // the icon theme's name for the sparkle the packages install
        n.icon("luminescent");
    }
    n
}

/// Shows a notification and returns once it was handed over: for the command line, which exits right after.
pub fn show_now(title: &str, message: &str, ms: u32, icon: Option<PathBuf>) {
    if let Err(e) = made(title, message, ms, icon).show() {
        tracing::warn!("could not show the notification {title:?}: {e}");
    }
}
