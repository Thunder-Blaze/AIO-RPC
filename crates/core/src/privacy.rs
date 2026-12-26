use crate::{ActivityEvent, Category, PresenceConfig};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Privacy {
    pub ignored_repos: Vec<String>,
    pub private_repos: Vec<String>,
    pub ignored_apps: Vec<String>,
    pub ignored_domains: Vec<String>,
    pub hide_private_repos: bool,
    pub hide_filenames: bool,
    pub hide_chat_titles: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            ignored_repos: vec![],
            private_repos: vec![],
            ignored_apps: vec![],
            ignored_domains: vec![],
            hide_private_repos: true,
            hide_filenames: true,
            hide_chat_titles: true,
        }
    }
}

impl Privacy {
    pub(crate) fn redact(&self, event: &mut ActivityEvent) {
        if self.hide_filenames {
            event.filename = None;
        }
        if self.hide_chat_titles && event.category == Category::AiAgent {
            event.title = None;
        }
    }
}

fn listed(values: &[String], value: &str) -> bool {
    values.iter().any(|v| v.eq_ignore_ascii_case(value))
}

impl PresenceConfig {
    pub(crate) fn allows(&self, e: &ActivityEvent) -> bool {
        let p = &self.privacy;
        if !self.provider(&e.provider).enabled
            || (!self.allowed_providers.is_empty() && !self.allowed_providers.contains(&e.provider))
            || self.ignored_providers.contains(&e.provider)
            || listed(&p.ignored_apps, &e.provider)
            || e.app.as_ref().is_some_and(|s| listed(&p.ignored_apps, s))
            || e.project
                .as_ref()
                .is_some_and(|s| listed(&p.ignored_repos, s))
            || (p.hide_private_repos
                && (e.private_repo
                    || e.project
                        .as_ref()
                        .is_some_and(|s| listed(&p.private_repos, s))))
        {
            return false;
        }
        if p.ignored_domains.is_empty() {
            return true;
        }
        let blocked = |host: &str| {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            p.ignored_domains.iter().any(|d| {
                host.eq_ignore_ascii_case(d)
                    || host.ends_with(&format!(".{}", d.to_ascii_lowercase()))
            })
        };
        !e.site.as_deref().is_some_and(blocked)
            && !e
                .extra
                .as_ref()
                .and_then(|x| x.get("player_domain"))
                .is_some_and(|host| blocked(host))
            && !e
                .urls()
                .any(|s| Url::parse(s).is_ok_and(|u| u.host_str().is_some_and(blocked)))
    }
}
