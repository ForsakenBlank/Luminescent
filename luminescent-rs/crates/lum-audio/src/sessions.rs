//! The media sessions Windows knows about (the same ones the volume flyout shows: Spotify, browsers, the Media
//! Player...). When a session can not be told, the play / next / previous buttons press the media keys instead.

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, keybd_event};
use windows::core::Interface;
use windows_future::IAsyncOperation;

use crate::media::{Backend, Control, Cover, Player, cover_from};

#[derive(Default)]
pub struct Sessions {
    manager: Option<Manager>,
    com: bool,
    /// The last cover, so a thumbnail is read once per track and not every second.
    cover: Option<Cover>,
}

impl Sessions {
    fn manager(&mut self) -> windows::core::Result<Manager> {
        if !self.com {
            // SAFETY: called once on the media thread, which keeps COM (multithreaded) for its whole life.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
            self.com = true;
        }
        if let Some(manager) = &self.manager {
            return Ok(manager.clone());
        }
        let manager = Manager::RequestAsync()?.join()?;
        self.manager = Some(manager.clone());
        Ok(manager)
    }

    fn player(&mut self, session: &Session) -> windows::core::Result<Player> {
        let id = session.SourceAppUserModelId()?.to_string();
        let properties = session.TryGetMediaPropertiesAsync()?.join()?;
        let status = session.GetPlaybackInfo()?.PlaybackStatus()?.0;
        let timeline = session.GetTimelineProperties().ok();
        let micros =
            |span: windows::core::Result<windows::Foundation::TimeSpan>| span.map_or(0, |s| s.Duration / 10);
        let mut player = Player {
            name: nice_name(&id),
            status: status_name(status).into(),
            title: properties.Title()?.to_string(),
            artist: properties.Artist()?.to_string(),
            album: properties.AlbumTitle()?.to_string(),
            position: timeline.as_ref().map_or(0, |t| micros(t.Position())),
            length: timeline.as_ref().map_or(0, |t| micros(t.EndTime())),
            id,
            ..Player::default()
        };
        let key = format!("{}\n{}\n{}\n{}", player.id, player.title, player.artist, player.album);
        player.cover = match self.cover.as_ref().filter(|c| c.key == key) {
            Some(cover) => Some(cover.clone()),
            None => {
                self.cover = thumbnail(&properties).and_then(|bytes| cover_from(key, &bytes));
                self.cover.clone()
            }
        };
        Ok(player)
    }

    fn tell(&mut self, id: &str, what: Control) -> windows::core::Result<bool> {
        let manager = self.manager()?;
        let sessions = manager.GetSessions()?;
        let found = sessions.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|a| a == id));
        let Some(session) = found.or_else(|| manager.GetCurrentSession().ok()) else { return Ok(false) };
        let call = match what {
            Control::PlayPause => session.TryTogglePlayPauseAsync()?,
            Control::Next => session.TrySkipNextAsync()?,
            Control::Previous => session.TrySkipPreviousAsync()?,
            // Windows' sessions say they can not do these, so nothing offers them
            _ => return Ok(true),
        };
        call.join()
    }
}

impl Backend for Sessions {
    fn query(&mut self) -> Result<Vec<Player>, String> {
        let manager = self.manager().map_err(|e| format!("no media sessions: {e}"))?;
        let sessions = manager.GetSessions().map_err(|e| e.to_string())?;
        let mut players = Vec::new();
        for session in sessions {
            match self.player(&session) {
                Ok(player) => players.push(player),
                Err(e) => tracing::debug!("a media session could not be read: {e}"),
            }
        }
        Ok(players)
    }

    fn control(&mut self, id: &str, what: Control) {
        if self.tell(id, what).unwrap_or(false) {
            return;
        }
        let key: u8 = match what {
            Control::PlayPause => 0xB3,
            Control::Next => 0xB0,
            Control::Previous => 0xB1,
            // only sessions that answered are offered these
            _ => return,
        };
        // SAFETY: plain key events with no pointers; Windows hands them to whoever plays media.
        unsafe {
            keybd_event(key, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(key, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    fn rest(&mut self) {
        self.manager = None;
    }
}

/// The session's cover picture as encoded bytes, or `None` when it has none.
fn thumbnail(properties: &Properties) -> Option<Vec<u8>> {
    let stream = properties.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok().filter(|&n| n > 0 && n < 10_000_000)?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let load: IAsyncOperation<u32> = reader.LoadAsync(size).ok()?.cast().ok()?;
    let read = load.join().ok()?;
    let mut bytes = vec![0; read as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn status_name(status: i32) -> &'static str {
    match status {
        0 => "Closed",
        1 => "Opened",
        2 => "Changing",
        4 => "Playing",
        5 => "Paused",
        _ => "Stopped",
    }
}

/// `Spotify.exe` to `Spotify`, `Microsoft.ZuneMusic_8wekyb3d8bbwe!App` to `ZuneMusic`, as Python's `_nice`.
pub fn nice_name(app_id: &str) -> String {
    let mut name = app_id.split('!').next().unwrap_or("").split('_').next().unwrap_or("");
    if name.to_lowercase().ends_with(".exe") {
        name = &name[..name.len() - 4];
    }
    if let Some((_, last)) = name.rsplit_once('.') {
        name = last;
    }
    if !name.is_empty() {
        name.to_owned()
    } else if !app_id.is_empty() {
        app_id.to_owned()
    } else {
        "Player".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_like_python() {
        assert_eq!(nice_name("Spotify.exe"), "Spotify");
        assert_eq!(nice_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!App"), "ZuneMusic");
        assert_eq!(nice_name("308046B0AF4A39CB"), "308046B0AF4A39CB");
        assert_eq!(nice_name(""), "Player");
    }
}
