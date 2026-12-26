mod config;
mod engine;
mod model;
mod privacy;
mod render;

pub use config::*;
pub use engine::*;
pub use model::*;
pub use privacy::Privacy;
pub use render::*;

#[async_trait::async_trait]
pub trait ActivityProvider: Send + Sync {
    async fn run(&self, events: tokio::sync::mpsc::Sender<Event>) -> anyhow::Result<()>;
}
