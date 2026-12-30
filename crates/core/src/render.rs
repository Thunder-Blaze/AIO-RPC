use crate::{ActivityEvent, ActivityType, Category, PresenceConfig};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    #[serde(skip)]
    pub source_id: String,
    pub client_id: Option<String>,
    pub category: Category,
    pub activity: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Timestamps {
    pub start: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

pub fn timestamps(e: &ActivityEvent, now: u64, session: u64) -> Option<Timestamps> {
    if !e.is_playing {
        return None;
    }
    if e.is_live || e.position_secs.is_none() {
        return Some(Timestamps {
            start: session,
            end: None,
        });
    }
    let position = e
        .position_secs
        .unwrap_or_default()
        .min(e.duration_secs.unwrap_or(f64::MAX));
    let start = now.saturating_sub((position / e.playback_rate).round() as u64);
    let end = e
        .duration_secs
        .map(|d| start.saturating_add(((d / e.playback_rate).round() as u64).max(1)));
    Some(Timestamps { start, end })
}

fn clip(s: &str) -> String {
    s.chars().take(128).collect()
}

fn is_youtube(e: &ActivityEvent) -> bool {
    // Native media keeps its SMTC/MPRIS provider after YouTube enrichment.
    e.provider == "youtube"
        || matches!(e.site.as_deref(), Some("youtube.com" | "www.youtube.com"))
        || e.url
            .as_deref()
            .is_some_and(|url| url.starts_with("https://www.youtube.com/watch?v="))
}

// Discord supplies the verb. Keep this line separate from the title in details.
fn default_name(e: &ActivityEvent, kind: ActivityType) -> &'static str {
    match e.category {
        Category::Game => "Games",
        Category::Music => "Songs",
        Category::Anime => "Anime",
        Category::Browser if kind == ActivityType::Listening => "Songs",
        Category::Video | Category::Browser if is_youtube(e) => "YouTube",
        Category::Video => "Video",
        Category::Browser if kind == ActivityType::Watching => "Video",
        Category::Browser => "Browser",
        Category::Editor => "Code Editor",
        Category::AiAgent => "AI Assistant",
    }
}

pub(crate) fn render(cfg: &PresenceConfig, e: &ActivityEvent, times: Option<Timestamps>) -> Card {
    let p = cfg.provider(&e.provider);
    let kind = p
        .activity_type
        .or(e.activity_type)
        .unwrap_or(match e.category {
            Category::Music => ActivityType::Listening,
            Category::Video | Category::Anime => ActivityType::Watching,
            _ => ActivityType::Playing,
        });
    let app = e.app.as_ref().unwrap_or(&e.provider);
    let (details, mut state) = match e.category {
        Category::AiAgent => {
            let mut parts = vec![];
            if let Some(project) = &e.project {
                parts.push(project.as_str());
            }
            if let Some(model) = &e.model {
                parts.push(model.as_str());
            }
            if let Some(phase) = e.phase {
                parts.push(phase.label());
            }
            if !cfg.privacy.hide_chat_titles
                && let Some(title) = &e.title
            {
                parts.push(title);
            }
            (format!("Coding with {app}"), parts.join(" • "))
        }
        Category::Editor => {
            let mut details = format!("Working on {}", e.project.as_deref().unwrap_or("a project"));
            if !cfg.privacy.hide_filenames
                && let Some(file) = &e.filename
            {
                details.push_str(&format!(" • {file}"));
            }
            let mut state = app.clone();
            if let Some(language) = &e.language {
                state.push_str(&format!(" • {language}"));
            }
            if let Some(branch) = &e.branch {
                state.push_str(&format!(" • Branch: {branch}"));
            }
            (details, state)
        }
        _ => (
            e.title.clone().unwrap_or_default(),
            e.subtitle.clone().unwrap_or_default(),
        ),
    };
    if !e.is_playing {
        state = if state.is_empty() {
            "Paused".into()
        } else {
            format!("Paused • {state}")
        };
    }
    let mut activity = json!({
        "name": p.name.as_deref().unwrap_or_else(|| default_name(e, kind)),
        "type": kind as u8, "status_display_type": p.status_display_type, "details": clip(&details),
    });
    if !state.is_empty() {
        activity["state"] = json!(clip(&state));
    }
    if let Some(t) = times {
        activity["timestamps"] = json!(t);
    }

    // Don't let free-form fields, chat links or button labels bypass structured privacy settings.
    if !matches!(e.category, Category::AiAgent | Category::Editor) {
        if !e.buttons.is_empty() {
            activity["buttons"] = json!(e.buttons);
        }
        if let Some(url) = &e.url {
            activity["details_url"] = json!(url);
        }
        if let Some(url) = &e.state_url {
            activity["state_url"] = json!(url);
        }
        let mut assets = json!({});
        if let Some(image) = &e.artwork_url {
            assets["large_image"] = json!(image);
            if let Some(album) = &e.album {
                assets["large_text"] = json!(clip(album));
            }
            if let Some(url) = &e.large_url {
                assets["large_url"] = json!(url);
            }
        }
        if let Some(image) = &e.small_image {
            assets["small_image"] = json!(image);
            if let Some(text) = &e.small_text {
                assets["small_text"] = json!(clip(text));
            }
            if let Some(url) = &e.small_url {
                assets["small_url"] = json!(url);
            }
        }
        if assets != json!({}) {
            activity["assets"] = assets;
        }
    }
    if let Some(image) = p.icon_url {
        let key = if matches!(e.category, Category::Editor | Category::AiAgent)
            || activity.get("assets").is_none()
        {
            "large_image"
        } else {
            "small_image"
        };
        activity["assets"][key] = json!(image);
    }
    Card {
        source_id: e.source_id.clone(),
        client_id: p
            .client_id
            .or_else(|| cfg.client_ids.get(&e.category).cloned())
            .or_else(|| cfg.client_id.clone()),
        category: e.category,
        activity,
    }
}
