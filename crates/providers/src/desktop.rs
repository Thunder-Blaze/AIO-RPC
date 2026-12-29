use super::*;
use serde_json::json;
use std::path::Path;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub struct Desktop(pub PresenceConfig);
#[async_trait::async_trait]
impl ActivityProvider for Desktop {
    async fn run(&self, tx: mpsc::Sender<Event>) -> Result<()> {
        poll(Self(self.0.clone()), tx, 5).await
    }
}
#[async_trait::async_trait]
impl Poll for Desktop {
    async fn sample(&mut self) -> Result<Vec<ActivityEvent>> {
        let config = self.0.clone();
        tokio::task::spawn_blocking(move || scan(&config)).await?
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

fn scan(cfg: &PresenceConfig) -> Result<Vec<ActivityEvent>> {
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
    let selected: Vec<_> = system
        .processes()
        .iter()
        .filter_map(|(pid, p)| {
            let exe = p.name().to_string_lossy().to_ascii_lowercase();
            let stem = exe.trim_end_matches(".exe");
            (focus.contains(pid)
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
            let installed = if active == Some(pid) {
                p.exe().and_then(steam_install)
            } else {
                None
            };
            let steam = if active == Some(pid)
                && !matches!(stem, "steam" | "steamwebhelper" | "steam-runtime")
            {
                installed
                    .as_ref()
                    .map(|(id, _)| *id)
                    .or_else(|| os::steam_id(pid.as_u32()).filter(|id| *id != 0))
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
            if game.is_some() || steam.is_some() {
                let id = game.and_then(|g| g.steam_id).or(steam);
                let title = game
                    .map(|g| g.name.as_str())
                    .or_else(|| installed.as_ref().map(|(_, name)| name.as_str()))
                    .unwrap_or(stem);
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
}
