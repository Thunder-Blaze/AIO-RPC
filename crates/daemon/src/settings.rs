use aio_core::PresenceConfig;
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use std::path::Path;
use toml_edit::{Array, DocumentMut, Item, Table, value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: Vec<String>,
    pub value: serde_json::Value,
}

fn edit(input: &str, change: Change) -> Result<String> {
    let mut doc = input.parse::<DocumentMut>()?;
    let keys = change.path.iter().map(String::as_str).collect::<Vec<_>>();
    let v = change.value;
    let item = match keys.as_slice() {
        ["paused"]
        | [
            "sources",
            "mpv" | "desktop" | "media" | "games" | "metadata",
        ]
        | [
            "privacy",
            "hide_chat_titles" | "hide_private_repos" | "hide_filenames",
        ]
        | ["providers", _, "enabled"] => value(
            v.as_bool()
                .ok_or_else(|| anyhow::anyhow!("boolean required"))?,
        ),
        ["mode" | "client_id"] | ["client_ids", _] => value(
            v.as_str()
                .ok_or_else(|| anyhow::anyhow!("string required"))?,
        ),
        ["priority"]
        | [
            "privacy",
            "ignored_repos" | "private_repos" | "ignored_apps" | "ignored_domains",
        ] => {
            let values: Vec<String> = serde_json::from_value(v)?;
            value(values.into_iter().collect::<Array>())
        }
        _ => bail!("unknown setting"),
    };
    let (key, parents) = keys
        .split_last()
        .ok_or_else(|| anyhow::anyhow!("missing key"))?;
    let mut table = doc.as_table_mut();
    for parent in parents {
        table = table
            .entry(parent)
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .ok_or_else(|| anyhow::anyhow!("expected table"))?;
    }
    if item.as_str() == Some("") && (*key == "client_id" || parents.first() == Some(&"client_ids"))
    {
        table.remove(key);
    } else {
        table.insert(key, item);
    }
    let contents = doc.to_string();
    PresenceConfig::parse(&contents)?;
    Ok(contents)
}

pub async fn save(path: &Path, change: Change) -> Result<PresenceConfig> {
    use tokio::fs;
    let path = std::path::absolute(path)?;
    let read = || async {
        match fs::read_to_string(&path).await {
            Ok(s) => Ok(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e),
        }
    };
    let input = read().await?;
    let contents = edit(&input, change)?;
    let config = PresenceConfig::parse(&contents)?;
    ensure!(read().await? == input, "settings changed");
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    use tokio::io::AsyncWriteExt;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .await?;
    let result = async {
        f.write_all(contents.as_bytes()).await?;
        f.sync_all().await?;
        drop(f);
        fs::rename(&temp, &path).await
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(temp).await;
    }
    result?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unrelated_settings() {
        let edited = edit(
            "# config\nmode='multi'\n",
            Change {
                path: vec!["providers".into(), "mpv".into(), "enabled".into()],
                value: false.into(),
            },
        )
        .unwrap();
        assert!(edited.starts_with("# config"));
        let cfg = PresenceConfig::parse(&edited).unwrap();
        assert_eq!(cfg.mode, aio_core::Mode::Multi);
        assert!(!cfg.provider("mpv").enabled);
    }
}
