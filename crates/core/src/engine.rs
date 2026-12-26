use crate::{
    ActivityEvent, Card, Category, Event, Mode, Phase, PresenceConfig, Timestamps, render::render,
    timestamps,
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

struct Entry {
    event: Box<ActivityEvent>,
    updated: Instant,
    paused_since: Option<Instant>,
    session: u64,
    times: Option<Timestamps>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    Active,
    Background,
    Paused,
}

impl Entry {
    fn state(&self) -> ActivityState {
        if !self.event.is_playing {
            ActivityState::Paused
        } else if self.event.category == Category::AiAgent
            && matches!(self.event.phase, Some(Phase::Idle | Phase::Waiting))
        {
            ActivityState::Background
        } else {
            ActivityState::Active
        }
    }

    fn deadline(&self, config: &PresenceConfig) -> Instant {
        let p = config.provider(&self.event.provider);
        let ttl = self.event.ttl_secs.min(p.idle_timeout_secs);
        let expires = self.updated + Duration::from_secs(ttl);
        match self.paused_since {
            Some(at) => expires.min(at + Duration::from_secs(p.pause_timeout_secs)),
            None => expires,
        }
    }

    fn continues(&self, e: &ActivityEvent) -> bool {
        self.event.provider == e.provider
            && self.event.category == e.category
            && self.event.app == e.app
            && self.event.project == e.project
            && (matches!(e.category, Category::Editor | Category::AiAgent)
                || (self.event.title == e.title
                    && self.event.subtitle == e.subtitle
                    && self.event.url == e.url))
    }
}

#[derive(Default)]
pub struct Engine {
    entries: BTreeMap<String, Entry>,
    states: BTreeMap<Category, ActivityState>,
}

impl Engine {
    // Only publish category-level diagnostics, never raw source names or content.
    pub fn states(&self) -> &BTreeMap<Category, ActivityState> {
        &self.states
    }

    pub fn ingest(
        &mut self,
        cfg: &PresenceConfig,
        event: Event,
        now: Instant,
        unix: u64,
    ) -> Result<()> {
        event.validate()?;
        self.prune(cfg, now);
        let id = event.source_id().to_owned();
        let previous = self.entries.remove(&id);
        let Event::Update(mut e) = event else {
            return Ok(());
        };
        if !cfg.allows(&e) {
            return Ok(());
        }
        cfg.privacy.redact(&mut e);
        if !matches!(e.category, Category::AiAgent | Category::Editor) {
            if let Some(site) = &e.site
                && let Some((_, cat)) = cfg
                    .domains
                    .iter()
                    .filter(|(host, _)| {
                        site.eq_ignore_ascii_case(host)
                            || site
                                .to_lowercase()
                                .ends_with(&format!(".{}", host.to_lowercase()))
                    })
                    .max_by_key(|(host, _)| host.len())
            {
                e.category = *cat;
            }
            if let Some(pattern) = cfg.provider(&e.provider).title_cleaner
                && let Some(title) = &mut e.title
                && let Ok(re) = regex::Regex::new(&pattern)
            {
                let clean = re.replace_all(title, "");
                if !clean.trim().is_empty() {
                    *title = clean.trim().to_owned();
                }
            }
        }
        ensure!(self.entries.len() < 512, "too many active sources");
        let prev = previous.filter(|old| old.continues(&e));
        let session = prev.as_ref().map_or(unix, |old| old.session);
        let paused_since = (!e.is_playing).then(|| {
            prev.as_ref()
                .and_then(|old| old.paused_since)
                .unwrap_or(now)
        });
        let mut times = timestamps(&e, unix, session);
        // Normal heartbeat jitter must not cause new SET_ACTIVITY commands.
        if let Some(old) = &prev
            && old.event.playback_rate == e.playback_rate
            && old.event.duration_secs == e.duration_secs
            && old.event.is_live == e.is_live
            && let (Some(a), Some(b)) = (old.times, times)
            && a.start.abs_diff(b.start) <= 1
            && a.end.is_some() == b.end.is_some()
        {
            times = old.times;
        }
        self.entries.insert(
            id,
            Entry {
                event: e,
                updated: now,
                paused_since,
                session,
                times,
            },
        );
        Ok(())
    }

    fn prune(&mut self, cfg: &PresenceConfig, now: Instant) {
        self.entries.retain(|_, entry| {
            cfg.privacy.redact(&mut entry.event);
            entry.deadline(cfg) > now && cfg.allows(&entry.event)
        });
    }

    pub fn snapshot(&mut self, cfg: &PresenceConfig, now: Instant) -> (Vec<Card>, Option<Instant>) {
        self.snapshot_with(cfg, now, |_| {})
    }

    pub fn snapshot_with(
        &mut self,
        cfg: &PresenceConfig,
        now: Instant,
        mut enrich: impl FnMut(&mut ActivityEvent),
    ) -> (Vec<Card>, Option<Instant>) {
        self.prune(cfg, now);
        let next = self.entries.values().map(|e| e.deadline(cfg)).min();
        let mut ordered: Vec<_> = self.entries.values().collect();
        let browsers: BTreeSet<_> = ordered
            .iter()
            .filter(|entry| {
                entry.event.site.is_some()
                    && entry.event.is_playing
                    && matches!(
                        entry.event.category,
                        Category::Video | Category::Anime | Category::Music
                    )
            })
            .filter_map(|entry| entry.event.browser.as_deref())
            .collect();
        ordered.retain(|entry| {
            !matches!(entry.event.provider.as_str(), "smtc" | "mpris")
                || entry
                    .event
                    .browser
                    .as_deref()
                    .is_none_or(|b| !browsers.contains(b))
        });
        ordered.sort_by_key(|e| {
            (
                e.state(),
                cfg.priority
                    .iter()
                    .position(|c| *c == e.event.category)
                    .unwrap_or(usize::MAX),
                e.event.source_id.starts_with("os:") && e.event.provider != "mpv",
                // Background process scans arrive in an arbitrary order.
                // Don't switch cards just because another PID was polled last.
                std::cmp::Reverse(
                    (e.state() != ActivityState::Background
                        || !e.event.source_id.starts_with("os:"))
                    .then_some(e.updated),
                ),
            )
        });
        self.states.clear();
        for entry in &ordered {
            self.states
                .entry(entry.event.category)
                .or_insert(entry.state());
        }
        if cfg.paused {
            return (vec![], next);
        }
        let mut used = BTreeSet::new();
        let mut cards = vec![];
        for entry in ordered {
            let mut card = render(cfg, &entry.event, entry.times);
            // Unconfigured applications get a local preview slot per category.
            let slot = card.client_id.clone().ok_or(card.category);
            if used.insert(slot) {
                if cfg.sources.metadata {
                    let mut rich = (*entry.event).clone();
                    enrich(&mut rich);
                    if cfg.allows(&rich) {
                        card = render(cfg, &rich, entry.times);
                    }
                }
                cards.push(card);
            }
            if cfg.mode == Mode::Single {
                break;
            }
        }
        (cards, next)
    }
}
