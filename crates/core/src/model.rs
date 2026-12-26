use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Game,
    Video,
    Anime,
    AiAgent,
    Editor,
    Music,
    Browser,
}

impl Category {
    pub const ALL: [Self; 7] = [
        Self::Game,
        Self::Video,
        Self::Anime,
        Self::AiAgent,
        Self::Editor,
        Self::Music,
        Self::Browser,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum ActivityType {
    Playing = 0,
    Listening = 2,
    Watching = 3,
    Competing = 5,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Planning,
    Editing,
    RunningTools,
    Testing,
    Thinking,
    Generating,
    Waiting,
    Idle,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Planning => "Planning",
            Self::Editing => "Editing files",
            Self::RunningTools => "Running tools",
            Self::Testing => "Running tests",
            Self::Thinking => "Thinking",
            Self::Generating => "Generating",
            Self::Waiting => "Waiting for input",
            Self::Idle => "Idle",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Button {
    #[schemars(length(min = 1, max = 32))]
    pub label: String,
    pub url: String,
}

fn default_ttl() -> u64 {
    45
}
fn playing() -> bool {
    true
}
fn normal_rate() -> f64 {
    1.0
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityEvent {
    pub browser: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub diagnostics: Option<u32>,
    pub episode: Option<u32>,
    pub season: Option<u32>,
    pub year: Option<u32>,
    pub steam_id: Option<u32>,
    pub extra: Option<std::collections::BTreeMap<String, String>>,
    #[schemars(regex(pattern = "^[A-Za-z0-9._:-]{1,96}$"))]
    pub source_id: String,
    #[schemars(regex(pattern = "^[A-Za-z0-9._:-]{1,96}$"))]
    pub provider: String,
    pub category: Category,
    #[serde(default = "default_ttl")]
    #[schemars(range(min = 1, max = 3600))]
    pub ttl_secs: u64,
    pub activity_type: Option<ActivityType>,
    pub app: Option<String>,
    pub site: Option<String>,
    /// Required except for editor and ai_agent events.
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub album: Option<String>,
    pub artwork_url: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub url: Option<String>,
    pub state_url: Option<String>,
    pub large_url: Option<String>,
    pub small_url: Option<String>,
    #[serde(default)]
    #[schemars(length(max = 2))]
    pub buttons: Vec<Button>,
    #[serde(default = "playing")]
    pub is_playing: bool,
    #[schemars(range(min = 0, max = 31536000))]
    pub position_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    #[serde(default = "normal_rate")]
    #[schemars(range(min = 0.01, max = 100))]
    pub playback_rate: f64,
    #[serde(default)]
    pub is_live: bool,
    pub project: Option<String>,
    pub filename: Option<String>,
    pub branch: Option<String>,
    pub language: Option<String>,
    #[serde(default)]
    pub private_repo: bool,
    pub model: Option<String>,
    pub phase: Option<Phase>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    #[schemars(regex(pattern = "^[A-Za-z0-9._:-]{1,96}$"))]
    pub source_id: String,
    #[schemars(extend("const" = true))]
    pub stop: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Event {
    Update(Box<ActivityEvent>),
    Stop(Stop),
}

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

pub(crate) fn valid_text(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= limit && !s.chars().any(char::is_control)
}

pub(crate) fn https(s: &str) -> bool {
    valid_text(s, 512)
        && Url::parse(s).is_ok_and(|u| {
            u.scheme() == "https"
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}

pub(crate) fn domain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl ActivityEvent {
    pub(crate) fn urls(&self) -> impl Iterator<Item = &String> {
        [
            &self.url,
            &self.state_url,
            &self.large_url,
            &self.small_url,
            &self.artwork_url,
            &self.small_image,
        ]
        .into_iter()
        .flatten()
        .chain(self.buttons.iter().map(|b| &b.url))
    }
}

impl Event {
    pub fn source_id(&self) -> &str {
        match self {
            Self::Update(e) => &e.source_id,
            Self::Stop(s) => &s.source_id,
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(valid_id(self.source_id()), "invalid source_id");
        match self {
            Self::Stop(s) => ensure!(s.stop, "stop must be true"),
            Self::Update(e) => {
                ensure!(valid_id(&e.provider), "invalid provider");
                ensure!((1..=3600).contains(&e.ttl_secs), "ttl_secs must be 1..3600");
                ensure!(
                    e.site.as_deref().is_none_or(domain),
                    "invalid site hostname"
                );
                ensure!(
                    matches!(e.category, Category::AiAgent | Category::Editor) || e.title.is_some(),
                    "title required"
                );
                for s in [
                    &e.title,
                    &e.subtitle,
                    &e.app,
                    &e.album,
                    &e.small_text,
                    &e.project,
                    &e.filename,
                    &e.branch,
                    &e.language,
                    &e.model,
                    &e.browser,
                ]
                .into_iter()
                .flatten()
                {
                    ensure!(valid_text(s, 256), "invalid display text");
                }
                for s in [&e.project, &e.filename].into_iter().flatten() {
                    ensure!(!s.contains(['/', '\\']), "use a basename");
                }
                ensure!(
                    e.buttons.len() <= 2 && e.buttons.iter().all(|b| valid_text(&b.label, 32)),
                    "invalid buttons"
                );
                for s in e.urls() {
                    ensure!(https(s), "invalid HTTPS URL");
                }
                ensure!(
                    (0.01..=100.0).contains(&e.playback_rate)
                        && e.position_secs
                            .is_none_or(|v| (0.0..=31_536_000.0).contains(&v))
                        && e.duration_secs.is_none_or(|v| v > 0.0 && v <= 31_536_000.0),
                    "invalid playback timing"
                );
            }
        }
        Ok(())
    }
}
