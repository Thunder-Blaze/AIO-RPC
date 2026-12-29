//! Cached media enrichment.
mod parse;
mod resolvers;
use aio_core::{ActivityEvent, Button, Category};
pub use parse::{Media, parse};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tokio::sync::{Notify, mpsc};

#[derive(Debug, Hash, PartialEq, Eq, Clone, Serialize)]
enum Query {
    Game(String, Option<u32>),
    Anime(String, Option<u32>),
    Music(String, String),
    Film(String, bool, Option<u32>, Option<u32>),
    YouTube(String, String),
}
impl Query {
    fn from_event(e: &ActivityEvent) -> Option<Self> {
        let title = e.title.as_deref()?.trim();
        if e.is_live
            || title.contains("://")
            || title.contains('\\')
            || title.starts_with('/')
            || e.site.as_deref() == Some(title)
            || title.is_empty()
        {
            return None;
        }
        match e.category {
            Category::Game => {
                if e.artwork_url.is_some() && !e.buttons.is_empty() {
                    None
                } else {
                    Some(Self::Game(title.into(), e.steam_id))
                }
            }
            Category::Music => Some(Self::Music(
                title.into(),
                e.subtitle.clone().unwrap_or_default(),
            )),
            Category::Anime => Some(Self::Anime(title.into(), e.season)),
            Category::Video
                if matches!(e.provider.as_str(), "netflix" | "prime")
                    || (matches!(e.provider.as_str(), "smtc" | "mpris")
                        && (e.episode.is_some() || e.season.is_some()))
                    || (e.provider == "web"
                        && e.extra
                            .as_ref()
                            .and_then(|x| x.get("media_kind"))
                            .is_some_and(|k| matches!(k.as_str(), "movie" | "series")))
                    || (e.site.is_none()
                        && e.browser.is_none()
                        && !matches!(e.provider.as_str(), "youtube" | "twitch" | "web")) =>
            {
                Some(Self::Film(
                    title.into(),
                    e.episode.is_some()
                        || e.season.is_some()
                        || e.extra
                            .as_ref()
                            .and_then(|x| x.get("media_kind"))
                            .is_some_and(|k| k == "series"),
                    e.year,
                    e.season,
                ))
            }
            Category::Browser
                if matches!(e.provider.as_str(), "smtc" | "mpris")
                    && e.artwork_url.is_none()
                    && e.album.is_none()
                    && e.subtitle.as_deref().is_some_and(|s| !s.trim().is_empty()) =>
            {
                Some(Self::YouTube(
                    title.into(),
                    e.subtitle.clone().unwrap_or_default().trim().into(),
                ))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Info {
    image: Option<String>,
    title: Option<String>,
    album: Option<String>,
    link: Option<String>,
    service: Option<String>,
    episodes: Option<u64>,
    year: Option<u32>,
}
impl Info {
    fn apply(&self, e: &mut ActivityEvent) {
        let allow_image = match e.category {
            Category::Game => e.artwork_url.is_none(),
            Category::Music => e.artwork_url.is_none() || e.provider == "youtube",
            _ => true,
        };
        if self.image.is_some() && allow_image {
            e.artwork_url = self.image.clone();
        }
        if self.title.is_some() && !matches!(e.category, Category::Game | Category::Browser) {
            e.title = self.title.clone();
        }
        if e.album.is_none() {
            e.album = self.album.clone();
        }
        let is_youtube = self.service.as_deref() == Some("YouTube");
        if is_youtube {
            e.activity_type = Some(aio_core::ActivityType::Watching);
        }
        if let (Some(url), Some(service)) = (&self.link, &self.service) {
            e.url.get_or_insert_with(|| url.clone());
            if e.artwork_url.is_some() {
                e.large_url.get_or_insert_with(|| url.clone());
            }
            if e.buttons.len() < 2 && !e.buttons.iter().any(|b| b.url == *url) {
                let label = if is_youtube {
                    "Watch on YouTube".into()
                } else {
                    format!("View on {service}")
                };
                e.buttons.push(Button {
                    label,
                    url: url.clone(),
                });
            }
        }
        if matches!(
            self.service.as_deref(),
            Some("AniList" | "Kitsu" | "MyAnimeList")
        ) {
            if let Some(ep) = e.episode {
                let prefix = e
                    .season
                    .map(|s| format!("Season {s} • "))
                    .unwrap_or_default();
                let total = self
                    .episodes
                    .filter(|&n| n >= u64::from(ep))
                    .map(|n| format!(" of {n}"))
                    .unwrap_or_default();
                e.subtitle = Some(format!("{prefix}Episode {ep}{total}"));
            }
        } else if e.episode.is_none()
            && e.category == Category::Video
            && let Some(y) = self.year
        {
            e.subtitle = Some(y.to_string());
        }
    }
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

struct Disk(Connection);
impl Disk {
    fn open(path: PathBuf) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let c = Connection::open(path)?;
        c.execute_batch("CREATE TABLE IF NOT EXISTS cache (key TEXT PRIMARY KEY, data TEXT NOT NULL, expiry INTEGER NOT NULL); DELETE FROM cache WHERE expiry <= unixepoch();")?;
        Ok(Self(c))
    }
    fn read(&self, key: &str) -> Option<(Info, i64)> {
        let (json, expiry): (String, i64) = self
            .0
            .query_row(
                "SELECT data,expiry FROM cache WHERE key=? AND expiry>?",
                params![key, now()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()?;
        Some((serde_json::from_str(&json).ok()?, expiry))
    }
    fn write(&self, key: &str, info: &Info, expiry: i64) -> anyhow::Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO cache VALUES (?,?,?)",
            params![key, serde_json::to_string(info)?, expiry],
        )?;
        Ok(())
    }
}

#[derive(Default)]
struct State {
    pending: HashSet<Query>,
    ready: HashMap<Query, (Info, i64)>,
}
pub struct Metadata {
    task: tokio::task::AbortHandle,
    tx: mpsc::Sender<Query>,
    state: Arc<Mutex<State>>,
    pub changed: Arc<Notify>,
}
impl Drop for Metadata {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Metadata {
    pub fn start(path: PathBuf) -> Self {
        let (tx, mut rx) = mpsc::channel::<Query>(32);
        let state = Arc::new(Mutex::new(State::default()));
        let changed = Arc::new(Notify::new());
        let shared = state.clone();
        let notifications = changed.clone();
        let task = tokio::spawn(async move {
            let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .user_agent(concat!(
                    "AIO-RPC/",
                    env!("CARGO_PKG_VERSION"),
                    " (desktop presence)"
                ))
                .build()
            else {
                return;
            };
            let mut db = None;
            while let Some(query) = rx.recv().await {
                let version = if matches!(query, Query::Game(..)) {
                    "v7"
                } else {
                    "v6"
                };
                let Ok(key) = serde_json::to_string(&(version, &query)) else {
                    continue;
                };
                let file = path.clone();
                let read_key = key.clone();
                let Ok((disk, hit)) = tokio::task::spawn_blocking(move || {
                    let disk = db.or_else(|| Disk::open(file).ok());
                    let hit = disk.as_ref().and_then(|d| d.read(&read_key));
                    (disk, hit)
                })
                .await
                else {
                    break;
                };
                db = disk;
                let miss = hit.is_none();
                let pair = match hit {
                    Some(pair) => pair,
                    None => {
                        let info = resolvers::resolve(&client, &query)
                            .await
                            .unwrap_or_default();
                        let expiry = now() + if info.image.is_some() { 7 * 86400 } else { 900 };
                        let stored = info.clone();
                        db = tokio::task::spawn_blocking(move || {
                            if let Some(d) = &db {
                                let _ = d.write(&key, &stored, expiry);
                            }
                            db
                        })
                        .await
                        .unwrap_or_default();
                        (info, expiry)
                    }
                };
                if let Ok(mut s) = state.lock() {
                    s.pending.remove(&query);
                    if s.ready.len() >= 1024 {
                        s.ready.clear();
                    }
                    s.ready.insert(query, pair);
                }
                changed.notify_one();
                if miss {
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                }
            }
        });
        Self {
            tx,
            state: shared,
            changed: notifications,
            task: task.abort_handle(),
        }
    }
    pub fn enrich(&self, e: &mut ActivityEvent) {
        // Domain rules and integrations may deliver a raw episode title.
        if e.category == Category::Anime
            && e.episode.is_none()
            && let Some(title) = e.title.as_deref()
            && !title.contains(['/', '\\'])
        {
            let parsed = parse(title);
            if let Some(ep) = parsed.episode {
                e.episode = Some(ep);
                e.season = e.season.or(parsed.season);
                e.title = Some(parsed.title);
                e.subtitle = Some(format!("Episode {ep}"));
            }
        }
        let Some(q) = Query::from_event(e) else {
            return;
        };
        if let Ok(mut s) = self.state.lock() {
            if let Some((info, expiry)) = s.ready.get(&q)
                && *expiry > now()
            {
                let mut candidate = e.clone();
                info.apply(&mut candidate);
                if aio_core::Event::Update(Box::new(candidate.clone()))
                    .validate()
                    .is_ok()
                {
                    *e = candidate;
                }
            } else if !s.pending.contains(&q) && self.tx.try_send(q.clone()).is_ok() {
                s.pending.insert(q);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn routing_and_button_budget() {
        let smtc_ep: ActivityEvent = serde_json::from_value(json!({
            "source_id":"os:smtc:1","category":"video","provider":"smtc","browser":"firefox",
            "title":"The Exiled Heavy Knight Knows How to Game the System","episode":26
        }))
        .unwrap();
        assert_eq!(
            Query::from_event(&smtc_ep),
            Some(Query::Film(
                "The Exiled Heavy Knight Knows How to Game the System".into(),
                true,
                None,
                None
            ))
        );
        let mut e: ActivityEvent = serde_json::from_value(json!({
            "source_id":"browser","category":"video","provider":"web","title":"Demo",
            "site":"example.org","artwork_url":"https://example.org/image.jpg","episode":4,
            "url":"https://example.org/player","buttons":[{"url":"https://example.org/player","label":"Watch"}]
        })).unwrap();
        assert!(Query::from_event(&e).is_none());
        e.provider = "netflix".into();
        assert_eq!(
            Query::from_event(&e),
            Some(Query::Film("Demo".into(), true, None, None))
        );
        e.category = Category::Music;
        assert!(matches!(Query::from_event(&e), Some(Query::Music(..))));
        e.category = Category::Anime;
        e.is_live = true;
        assert!(Query::from_event(&e).is_none());
        e.is_live = false;
        let info = Info {
            image: Some("https://example.org/poster.jpg".into()),
            link: Some("https://anilist.co/anime/1".into()),
            service: Some("AniList".into()),
            episodes: Some(12),
            ..Default::default()
        };
        info.apply(&mut e);
        info.apply(&mut e);
        assert_eq!(e.subtitle.as_deref(), Some("Episode 4 of 12"));
        assert_eq!(e.buttons.len(), 2);
        assert_eq!(e.buttons[1].label, "View on AniList");
        assert_eq!(e.url.as_deref(), Some("https://example.org/player"));
        assert_eq!(e.artwork_url, info.image);
        assert_eq!(e.large_url, info.link);
        aio_core::Event::Update(Box::new(e)).validate().unwrap();
    }

    #[test]
    fn game_routing_and_apply_preserves_explicit_fields() {
        let complete: ActivityEvent = serde_json::from_value(json!({
            "source_id":"os:steam:1","category":"game","provider":"steam",
            "title":"Hades","steam_id":1145360,
            "artwork_url":"https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1145360/header.jpg",
            "buttons":[{"label":"View on Steam","url":"https://store.steampowered.com/app/1145360/"}]
        }))
        .unwrap();
        assert!(Query::from_event(&complete).is_none());

        let mut missing_btn = complete.clone();
        missing_btn.buttons.clear();
        assert_eq!(
            Query::from_event(&missing_btn),
            Some(Query::Game("Hades".into(), Some(1145360)))
        );

        let mut missing_art = complete.clone();
        missing_art.artwork_url = None;
        assert_eq!(
            Query::from_event(&missing_art),
            Some(Query::Game("Hades".into(), Some(1145360)))
        );

        let info = Info {
            image: Some("https://cdn2.steamgriddb.com/grid/123.png".into()),
            title: Some("Hades: Canonical".into()),
            link: Some("https://store.steampowered.com/app/1145360/".into()),
            service: Some("Steam".into()),
            ..Default::default()
        };
        info.apply(&mut missing_btn);
        assert_eq!(missing_btn.title.as_deref(), Some("Hades"));
        assert_eq!(missing_btn.artwork_url, complete.artwork_url);
        assert_eq!(missing_btn.buttons.len(), 1);
        assert_eq!(missing_btn.buttons[0].label, "View on Steam");
        assert_eq!(missing_btn.url, info.link);
        assert_eq!(missing_btn.large_url, info.link);
        aio_core::Event::Update(Box::new(missing_btn))
            .validate()
            .unwrap();

        info.apply(&mut missing_art);
        assert_eq!(missing_art.artwork_url, info.image);
        assert_eq!(missing_art.title.as_deref(), Some("Hades"));
        aio_core::Event::Update(Box::new(missing_art))
            .validate()
            .unwrap();
    }

    #[test]
    fn youtube_smtc_routing_and_apply() {
        let mut e: ActivityEvent = serde_json::from_value(json!({
            "source_id":"os:smtc:1","category":"browser","provider":"smtc","browser":"firefox",
            "title":"Frieren: Beyond Journey's End | OFFICIAL TRAILER","subtitle":"Crunchyroll",
            "activity_type":"listening"
        }))
        .unwrap();
        assert_eq!(
            Query::from_event(&e),
            Some(Query::YouTube(
                "Frieren: Beyond Journey's End | OFFICIAL TRAILER".into(),
                "Crunchyroll".into()
            ))
        );
        let mut with_album = e.clone();
        with_album.album = Some("Album".into());
        assert!(Query::from_event(&with_album).is_none());

        let mut no_channel = e.clone();
        no_channel.subtitle = None;
        assert!(Query::from_event(&no_channel).is_none());

        let info = Info {
            image: Some("https://i.ytimg.com/vi/Iwr1aLEDpe4/hqdefault.jpg".into()),
            title: Some("Canonical".into()),
            link: Some("https://www.youtube.com/watch?v=Iwr1aLEDpe4".into()),
            service: Some("YouTube".into()),
            ..Default::default()
        };
        info.apply(&mut e);
        assert_eq!(e.activity_type, Some(aio_core::ActivityType::Watching));
        assert_eq!(
            e.title.as_deref(),
            Some("Frieren: Beyond Journey's End | OFFICIAL TRAILER")
        );
        assert_eq!(e.artwork_url, info.image);
        assert_eq!(e.url, info.link);
        assert_eq!(e.large_url, info.link);
        assert_eq!(e.buttons.len(), 1);
        assert_eq!(e.buttons[0].label, "Watch on YouTube");
        aio_core::Event::Update(Box::new(e)).validate().unwrap();
    }

    #[tokio::test]
    async fn selected_card_uses_cached_poster_and_link_only_when_enabled() {
        use aio_core::{Engine, Event, PresenceConfig};
        let mut engine = Engine::default();
        let metadata = Metadata::start(":memory:".into());
        let info = Info {
            image: Some("https://example.org/art.jpg".into()),
            link: Some("https://anilist.co/anime/1".into()),
            service: Some("AniList".into()),
            episodes: Some(12),
            ..Default::default()
        };
        metadata
            .state
            .lock()
            .unwrap()
            .ready
            .insert(Query::Anime("Demo".into(), None), (info, now() + 60));
        let mut cfg = PresenceConfig::parse("[sources]\nmetadata=true").unwrap();
        let event:Event=serde_json::from_value(json!({"source_id":"test","provider":"mpv","category":"anime","title":"Demo Episode 7","position_secs":14,"duration_secs":90})).unwrap();
        let t = std::time::Instant::now();
        engine.ingest(&cfg, event, t, 1000).unwrap();
        let mut card = |cfg: &PresenceConfig| {
            engine
                .snapshot_with(cfg, t, |e| metadata.enrich(e))
                .0
                .remove(0)
                .activity
        };
        let activity = card(&cfg);
        assert_eq!(activity["state"], "Episode 7 of 12");
        assert_eq!(
            activity["assets"]["large_image"],
            "https://example.org/art.jpg"
        );
        assert_eq!(activity["buttons"][0]["url"], "https://anilist.co/anime/1");
        assert_eq!(activity["timestamps"]["end"], 1076);
        cfg.privacy.ignored_domains.push("anilist.co".into());
        assert!(card(&cfg).get("buttons").is_none());
        cfg.privacy.ignored_domains.clear();
        cfg.sources.metadata = false;
        assert!(card(&cfg).get("assets").is_none());
    }
    #[test]
    fn cache_expires() {
        let db = Disk::open(":memory:".into()).unwrap();
        db.write("a", &Info::default(), now() + 90).unwrap();
        assert!(db.read("a").is_some());
        db.write("a", &Info::default(), now()).unwrap();
        assert!(db.read("a").is_none());
    }
}
