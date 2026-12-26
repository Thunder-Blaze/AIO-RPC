use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

pub type Stream = NamedPipeClient;

pub fn endpoints() -> impl Iterator<Item = String> {
    (0..10).map(|index| format!(r"\\.\pipe\discord-ipc-{index}"))
}

pub async fn open(path: String) -> std::io::Result<Stream> {
    ClientOptions::new().open(path)
}
