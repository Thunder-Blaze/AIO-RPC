#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::start;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::start;
#[cfg(not(any(windows, target_os = "linux")))]
pub fn start(_quit: tokio::sync::watch::Sender<bool>) {}

fn dashboard() {
    if open::that_detached("http://127.0.0.1:47621/").is_err() {
        tracing::warn!("could not open dashboard");
    }
}
