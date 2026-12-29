use super::*;
use serde_json::json;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Clone)]
struct CachedGame {
    exe: String,
    title: String,
    steam_id: Option<u32>,
}

#[derive(Clone)]
pub struct Desktop {
    cfg: PresenceConfig,
    known_games: Arc<Mutex<HashMap<u32, CachedGame>>>,
}
impl Desktop {
    pub fn new(cfg: PresenceConfig) -> Self {
        Self {
            cfg,
            known_games: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}
#[async_trait::async_trait]
impl ActivityProvider for Desktop {
    async fn run(&self, tx: mpsc::Sender<Event>) -> Result<()> {
        poll(self.clone(), tx, 5).await
    }
}
#[async_trait::async_trait]
impl Poll for Desktop {
    async fn sample(&mut self) -> Result<Vec<ActivityEvent>> {
        let config = self.cfg.clone();
        let known = self.known_games.clone();
        tokio::task::spawn_blocking(move || scan(&config, &known)).await?
    }
}

fn workspace(path: &Path) -> Option<(String, Option<String>)> {
    for root in path.ancestors() {
        let git = root.join(".git");
        if !git.exists()
            && ![
                "Cargo.toml",
                "go.mod",
                "package.json",
                "pyproject.toml",
                ".project",
            ]
            .iter()
            .any(|f| root.join(f).is_file())
        {
            continue;
        }
        let dir = if git.is_file() {
            root.join(
                std::fs::read_to_string(&git)
                    .ok()?
                    .trim()
                    .strip_prefix("gitdir: ")?,
            )
        } else {
            git
        };
        let branch = std::fs::read_to_string(dir.join("HEAD"))
            .ok()
            .and_then(|s| s.trim().strip_prefix("ref: refs/heads/").map(str::to_owned));
        return Some((root.file_name()?.to_str()?.to_owned(), branch));
    }
    None
}

fn identify(exe: &str) -> Option<(&'static str, &'static str)> {
    let editor = match exe {
        "code" | "code-insiders" | "codium" => "VS Code",
        "zed" | "zed-editor" => "Zed",
        "nvim" | "neovim" => "Neovim",
        "hx" | "helix" => "Helix",
        "cursor" => "Cursor",
        "windsurf" => "Windsurf",
        "idea64" | "idea" | "intellij" => "IntelliJ IDEA",
        "pycharm64" | "pycharm" => "PyCharm",
        "webstorm64" | "webstorm" => "WebStorm",
        "clion64" | "clion" => "CLion",
        "rustrover64" | "rustrover" => "RustRover",
        "rider64" | "rider" => "Rider",
        "goland64" | "goland" => "GoLand",
        _ => {
            return Some((
                "ai_agent",
                match exe {
                    "claude" | "claude-code" => "Claude Code",
                    "claude-desktop" => "Claude Desktop",
                    "chatgpt" => "ChatGPT",
                    "codex" | "codex-x86_64-pc-windows-msvc" => "Codex",
                    "t3" | "t3code" | "t3-code" | "t3 code" | "t3 code (beta)" => "T3 Code",
                    "omp" => "Oh My Pi",
                    "opencode" => "OpenCode",
                    "aider" => "Aider",
                    "cursor-agent" => "Cursor Agent",
                    _ => return None,
                },
            ));
        }
    };
    Some(("editor", editor))
}

fn project_from_title(title: &str) -> Option<String> {
    let parts: Vec<_> = title.split(" - ").map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }
    let name = parts[parts.len() - 2];
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('[') {
        return None;
    }
    Some(name.to_owned())
}

fn steam_install(executable: &Path) -> Option<(u32, String)> {
    let common = executable.ancestors().find(|p| {
        p.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("common"))
            && p.parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
    })?;
    let folder = executable
        .strip_prefix(common)
        .ok()?
        .iter()
        .next()?
        .to_str()?;
    for file in std::fs::read_dir(common.parent()?).ok()?.flatten() {
        let path = file.path();
        if path.extension().and_then(|e| e.to_str()) != Some("acf") {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("appmanifest_"))
            .and_then(|s| s.parse().ok())
        else {
            continue;
        };
        let Ok(data) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(name) = manifest(&data, folder) {
            return Some((id, name));
        }
    }
    None
}

