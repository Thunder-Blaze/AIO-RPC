use std::{env, path::PathBuf};

pub type Stream = tokio::net::UnixStream;

pub fn endpoints() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for path in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .chain([PathBuf::from("/tmp")])
    {
        if path.is_absolute() && !roots.contains(&path) {
            roots.push(path);
        }
    }
    let mut sockets = Vec::new();
    for dir in roots {
        for sub in [
            "",
            "app/com.discordapp.Discord",
            "app/com.discordapp.DiscordCanary",
            "app/dev.vencord.Vesktop",
            "snap.discord",
            "snap.vesktop",
            "vesktop",
            "arrpc",
        ] {
            for n in 0..10 {
                sockets.push(dir.join(sub).join(format!("discord-ipc-{n}")));
            }
        }
    }
    sockets
}

pub async fn open(path: PathBuf) -> std::io::Result<Stream> {
    Stream::connect(path).await
}
