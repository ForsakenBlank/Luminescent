//! The MPRIS backend against a pretend player on a real session bus.
#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lum_audio::media::{Backend, Control};
use lum_audio::mpris::Mpris;
use zbus::zvariant::{OwnedValue, Value};

/// Run under `dbus-run-session` with `LUM_AUDIO_LIVE=1`: on someone's own desktop the real players would be listed
/// and told to skip.
fn live() -> bool {
    let on = std::env::var_os("LUM_AUDIO_LIVE").is_some_and(|v| v == "1")
        && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    if !on {
        eprintln!("LUM_AUDIO_LIVE is not 1 or there is no session bus; skipped");
    }
    on
}

struct Pretend {
    skipped: Arc<AtomicU32>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Pretend {
    fn next(&self) {
        self.skipped.fetch_add(1, Ordering::SeqCst);
    }

    fn previous(&self) {}

    fn play_pause(&self) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        "Playing".into()
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        61_000_000
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let entry = |v: Value<'_>| OwnedValue::try_from(v).expect("owned");
        HashMap::from([
            ("xesam:title".to_owned(), entry(Value::from("A song"))),
            ("xesam:artist".to_owned(), entry(Value::from(vec!["Someone"]))),
            ("mpris:length".to_owned(), entry(Value::from(180_000_000i64))),
        ])
    }
}

#[test]
fn a_player_is_listed_and_told_to_skip() {
    if !live() {
        return;
    }
    let skipped = Arc::new(AtomicU32::new(0));
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("runtime");
    let _player = runtime.block_on(async {
        zbus::connection::Builder::session()
            .expect("session bus")
            .name("org.mpris.MediaPlayer2.pretend.instance_42")
            .expect("name")
            .serve_at("/org/mpris/MediaPlayer2", Pretend { skipped: skipped.clone() })
            .expect("serve")
            .build()
            .await
            .expect("connect")
    });

    let mut mpris = Mpris::default();
    let players = mpris.query().expect("query");
    let player = players.iter().find(|p| p.name == "pretend").expect("the pretend player is listed");
    assert_eq!(
        (player.status.as_str(), player.title.as_str(), player.artist.as_str()),
        ("Playing", "A song", "Someone")
    );
    assert_eq!((player.position, player.length), (61_000_000, 180_000_000));

    mpris.control(&player.id, Control::Next);
    assert_eq!(skipped.load(Ordering::SeqCst), 1);
    mpris.control("", Control::Next);
    assert_eq!(skipped.load(Ordering::SeqCst), 2, "with nothing chosen the first player is told");
    mpris.rest();
    assert!(mpris.query().is_ok(), "a rested backend connects again");
}
