use super::*;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    time::{Instant, timeout},
};
pub struct Mpv(pub String);
const ID: &str = "os:mpv";
const FIELDS: [&str; 10] = [
    "media-title",
    "metadata",
    "filename",
    "path",
    "duration",
    "time-pos",
    "pause",
    "speed",
    "eof-reached",
    "idle-active",
];

#[async_trait::async_trait]
impl ActivityProvider for Mpv {
    async fn run(&self, tx: mpsc::Sender<Event>) -> Result<()> {
        let mut delay = 2;
        loop {
            let start = Instant::now();
            let _ = self.connected(&tx).await;
            tx.send(stop(ID.into())).await?;
            if start.elapsed().as_secs() > 10 {
                delay = 2;
            }
            sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(12);
        }
    }
}

impl Mpv {
    async fn connected(&self, tx: &mpsc::Sender<Event>) -> Result<()> {
        let mut stream = timeout(Duration::from_secs(4), os::open_mpv(&self.0)).await??;
        let mut commands = String::new();
        for (id, field) in FIELDS.iter().enumerate() {
            commands += &format!("{}\n", json!({"command":["observe_property",id,field]}));
        }
        timeout(
            Duration::from_secs(3),
            stream.write_all(commands.as_bytes()),
        )
        .await??;
        let (read, mut write) = tokio::io::split(stream);
        let mut lines = BufReader::new(read).lines();
        let mut state = json!({});
        let mut tick = tokio::time::interval(Duration::from_millis(400));
        let mut last = Instant::now();
        let mut heard = last;
        let mut dirty = false;
        loop {
            tokio::select! {
                line=lines.next_line()=>{
                    let Some(line)=line? else{break;};
                    let data:Value=serde_json::from_str(&line)?;
                    heard=Instant::now();
                    if data["event"]=="start-file"||data["event"]=="end-file"{state=json!({});tx.send(stop(ID.into())).await?;}
                    if let Some(field)=data["name"].as_str() && FIELDS.contains(&field){
                        state[field]=data["data"].clone();
                        dirty=true;
                    }
                }
                _=tick.tick()=>{
                    if heard.elapsed().as_secs()>15{break;}
                    if last.elapsed().as_secs()>=5{
                        timeout(Duration::from_secs(2),write.write_all(b"{\"command\":[\"get_property\",\"pause\"]}\n")).await??;
                        dirty=true;
                    }
                    if dirty{
                        if let Some(event)=snapshot(&state)?{tx.send(event).await?;}
                        dirty=false;last=Instant::now();
                    }
                }
            }
        }
        Ok(())
    }
}

fn snapshot(s: &Value) -> Result<Option<Event>> {
    if s["eof-reached"] == true || s["idle-active"] == true {
        return Ok(Some(stop(ID.into())));
    }
    let filename = s["filename"].as_str().unwrap_or_default();
    let title = s["media-title"].as_str().unwrap_or(filename);
    if title.is_empty() || title.contains("://") {
        return Ok(None);
    }
    let parsed = aio_metadata::parse(filename);
    let info = if parsed.episode.is_some() || parsed.year.is_some() {
        parsed
    } else {
        aio_metadata::parse(title)
    };
    let music = filename.rsplit('.').next().is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "mp3" | "m4a" | "flac" | "ogg" | "opus" | "wav"
        )
    });
    let mut e = activity(
        json!({"source_id":ID,"provider":"mpv","category":if music{"music"}else if info.anime{"anime"}else{"video"},
        "app":"mpv","title":info.title,"is_playing":s["pause"]!=true,"position_secs":s["time-pos"].as_f64().map(|p|p.max(0.0)),
        "duration_secs":s["duration"].as_f64().filter(|d|*d>0.),"playback_rate":s["speed"].as_f64().unwrap_or(1.),"ttl_secs":12}),
    )?;
    if music {
        let tag = |name: &str| {
            s["metadata"]
                .as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))?
                .1
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        e.album = tag("album");
        e.subtitle = tag("artist");
        if let Some(track) = tag("title") {
            e.title = Some(track);
        } else if e.subtitle.is_none()
            && let Some((artist, track)) = info.title.split_once(" - ")
        {
            e.subtitle = Some(artist.to_owned());
            e.title = Some(track.to_owned());
        }
    } else {
        media::describe(&mut e, &info);
    }
    Ok(Some(Event::Update(Box::new(e))))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_tags_override_filename() {
        let Some(Event::Update(e))=snapshot(&json!({"filename":"01-track.flac","metadata":{"ARTIST":"Band","Title":"Song","album":"Album"}})).unwrap() else {panic!()};
        assert_eq!(e.title.as_deref(), Some("Song"));
        assert_eq!(e.subtitle.as_deref(), Some("Band"));
        assert_eq!(e.album.as_deref(), Some("Album"));
    }
    #[test]
    fn observed_state() {
        let Some(Event::Update(e)) = snapshot(
            &json!({"filename":"[Team] Sample - 07.mkv","pause":true,"time-pos":44,"speed":1.25}),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(e.episode, Some(7));
        assert!(!e.is_playing);
        assert_eq!(e.position_secs, Some(44.));
        assert!(matches!(
            snapshot(&json!({"eof-reached":true})).unwrap(),
            Some(Event::Stop(_))
        ));
    }
}
