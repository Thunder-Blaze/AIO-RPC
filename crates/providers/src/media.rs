use super::*;
use serde_json::json;
pub struct Media;
#[async_trait::async_trait]
impl ActivityProvider for Media {
    async fn run(&self, tx: mpsc::Sender<Event>) -> Result<()> {
        poll(os::Player::default(), tx, 3).await
    }
}

#[derive(Default)]
pub struct Track {
    pub gecko: bool,
    pub app: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art: Option<String>,
    pub playing: bool,
    pub video: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    pub rate: f64,
}
impl Track {
    pub fn event(self, provider: &str) -> Result<ActivityEvent> {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.app.hash(&mut hash);
        let app = self.app.to_ascii_lowercase();
        let browser = [
            ("firefox", "firefox"),
            ("zen-browser", "firefox"),
            ("zen.", "firefox"),
            ("msedge", "edge"),
            ("brave", "brave"),
            ("chrome", "chrome"),
            ("chromium", "chrome"),
            ("vivaldi", "vivaldi"),
            ("opera", "opera"),
        ]
        .into_iter()
        .find(|(k, _)| app.contains(k))
        .map(|(_, v)| v)
        .or_else(|| (self.gecko || app == "zen").then_some("firefox"));
        let video = self.video
            || ["vlc", "mpv", "plex", "jellyfin", "haruna", "celluloid"]
                .iter()
                .any(|s| app.contains(s));
        let parsed = aio_metadata::parse(&self.title);
        let artist = self.artist.filter(|s| !s.trim().is_empty());
        let album = self.album.filter(|s| !s.trim().is_empty());
        let local = video && browser.is_none();
        let browser_show = browser.is_some() && !video && (parsed.anime || parsed.episode.is_some());
        let title = if local || browser_show {
            &parsed.title
        } else {
            &self.title
        };
        // SMTC frequently reports Music for every browser tab, including
        // videos. Leave ambiguous sessions in Browser until an adapter reports,
        // unless the title clearly identifies an anime/episode.
        let category = if (local || browser_show) && parsed.anime {
            "anime"
        } else if video || browser_show {
            "video"
        } else if browser.is_some() {
            "browser"
        } else {
            "music"
        };
        let mut e = activity(
            json!({"source_id":format!("os:{provider}:{}",hash.finish()),"provider":provider,"app":self.app,
            "browser":browser,"category":category,
            "title":title,"subtitle":artist.clone(),"album":album.clone(),
            "artwork_url":self.art.filter(|s|s.starts_with("https://") && s.len()<=512),
            "is_playing":self.playing,"position_secs":self.position.map(|p|p.max(0.0)),"duration_secs":self.duration.filter(|d|*d>0.0),"playback_rate":if self.rate>0.{self.rate}else{1.},"ttl_secs":15}),
        )?;
        if local || browser_show {
            describe(&mut e, &parsed);
        } else if browser.is_some() && !video {
            // Music sites usually expose artist or album via SMTC, whereas
            // anime/video players often omit both.
            e.activity_type = Some(if artist.is_some() || album.is_some() {
                aio_core::ActivityType::Listening
            } else {
                aio_core::ActivityType::Watching
            });
        }
        Ok(e)
    }
}
pub fn describe(e: &mut ActivityEvent, p: &aio_metadata::Media) {
    e.episode = p.episode;
    e.season = p.season;
    e.year = p.year;
    if let Some(ep) = p.episode {
        e.subtitle = Some(match p.season {
            Some(s) => format!("S{s:02}E{ep:02}"),
            None => format!("Episode {ep}"),
        });
    } else if let Some(year) = p.year {
        e.subtitle = Some(year.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aio_core::{Category, Engine, PresenceConfig};
    use std::time::Instant;

    #[test]
    fn gecko_smtc_yields_to_extension_and_recovers_after_expiry() {
        let mut engine = Engine::default();
        let cfg =
            PresenceConfig::parse("mode='multi'\npriority=['browser','ai_agent','music']").unwrap();
        let now = Instant::now();
        let native = Track {
            app: "0123456789ABCDEF".into(),
            gecko: true,
            title: "Media".into(),
            playing: true,
            ..Default::default()
        }
        .event("smtc")
        .unwrap();
        assert_eq!(native.category, Category::Browser);
        assert_eq!(native.browser.as_deref(), Some("firefox"));
        engine
            .ingest(&cfg, Event::Update(Box::new(native)), now, 1000)
            .unwrap();
        let web=activity(json!({"source_id":"web:firefox:media","provider":"youtube","site":"www.youtube.com","category":"video","title":"Video","browser":"firefox","ttl_secs":2})).unwrap();
        engine
            .ingest(&cfg, Event::Update(Box::new(web)), now, 1000)
            .unwrap();
        let cards = engine.snapshot(&cfg, now).0;
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].category, Category::Video);
        assert_eq!(
            engine.snapshot(&cfg, now + Duration::from_secs(3)).0[0].category,
            Category::Browser
        );
    }

    #[test]
    fn browser_smtc_uses_watching_for_videos_and_parses_anime_titles() {
        use aio_core::ActivityType;
        let show = Track {
            app: "firefox".into(),
            title: "The Exiled Heavy Knight Knows How to Game the System".into(),
            playing: true,
            ..Default::default()
        }
        .event("smtc")
        .unwrap();
        assert_eq!(show.category, Category::Browser);
        assert_eq!(show.activity_type, Some(ActivityType::Watching));

        let music = Track {
            app: "firefox".into(),
            title: "One More Time".into(),
            artist: Some("Daft Punk".into()),
            playing: true,
            ..Default::default()
        }
        .event("smtc")
        .unwrap();
        assert_eq!(music.category, Category::Browser);
        assert_eq!(music.activity_type, Some(ActivityType::Listening));

        let ep = Track {
            app: "firefox".into(),
            title: "Frieren - 04".into(),
            playing: true,
            ..Default::default()
        }
        .event("smtc")
        .unwrap();
        assert_eq!(ep.category, Category::Anime);
        assert_eq!(ep.title.as_deref(), Some("Frieren"));
        assert_eq!(ep.episode, Some(4));
        assert_eq!(ep.subtitle.as_deref(), Some("Episode 4"));
    }
}
