use aio_core::{ActivityState, Card, Category, Engine, Event, PresenceConfig};
use discord_ipc::Pool;
use std::collections::{BTreeMap, BTreeSet};
use std::{
    future::pending,
    time::{Instant, SystemTime},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

struct Request {
    event: Event,
    reply: oneshot::Sender<bool>,
}

#[derive(Clone)]
pub struct Hub {
    pub states: watch::Receiver<BTreeMap<Category, ActivityState>>,
    pub connections: watch::Receiver<BTreeSet<String>>,
    pub browser_clients: watch::Receiver<usize>,
    browser_clients_tx: watch::Sender<usize>,
    pub config: watch::Receiver<PresenceConfig>,
    pub path: std::sync::Arc<tokio::sync::Mutex<std::path::PathBuf>>,
    pub log: tokio::sync::broadcast::Sender<String>,
    requests: mpsc::Sender<Request>,
    pub cards: watch::Receiver<Vec<Card>>,
}

pub struct BrowserGuard(Hub);
impl Drop for BrowserGuard {
    fn drop(&mut self) {
        self.0.browser_clients_tx.send_modify(|n| {
            *n = n.saturating_sub(1);
        });
        let _ = self.0.log.send("Browser extension disconnected".into());
    }
}

pub enum Rejection {
    Invalid,
    Busy,
}

impl Hub {
    pub fn start(
        path: std::path::PathBuf,
        config: watch::Receiver<PresenceConfig>,
        shutdown: watch::Receiver<bool>,
    ) -> (Self, JoinHandle<()>) {
        let (requests, rx) = mpsc::channel(128);
        let (tx, cards) = watch::channel(Vec::new());
        let (log, _) = tokio::sync::broadcast::channel(128);
        let (states_tx, states) = watch::channel(BTreeMap::new());
        let (connection_tx, connections) = watch::channel(BTreeSet::new());
        let (browser_clients_tx, browser_clients) = watch::channel(0usize);
        let pool = Pool::monitored(log.clone(), connection_tx);
        (
            Self {
                states,
                connections,
                browser_clients,
                browser_clients_tx,
                requests,
                cards,
                config: config.clone(),
                path: std::sync::Arc::new(tokio::sync::Mutex::new(path)),
                log: log.clone(),
            },
            tokio::spawn(run(config, rx, tx, shutdown, log, states_tx, pool)),
        )
    }

    pub fn track_browser(&self) -> BrowserGuard {
        self.browser_clients_tx.send_modify(|n| *n += 1);
        let _ = self.log.send("Browser extension connected".into());
        BrowserGuard(self.clone())
    }

    pub async fn push(&self, event: Event) -> Result<(), Rejection> {
        let (reply, result) = oneshot::channel();
        self.requests
            .try_send(Request { event, reply })
            .map_err(|_| Rejection::Busy)?;
        match result.await {
            Ok(true) => Ok(()),
            Ok(false) => Err(Rejection::Invalid),
            Err(_) => Err(Rejection::Busy),
        }
    }
}

async fn expire(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => pending().await,
    }
}

async fn run(
    mut config: watch::Receiver<PresenceConfig>,
    mut requests: mpsc::Receiver<Request>,
    tx: watch::Sender<Vec<Card>>,
    mut shutdown: watch::Receiver<bool>,
    log: tokio::sync::broadcast::Sender<String>,
    states: watch::Sender<BTreeMap<Category, ActivityState>>,
    mut pool: Pool,
) {
    let mut native = aio_providers::start(config.clone());
    let cache = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aio-rpc/metadata.sqlite");
    let mut metadata = aio_metadata::Metadata::start(cache.clone());
    let mut engine = Engine::default();
    let mut cfg = config.borrow_and_update().clone();
    let mut next = None;
    loop {
        let mut response = None;
        tokio::select! {
            _ = shutdown.changed() => break,
            result = config.changed() => {
                if result.is_err() { break; }
                let next_cfg = config.borrow_and_update().clone();
                if next_cfg.privacy!=cfg.privacy || next_cfg.sources.metadata!=cfg.sources.metadata || next_cfg.paused || next_cfg.allowed_providers!=cfg.allowed_providers || next_cfg.ignored_providers!=cfg.ignored_providers {
                    metadata=aio_metadata::Metadata::start(cache.clone());
                }
                if next_cfg.privacy!=cfg.privacy { pool.reconcile(&[]); }
                cfg=next_cfg;
                let _=log.send("Settings reloaded".into());
            }
            _ = expire(next) => {}
            _ = metadata.changed.notified()=>{}
            Some(event) = native.recv()=>{
                let unix=SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
                if engine.ingest(&cfg,event,Instant::now(),unix).is_err(){tracing::debug!("discarded invalid native event");}
            }
            request = requests.recv() => {
                let Some(request) = request else { break; };
                let unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
                let accepted = engine.ingest(&cfg, request.event, Instant::now(), unix).is_ok();
                response = Some((request.reply, accepted));
                let _=log.send(if accepted{"Event received"}else{"Event rejected"}.into());
            }
        }
        let (cards, deadline) =
            engine.snapshot_with(&cfg, Instant::now(), |event| metadata.enrich(event));
        next = deadline;
        if states.send_if_modified(|prev| {
            if prev == engine.states() {
                return false;
            }
            prev.clone_from(engine.states());
            true
        }) {
            let _ = log.send("Activity changed".into());
        }
        pool.reconcile(&cards);
        tx.send_if_modified(|previous| {
            if *previous == cards {
                return false;
            }
            *previous = cards;
            let _ = log.send(format!("Selection changed · {} cards", previous.len()));
            true
        });
        if let Some((reply, accepted)) = response {
            let _ = reply.send(accepted);
        }
    }
    pool.shutdown().await;
}
