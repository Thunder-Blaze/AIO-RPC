mod http;
mod hub;
mod settings;
mod signal;
#[cfg(test)]
mod tests;
mod tray;

use anyhow::{Context, Result};
use std::path::PathBuf;
use tokio::{net::TcpListener, sync::watch};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--schema")
    {
        println!("{}", http::schemas());
        return Ok(());
    }
    tracing_subscriber::fmt().with_target(false).init();
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "config.toml".into());
    let (_watcher, config) =
        aio_core::watch_config(path.clone()).context("opening configuration")?;
    let listener = TcpListener::bind("127.0.0.1:47621")
        .await
        .context("binding local API")?;
    let (quit, shutdown) = watch::channel(false);
    let (hub, worker) = hub::Hub::start(path, config, shutdown);
    if std::env::var_os("AIO_RPC_HEADLESS").is_none() {
        tray::start(quit.clone());
    }
    tracing::info!("AIO-RPC listening at http://127.0.0.1:47621");
    let server = axum::serve(listener, http::router(hub));
    let mut exit = quit.subscribe();
    let result = tokio::select! {
        result = server.into_future() => result,
        result = signal::shutdown() => result,
        _ = exit.wait_for(|&stop| stop) => Ok(()),
    };
    quit.send_replace(true);
    worker.await?;
    Ok(result?)
}
