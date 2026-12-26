use super::{Info, Query};
use anyhow::{Result, ensure};
use reqwest::Client;
use serde_json::{Value, json};

async fn response(req: reqwest::RequestBuilder) -> Result<Value> {
    let mut r = req.send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= 2_000_000, "response too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn string(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
fn year(v: &Value) -> Option<u32> {
    v.as_str()?.get(..4)?.parse().ok()
}
fn key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn matches(title: &str, candidate: &Value) -> bool {
    let want = key(title);
    !want.is_empty() && candidate.as_str().is_some_and(|s| key(s) == want)
}

const ANIME_SEARCH: &str = r#"query($title:String!) {
    Page(page:1, perPage:6) {
        media(search:$title, type:ANIME, sort:SEARCH_MATCH) {
            title { english romaji native }
            synonyms episodes coverImage { extraLarge large } siteUrl
        }
    }
}"#;

fn anime_info(data: &Value, title: &str, season: Option<u32>) -> Option<Info> {
    let mut best = None;
    let mut score = 0;
    let target = key(title);
    if target.is_empty() {
        return None;
    }
    for m in data["data"]["Page"]["media"].as_array()? {
        let names = ["english", "romaji", "native"].map(|lang| &m["title"][lang]);
        for name in names
            .into_iter()
            .chain(m["synonyms"].as_array().into_iter().flatten())
        {
            let Some(alias) = name.as_str() else { continue };
            let normalized = key(alias);
            // Prefer an exact alias over a sequel, a recap or a spin-off.
            let rank = if let Some(n) = season.filter(|&n| n > 1) {
                let Some(suffix) = normalized.strip_prefix(&target) else {
                    continue;
                };
                if ![
                    "season#",
                    "#ndseason",
                    "#rdseason",
                    "#thseason",
                    "#stseason",
                    "s#",
                    "#",
                ]
                .iter()
                .any(|pattern| suffix == pattern.replace('#', &n.to_string()))
                {
                    continue;
                }
                3
            } else if normalized == target {
                3
            } else if target.len() >= 4
                && alias.split_once(':').is_some_and(|(s, _)| key(s) == target)
            {
                1
            } else {
                continue;
            };
            if rank > score {
                best = Some(m);
                score = rank;
            }
        }
    }
    let m = best?;
    Some(Info {
        title: string(&m["title"]["english"])
            .or_else(|| string(&m["title"]["romaji"]))
            .or_else(|| string(&m["title"]["native"])),
        image: string(&m["coverImage"]["extraLarge"]).or_else(|| string(&m["coverImage"]["large"])),
        link: string(&m["siteUrl"]),
        service: Some("AniList".into()),
        episodes: m["episodes"].as_u64(),
        ..Default::default()
    })
}

async fn anime(c: &Client, title: &str, season: Option<u32>) -> Result<Option<Info>> {
    let search = match season {
        Some(n) if n > 1 => format!("{title} Season {n}"),
        _ => title.to_owned(),
    };
    let data = response(
        c.post("https://graphql.anilist.co")
            .json(&json!({"query":ANIME_SEARCH,"variables":{"title":search}})),
    )
    .await?;
    Ok(anime_info(&data, title, season))
}

fn movie_info(data: &Value, title: &str, date: Option<u32>) -> Option<Info> {
    let m = data["metas"].as_array()?.iter().find(|m| {
        matches(title, &m["name"]) && date.is_none_or(|y| year(&m["releaseInfo"]) == Some(y))
    })?;
    let id = m["id"].as_str()?;
    if !id
        .strip_prefix("tt")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(Info {
        image: string(&m["poster"]),
        title: string(&m["name"]),
        link: Some(format!("https://www.imdb.com/title/{id}/")),
        service: Some("IMDb".into()),
        year: year(&m["releaseInfo"]),
        ..Default::default()
    })
}

async fn movie(c: &Client, title: &str, date: Option<u32>) -> Result<Info> {
    let mut url = reqwest::Url::parse("https://v3-cinemeta.strem.io/catalog/movie/top")?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid catalog base"))?
        .push(&format!("search={title}.json"));
    let data = response(c.get(url)).await?;
    Ok(movie_info(&data, title, date).unwrap_or_default())
}

fn apple_info(data: &Value, title: &str, artist: &str) -> Option<Info> {
    let m = data["results"].as_array()?.iter().find(|m| {
        matches(title, &m["trackName"]) && (artist.is_empty() || matches(artist, &m["artistName"]))
    })?;
    Some(Info {
        image: string(&m["artworkUrl100"]).map(|url| url.replace("100x100bb", "600x600bb")),
        album: string(&m["collectionName"]),
        link: string(&m["trackViewUrl"]),
        service: Some("Apple Music".into()),
        ..Default::default()
    })
}

async fn music(c: &Client, title: &str, artist: &str) -> Result<Info> {
    let term = format!("{artist} {title}");
    if let Ok(data) = response(c.get("https://itunes.apple.com/search").query(&[
        ("term", term.trim()),
        ("entity", "song"),
        ("limit", "10"),
    ]))
    .await
        && let Some(info) = apple_info(&data, title, artist)
    {
        return Ok(info);
    }
    let data = response(c.get("https://musicbrainz.org/ws/2/recording/").query(&[
        ("query", term.trim()),
        ("fmt", "json"),
        ("limit", "5"),
    ]))
    .await?;
    for m in data["recordings"].as_array().into_iter().flatten() {
        if !matches(title, &m["title"])
            || (!artist.is_empty() && !matches(artist, &m["artist-credit"][0]["name"]))
        {
            continue;
        }
        let release = &m["releases"][0];
        if let Some(id) = release["id"].as_str() {
            return Ok(Info {
                image: Some(format!(
                    "https://coverartarchive.org/release/{id}/front-500"
                )),
                album: string(&release["title"]),
                link: Some(format!("https://musicbrainz.org/release/{id}")),
                service: Some("MusicBrainz".into()),
                ..Default::default()
            });
        }
    }
    Ok(Info::default())
}

