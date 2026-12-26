use crate::frame::Connection;
use aio_core::Card;
use anyhow::{Result, bail};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{Instant, sleep, sleep_until, timeout},
};

const UPDATE_INTERVAL: Duration = Duration::from_secs(15);
const ACK_TIMEOUT: Duration = Duration::from_secs(8);

struct Worker {
    tx: watch::Sender<Card>,
    task: JoinHandle<()>,
}

#[derive(Default)]
pub struct Pool {
    log: Option<tokio::sync::broadcast::Sender<String>>,
    connections: Option<watch::Sender<BTreeSet<String>>>,
    workers: HashMap<String, Worker>,
    retiring: HashMap<String, JoinHandle<()>>,
}

impl Pool {
    pub fn monitored(
        log: tokio::sync::broadcast::Sender<String>,
        connections: watch::Sender<BTreeSet<String>>,
    ) -> Self {
        Self {
            log: Some(log),
            connections: Some(connections),
            ..Self::default()
        }
    }
    pub fn reconcile(&mut self, cards: &[Card]) {
        self.retiring.retain(|_, task| !task.is_finished());
        for (id, worker) in self.workers.extract_if(|id, worker| {
            worker.task.is_finished() || !cards.iter().any(|c| c.client_id.as_ref() == Some(id))
        }) {
            // Drop the last sender to notify the worker to clear the old slot.
            self.retiring.insert(id, worker.task);
        }
        for card in cards {
            let Some(id) = &card.client_id else {
                continue;
            };
            if let Some(worker) = self.workers.get(id) {
                worker.tx.send_if_modified(|current| {
                    if current == card {
                        return false;
                    }
                    *current = card.clone();
                    true
                });
            } else {
                let (tx, rx) = watch::channel(card.clone());
                let old = self.retiring.remove(id);
                let key = id.clone();
                let log = self.log.clone();
                let connections = self.connections.clone();
                let task = tokio::spawn(async move {
                    if let Some(old) = old {
                        let _ = old.await;
                    }
                    run(&key, rx, log, connections).await;
                });
                self.workers.insert(id.clone(), Worker { tx, task });
            }
        }
    }

    pub async fn shutdown(mut self) {
        self.reconcile(&[]);
        for task in self.retiring.into_values() {
            let _ = task.await;
        }
    }
}

async fn closed(rx: &mut watch::Receiver<Card>) {
    while rx.changed().await.is_ok() {}
}

async fn run(
    id: &str,
    mut rx: watch::Receiver<Card>,
    log: Option<tokio::sync::broadcast::Sender<String>>,
    connections: Option<watch::Sender<BTreeSet<String>>>,
) {
    let mut delay = Duration::from_secs(1);
    loop {
        let result = tokio::select! {
            _ = closed(&mut rx) => return,
            result = Connection::connect(id) => result,
        };
        let error = match result {
            Ok(mut conn) => {
                if let Some(tx) = &connections {
                    tx.send_modify(|ids| {
                        ids.insert(id.to_owned());
                    });
                }
                if let Some(log) = &log {
                    let _ = log.send("Discord connected".into());
                }
                let start = Instant::now();
                let result = session(&mut conn, &mut rx).await;
                if let Some(tx) = &connections {
                    tx.send_modify(|ids| {
                        ids.remove(id);
                    });
                }
                match result {
                    Ok(()) => {
                        let _ =
                            timeout(Duration::from_secs(1), conn.publish(&Value::Null, 0)).await;
                        return;
                    }
                    Err(err) => {
                        if start.elapsed() >= Duration::from_secs(60) {
                            delay = Duration::from_secs(1);
                        }
                        err
                    }
                }
            }
            Err(err) => err,
        };
        tracing::warn!(%id, %error, retry_secs = delay.as_secs(), "Discord IPC unavailable");
        if let Some(log) = &log {
            let _ = log.send(format!("Discord offline · retry in {}s", delay.as_secs()));
        }
        tokio::select! {
            _ = closed(&mut rx) => return,
            _ = sleep(delay) => {}
        }
        delay = (delay * 2).min(Duration::from_secs(60));
    }
}

async fn session(conn: &mut Connection, rx: &mut watch::Receiver<Card>) -> Result<()> {
    let mut sent: Option<Card> = None;
    let mut nonce = 0u64;
    let mut awaiting = false;
    let mut next_send = Instant::now();
    let mut ack_by = next_send;
    loop {
        if rx.has_changed().is_err() {
            return Ok(());
        }
        let desired = rx.borrow_and_update().clone();
        let changed = sent.as_ref() != Some(&desired);
        let switch = sent.as_ref().is_some_and(|old| {
            old.source_id != desired.source_id
                || old.category != desired.category
                || old.activity.get("timestamps").is_some()
                    != desired.activity.get("timestamps").is_some()
        });
        if !awaiting && changed && (switch || Instant::now() >= next_send) {
            nonce += 1;
            conn.publish(&desired.activity, nonce).await?;
            next_send = Instant::now() + UPDATE_INTERVAL;
            ack_by = Instant::now() + ACK_TIMEOUT;
            awaiting = true;
            sent = Some(desired);
            continue;
        }
        tokio::select! {
            result = rx.changed() => if result.is_err() { return Ok(()); },
            _ = sleep_until(next_send), if changed && !awaiting => {},
            _ = sleep_until(ack_by), if awaiting => bail!("Discord acknowledgement timeout"),
            frame = conn.read() => {
                if let Some(msg) = conn.handle(frame?).await?
                    && msg["nonce"].as_str().and_then(|s| s.parse::<u64>().ok()) == Some(nonce) {
                    awaiting = false;
                }
            }
        }
    }
}
