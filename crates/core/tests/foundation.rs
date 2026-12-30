use aio_core::{ActivityEvent, Category, Engine, Event, PresenceConfig, Timestamps, timestamps};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn event(id: &str, category: &str, extra: Value) -> Event {
    let mut base = json!({"source_id":id, "provider":id, "category":category, "title":"Example"});
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

#[test]
fn card_names_are_separate_from_titles_and_respect_overrides() {
    let cfg = PresenceConfig::parse("[providers.custom]\nname = 'My Games'").unwrap();
    let now = Instant::now();
    for (provider, category, extra, kind, name) in [
        ("game", "game", json!({}), 0, "Games"),
        ("custom", "game", json!({}), 0, "My Games"),
        ("youtube", "video", json!({}), 3, "YouTube"),
        ("youtube", "music", json!({}), 2, "Songs"),
        ("spotify", "music", json!({}), 2, "Songs"),
        ("mpv", "anime", json!({}), 3, "Anime"),
        (
            "web",
            "video",
            json!({"site":"private.example"}),
            3,
            "Video",
        ),
        (
            "mpris",
            "browser",
            json!({"activity_type":"listening"}),
            2,
            "Songs",
        ),
        (
            "smtc",
            "browser",
            json!({"activity_type":"watching"}),
            3,
            "Video",
        ),
        (
            "smtc",
            "browser",
            json!({"activity_type":"watching",
            "url":"https://www.youtube.com/watch?v=6shUJ7vk104"}),
            3,
            "YouTube",
        ),
    ] {
        let mut engine = Engine::default();
        engine
            .ingest(&cfg, event(provider, category, extra), now, 1000)
            .unwrap();
        let card = engine.snapshot(&cfg, now).0.remove(0);
        assert_eq!(card.activity["name"], name, "{provider} / {category}");
        assert_eq!(card.activity["type"], kind);
        assert_eq!(card.activity["details"], "Example");
    }
}

#[test]
fn priority_pause_stop_and_ttl_fallback() {
    let cfg = PresenceConfig::default();
    let now = Instant::now();
    let mut engine = Engine::default();
    for (id, cat) in [("player", "music"), ("screen", "video"), ("game", "game")] {
        engine
            .ingest(&cfg, event(id, cat, json!({})), now, 1000)
            .unwrap();
    }
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::Game);
    engine
        .ingest(
            &cfg,
            event("game", "game", json!({"is_playing":false})),
            now,
            1000,
        )
        .unwrap();
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::Video);
    let stop = serde_json::from_value(json!({"source_id":"screen","stop":true})).unwrap();
    engine.ingest(&cfg, stop, now, 1000).unwrap();
    let (cards, next) = engine.snapshot(&cfg, now);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].category, Category::Music);
    assert_eq!(next, Some(now + Duration::from_secs(45)));
    assert_eq!(engine.snapshot(&cfg, next.unwrap()), (vec![], None));
}

#[test]
fn concurrent_slots_are_unique_and_respect_overrides() {
    let cfg = PresenceConfig::parse(
        r#"
        mode = "multi"
        priority = ["music", "video"]
        client_id = "111"
        [client_ids]
        game = "222"
        [providers.cli]
        client_id = "333"
        activity_type = "competing"
        status_display_type = 1
    "#,
    )
    .unwrap();
    let mut engine = Engine::default();
    let now = Instant::now();
    for (id, cat) in [
        ("player", "music"),
        ("screen", "video"),
        ("game", "game"),
        ("cli", "ai_agent"),
    ] {
        engine
            .ingest(&cfg, event(id, cat, json!({})), now, 1000)
            .unwrap();
    }
    let cards = engine.snapshot(&cfg, now).0;
    assert_eq!(
        cards
            .iter()
            .map(|c| c.client_id.as_deref().unwrap())
            .collect::<Vec<_>>(),
        ["111", "222", "333"]
    );
    assert_eq!(cards[0].activity["type"], 2);
    assert_eq!(cards[2].activity["type"], 5);
    assert_eq!(cards[2].activity["status_display_type"], 1);
}