async fn tmdb(
    c: &Client,
    api_key: &str,
    title: &str,
    tv: bool,
    date: Option<u32>,
) -> Result<Option<Info>> {
    let (kind, name, released, filter) = if tv {
        ("tv", "name", "first_air_date", "first_air_date_year")
    } else {
        ("movie", "title", "release_date", "year")
    };
    let mut req = c
        .get(format!("https://api.themoviedb.org/3/search/{kind}"))
        .query(&[("api_key", api_key), ("query", title)]);
    if let Some(y) = date {
        req = req.query(&[(filter, y)]);
    }
    let data = response(req).await?;
    for m in data["results"].as_array().into_iter().flatten() {
        if !matches(title, &m[name]) && !matches(title, &m[format!("original_{name}")]) {
            continue;
        }
        if let (Some(path), Some(id)) = (m["poster_path"].as_str(), m["id"].as_u64()) {
            return Ok(Some(Info {
                image: Some(format!("https://image.tmdb.org/t/p/w500{path}")),
                title: string(&m[name]),
                link: Some(format!("https://www.themoviedb.org/{kind}/{id}")),
                service: Some("TMDB".into()),
                year: year(&m[released]),
                ..Default::default()
            }));
        }
    }
    Ok(None)
}

async fn show(c: &Client, title: &str, date: Option<u32>, season: Option<u32>) -> Result<Info> {
    let data = response(
        c.get("https://api.tvmaze.com/search/shows")
            .query(&[("q", title)]),
    )
    .await?;
    for row in data.as_array().into_iter().flatten() {
        let m = &row["show"];
        if !matches(title, &m["name"]) || date.is_some_and(|y| year(&m["premiered"]) != Some(y)) {
            continue;
        }
        if m["type"] == "Animation"
            && m["language"] == "Japanese"
            && let Ok(Some(info)) = anime(c, title, season).await
        {
            return Ok(info);
        }
        return Ok(Info {
            image: string(&m["image"]["original"]).or_else(|| string(&m["image"]["medium"])),
            title: string(&m["name"]),
            link: string(&m["url"]),
            service: Some("TVmaze".into()),
            ..Default::default()
        });
    }
    Ok(Info::default())
}

pub async fn resolve(c: &Client, q: &Query) -> Result<Info> {
    match q {
        Query::Anime(title, season) => Ok(anime(c, title, *season).await?.unwrap_or_default()),
        Query::Music(title, artist) => music(c, title, artist).await,
        Query::Film(title, tv, date, season) => {
            if let Ok(api_key) = std::env::var("TMDB_API_KEY")
                && !api_key.trim().is_empty()
                && let Ok(Some(info)) = tmdb(c, &api_key, title, *tv, *date).await
            {
                return Ok(info);
            }
            if *tv {
                show(c, title, *date, *season).await
            } else {
                movie(c, title, *date).await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specific_matches_only() {
        let data = json!({"data":{"Page":{"media":[
          {"title":{"english":"Example Season 2"},"episodes":12,"siteUrl":"https://anilist.co/anime/2"},
          {"title":{"english":"Example: A Story"},"synonyms":["Example"],"episodes":24,"siteUrl":"https://anilist.co/anime/1"}
        ]}}});
        assert_eq!(
            anime_info(&data, "Example", None).unwrap().episodes,
            Some(24)
        );
        assert_eq!(
            anime_info(&data, "Example", Some(2)).unwrap().episodes,
            Some(12)
        );
        assert!(anime_info(&data, "Example", Some(3)).is_none());
        let films = json!({"metas":[{"name":"Dune","id":"tt1160419","releaseInfo":"2021"},{"name":"Dune","id":"tt0087182","releaseInfo":"1984"}]});
        assert_eq!(
            movie_info(&films, "Dune", Some(1984))
                .unwrap()
                .link
                .as_deref(),
            Some("https://www.imdb.com/title/tt0087182/")
        );
        assert!(movie_info(&films, "Dune", Some(1999)).is_none());
        let tracks = json!({"results":[{"trackName":"Song","artistName":"Artist","artworkUrl100":"https://example.com/100x100bb.jpg"}]});
        assert!(apple_info(&tracks, "Song", "Other").is_none());
        assert_eq!(
            apple_info(&tracks, "Song", "Artist")
                .unwrap()
                .image
                .as_deref(),
            Some("https://example.com/600x600bb.jpg")
        );
    }

    #[tokio::test]
    #[ignore = "contacts public metadata catalogs"]
    async fn live_catalogs() {
        let c = Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .user_agent("AIO-RPC/0.1 (desktop presence)")
            .build()
            .unwrap();
        let results = [
            (
                "AniList",
                anime(&c, "Frieren", None)
                    .await
                    .map(Option::unwrap_or_default),
            ),
            ("IMDb", movie(&c, "Arrival", Some(2016)).await),
            ("TVmaze", show(&c, "Severance", None, Some(1)).await),
            ("Apple Music", music(&c, "One More Time", "Daft Punk").await),
        ];
        let mut failures = Vec::new();
        for (service, result) in results {
            if !result.as_ref().is_ok_and(|info| {
                info.service.as_deref() == Some(service)
                    && info.image.is_some()
                    && info.link.is_some()
            }) {
                failures.push(format!("{service} {result:?}"));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