fn manifest(data: &str, folder: &str) -> Option<String> {
    let field = |key: &str| {
        data.lines().find_map(|line| {
            let mut fields = line.split('"');
            if fields.nth(1)?.eq_ignore_ascii_case(key) {
                fields.nth(1)
            } else {
                None
            }
        })
    };
    if !field("installdir")?.eq_ignore_ascii_case(folder) {
        return None;
    }
    field("name").map(str::to_owned)
}

fn game_event(
    pid: Pid,
    exe: &str,
    title: &str,
    steam_id: Option<u32>,
    artwork_url: Option<&str>,
) -> Result<ActivityEvent> {
    let artwork = artwork_url.map(str::to_owned).or_else(|| {
        steam_id.map(|id| {
            format!(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"
            )
        })
    });
    let store_url = steam_id.map(|id| format!("https://store.steampowered.com/app/{id}/"));
    let buttons = store_url
        .as_deref()
        .map(|url| vec![json!({"label": "View on Steam", "url": url})])
        .unwrap_or_default();
    activity(json!({
        "source_id": format!("game:{pid}"),
        "provider": "game",
        "category": "game",
        "title": title,
        "app": exe,
        "steam_id": steam_id,
        "artwork_url": artwork,
        "url": store_url,
        "large_url": store_url,
        "buttons": buttons,
        "ttl_secs": 15
    }))
}

fn is_ignored_game_helper(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "steam"
            | "steamwebhelper"
            | "steam-runtime"
            | "games"
            | "gamesperf"
            | "epicgameslauncher"
            | "galaxyclient"
            | "battle.net"
            | "hoyoplay"
            | "gryphlink"
            | "riotclientservices"
            | "explorer"
            | "cmd"
            | "pwsh"
            | "powershell"
    ) {
        return true;
    }
    [
        "launcher",
        "updater",
        "unins",
        "installer",
        "setup",
        "crash",
        "helper",
        "webhelper",
        "webview",
        "bootstrap",
        "anticheat",
        "battleye",
        "easyanticheat",
        "cefprocess",
        "unitycrashhandler",
    ]
    .iter()
    .any(|bad| lower.contains(bad))
}

fn clean_game_title(raw: &str) -> Option<String> {
    let mut s = raw.trim().replace('_', " ");
    for suffix in ["-Win64-Shipping", "-Win32-Shipping", "-Linux-Shipping", "-Shipping"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.to_owned();
        }
    }
    for region in [" EN", " GL", " JP", " CN", " KR", " TW", " Game"] {
        if s.len() > region.len() + 2
            && s.to_ascii_lowercase().ends_with(&region.to_ascii_lowercase())
        {
            s.truncate(s.len() - region.len());
        }
    }
    let s = s.trim().to_owned();
    (!s.is_empty() && s.chars().count() <= 80 && !s.contains(['/', '\\']) && !s.contains("://"))
        .then_some(s)
}

fn has_game_library_ancestor(executable: &Path) -> bool {
    executable.parent().into_iter().flat_map(Path::ancestors).any(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "games"
                    | "yostargames"
                    | "hoyoplay"
                    | "gryphlink"
                    | "epic games"
                    | "gog galaxy"
                    | "riot games"
                    | "xboxgames"
            )
        })
    })
}

fn is_unreal_binary(executable: &Path) -> bool {
    let components: Vec<String> = executable
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    components
        .windows(2)
        .any(|w| w[0] == "binaries" && matches!(w[1].as_str(), "win64" | "win32" | "linux"))
}

fn detect_game_title(executable: &Path, stem: &str, window_title: Option<&str>) -> Option<String> {
    if is_ignored_game_helper(stem) {
        return None;
    }
    let raw_stem = executable.file_stem().and_then(|s| s.to_str()).unwrap_or(stem);
    let unity = executable.parent().is_some_and(|dir| {
        dir.join(format!("{raw_stem}_Data")).is_dir() || dir.join("UnityPlayer.dll").is_file()
    });
    let unreal = is_unreal_binary(executable);
    let library = has_game_library_ancestor(executable);
    if !unity && !unreal && !library {
        return None;
    }
    if let Some(title) = window_title
        .map(str::trim)
        .filter(|t| {
            !t.is_empty()
                && t.chars().count() <= 80
                && !t.contains(['/', '\\'])
                && !t.contains("://")
                && !t.to_ascii_lowercase().contains("launcher")
        })
    {
        return Some(title.to_owned());
    }
    if unreal
        && let Some(project_dir) = executable
            .ancestors()
            .skip_while(|p| {
                !p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("binaries"))
            })
            .nth(1)
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
    {
        return clean_game_title(project_dir);
    }
    clean_game_title(raw_stem)
}

