use crate::{http, hub::Hub};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use tokio::sync::watch;
use tower::ServiceExt;
async fn request(app: &Router, path: &str, method: &str, input: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Host", "127.0.0.1:47621")
        .header("Content-Type", "application/json")
        .body(Body::from(input.to_string()))
        .unwrap();
    let out = app.clone().oneshot(req).await.unwrap();
    let code = out.status();
    let bytes = to_bytes(out.into_body(), 65536).await.unwrap();
    (code, serde_json::from_slice(&bytes).unwrap_or_default())
}
#[tokio::test]
async fn local_ingestion_preview_and_reload() {
    let path = std::env::temp_dir().join(format!("aio-rpc-test-{}.toml", std::process::id()));
    let settings = "[sources]\nmedia=false\nmpv=false\ndesktop=false\ngames=false\n";
    std::fs::write(&path, settings).unwrap();
    let (_watch, mut config) = aio_core::watch_config(path.clone()).unwrap();
    let (quit, done) = watch::channel(false);
    let (hub, worker) = Hub::start(path.clone(), config.clone(), done);
    let app = http::router(hub.clone());
    let editor = json!({"source_id":"editor1","provider":"nvim","category":"editor","project":"demo","filename":"private.txt"});
    assert_eq!(
        request(&app, "/v1/events/agent", "POST", editor.clone())
            .await
            .0,
        422
    );
    assert_eq!(
        request(&app, "/v1/events/editor", "POST", editor).await.0,
        204
    );
    let (status, preview) = request(&app, "/v1/presence", "GET", Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(preview[0]["activity"]["details"], "Working on demo");
    assert!(!preview.to_string().contains("private"));
    let video = json!({"source_id":"tab","category":"video","provider":"youtube","title":"Clip"});
    assert_eq!(
        request(&app, "/v1/presence/push", "POST", video).await.0,
        204
    );
    assert_eq!(hub.cards.borrow()[0].category, aio_core::Category::Video);
    let (_, diagnostics) = request(&app, "/v1/status", "GET", Value::Null).await;
    assert_eq!(
        diagnostics["categories"],
        json!({"video":"active","editor":"active"})
    );
    assert!(!diagnostics.to_string().contains("Clip"));
    let change = json!({"path":["priority"],"value":["editor","video"]});
    assert_eq!(request(&app, "/v1/config", "PATCH", change).await.0, 200);
    tokio::time::timeout(std::time::Duration::from_secs(5), config.changed())
        .await
        .unwrap()
        .unwrap();
    let mut selected = hub.cards.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        selected.wait_for(|c| {
            c.first()
                .is_some_and(|card| card.category == aio_core::Category::Editor)
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        request(
            &app,
            "/v1/config",
            "PATCH",
            json!({"path":["paused"],"value":true})
        )
        .await
        .0,
        200
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), config.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(config.borrow().paused);
    let mut cards = hub.cards.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        cards.wait_for(|c| c.is_empty()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        request(
            &app,
            "/v1/config",
            "PATCH",
            json!({"path":["mode"],"value":"bad"})
        )
        .await
        .0,
        422
    );
    quit.send_replace(true);
    worker.await.unwrap();
    std::fs::remove_file(path).unwrap();
}
