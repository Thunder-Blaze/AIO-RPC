use aio_core::{Engine, Event, PresenceConfig};
use serde_json::json;
use std::time::Instant;

#[test]
fn active_sources_obey_priority_while_background_agents_only_fill_empty_slots() {
    use aio_core::{ActivityState, Category};
    let mut cfg = PresenceConfig::parse("priority=['browser','ai_agent','music']").unwrap();
    let now = Instant::now();
    let mut engine = Engine::default();
    let music = json!({"source_id":"tab","provider":"youtube","category":"music","title":"Track"});
    let idle = json!({"source_id":"os:ai_agent:42","provider":"agent","category":"ai_agent","phase":"idle"});
    let working =
        json!({"source_id":"tool","provider":"claude","category":"ai_agent","phase":"editing"});
    for event in [music, idle] {
        engine
            .ingest(&cfg, serde_json::from_value(event).unwrap(), now, 1000)
            .unwrap();
    }
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::Music);
    assert_eq!(
        engine.states()[&Category::AiAgent],
        ActivityState::Background
    );
    engine
        .ingest(&cfg, serde_json::from_value(working).unwrap(), now, 1000)
        .unwrap();
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::AiAgent);
    cfg.priority.swap(1, 2);
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::Music);
    for id in ["tool", "tab"] {
        engine
            .ingest(
                &cfg,
                serde_json::from_value(json!({"source_id":id,"stop":true})).unwrap(),
                now,
                1001,
            )
            .unwrap();
    }
    assert_eq!(engine.snapshot(&cfg, now).0[0].category, Category::AiAgent);
}
#[test]
fn browser_wins_across_categories_and_expires() {
    let mut e = Engine::default();
    let cfg=PresenceConfig::parse("mode='multi'\n[domains]\n'youtube.com'='music'\n[providers.youtube]\ntitle_cleaner='^Strip '").unwrap();
    let now = Instant::now();
    for event in [
        json!({"source_id":"os:player","provider":"mpris","category":"video","title":"Lossy","browser":"firefox"}),
        json!({"source_id":"tab","provider":"youtube","browser":"firefox","site":"www.youtube.com","category":"video","title":"Strip Song","ttl_secs":2}),
    ] {
        e.ingest(
            &cfg,
            serde_json::from_value::<Event>(event).unwrap(),
            now,
            1234,
        )
        .unwrap();
    }
    let (cards, _) = e.snapshot(&cfg, now);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].activity["details"], "Song");
    assert_eq!(cards[0].activity["type"], 2);
    assert_eq!(
        e.snapshot(&cfg, now + std::time::Duration::from_secs(3)).0[0].activity["details"],
        "Lossy"
    );
}