#[test]
fn speed_seek_live_and_pause() {
    let mut e: ActivityEvent = serde_json::from_value(json!({
        "source_id":"tab", "provider":"youtube", "category":"video", "title":"Example",
        "position_secs":60, "duration_secs":240, "playback_rate":1.5
    }))
    .unwrap();
    assert_eq!(
        timestamps(&e, 1000, 800),
        Some(Timestamps {
            start: 960,
            end: Some(1120)
        })
    );
    e.position_secs = Some(180.0);
    assert_eq!(
        timestamps(&e, 1000, 800),
        Some(Timestamps {
            start: 880,
            end: Some(1040)
        })
    );
    e.is_live = true;
    assert_eq!(
        timestamps(&e, 1000, 800),
        Some(Timestamps {
            start: 800,
            end: None
        })
    );
    e.is_playing = false;
    assert_eq!(timestamps(&e, 1000, 800), None);
}

#[test]
fn repeated_pause_does_not_extend_timeout() {
    let cfg = PresenceConfig::parse("[providers.player]\npause_timeout_secs = 10").unwrap();
    let now = Instant::now();
    let mut engine = Engine::default();
    for delta in [0, 8] {
        engine
            .ingest(
                &cfg,
                event("player", "music", json!({"is_playing":false})),
                now + Duration::from_secs(delta),
                1000 + delta,
            )
            .unwrap();
    }
    let (cards, next) = engine.snapshot(&cfg, now + Duration::from_secs(9));
    assert_eq!(cards[0].activity["state"], "Paused");
    assert!(cards[0].activity.get("timestamps").is_none());
    assert_eq!(next, Some(now + Duration::from_secs(10)));
    assert!(engine.snapshot(&cfg, next.unwrap()).0.is_empty());
}

#[test]
fn privacy_filters_structured_and_freeform_fields_and_preserves_editor_session() {
    let cfg = PresenceConfig::default();
    let mut engine = Engine::default();
    let now = Instant::now();
    for (i, file) in ["private.txt", "private.rs"].into_iter().enumerate() {
        engine
            .ingest(
                &cfg,
                event(
                    "zed",
                    "editor",
                    json!({"project":"demo", "filename":file,
            "title":"private", "subtitle":"private", "url":"https://example.org/private"}),
                ),
                now,
                1000 + i as u64,
            )
            .unwrap();
        let card = engine.snapshot(&cfg, now).0.remove(0);
        assert!(!card.activity.to_string().contains("private"));
        assert_eq!(card.activity["timestamps"]["start"], 1000);
    }
    engine
        .ingest(
            &cfg,
            event(
                "claude",
                "ai_agent",
                json!({"title":"private", "phase":"thinking",
        "buttons":[{"label":"private","url":"https://example.org"}]}),
            ),
            now,
            1002,
        )
        .unwrap();
    let card = engine.snapshot(&cfg, now).0.remove(0);
    assert_eq!(card.activity["state"], "Thinking");
    assert!(!card.activity.to_string().contains("private"));
}

#[test]
fn reload_removes_denied_entries_including_subdomains_and_private_projects() {
    let cfg = PresenceConfig::default();
    let mut engine = Engine::default();
    let now = Instant::now();
    engine
        .ingest(
            &cfg,
            event(
                "tab",
                "video",
                json!({"url":"https://tv.Example.org/watch"}),
            ),
            now,
            1000,
        )
        .unwrap();
    engine
        .ingest(
            &cfg,
            event("zed", "editor", json!({"private_repo":true})),
            now,
            1000,
        )
        .unwrap();
    let strict = PresenceConfig::parse("[privacy]\nignored_domains = ['example.org']").unwrap();
    assert!(engine.snapshot(&strict, now).0.is_empty());
    assert!(engine.snapshot(&cfg, now).0.is_empty());
}

#[test]
fn reject_bad_settings_and_events() {
    PresenceConfig::parse(include_str!("../../../config.example.toml")).unwrap();
    for invalid in [
        "mode='other'",
        "priority=['music','music']",
        "client_id='bad'",
        "[providers.mpv]\nstatus_display_type=3",
        "pausd=true",
    ] {
        assert!(PresenceConfig::parse(invalid).is_err());
    }
    for extra in [
        json!({"playback_rate":0}),
        json!({"ttl_secs":0}),
        json!({"url":"file:///private"}),
        json!({"filename":"folder/file"}),
    ] {
        assert!(event("a", "music", extra).validate().is_err());
    }
    assert!(
        serde_json::from_value::<Event>(json!({"source_id":"a","provider":"tool",
        "category":"ai_agent","prompt":"text"}))
        .is_err()
    );
}
