use crate::{
    ActivityType, Category, Privacy,
    model::{domain, valid_id, valid_text},
};
use anyhow::{Context, Result, ensure};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::Duration,
};
use tokio::sync::{mpsc, watch};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Single,
    Multi,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderConfig {
    pub icon_url: Option<String>,
    pub title_cleaner: Option<String>,
    pub enabled: bool,
    pub client_id: Option<String>,
    pub name: Option<String>,
    pub activity_type: Option<ActivityType>,
    #[schemars(range(max = 2))]
    pub status_display_type: u8,
    pub pause_timeout_secs: u64,
    pub idle_timeout_secs: u64,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            title_cleaner: None,
            icon_url: None,
            enabled: true,
            client_id: None,
            name: None,
            activity_type: None,
            status_display_type: 2,
            pause_timeout_secs: 0,
            idle_timeout_secs: 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Sources {
    pub media: bool,
    pub mpv: bool,
    pub desktop: bool,
    pub games: bool,
    pub mpv_socket: Option<String>,
    pub metadata: bool,
}
impl Default for Sources {
    fn default() -> Self {
        Self {
            media: true,
            mpv: true,
            desktop: true,
            games: true,
            mpv_socket: None,
            metadata: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub name: String,
    pub steam_id: Option<u32>,
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub defer_to_discord: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PresenceConfig {
    pub sources: Sources,
    pub games: BTreeMap<String, Game>,
    pub domains: BTreeMap<String, Category>,
    pub mode: Mode,
    pub priority: Vec<Category>,
    pub paused: bool,
    pub client_id: Option<String>,
    pub client_ids: BTreeMap<Category, String>,
    pub providers: BTreeMap<String, ProviderConfig>,
    pub allowed_providers: Vec<String>,
    pub ignored_providers: Vec<String>,
    pub privacy: Privacy,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            mode: Mode::Single,
            sources: Sources::default(),
            games: BTreeMap::new(),
            domains: BTreeMap::new(),
            priority: Category::ALL.to_vec(),
            paused: false,
            client_id: None,
            client_ids: BTreeMap::new(),
            providers: BTreeMap::new(),
            allowed_providers: vec![],
            ignored_providers: vec![],
            privacy: Privacy::default(),
        }
    }
}

impl PresenceConfig {
    pub fn parse(input: &str) -> Result<Self> {
        let mut cfg: Self = toml::from_str(input)
            .map_err(|e: toml::de::Error| anyhow::anyhow!("invalid TOML: {}", e.message()))?;
        ensure!(
            cfg.priority.iter().collect::<BTreeSet<_>>().len() == cfg.priority.len(),
            "duplicate priority"
        );
        for cat in Category::ALL {
            if !cfg.priority.contains(&cat) {
                cfg.priority.push(cat);
            }
        }
        for id in cfg
            .client_id
            .iter()
            .chain(cfg.client_ids.values())
            .chain(cfg.providers.values().filter_map(|p| p.client_id.as_ref()))
        {
            ensure!(
                id.bytes().all(|b| b.is_ascii_digit())
                    && !id.starts_with('0')
                    && id.parse::<u64>().is_ok(),
                "invalid Discord application ID"
            );
        }
        for key in cfg
            .providers
            .keys()
            .chain(&cfg.allowed_providers)
            .chain(&cfg.ignored_providers)
        {
            ensure!(valid_id(key), "invalid provider name");
        }
        for p in cfg.providers.values() {
            if let Some(icon) = &p.icon_url {
                ensure!(crate::model::https(icon), "invalid provider icon URL");
            }
            if let Some(pattern) = &p.title_cleaner {
                ensure!(
                    pattern.len() <= 512 && regex::Regex::new(pattern).is_ok(),
                    "invalid title cleaner"
                );
            }
            ensure!(
                p.status_display_type <= 2
                    && (1..=86400).contains(&p.idle_timeout_secs)
                    && p.pause_timeout_secs <= 86400
                    && p.name.as_ref().is_none_or(|s| valid_text(s, 128)),
                "invalid provider settings"
            );
        }
        ensure!(
            cfg.privacy
                .ignored_domains
                .iter()
                .chain(cfg.domains.keys())
                .all(|s| domain(s)),
            "invalid ignored domain"
        );
        for game in cfg.games.values() {
            if let Some(image) = &game.artwork_url {
                ensure!(crate::model::https(image), "invalid game artwork URL");
            }
            ensure!(valid_text(&game.name, 128), "invalid game title");
        }
        Ok(cfg)
    }

    pub fn provider(&self, key: &str) -> ProviderConfig {
        self.providers.get(key).cloned().unwrap_or_default()
    }
}

// Watch the directory so editor saves that replace the inode also trigger reloads.
pub fn watch_config(
    path: PathBuf,
) -> Result<(RecommendedWatcher, watch::Receiver<PresenceConfig>)> {
    let path = std::path::absolute(path)?;
    let (signal, mut changes) = mpsc::channel(1);
    let filename = path
        .file_name()
        .context("missing config filename")?
        .to_owned();
    let mut watcher =
        notify::recommended_watcher(move |result: notify::Result<notify::Event>| match result {
            Ok(e)
                if !e.kind.is_access()
                    && e.paths.iter().any(|p| p.file_name() == Some(&filename)) =>
            {
                let _ = signal.try_send(());
            }
            Err(err) => tracing::warn!(%err, "config watcher error"),
            _ => {}
        })?;
    watcher.watch(
        path.parent().context("missing config directory")?,
        RecursiveMode::NonRecursive,
    )?;
    let initial = match std::fs::read_to_string(&path) {
        Ok(data) => PresenceConfig::parse(&data)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PresenceConfig::default(),
        Err(e) => return Err(e.into()),
    };
    let (tx, rx) = watch::channel(initial);
    tokio::spawn(async move {
        while changes.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            while changes.try_recv().is_ok() {}
            let result = tokio::fs::read_to_string(&path)
                .await
                .map_err(anyhow::Error::from)
                .and_then(|data| PresenceConfig::parse(&data));
            match result {
                Ok(config) => {
                    if tx.send(config).is_err() {
                        break;
                    }
                    tracing::info!("configuration reloaded");
                }
                Err(err) => tracing::warn!(%err, "keeping last accepted configuration"),
            }
        }
    });
    Ok((watcher, rx))
}
