use crate::hub::{Hub, Rejection};
use aio_core::{Category, Event, PresenceConfig};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Request, State,
        rejection::JsonRejection,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::time::{Duration, timeout};

const LIMIT: usize = 32 * 1024;
const HOST: &str = "127.0.0.1:47621";
const ORIGIN: &str = "http://127.0.0.1:47621";

pub fn router(hub: Hub) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { axum::response::Html(include_str!("../../../ui/dist/index.html")) }),
        )
        .route(
            "/dashboard.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/javascript")],
                    include_str!("../../../ui/dist/dashboard.js"),
                )
            }),
        )
        .route(
            "/dashboard.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../../../ui/dist/dashboard.css"),
                )
            }),
        )
        .route("/v1/config", get(read_config).patch(update_config))
        .route("/v1/status", get(status))
        .route("/v1/log", get(logs))
        .route("/v1/presence/push", post(push))
        .route("/v1/events/editor", post(editor))
        .route("/v1/events/agent", post(agent))
        .route("/v1/presence", get(preview))
        .route("/v1/schema", get(schema))
        .route("/v1/stream", get(stream))
        .route("/ws/browser", get(browser))
        .layer(DefaultBodyLimit::max(LIMIT))
        .layer(middleware::from_fn(local_only))
        .with_state(hub)
}

async fn local_only(request: Request, next: Next) -> Response {
    let headers = request.headers();
    if !headers.get(header::HOST).is_some_and(|host| host == HOST) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let extension = request.uri().path() == "/ws/browser"
            && origin.to_str().is_ok_and(|value| {
                (value.starts_with("chrome-extension://") || value.starts_with("moz-extension://"))
                    && std::env::var("AIO_RPC_EXTENSION_ORIGIN")
                        .map_or(true, |allowed| allowed == value)
            });
        if origin != ORIGIN && !extension {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static("default-src 'self'; connect-src 'self' ws://127.0.0.1:47621; img-src 'self' https: data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'"));
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn schema() -> Json<Value> {
    Json(schemas())
}

async fn read_config(State(hub): State<Hub>) -> Json<PresenceConfig> {
    Json(hub.config.borrow().clone())
}
async fn status(State(hub): State<Hub>) -> Json<Value> {
    Json(json!({
        "categories": &*hub.states.borrow(),
        "connected_ids": &*hub.connections.borrow(),
        "browser_connected": *hub.browser_clients.borrow() > 0,
    }))
}
async fn update_config(
    State(hub): State<Hub>,
    Json(change): Json<crate::settings::Change>,
) -> Result<Json<PresenceConfig>, StatusCode> {
    let path = hub.path.lock().await;
    crate::settings::save(&path, change)
        .await
        .map(Json)
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)
}
async fn logs(ws: WebSocketUpgrade, State(hub): State<Hub>) -> Response {
    let mut messages = hub.log.subscribe();
    ws.max_message_size(LIMIT).on_upgrade(move|mut socket|async move{
        loop{
            tokio::select!{
                msg=messages.recv()=>match msg{
                    Ok(line)=>if !send(&mut socket,line).await{return;},
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>continue,
                    Err(_)=>return,
                },
                input=socket.recv()=>if !matches!(input,Some(Ok(Message::Ping(_) | Message::Pong(_)))){return;}
            }
        }
    })
}
pub fn schemas() -> Value {
    json!({"event":schemars::schema_for!(Event), "config":schemars::schema_for!(PresenceConfig)})
}

async fn preview(State(hub): State<Hub>) -> Json<Vec<aio_core::Card>> {
    Json(hub.cards.borrow().clone())
}

type Payload = Result<Json<Event>, JsonRejection>;

async fn push(State(hub): State<Hub>, input: Payload) -> StatusCode {
    submit(hub, input, None).await
}
async fn editor(State(hub): State<Hub>, input: Payload) -> StatusCode {
    submit(hub, input, Some(Category::Editor)).await
}
async fn agent(State(hub): State<Hub>, input: Payload) -> StatusCode {
    submit(hub, input, Some(Category::AiAgent)).await
}

async fn submit(hub: Hub, input: Payload, category: Option<Category>) -> StatusCode {
    let event = match input {
        Ok(Json(event)) => event,
        Err(err) => return err.status(),
    };
    if let Event::Update(e) = &event
        && category.is_some_and(|cat| cat != e.category)
    {
        return StatusCode::UNPROCESSABLE_ENTITY;
    }
    match hub.push(event).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(Rejection::Invalid) => StatusCode::UNPROCESSABLE_ENTITY,
        Err(Rejection::Busy) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn stream(ws: WebSocketUpgrade, State(hub): State<Hub>) -> Response {
    ws.max_message_size(LIMIT)
        .max_frame_size(LIMIT)
        .on_upgrade(move |socket| stream_loop(socket, hub))
}

async fn browser(ws: WebSocketUpgrade, State(hub): State<Hub>) -> Response {
    ws.max_message_size(LIMIT)
        .max_frame_size(LIMIT)
        .on_upgrade(move |socket| browser_loop(socket, hub))
}

async fn send(socket: &mut WebSocket, text: String) -> bool {
    matches!(
        timeout(
            Duration::from_secs(5),
            socket.send(Message::Text(text.into()))
        )
        .await,
        Ok(Ok(()))
    )
}

async fn stream_loop(mut socket: WebSocket, hub: Hub) {
    let mut cards = hub.cards;
    loop {
        let Ok(snapshot) = serde_json::to_string(&*cards.borrow_and_update()) else {
            return;
        };
        if !send(&mut socket, snapshot).await {
            return;
        }
        loop {
            tokio::select! {
                result = cards.changed() => {
                    if result.is_err() { return; }
                    break;
                },
                msg = socket.recv() => match msg {
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => return,
                }
            }
        }
    }
}

async fn browser_loop(mut socket: WebSocket, hub: Hub) {
    let _guard = hub.track_browser();
    while let Ok(Some(Ok(message))) = timeout(Duration::from_secs(120), socket.recv()).await {
        let reply = match message {
            Message::Text(text) => match serde_json::from_str::<Event>(&text) {
                Ok(event) => match hub.push(event).await {
                    Ok(()) => json!({"accepted":true}),
                    Err(Rejection::Busy) => json!({"error":"busy"}),
                    Err(Rejection::Invalid) => {
                        let _ = hub.log.send("Browser event rejected".into());
                        json!({"error":"invalid event"})
                    }
                },
                Err(_) => {
                    let _ = hub.log.send("Browser event rejected".into());
                    json!({"error":"invalid event"})
                }
            },
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        };
        if !send(&mut socket, reply.to_string()).await {
            break;
        }
    }
}
