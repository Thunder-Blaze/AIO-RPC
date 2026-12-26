use super::super::{Poll, media::Track};
use aio_core::ActivityEvent;
use anyhow::Result;
use std::collections::HashMap;
use zbus::{Connection, Proxy, zvariant::OwnedValue};

pub const MPV: &str = "/tmp/mpvsocket";
pub async fn open_mpv(path: &str) -> Result<tokio::net::UnixStream> {
    Ok(tokio::net::UnixStream::connect(path).await?)
}

#[derive(Default)]
pub struct Player(Option<Connection>);
pub fn steam_id(pid: u32) -> Option<u32> {
    let bytes = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    bytes.split(|b| *b == 0).find_map(|s| {
        std::str::from_utf8(s.strip_prefix(b"SteamAppId=")?)
            .ok()?
            .parse()
            .ok()
    })
}
fn hypr() -> Option<(u32, String)> {
    use std::io::{Read, Write};
    let instance = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let root = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let mut socket =
        std::os::unix::net::UnixStream::connect(format!("{root}/hypr/{instance}/.socket.sock"))
            .ok()?;
    socket
        .set_read_timeout(Some(std::time::Duration::from_millis(500)))
        .ok()?;
    socket.write_all(b"j/activewindow").ok()?;
    let mut msg = String::new();
    socket.take(65536).read_to_string(&mut msg).ok()?;
    let data: serde_json::Value = serde_json::from_str(&msg).ok()?;
    Some((data["pid"].as_u64()? as u32, data["title"].as_str()?.into()))
}
fn x11() -> Option<(u32, String)> {
    use x11rb::{
        connection::Connection as _,
        protocol::xproto::{AtomEnum, ConnectionExt},
    };
    let (c, index) = x11rb::connect(None).ok()?;
    let root = c.setup().roots.get(index)?.root;
    let property = |id, name: &[u8]| {
        let atom = c.intern_atom(true, name).ok()?.reply().ok()?.atom;
        c.get_property(false, id, atom, AtomEnum::ANY, 0, 2048)
            .ok()?
            .reply()
            .ok()
    };
    let active = property(root, b"_NET_ACTIVE_WINDOW")?.value32()?.next()?;
    let pid = property(active, b"_NET_WM_PID")?.value32()?.next()?;
    let title = property(active, b"_NET_WM_NAME")?.value;
    Some((pid, String::from_utf8_lossy(&title).into_owned()))
}
pub fn foreground() -> Option<(u32, String)> {
    hypr().or_else(x11)
}
#[async_trait::async_trait]
impl Poll for Player {
    async fn sample(&mut self) -> Result<Vec<ActivityEvent>> {
        let bus = match self.0.take() {
            Some(b) => b,
            None => Connection::session().await?,
        };
        let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
        let mut output = vec![];
        for name in dbus.list_names().await? {
            let Some(app) = name.as_str().strip_prefix("org.mpris.MediaPlayer2.") else {
                continue;
            };
            if let Ok(Ok(Some(track))) = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                read(&bus, name.as_str(), app),
            )
            .await
            {
                output.push(track.event("mpris")?);
            }
        }
        self.0 = Some(bus);
        Ok(output)
    }
}
async fn read(bus: &Connection, name: &str, app: &str) -> Result<Option<Track>> {
    let p = Proxy::new(
        bus,
        name,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    )
    .await?;
    let status: String = p.get_property("PlaybackStatus").await?;
    if status == "Stopped" {
        return Ok(None);
    }
    let mut m: HashMap<String, OwnedValue> = p.get_property("Metadata").await?;
    let Some(title) = m
        .remove("xesam:title")
        .and_then(|s| String::try_from(s).ok())
    else {
        return Ok(None);
    };
    let artist = m
        .remove("xesam:artist")
        .and_then(|s| Vec::<String>::try_from(s).ok())
        .map(|v| v.join(", "));
    Ok(Some(Track {
        app: app.into(),
        title,
        artist,
        playing: status == "Playing",
        album: m
            .remove("xesam:album")
            .and_then(|s| String::try_from(s).ok()),
        art: m
            .remove("mpris:artUrl")
            .and_then(|s| String::try_from(s).ok()),
        position: p
            .get_property::<i64>("Position")
            .await
            .ok()
            .map(|v| v as f64 / 1e6),
        duration: m
            .remove("mpris:length")
            .and_then(|s| i64::try_from(s).ok())
            .map(|v| v as f64 / 1e6),
        rate: p.get_property("Rate").await.unwrap_or(1.0),
        video: false,
        gecko: false,
    }))
}
