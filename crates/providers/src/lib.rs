//! Native activity providers.
mod desktop;
mod media;
mod mpv;
mod os;
use aio_core::{ActivityEvent, ActivityProvider, Event, PresenceConfig, Stop};
use anyhow::Result;
use std::collections::HashSet;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Duration, sleep},
};

pub fn start(mut config: watch::Receiver<PresenceConfig>) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel(128);
    tokio::spawn(async move {
        loop {
            let cfg = config.borrow_and_update().clone();
            let mut tasks = JoinSet::new();
            let (emit, mut incoming) = mpsc::channel(64);
            let mut known = HashSet::new();
            if cfg.sources.desktop || cfg.sources.games {
                let out = emit.clone();
                let scanner = desktop::Desktop::new(cfg.clone());
                tasks.spawn(async move { scanner.run(out).await });
            }
            if cfg.sources.media {
                let out = emit.clone();
                tasks.spawn(async move { media::Media.run(out).await });
            }
            if cfg.sources.mpv && cfg.provider("mpv").enabled {
                let path = cfg
                    .sources
                    .mpv_socket
                    .clone()
                    .unwrap_or_else(|| os::MPV.to_owned());
                let out = emit.clone();
                tasks.spawn(async move { mpv::Mpv(path).run(out).await });
            }
            loop {
                tokio::select! {
                    _=tx.closed()=>return,
                    result=config.changed()=>{
                        if result.is_err(){return;}
                        let next=config.borrow_and_update();
                        if cfg.sources!=next.sources || cfg.games!=next.games
                            || cfg.provider("mpv").enabled!=next.provider("mpv").enabled {break;}
                    }
                    Some(event)=incoming.recv()=>{
                        match &event {
                            Event::Update(e)=>{known.insert(e.source_id.clone());}
                            Event::Stop(s)=>{known.remove(&s.source_id);}
                        }
                        if tx.send(event).await.is_err(){return;}
                    }
                    Some(result)=tasks.join_next()=>if !matches!(result,Ok(Ok(()))){tracing::warn!("provider exited unexpectedly");}
                }
            }
            tasks.abort_all();
            for id in known {
                let _ = tx.send(stop(id)).await;
            }
        }
    });
    rx
}
fn stop(source_id: String) -> Event {
    Event::Stop(Stop {
        source_id,
        stop: true,
    })
}
fn activity(json: serde_json::Value) -> Result<ActivityEvent> {
    Ok(serde_json::from_value(json)?)
}

#[async_trait::async_trait]
trait Poll: Send + Sync {
    async fn sample(&mut self) -> Result<Vec<ActivityEvent>>;
}
async fn poll(mut source: impl Poll, tx: mpsc::Sender<Event>, interval: u64) -> Result<()> {
    let mut previous = HashSet::new();
    loop {
        if let Ok(Ok(rows)) = tokio::time::timeout(Duration::from_secs(8), source.sample()).await {
            let mut ids = HashSet::new();
            for row in rows {
                ids.insert(row.source_id.clone());
                tx.send(Event::Update(Box::new(row))).await?;
            }
            for id in previous.difference(&ids) {
                tx.send(stop(id.clone())).await?;
            }
            previous = ids;
        }
        sleep(Duration::from_secs(interval)).await;
    }
}
