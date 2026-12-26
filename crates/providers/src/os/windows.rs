use super::super::{Poll, media::Track};
use aio_core::ActivityEvent;
use anyhow::Result;
use windows::Media::{
    Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    MediaPlaybackType,
};
pub const MPV: &str = r"\\.\pipe\mpvsocket";
pub async fn open_mpv(path: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    Ok(tokio::net::windows::named_pipe::ClientOptions::new().open(path)?)
}

#[derive(Default)]
pub struct Player(Option<Manager>);

// Gecko can expose just its per-install hash as the SMTC app ID. Resolve it
// against the registered browser instead of hardcoding one user's hash.
fn registered_gecko(id: &str) -> bool {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let path = format!(r"Software\Clients\StartMenuInternet\Firefox-{id}");
    [CURRENT_USER, LOCAL_MACHINE]
        .iter()
        .any(|root| root.open(&path).is_ok())
}
pub fn foreground() -> Option<(u32, String)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };
    let mut pid = 0;
    let mut buf = [0u16; 1024];
    // The window handle is borrowed from the OS. Both output buffers live through the calls.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        GetWindowThreadProcessId(window, Some(&mut pid));
        let length = GetWindowTextW(window, &mut buf);
        Some((
            pid,
            String::from_utf16_lossy(&buf[..length.max(0) as usize]),
        ))
    }
}
pub fn steam_id(_pid: u32) -> Option<u32> {
    None
}
#[async_trait::async_trait]
impl Poll for Player {
    async fn sample(&mut self) -> Result<Vec<ActivityEvent>> {
        let manager = match &self.0 {
            Some(m) => m.clone(),
            None => Manager::RequestAsync()?.await?,
        };
        self.0 = None;
        let sessions = {
            let view = manager.GetSessions()?;
            (0..view.Size()?)
                .filter_map(|i| view.GetAt(i).ok())
                .collect::<Vec<_>>()
        };
        let mut output = vec![];
        for session in sessions {
            let Ok(info) = session.GetPlaybackInfo() else {
                continue;
            };
            let Ok(status) = info.PlaybackStatus() else {
                continue;
            };
            if !matches!(status, Status::Playing | Status::Paused) {
                continue;
            }
            let Ok(request) = session.TryGetMediaPropertiesAsync() else {
                continue;
            };
            let Ok(meta) = request.await else { continue };
            let (Ok(app), Ok(title)) = (session.SourceAppUserModelId(), meta.Title()) else {
                continue;
            };
            let app = app.to_string();
            let mut track = Track {
                gecko: registered_gecko(&app),
                app,
                title: title.to_string(),
                artist: meta.Artist().ok().map(|v| v.to_string()),
                album: meta.AlbumTitle().ok().map(|v| v.to_string()),
                playing: status == Status::Playing,
                video: [info.PlaybackType(), meta.PlaybackType()]
                    .into_iter()
                    .any(|kind| {
                        kind.and_then(|t| t.Value()).ok() == Some(MediaPlaybackType::Video)
                    }),
                rate: info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.),
                ..Default::default()
            };
            if let Ok(t) = session.GetTimelineProperties() {
                let start = t.StartTime()?.Duration;
                let length = (t.EndTime()?.Duration - start) as f64 / 1e7;
                if length > 0.0 {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs_f64();
                    let delta =
                        now - (t.LastUpdatedTime()?.UniversalTime as f64 / 1e7 - 11644473600.);
                    let pos = (t.Position()?.Duration - start) as f64 / 1e7;
                    track.position = Some(if track.playing && (0.0..length).contains(&delta) {
                        (pos + delta * track.rate).min(length)
                    } else {
                        pos
                    });
                    track.duration = Some(length);
                }
            }
            if !track.title.is_empty() {
                output.push(track.event("smtc")?);
            }
        }
        self.0 = Some(manager);
        Ok(output)
    }
}