fn scan(cfg: &PresenceConfig, known_games: &Arc<Mutex<HashMap<u32, CachedGame>>>) -> Result<Vec<ActivityEvent>> {
    let foreground = os::foreground();
    let active = foreground.as_ref().map(|(pid, _)| Pid::from_u32(*pid));
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let mut focus = HashSet::new();
    let mut parent = active;
    for _ in 0..10 {
        let Some(pid) = parent else { break };
        focus.insert(pid);
        parent = system.process(pid).and_then(|p| p.parent());
    }
    if let Ok(mut cache) = known_games.lock() {
        cache.retain(|pid, entry| {
            system
                .process(Pid::from_u32(*pid))
                .is_some_and(|p| p.name().to_string_lossy().eq_ignore_ascii_case(&entry.exe))
        });
    }
    let cached_pids: HashSet<u32> = known_games
        .lock()
        .map(|c| c.keys().copied().collect())
        .unwrap_or_default();
    let selected: Vec<_> = system
        .processes()
        .iter()
        .filter_map(|(pid, p)| {
            let exe = p.name().to_string_lossy().to_ascii_lowercase();
            let stem = exe.trim_end_matches(".exe");
            (focus.contains(pid)
                || cached_pids.contains(&pid.as_u32())
                || identify(stem).is_some()
                || cfg
                    .games
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case(&exe) || k.eq_ignore_ascii_case(stem))
                || matches!(
                    stem,
                    "wine" | "wine64" | "wine64-preloader" | "lutris" | "node" | "bun"
                ))
            .then_some(*pid)
        })
        .collect();
    let kind = ProcessRefreshKind::new()
        .with_exe(UpdateKind::Always)
        .with_cwd(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&selected), kind);
    let mut rows = vec![];
    for pid in selected {
        let Some(p) = system.process(pid) else {
            continue;
        };
        let exe = p.name().to_string_lossy().to_ascii_lowercase();
        let stem = exe.trim_end_matches(".exe");
        let focused = focus.contains(&pid);
        if cfg.sources.games {
            let mapping = cfg.games.iter().find(|(k, _)| {
                k.eq_ignore_ascii_case(&exe)
                    || k.eq_ignore_ascii_case(stem)
                    || (matches!(stem, "wine" | "wine64" | "wine64-preloader" | "lutris")
                        && p.cmd().iter().any(|s| {
                            s.to_string_lossy()
                                .rsplit(['/', '\\'])
                                .next()
                                .is_some_and(|s| s.eq_ignore_ascii_case(k))
                        }))
            });
            let cached = known_games
                .lock()
                .ok()
                .and_then(|c| c.get(&pid.as_u32()).cloned());
            let installed = if active == Some(pid) {
                p.exe().and_then(steam_install)
            } else {
                None
            };
            let steam = if active == Some(pid) && !is_ignored_game_helper(stem) {
                installed
                    .as_ref()
                    .map(|(id, _)| *id)
                    .or_else(|| os::steam_id(pid.as_u32()).filter(|id| *id != 0))
            } else {
                cached.as_ref().and_then(|c| c.steam_id)
            };
            let auto_title = if active == Some(pid) && installed.is_none() && steam.is_none() {
                p.exe().and_then(|path| {
                    detect_game_title(path, stem, foreground.as_ref().map(|(_, t)| t.as_str()))
                })
            } else {
                None
            };
            let game = mapping.map(|(_, g)| g).or_else(|| {
                cfg.games
                    .values()
                    .find(|g| steam.is_some() && g.steam_id == steam)
            });
            if game.is_some_and(|g| g.defer_to_discord) {
                continue;
            }
            if game.is_some() || steam.is_some() || auto_title.is_some() || cached.is_some() {
                let id = game.and_then(|g| g.steam_id).or(steam);
                let title = game
                    .map(|g| g.name.as_str())
                    .or_else(|| installed.as_ref().map(|(_, name)| name.as_str()))
                    .or(auto_title.as_deref())
                    .or_else(|| cached.as_ref().map(|c| c.title.as_str()))
                    .unwrap_or(stem);
                if (steam.is_some() || auto_title.is_some())
                    && let Ok(mut cache) = known_games.lock()
                {
                    cache.insert(
                        pid.as_u32(),
                        CachedGame {
                            exe: exe.clone(),
                            title: title.to_owned(),
                            steam_id: id,
                        },
                    );
                }
                rows.push(game_event(
                    pid,
                    &exe,
                    title,
                    id,
                    game.and_then(|g| g.artwork_url.as_deref()),
                )?);
                continue;
            }
        }
        if !cfg.sources.desktop {
            continue;
        }
        let script = if matches!(stem, "node" | "bun") {
            p.cmd()
                .get(1)
                .and_then(|s| Path::new(s).file_stem())
                .and_then(|s| s.to_str())
                .and_then(identify)
        } else {
            None
        };
        let Some((category, mut app)) = identify(stem).or(script) else {
            continue;
        };
        if active.is_some() && !focused && category == "editor" {
            continue;
        }
        if p.cmd()
            .iter()
            .any(|s| s.to_string_lossy().starts_with("--type="))
        {
            continue;
        }
        if stem == "claude"
            && p.exe().is_some_and(|path| {
                path.to_string_lossy()
                    .to_lowercase()
                    .contains("claude_desktop")
                    || path.to_string_lossy().contains("app-")
            })
        {
            app = "Claude Desktop";
        }
        let root = p.cwd().and_then(workspace);
        let (mut project, branch) = root.map(|(n, b)| (Some(n), b)).unwrap_or_default();
        if category == "editor"
            && focused
            && let Some(name) = foreground.as_ref().and_then(|(_, t)| project_from_title(t))
        {
            project = Some(name);
        }
        rows.push(activity(json!({"source_id":format!("os:{category}:{pid}"),"provider":if category=="editor"{"editor"}else{"agent"},
            "category":category,"app":app,"project":project,"branch":branch,
            "phase":if category=="ai_agent" && !focused {Some("idle")}else{None},"ttl_secs":15}))?);
    }
    rows.sort_by_key(|e| {
        e.source_id
            .rsplit(':')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .is_some_and(|id| focus.contains(&Pid::from_u32(id)))
    });
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_manifest_matches_only_the_install_folder() {
        let data = "\"name\" \"Test Game\"\n\"installdir\" \"GameFolder\"";
        assert_eq!(manifest(data, "GameFolder").as_deref(), Some("Test Game"));
        assert!(manifest(data, "Other").is_none());
    }
    #[test]
    fn title_avoids_active_filename() {
        assert_eq!(
            project_from_title("main.rs - demo - Visual Studio Code").as_deref(),
            Some("demo")
        );
        assert!(project_from_title("private.txt - Editor").is_none());
    }
    #[test]
    fn agents_and_editors() {
        assert_eq!(identify("omp").unwrap().0, "ai_agent");
        assert_eq!(identify("nvim").unwrap().0, "editor");
    }
    #[test]
    fn steam_game_emits_store_link_and_button() {
        let ev = game_event(Pid::from_u32(42), "portal2.exe", "Portal 2", Some(620), None).unwrap();
        Event::Update(Box::new(ev.clone())).validate().unwrap();
        assert_eq!(ev.source_id, "game:42");
        assert_eq!(ev.provider, "game");
        assert_eq!(ev.category, aio_core::Category::Game);
        assert_eq!(ev.title.as_deref(), Some("Portal 2"));
        assert_eq!(ev.app.as_deref(), Some("portal2.exe"));
        assert_eq!(ev.steam_id, Some(620));
        assert_eq!(
            ev.artwork_url.as_deref(),
            Some("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/620/header.jpg")
        );
        assert_eq!(ev.url.as_deref(), Some("https://store.steampowered.com/app/620/"));
        assert_eq!(
            ev.large_url.as_deref(),
            Some("https://store.steampowered.com/app/620/")
        );
        assert_eq!(
            ev.buttons,
            vec![aio_core::Button {
                label: "View on Steam".to_owned(),
                url: "https://store.steampowered.com/app/620/".to_owned(),
            }]
        );
    }
    #[test]
    fn custom_artwork_overrides_steam_header_and_keeps_button() {
        let ev = game_event(
            Pid::from_u32(42),
            "portal2.exe",
            "Portal 2",
            Some(620),
            Some("https://example.com/custom.jpg"),
        )
        .unwrap();
        Event::Update(Box::new(ev.clone())).validate().unwrap();
        assert_eq!(ev.steam_id, Some(620));
        assert_eq!(ev.artwork_url.as_deref(), Some("https://example.com/custom.jpg"));
        assert_eq!(ev.url.as_deref(), Some("https://store.steampowered.com/app/620/"));
        assert_eq!(
            ev.large_url.as_deref(),
            Some("https://store.steampowered.com/app/620/")
        );
        assert_eq!(
            ev.buttons,
            vec![aio_core::Button {
                label: "View on Steam".to_owned(),
                url: "https://store.steampowered.com/app/620/".to_owned(),
            }]
        );
    }
    #[test]
    fn non_steam_game_omits_store_link_and_buttons() {
        let ev = game_event(Pid::from_u32(7), "custom.exe", "Custom Game", None, None).unwrap();
        Event::Update(Box::new(ev.clone())).validate().unwrap();
        assert_eq!(ev.provider, "game");
        assert_eq!(ev.category, aio_core::Category::Game);
        assert_eq!(ev.title.as_deref(), Some("Custom Game"));
        assert_eq!(ev.app.as_deref(), Some("custom.exe"));
        assert!(ev.steam_id.is_none());
        assert!(ev.artwork_url.is_none());
        assert!(ev.url.is_none());
        assert!(ev.large_url.is_none());
        assert!(ev.buttons.is_empty());

        let with_art = game_event(
            Pid::from_u32(7),
            "custom.exe",
            "Custom Game",
            None,
            Some("https://example.com/custom.png"),
        )
        .unwrap();
        Event::Update(Box::new(with_art.clone())).validate().unwrap();
        assert_eq!(
            with_art.artwork_url.as_deref(),
            Some("https://example.com/custom.png")
        );
        assert!(with_art.steam_id.is_none());
        assert!(with_art.url.is_none());
        assert!(with_art.large_url.is_none());
        assert!(with_art.buttons.is_empty());
    }
    #[test]
    fn non_steam_game_detection_and_launcher_filtering() {
        let root = std::env::temp_dir().join(format!("aio-rpc-unity-{}", std::process::id()));
        let data = root.join("Arknights_Data");
        std::fs::create_dir_all(&data).unwrap();
        let exe = root.join("Arknights.exe");
        assert_eq!(
            detect_game_title(&exe, "arknights", Some("Arknights")).as_deref(),
            Some("Arknights")
        );
        std::fs::remove_dir_all(&root).unwrap();

        assert!(
            detect_game_title(
                Path::new(r"D:\YostarGames\Arknights_EN_Gamelauncher\Arknights_EN_Gamelauncher.exe"),
                "arknights_en_gamelauncher",
                Some("Arknights")
            )
            .is_none()
        );
        assert!(
            detect_game_title(
                Path::new(r"D:\GRYPHLINK\Games.exe"),
                "games",
                Some("GRYPHLINK")
            )
            .is_none()
        );
        assert_eq!(
            detect_game_title(
                Path::new(r"D:\GRYPHLINK\games\EndField Game\Endfield.exe"),
                "endfield",
                Some("Endfield")
            )
            .as_deref(),
            Some("Endfield")
        );
        assert_eq!(
            detect_game_title(
                Path::new(r"D:\Games\SampleGame\Binaries\Win64\SampleGame-Win64-Shipping.exe"),
                "samplegame-win64-shipping",
                None
            )
            .as_deref(),
            Some("SampleGame")
        );
    }
}
