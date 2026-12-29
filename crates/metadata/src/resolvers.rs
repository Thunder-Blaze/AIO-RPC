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
fn https_str(s: &str) -> Option<String> {
    if s.chars().count() > 512 || s.chars().any(char::is_control) {
        return None;
    }
    let u = reqwest::Url::parse(s).ok()?;
    (u.scheme() == "https" && u.has_host() && u.username().is_empty() && u.password().is_none())
        .then(|| s.to_owned())
}
fn https_value(v: &Value) -> Option<String> {
    v.as_str().and_then(https_str)
}
fn env_key(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}
fn valid_imdb_id(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}
fn year(v: &Value) -> Option<u32> {
    v.as_str()?.get(..4)?.parse().ok()
}
fn key(s: &str) -> String {
    s.replace(['™', '®', '©'], "")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn matches(title: &str, candidate: &Value) -> bool {
    let want = key(title);
    !want.is_empty() && candidate.as_str().is_some_and(|s| key(s) == want)
}
fn artist_segments(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace(" featuring ", "\n")
        .replace(" feat. ", "\n")
        .replace(" ft. ", "\n")
        .replace(['/', ',', ';', '&'], "\n")
        .split('\n')
        .map(key)
        .filter(|seg| seg.chars().count() >= 2)
        .collect()
}
fn artist_matches(want: &str, candidate: &str) -> bool {
    let want_k = key(want);
    let cand_k = key(candidate);
    if want_k.is_empty() || cand_k.is_empty() {
        return false;
    }
    want_k == cand_k
        || artist_segments(want).iter().any(|s| s == &cand_k)
        || artist_segments(candidate).iter().any(|s| s == &want_k)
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

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c,
            '\u{3040}'..='\u{30ff}' | // Hiragana & Katakana
            '\u{4e00}'..='\u{9fff}' | // CJK Unified Ideographs
            '\u{3400}'..='\u{4dbf}' | // CJK Extension A
            '\u{ac00}'..='\u{d7af}'   // Hangul
        )
    })
}
fn alias_rank(aliases: impl IntoIterator<Item = String>, title: &str, season: Option<u32>) -> u8 {
    let target = key(title);
    if target.is_empty() {
        return 0;
    }
    let mut score = 0;
    for alias in aliases {
        let normalized = key(&alias);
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
        score = score.max(rank);
    }
    score
}

fn kitsu_info(data: &Value, title: &str, season: Option<u32>) -> Option<Info> {
    let mut best = None;
    let mut score = 0;
    for m in data["data"].as_array()? {
        let attr = &m["attributes"];
        let mut aliases = Vec::new();
        if let Some(obj) = attr["titles"].as_object() {
            aliases.extend(obj.values().filter_map(|v| v.as_str().map(str::to_owned)));
        }
        aliases.extend(attr["canonicalTitle"].as_str().map(str::to_owned));
        aliases.extend(
            attr["abbreviatedTitles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned)),
        );
        let rank = alias_rank(aliases, title, season);
        if rank > score {
            best = Some(attr);
            score = rank;
        }
    }
    let attr = best?;
    let slug = attr["slug"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))?;
    Some(Info {
        title: string(&attr["titles"]["en"])
            .or_else(|| string(&attr["titles"]["en_jp"]))
            .or_else(|| string(&attr["canonicalTitle"])),
        image: https_value(&attr["posterImage"]["large"])
            .or_else(|| https_value(&attr["posterImage"]["original"])),
        link: https_str(&format!("https://kitsu.io/anime/{slug}")),
        service: Some("Kitsu".into()),
        episodes: attr["episodeCount"].as_u64(),
        ..Default::default()
    })
}

async fn kitsu(c: &Client, title: &str, season: Option<u32>) -> Result<Option<Info>> {
    let search = match season {
        Some(n) if n > 1 => format!("{title} Season {n}"),
        _ => title.to_owned(),
    };
    let data = response(
        c.get("https://kitsu.io/api/edge/anime")
            .query(&[("filter[text]", search.as_str()), ("page[limit]", "5")]),
    )
    .await?;
    Ok(kitsu_info(&data, title, season))
}

fn jikan_info(data: &Value, title: &str, season: Option<u32>) -> Option<Info> {
    let mut best = None;
    let mut score = 0;
    for m in data["data"].as_array()? {
        let mut aliases = Vec::new();
        for f in ["title", "title_english", "title_japanese"] {
            aliases.extend(m[f].as_str().map(str::to_owned));
        }
        for arr in ["titles", "title_synonyms"] {
            if let Some(items) = m[arr].as_array() {
                for item in items {
                    aliases.extend(
                        item.as_str()
                            .or_else(|| item["title"].as_str())
                            .map(str::to_owned),
                    );
                }
            }
        }
        let rank = alias_rank(aliases, title, season);
        if rank > score {
            best = Some(m);
            score = rank;
        }
    }
    let m = best?;
    let link = https_value(&m["url"]).filter(|u| u.starts_with("https://myanimelist.net/"))?;
    Some(Info {
        title: string(&m["title_english"]).or_else(|| string(&m["title"])),
        image: https_value(&m["images"]["jpg"]["large_image_url"])
            .or_else(|| https_value(&m["images"]["jpg"]["image_url"])),
        link: Some(link),
        service: Some("MyAnimeList".into()),
        episodes: m["episodes"].as_u64(),
        ..Default::default()
    })
}

async fn jikan(c: &Client, title: &str, season: Option<u32>) -> Result<Option<Info>> {
    let search = match season {
        Some(n) if n > 1 => format!("{title} Season {n}"),
        _ => title.to_owned(),
    };
    let data = response(
        c.get("https://api.jikan.moe/v4/anime")
            .query(&[("q", search.as_str()), ("limit", "5")]),
    )
    .await?;
    Ok(jikan_info(&data, title, season))
}

async fn anime(c: &Client, title: &str, season: Option<u32>) -> Result<Option<Info>> {
    let search = match season {
        Some(n) if n > 1 => format!("{title} Season {n}"),
        _ => title.to_owned(),
    };
    if let Ok(data) = response(
        c.post("https://graphql.anilist.co")
            .json(&json!({"query":ANIME_SEARCH,"variables":{"title":search}})),
    )
    .await
        && let Some(info) = anime_info(&data, title, season)
    {
        return Ok(Some(info));
    }
    if let Ok(Some(info)) = kitsu(c, title, season).await {
        return Ok(Some(info));
    }
    Ok(jikan(c, title, season).await.ok().flatten())
}

fn movie_info(data: &Value, title: &str, date: Option<u32>) -> Option<Info> {
    let m = data["metas"].as_array()?.iter().find(|m| {
        matches(title, &m["name"]) && date.is_none_or(|y| year(&m["releaseInfo"]) == Some(y))
    })?;
    let id = m["id"].as_str()?;
    if !valid_imdb_id(id) {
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

fn omdb_info(data: &Value, title: &str) -> Option<Info> {
    if data["Response"].as_str() != Some("True") || !matches(title, &data["Title"]) {
        return None;
    }
    let id = data["imdbID"].as_str()?;
    if !valid_imdb_id(id) {
        return None;
    }
    let image = data["Poster"]
        .as_str()
        .filter(|s| *s != "N/A")
        .and_then(https_str);
    Some(Info {
        image,
        title: string(&data["Title"]),
        link: Some(format!("https://www.imdb.com/title/{id}/")),
        service: Some("IMDb".into()),
        year: year(&data["Year"]),
        ..Default::default()
    })
}

async fn omdb(
    c: &Client,
    api_key: &str,
    title: &str,
    tv: bool,
    date: Option<u32>,
) -> Result<Option<Info>> {
    let mut req = c.get("https://www.omdbapi.com/").query(&[
        ("apikey", api_key),
        ("t", title),
        ("type", if tv { "series" } else { "movie" }),
    ]);
    if let Some(y) = date {
        req = req.query(&[("y", y)]);
    }
    let data = response(req).await?;
    Ok(omdb_info(&data, title))
}

async fn cinemeta(c: &Client, kind: &str, title: &str, date: Option<u32>) -> Result<Info> {
    let mut url = reqwest::Url::parse(&format!("https://v3-cinemeta.strem.io/catalog/{kind}/top"))?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid catalog base"))?
        .push(&format!("search={title}.json"));
    let data = response(c.get(url)).await?;
    Ok(movie_info(&data, title, date).unwrap_or_default())
}

async fn movie(c: &Client, title: &str, date: Option<u32>) -> Result<Info> {
    cinemeta(c, "movie", title, date).await
}

fn itunes_movie_info(data: &Value, title: &str, date: Option<u32>) -> Option<Info> {
    let m = data["results"].as_array()?.iter().find(|m| {
        matches(title, &m["trackName"]) && date.is_none_or(|y| year(&m["releaseDate"]) == Some(y))
    })?;
    let image = string(&m["artworkUrl100"])
        .map(|url| url.replace("100x100bb", "600x600bb"))
        .and_then(|url| https_str(&url));
    let link = https_value(&m["trackViewUrl"]);
    if image.is_none() && link.is_none() {
        return None;
    }
    Some(Info {
        image,
        title: string(&m["trackName"]),
        link,
        service: Some("Apple TV".into()),
        year: year(&m["releaseDate"]),
        ..Default::default()
    })
}

async fn itunes_movie(c: &Client, title: &str, date: Option<u32>) -> Result<Option<Info>> {
    let data = response(c.get("https://itunes.apple.com/search").query(&[
        ("term", title),
        ("entity", "movie"),
        ("limit", "10"),
    ]))
    .await?;
    Ok(itunes_movie_info(&data, title, date))
}

fn apple_info(data: &Value, title: &str, artist: &str) -> Option<Info> {
    let m = data["results"].as_array()?.iter().find(|m| {
        matches(title, &m["trackName"])
            && (artist.is_empty()
                || m["artistName"]
                    .as_str()
                    .is_some_and(|a| artist_matches(artist, a)))
    })?;
    Some(Info {
        image: string(&m["artworkUrl100"])
            .map(|url| url.replace("100x100bb", "600x600bb"))
            .and_then(|url| https_str(&url)),
        album: string(&m["collectionName"]),
        link: https_value(&m["trackViewUrl"]),
        service: Some("Apple Music".into()),
        ..Default::default()
    })
}

fn deezer_info(data: &Value, title: &str, artist: &str) -> Option<Info> {
    data["data"].as_array()?.iter().find_map(|m| {
        if !matches(title, &m["title"])
            || (!artist.is_empty()
                && !m["artist"]["name"]
                    .as_str()
                    .is_some_and(|a| artist_matches(artist, a)))
        {
            return None;
        }
        let link = https_value(&m["link"]).filter(|u| u.starts_with("https://www.deezer.com/"))?;
        let image =
            https_value(&m["album"]["cover_xl"]).or_else(|| https_value(&m["album"]["cover_big"]));
        Some(Info {
            image,
            album: string(&m["album"]["title"]),
            link: Some(link),
            service: Some("Deezer".into()),
            ..Default::default()
        })
    })
}

async fn deezer(c: &Client, title: &str, artist: &str) -> Result<Option<Info>> {
    let term = format!("{artist} {title}");
    let data = response(
        c.get("https://api.deezer.com/search")
            .query(&[("q", term.trim()), ("limit", "10")]),
    )
    .await?;
    Ok(deezer_info(&data, title, artist))
}

fn musicbrainz_info(data: &Value, title: &str, artist: &str) -> Option<Info> {
    for m in data["recordings"].as_array()? {
        let title_ok = matches(title, &m["title"])
            || m["aliases"]
                .as_array()
                .is_some_and(|aliases| aliases.iter().any(|a| matches(title, &a["name"])));
        let artist_ok = artist.is_empty()
            || m["artist-credit"].as_array().is_some_and(|credits| {
                credits.iter().any(|c| {
                    c["name"]
                        .as_str()
                        .or_else(|| c["artist"]["name"].as_str())
                        .is_some_and(|a| artist_matches(artist, a))
                })
            });
        if !title_ok || !artist_ok {
            continue;
        }
        let releases = m["releases"].as_array()?;
        let release = releases
            .iter()
            .find(|r| {
                r["status"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("official"))
                    && r["id"].as_str().is_some()
            })
            .or_else(|| releases.iter().find(|r| r["id"].as_str().is_some()));
        if let Some(release) = release
            && let Some(id) = release["id"].as_str()
            && !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Some(Info {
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
    None
}

fn discogs_info(data: &Value, title: &str, artist: &str) -> Option<Info> {
    data["results"].as_array()?.iter().find_map(|m| {
        let full = m["title"].as_str()?;
        let (cand_artist, cand_title) = full
            .split_once(" - ")
            .map(|(a, t)| (a.trim(), t.trim()))
            .unwrap_or(("", full));
        if key(cand_title) != key(title)
            || (!artist.is_empty() && !cand_artist.is_empty() && !artist_matches(artist, cand_artist))
        {
            return None;
        }
        let image = https_value(&m["cover_image"])
            .filter(|u| !u.ends_with("spacer.gif"));
        let resource = m["resource_url"].as_str().unwrap_or_default();
        let link = m["uri"]
            .as_str()
            .and_then(|uri| {
                let path = if uri.starts_with('/') {
                    uri.to_owned()
                } else {
                    format!("/{uri}")
                };
                https_str(&format!("https://www.discogs.com{path}"))
            })
            .or_else(|| {
                resource
                    .rsplit('/')
                    .next()
                    .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|id| https_str(&format!("https://www.discogs.com/release/{id}")))
            })?;
        Some(Info {
            image,
            link: Some(link),
            service: Some("Discogs".into()),
            ..Default::default()
        })
    })
}

async fn discogs(c: &Client, token: &str, title: &str, artist: &str) -> Result<Option<Info>> {
    let term = format!("{artist} {title}");
    let data = response(
        c.get("https://api.discogs.com/database/search")
            .header("Authorization", format!("Discogs token={token}"))
            .query(&[("q", term.trim()), ("type", "release"), ("per_page", "5")]),
    )
    .await?;
    Ok(discogs_info(&data, title, artist))
}

async fn music(c: &Client, title: &str, artist: &str) -> Result<Info> {
    let term = format!("{artist} {title}");
    let query = term.trim();
    if let Ok(data) = response(c.get("https://itunes.apple.com/search").query(&[
        ("term", query),
        ("entity", "song"),
        ("limit", "10"),
    ]))
    .await
        && let Some(info) = apple_info(&data, title, artist)
    {
        return Ok(info);
    }
    if has_cjk(query) {
        for country in ["JP", "CN", "KR"] {
            if let Ok(data) = response(c.get("https://itunes.apple.com/search").query(&[
                ("term", query),
                ("entity", "song"),
                ("country", country),
                ("limit", "10"),
            ]))
            .await
                && let Some(info) = apple_info(&data, title, artist)
            {
                return Ok(info);
            }
        }
    }
    if let Ok(Some(info)) = deezer(c, title, artist).await {
        return Ok(info);
    }
    if let Ok(data) = response(c.get("https://musicbrainz.org/ws/2/recording/").query(&[
        ("query", query),
        ("fmt", "json"),
        ("limit", "5"),
    ]))
    .await
        && let Some(info) = musicbrainz_info(&data, title, artist)
    {
        return Ok(info);
    }
    if let Some(token) = env_key("DISCOGS_TOKEN")
        && let Ok(Some(info)) = discogs(c, &token, title, artist).await
    {
        return Ok(info);
    }
    Ok(Info::default())
}

fn steam_info_for_id(id: u64, title: Option<String>) -> Info {
    Info {
        image: Some(format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"
        )),
        title,
        link: Some(format!("https://store.steampowered.com/app/{id}/")),
        service: Some("Steam".into()),
        ..Default::default()
    }
}

fn steam_game_info(data: &Value, title: &str) -> Option<Info> {
    let item = data["items"].as_array()?.iter().find(|m| {
        m["type"].as_str().is_none_or(|t| t == "app") && matches(title, &m["name"])
    })?;
    let id = item["id"].as_u64().filter(|&id| id > 0)?;
    Some(steam_info_for_id(id, string(&item["name"])))
}

async fn steam_game(c: &Client, title: &str) -> Result<Option<Info>> {
    let data = response(
        c.get("https://store.steampowered.com/api/storesearch/")
            .query(&[("term", title), ("l", "english"), ("cc", "US")]),
    )
    .await?;
    Ok(steam_game_info(&data, title))
}

fn rawg_info(data: &Value, title: &str) -> Option<Info> {
    for m in data["results"].as_array()? {
        if !matches(title, &m["name"]) {
            continue;
        }
        let image = https_value(&m["background_image"]);
        let link = m["slug"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
            .and_then(|slug| https_str(&format!("https://rawg.io/games/{slug}")));
        if image.is_some() || link.is_some() {
            return Some(Info {
                image,
                title: string(&m["name"]),
                link,
                service: Some("RAWG".into()),
                year: year(&m["released"]),
                ..Default::default()
            });
        }
    }
    None
}

async fn rawg(c: &Client, api_key: &str, title: &str) -> Result<Option<Info>> {
    let data = response(c.get("https://api.rawg.io/api/games").query(&[
        ("key", api_key),
        ("search", title),
        ("page_size", "5"),
    ]))
    .await?;
    Ok(rawg_info(&data, title))
}

fn steamgriddb_image(data: &Value) -> Option<String> {
    if data["success"].as_bool() == Some(false) {
        return None;
    }
    data["data"]
        .as_array()?
        .iter()
        .find_map(|item| https_value(&item["url"]))
}

async fn steamgriddb_grid(c: &Client, api_key: &str, kind: &str, id: u64) -> Result<Option<String>> {
    let data = response(
        c.get(format!("https://www.steamgriddb.com/api/v2/grids/{kind}/{id}"))
            .bearer_auth(api_key)
            .query(&[("dimensions", "600x900,460x215,920x430")]),
    )
    .await?;
    Ok(steamgriddb_image(&data))
}

async fn steamgriddb_search(c: &Client, api_key: &str, title: &str) -> Result<Option<Info>> {
    let mut url = reqwest::Url::parse("https://www.steamgriddb.com/api/v2/search/autocomplete")?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid catalog base"))?
        .push(title);
    let data = response(c.get(url).bearer_auth(api_key)).await?;
    if data["success"].as_bool() == Some(false) {
        return Ok(None);
    }
    let Some(m) = data["data"]
        .as_array()
        .and_then(|arr| arr.iter().find(|m| matches(title, &m["name"])))
    else {
        return Ok(None);
    };
    let Some(id) = m["id"].as_u64().filter(|&id| id > 0) else {
        return Ok(None);
    };
    let image = steamgriddb_grid(c, api_key, "game", id).await?;
    if image.is_none() {
        return Ok(None);
    }
    Ok(Some(Info {
        image,
        title: string(&m["name"]),
        link: https_str(&format!("https://www.steamgriddb.com/game/{id}")),
        service: Some("SteamGridDB".into()),
        ..Default::default()
    }))
}

fn cheapshark_info(data: &Value, title: &str) -> Option<Info> {
    data.as_array()?.iter().find_map(|m| {
        if !matches(title, &m["external"]) {
            return None;
        }
        if let Some(steam_id) = m["steamAppID"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&id| id > 0)
        {
            return Some(steam_info_for_id(steam_id, string(&m["external"])));
        }
        let image = https_value(&m["thumb"])?;
        Some(Info {
            image: Some(image),
            title: string(&m["external"]),
            ..Default::default()
        })
    })
}

async fn cheapshark(c: &Client, title: &str) -> Result<Option<Info>> {
    let data = response(
        c.get("https://www.cheapshark.com/api/1.0/games")
            .query(&[("title", title), ("limit", "5")]),
    )
    .await?;
    Ok(cheapshark_info(&data, title))
}

fn gog_info(data: &Value, title: &str) -> Option<Info> {
    data["products"].as_array()?.iter().find_map(|m| {
        if m["productType"].as_str().is_some_and(|t| t != "game") || !matches(title, &m["title"]) {
            return None;
        }
        let link = https_value(&m["storeLink"]).filter(|u| u.starts_with("https://www.gog.com/"))?;
        let image = https_value(&m["coverHorizontal"])
            .or_else(|| https_value(&m["coverVertical"]));
        Some(Info {
            image,
            title: string(&m["title"]),
            link: Some(link),
            service: Some("GOG".into()),
            ..Default::default()
        })
    })
}

async fn gog(c: &Client, title: &str) -> Result<Option<Info>> {
    let like = format!("like:{title}");
    let data = response(
        c.get("https://catalog.gog.com/v1/catalog").query(&[
            ("query", like.as_str()),
            ("productType", "in:game"),
            ("limit", "5"),
        ]),
    )
    .await?;
    Ok(gog_info(&data, title))
}

fn igdb_record(m: &Value, title: &str, cover_id: Option<&str>) -> Option<Info> {
    if !matches(title, &m["name"]) {
        return None;
    }
    let slug = m["slug"].as_str().filter(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })?;
    let image = cover_id
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .and_then(|id| {
            https_str(&format!(
                "https://images.igdb.com/igdb/image/upload/t_cover_big/{id}.jpg"
            ))
        });
    Some(Info {
        image,
        title: string(&m["name"]),
        link: https_str(&format!("https://www.igdb.com/games/{slug}")),
        service: Some("IGDB".into()),
        ..Default::default()
    })
}

fn igdb_info(data: &Value, title: &str) -> Option<Info> {
    data.as_array()?
        .iter()
        .find_map(|m| igdb_record(m, title, m["cover"]["image_id"].as_str()))
}

// GameDB's original-title index uses the first two characters, including a
// special one-letter bucket for titles like "A Short Hike".
fn gamedb_bucket(title: &str) -> String {
    let mut chars = title.trim().chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) if a.is_alphanumeric() && b.is_alphanumeric() => {
            format!("{a}{b}").to_lowercase()
        }
        (Some(a), Some(' ')) if a.is_alphanumeric() => a.to_lowercase().collect(),
        _ => "@".into(),
    }
}

fn gamedb_id(index: &Value, title: &str) -> Option<u64> {
    let want = key(title);
    if want.is_empty() {
        return None;
    }
    let mut hits = index
        .as_object()?
        .iter()
        .filter(|(_, row)| row["name"].as_str().is_some_and(|name| key(name) == want));
    let id = hits.next()?.0.parse::<u64>().ok()?;
    (id > 0 && hits.next().is_none()).then_some(id)
}

fn gamedb_info(record: &Value, title: &str, id: u64) -> Option<Info> {
    if record["id"].as_u64()? != id {
        return None;
    }
    let cover = record["cover"]["url"]
        .as_str()?
        .trim_start_matches("https:")
        .strip_prefix("//images.igdb.com/igdb/image/upload/t_thumb/")?
        .strip_suffix(".jpg")?;
    let info = igdb_record(record, title, Some(cover))?;
    // Leave the App Store fallback available for incomplete records.
    (info.image.is_some() && info.link.is_some()).then_some(info)
}

async fn gamedb(c: &Client, title: &str) -> Result<Option<Info>> {
    const BASE: &str = "https://app.lizardbyte.dev/GameDB";
    let bucket = gamedb_bucket(title);
    let index = response(c.get(format!("{BASE}/buckets/{bucket}.json"))).await?;
    let Some(id) = gamedb_id(&index, title) else {
        return Ok(None);
    };
    let record = response(c.get(format!("{BASE}/games/{id}.json"))).await?;
    Ok(gamedb_info(&record, title, id))
}

async fn igdb(c: &Client, client_id: &str, token: &str, title: &str) -> Result<Option<Info>> {
    let escaped = title.replace('\\', "\\\\").replace('"', "\\\"");
    let body = format!("search \"{escaped}\"; fields name,slug,cover.image_id; limit 5;");
    let data = response(
        c.post("https://api.igdb.com/v4/games")
            .header("Client-ID", client_id)
            .bearer_auth(token)
            .body(body),
    )
    .await?;
    Ok(igdb_info(&data, title))
}

fn itunes_game_info(data: &Value, title: &str) -> Option<Info> {
    data["results"].as_array()?.iter().find_map(|m| {
        if m["primaryGenreName"].as_str() != Some("Games") || !matches(title, &m["trackName"]) {
            return None;
        }
        let image = https_value(&m["artworkUrl512"]).or_else(|| {
            string(&m["artworkUrl100"])
                .map(|url| url.replace("100x100bb", "512x512bb"))
                .and_then(|url| https_str(&url))
        });
        let link = https_value(&m["trackViewUrl"]);
        if image.is_none() && link.is_none() {
            return None;
        }
        Some(Info {
            image,
            title: string(&m["trackName"]),
            link,
            service: Some("App Store".into()),
            year: year(&m["releaseDate"]),
            ..Default::default()
        })
    })
}

async fn itunes_game(c: &Client, title: &str) -> Result<Option<Info>> {
    let data = response(c.get("https://itunes.apple.com/search").query(&[
        ("term", title),
        ("entity", "software"),
        ("limit", "5"),
    ]))
    .await?;
    Ok(itunes_game_info(&data, title))
}

fn wikipedia_game_info(data: &Value, title: &str) -> Option<Info> {
    if data["type"].as_str() != Some("standard") || !matches(title, &data["title"]) {
        return None;
    }
    let desc = data["description"].as_str()?.to_ascii_lowercase();
    if !desc.contains("video game") && !desc.contains("game") {
        return None;
    }
    let image = https_value(&data["originalimage"]["source"])
        .or_else(|| https_value(&data["thumbnail"]["source"]));
    let link = https_value(&data["content_urls"]["desktop"]["page"])
        .filter(|u| u.starts_with("https://en.wikipedia.org/wiki/"));
    if image.is_none() && link.is_none() {
        return None;
    }
    Some(Info {
        image,
        title: string(&data["title"]),
        link,
        service: Some("Wikipedia".into()),
        ..Default::default()
    })
}

async fn wikipedia_game(c: &Client, title: &str) -> Result<Option<Info>> {
    let mut url = reqwest::Url::parse("https://en.wikipedia.org/api/rest_v1/page/summary")?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid catalog base"))?
        .push(&title.replace(' ', "_"));
    let data = response(c.get(url)).await?;
    Ok(wikipedia_game_info(&data, title))
}

async fn game(c: &Client, title: &str, steam_id: Option<u32>) -> Result<Info> {
    let sgdb_key = env_key("STEAMGRIDDB_API_KEY");
    if let Some(id) = steam_id {
        let mut info = steam_info_for_id(u64::from(id), None);
        if let Some(api_key) = sgdb_key.as_deref()
            && let Ok(Some(img)) = steamgriddb_grid(c, api_key, "steam", u64::from(id)).await
        {
            info.image = Some(img);
        }
        return Ok(info);
    }
    let mut info = steam_game(c, title)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    if info.link.is_none()
        && let Ok(Some(cs_match)) = cheapshark(c, title).await
    {
        if cs_match.link.is_some() {
            info = cs_match;
        } else if info.image.is_none() {
            info.image = cs_match.image;
        }
    }
    if info.link.is_none()
        && let Ok(Some(gog_match)) = gog(c, title).await
    {
        info = gog_match;
    }
    if info.link.is_none()
        && let Ok(Some(db_match)) = gamedb(c, title).await
    {
        info = db_match;
    }
    if info.link.is_none()
        && let Ok(Some(app_match)) = itunes_game(c, title).await
    {
        info = app_match;
    }
    if info.image.is_none()
        && info.link.is_none()
        && let Some(api_key) = env_key("RAWG_API_KEY")
        && let Ok(Some(rawg_match)) = rawg(c, &api_key, title).await
    {
        info = rawg_match;
    }
    if info.link.is_none()
        && let (Some(client_id), Some(token)) =
            (env_key("IGDB_CLIENT_ID"), env_key("IGDB_ACCESS_TOKEN"))
        && let Ok(Some(igdb_match)) = igdb(c, &client_id, &token, title).await
    {
        info = igdb_match;
    }
    if info.image.is_none()
        && let Some(api_key) = sgdb_key.as_deref()
        && let Ok(Some(sgdb_match)) = steamgriddb_search(c, api_key, title).await
    {
        info.image = sgdb_match.image;
        if info.link.is_none() {
            info.link = sgdb_match.link;
            info.service = sgdb_match.service;
        }
    }
    if info.link.is_none()
        && let Ok(Some(wiki_match)) = wikipedia_game(c, title).await
    {
        if info.image.is_none() {
            info.image = wiki_match.image;
        }
        info.link = wiki_match.link;
        info.service = wiki_match.service;
    }
    Ok(info)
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

async fn text_response(req: reqwest::RequestBuilder, max_bytes: usize) -> Result<String> {
    let mut r = req.send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= max_bytes, "response too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8(bytes)?)
}
fn valid_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn youtube_info_for_id(id: &str, title: Option<String>) -> Option<Info> {
    if !valid_youtube_id(id) {
        return None;
    }
    Some(Info {
        image: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
        title,
        link: Some(format!("https://www.youtube.com/watch?v={id}")),
        service: Some("YouTube".into()),
        ..Default::default()
    })
}
fn youtube_api_info(data: &Value, title: &str, channel: &str) -> Option<Info> {
    data["items"].as_array()?.iter().find_map(|item| {
        let id = item["id"]["videoId"].as_str()?;
        let snippet = &item["snippet"];
        if !matches(title, &snippet["title"])
            || !snippet["channelTitle"]
                .as_str()
                .is_some_and(|c| artist_matches(channel, c))
        {
            return None;
        }
        youtube_info_for_id(id, string(&snippet["title"]))
    })
}
fn runs_text(v: &Value) -> Option<String> {
    v["simpleText"].as_str().map(str::to_owned).or_else(|| {
        let parts: Vec<_> = v["runs"]
            .as_array()?
            .iter()
            .filter_map(|r| r["text"].as_str())
            .collect();
        (!parts.is_empty()).then(|| parts.concat())
    })
}
fn youtube_search_info(data: &Value, title: &str, channel: &str) -> Option<Info> {
    let sections = data["contents"]["twoColumnSearchResultsRenderer"]["primaryContents"]
        ["sectionListRenderer"]["contents"]
        .as_array()?;
    for section in sections {
        let Some(items) = section["itemSectionRenderer"]["contents"].as_array() else {
            continue;
        };
        for item in items {
            let v = &item["videoRenderer"];
            let Some(id) = v["videoId"].as_str() else {
                continue;
            };
            let Some(cand_title) = runs_text(&v["title"]) else {
                continue;
            };
            let Some(cand_channel) =
                runs_text(&v["ownerText"]).or_else(|| runs_text(&v["longBylineText"]))
            else {
                continue;
            };
            if key(&cand_title) == key(title) && artist_matches(channel, &cand_channel) {
                return youtube_info_for_id(id, Some(cand_title));
            }
        }
    }
    None
}
fn extract_yt_initial_data(html: &str) -> Option<Value> {
    let rest = html.split_once("var ytInitialData = ")?.1;
    let json_text = rest.split_once(";</script>")?.0;
    serde_json::from_str(json_text).ok()
}
async fn youtube(c: &Client, title: &str, channel: &str) -> Result<Info> {
    let query = format!("{channel} {title}");
    if let Some(api_key) = env_key("YOUTUBE_API_KEY")
        && let Ok(data) = response(
            c.get("https://www.googleapis.com/youtube/v3/search")
                .query(&[
                    ("part", "snippet"),
                    ("type", "video"),
                    ("maxResults", "5"),
                    ("q", query.trim()),
                    ("key", api_key.as_str()),
                ]),
        )
        .await
        && let Some(info) = youtube_api_info(&data, title, channel)
    {
        return Ok(info);
    }
    let html = text_response(
        c.get("https://www.youtube.com/results")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
            )
            .query(&[("search_query", query.trim())]),
        4_000_000,
    )
    .await?;
    Ok(extract_yt_initial_data(&html)
        .and_then(|data| youtube_search_info(&data, title, channel))
        .unwrap_or_default())
}

pub async fn resolve(c: &Client, q: &Query) -> Result<Info> {
    match q {
        Query::Game(title, steam_id) => game(c, title, *steam_id).await,
        Query::Anime(title, season) => Ok(anime(c, title, *season).await?.unwrap_or_default()),
        Query::Music(title, artist) => music(c, title, artist).await,
        Query::YouTube(title, channel) => youtube(c, title, channel).await,
        Query::Film(title, tv, date, season) => {
            if let Some(api_key) = env_key("TMDB_API_KEY")
                && let Ok(Some(info)) = tmdb(c, &api_key, title, *tv, *date).await
            {
                return Ok(info);
            }
            let primary = if *tv {
                show(c, title, *date, *season).await
            } else {
                movie(c, title, *date).await
            };
            if let Ok(info) = &primary
                && (info.image.is_some() || info.link.is_some())
            {
                return primary;
            }
            if *tv {
                if let Ok(info) = cinemeta(c, "series", title, *date).await
                    && (info.image.is_some() || info.link.is_some())
                {
                    return Ok(info);
                }
            } else if let Ok(Some(info)) = itunes_movie(c, title, *date).await {
                return Ok(info);
            }
            if let Some(api_key) = env_key("OMDB_API_KEY")
                && let Ok(Some(info)) = omdb(c, &api_key, title, *tv, *date).await
            {
                return Ok(info);
            }
            primary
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

    #[test]
    fn game_and_fallback_parsers() {
        let steam = json!({"items":[
            {"type":"app","name":"Hades II","id":1145350},
            {"type":"app","name":"Hades™","id":1145360}
        ]});
        let hades = steam_game_info(&steam, "Hades").unwrap();
        assert_eq!(hades.service.as_deref(), Some("Steam"));
        assert_eq!(hades.title.as_deref(), Some("Hades™"));
        assert_eq!(
            hades.link.as_deref(),
            Some("https://store.steampowered.com/app/1145360/")
        );
        assert_eq!(
            hades.image.as_deref(),
            Some("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1145360/header.jpg")
        );
        assert!(steam_game_info(&steam, "Missing").is_none());

        let rawg_data = json!({"results":[
            {"name":"Elden Ring: Shadow","slug":"elden-ring-shadow","background_image":"https://media.rawg.io/1.jpg"},
            {"name":"Elden Ring®","slug":"elden-ring","released":"2022-02-25","background_image":"https://media.rawg.io/2.jpg"}
        ]});
        let er = rawg_info(&rawg_data, "Elden Ring").unwrap();
        assert_eq!(er.service.as_deref(), Some("RAWG"));
        assert_eq!(er.link.as_deref(), Some("https://rawg.io/games/elden-ring"));
        assert_eq!(er.image.as_deref(), Some("https://media.rawg.io/2.jpg"));
        assert!(rawg_info(&rawg_data, "Dark Souls").is_none());

        let sgdb = json!({"success":true,"data":[{"url":"http://insecure.example/1.png"},{"url":"https://cdn2.steamgriddb.com/grid/1.png"}]});
        assert_eq!(
            steamgriddb_image(&sgdb).as_deref(),
            Some("https://cdn2.steamgriddb.com/grid/1.png")
        );

        let dz = json!({"data":[
            {"title":"One More Time","link":"https://evil.example/track/1","artist":{"name":"Daft Punk"},"album":{"title":"Discovery","cover_xl":"https://e-cdns-images.dzcdn.net/1000.jpg"}},
            {"title":"One More Time","link":"https://www.deezer.com/track/3135556","artist":{"name":"Daft Punk"},"album":{"title":"Discovery","cover_xl":"http://insecure/1000.jpg","cover_big":"https://e-cdns-images.dzcdn.net/500.jpg"}}
        ]});
        let track = deezer_info(&dz, "One More Time", "Daft Punk").unwrap();
        assert_eq!(track.service.as_deref(), Some("Deezer"));
        assert_eq!(track.album.as_deref(), Some("Discovery"));
        assert_eq!(
            track.link.as_deref(),
            Some("https://www.deezer.com/track/3135556")
        );
        assert_eq!(
            track.image.as_deref(),
            Some("https://e-cdns-images.dzcdn.net/500.jpg")
        );
        assert!(deezer_info(&dz, "One More Time", "Other").is_none());

        let omdb_ok = json!({"Response":"True","Title":"Arrival","Year":"2016","imdbID":"tt2543164","Poster":"N/A"});
        let omdb_res = omdb_info(&omdb_ok, "Arrival").unwrap();
        assert_eq!(omdb_res.service.as_deref(), Some("IMDb"));
        assert_eq!(
            omdb_res.link.as_deref(),
            Some("https://www.imdb.com/title/tt2543164/")
        );
        assert_eq!(omdb_res.image, None);
        assert_eq!(omdb_res.year, Some(2016));
        assert!(omdb_info(&json!({"Response":"True","Title":"Arrival","imdbID":"bad"}), "Arrival").is_none());
        assert!(omdb_info(&json!({"Response":"False","Title":"Arrival","imdbID":"tt2543164"}), "Arrival").is_none());

        let kitsu_data = json!({"data":[{"attributes":{
            "slug":"sousou-no-frieren",
            "canonicalTitle":"Sousou no Frieren",
            "titles":{"en":"Frieren: Beyond Journey's End","en_jp":"Sousou no Frieren"},
            "abbreviatedTitles":["Frieren"],
            "episodeCount":28,
            "posterImage":{"large":"https://media.kitsu.app/poster.jpg"}
        }}]});
        let ki = kitsu_info(&kitsu_data, "Frieren", None).unwrap();
        assert_eq!(ki.service.as_deref(), Some("Kitsu"));
        assert_eq!(ki.episodes, Some(28));
        assert_eq!(ki.link.as_deref(), Some("https://kitsu.io/anime/sousou-no-frieren"));

        let jikan_data = json!({"data":[{"url":"https://myanimelist.net/anime/52991/Frieren","title":"Sousou no Frieren","title_english":"Frieren: Beyond Journey's End","title_synonyms":["Frieren"],"episodes":28,"images":{"jpg":{"large_image_url":"https://cdn.myanimelist.net/images/1.jpg"}}}]});
        let ji = jikan_info(&jikan_data, "Frieren", None).unwrap();
        assert_eq!(ji.service.as_deref(), Some("MyAnimeList"));
        assert_eq!(ji.episodes, Some(28));

        let cs_data = json!([{"external":"Hades","steamAppID":"1145360","thumb":"https://shared.fastly.steamstatic.com/t.jpg"}]);
        let cs = cheapshark_info(&cs_data, "Hades").unwrap();
        assert_eq!(cs.service.as_deref(), Some("Steam"));
        assert_eq!(cs.link.as_deref(), Some("https://store.steampowered.com/app/1145360/"));

        let gog_data = json!({"products":[
            {"productType":"dlc","title":"Cyberpunk 2077","storeLink":"https://www.gog.com/en/game/dlc","coverHorizontal":"https://images.gog-statics.com/dlc.jpg"},
            {"productType":"game","title":"Cyberpunk 2077","storeLink":"https://www.gog.com/en/game/cyberpunk_2077","coverHorizontal":"https://images.gog-statics.com/cp.jpg"}
        ]});
        let g = gog_info(&gog_data, "Cyberpunk 2077").unwrap();
        assert_eq!(g.service.as_deref(), Some("GOG"));
        assert_eq!(g.link.as_deref(), Some("https://www.gog.com/en/game/cyberpunk_2077"));

        let igdb_data = json!([{"name":"Hollow Knight","slug":"hollow-knight","cover":{"image_id":"co1rgi"}}]);
        let ig = igdb_info(&igdb_data, "Hollow Knight").unwrap();
        assert_eq!(ig.service.as_deref(), Some("IGDB"));
        assert_eq!(ig.image.as_deref(), Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co1rgi.jpg"));

        let discogs_data = json!({"results":[{"title":"Artist - Track","cover_image":"https://i.discogs.com/art.jpg","uri":"/release/12345-Artist-Track"}]});
        let dc = discogs_info(&discogs_data, "Track", "Artist").unwrap();
        assert_eq!(dc.service.as_deref(), Some("Discogs"));
        assert_eq!(dc.link.as_deref(), Some("https://www.discogs.com/release/12345-Artist-Track"));

        let itm = json!({"results":[{"trackName":"Arrival","releaseDate":"2016-11-11T08:00:00Z","artworkUrl100":"https://is1-ssl.mzstatic.com/100x100bb.jpg","trackViewUrl":"https://itunes.apple.com/movie/arrival/id1"}]});
        let mv = itunes_movie_info(&itm, "Arrival", Some(2016)).unwrap();
        assert_eq!(mv.service.as_deref(), Some("Apple TV"));
        assert_eq!(mv.image.as_deref(), Some("https://is1-ssl.mzstatic.com/600x600bb.jpg"));
        assert!(has_cjk("ハルジオン"));
        assert!(!has_cjk("One More Time"));

        let yt_api = json!({"items":[
            {"id":{"videoId":"bad"},"snippet":{"title":"Clip","channelTitle":"Chan"}},
            {"id":{"videoId":"Iwr1aLEDpe4"},"snippet":{"title":"Clip","channelTitle":"Other"}},
            {"id":{"videoId":"Iwr1aLEDpe4"},"snippet":{"title":"Clip","channelTitle":"Chan"}}
        ]});
        let yta = youtube_api_info(&yt_api, "Clip", "Chan").unwrap();
        assert_eq!(yta.service.as_deref(), Some("YouTube"));
        assert_eq!(
            yta.image.as_deref(),
            Some("https://i.ytimg.com/vi/Iwr1aLEDpe4/hqdefault.jpg")
        );
        assert_eq!(
            yta.link.as_deref(),
            Some("https://www.youtube.com/watch?v=Iwr1aLEDpe4")
        );

        let yt_html = json!({"contents":{"twoColumnSearchResultsRenderer":{"primaryContents":{"sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[
            {"videoRenderer":{"videoId":"01WEqntM1NI","title":{"runs":[{"text":"Sample Video"}]},"ownerText":{"runs":[{"text":"Wrong"}]}}},
            {"videoRenderer":{"videoId":"Iwr1aLEDpe4","title":{"runs":[{"text":"Sample Video"}]},"ownerText":{"runs":[{"text":"Crunchyroll"}]}}}
        ]}}]}}}}});
        let yts = youtube_search_info(&yt_html, "Sample Video", "Crunchyroll").unwrap();
        assert_eq!(
            yts.image.as_deref(),
            Some("https://i.ytimg.com/vi/Iwr1aLEDpe4/hqdefault.jpg")
        );
        assert!(youtube_search_info(&yt_html, "Sample Video", "Unknown").is_none());

        let app_data = json!({"results":[
            {"primaryGenreName":"Utilities","trackName":"Arknights","artworkUrl512":"https://is1-ssl.mzstatic.com/bad.jpg","trackViewUrl":"https://apps.apple.com/us/app/bad/id1"},
            {"primaryGenreName":"Games","trackName":"Arknights","artworkUrl512":"https://is1-ssl.mzstatic.com/ark.jpg","trackViewUrl":"https://apps.apple.com/us/app/arknights/id1464872022"}
        ]});
        let ak = itunes_game_info(&app_data, "Arknights").unwrap();
        assert_eq!(ak.service.as_deref(), Some("App Store"));
        assert_eq!(ak.image.as_deref(), Some("https://is1-ssl.mzstatic.com/ark.jpg"));

        let wiki_data = json!({
            "type":"standard","title":"Arknights","description":"2019 video game",
            "thumbnail":{"source":"https://upload.wikimedia.org/ak.png"},
            "content_urls":{"desktop":{"page":"https://en.wikipedia.org/wiki/Arknights"}}
        });
        let wk = wikipedia_game_info(&wiki_data, "Arknights").unwrap();
        assert_eq!(wk.service.as_deref(), Some("Wikipedia"));
        assert!(wikipedia_game_info(&json!({"type":"standard","title":"Arknights","description":"2019 film"}), "Arknights").is_none());
    }

    #[test]
    fn artist_and_musicbrainz_matching() {
        assert!(artist_matches(
            "澤野弘之 / SawanoHiroyuki[nZk]",
            "SawanoHiroyuki[nZk]"
        ));
        assert!(artist_matches("A feat. Artist", "Artist"));
        assert!(artist_matches("Artist", "Other & Artist"));
        assert!(!artist_matches("Artist", "Other"));

        let mb = json!({"recordings":[{
            "title":"Original Title",
            "aliases":[{"name":"Alt Title"}],
            "artist-credit":[{"name":"First"},{"name":"SawanoHiroyuki[nZk]"}],
            "releases":[
                {"id":"11111111-1111-1111-1111-111111111111","title":"Bootleg","status":"Bootleg"},
                {"id":"22222222-2222-2222-2222-222222222222","title":"Official Release","status":"Official"}
            ]
        }]});
        let info = musicbrainz_info(&mb, "Alt Title", "澤野弘之 / SawanoHiroyuki[nZk]").unwrap();
        assert_eq!(info.service.as_deref(), Some("MusicBrainz"));
        assert_eq!(info.album.as_deref(), Some("Official Release"));
        assert_eq!(
            info.link.as_deref(),
            Some("https://musicbrainz.org/release/22222222-2222-2222-2222-222222222222")
        );
    }

    #[test]
    fn gamedb_matches_unique_titles_and_rechecks_records() {
        assert_eq!(gamedb_bucket("Arknights"), "ar");
        assert_eq!(gamedb_bucket("A Short Hike"), "a");
        assert_eq!(gamedb_bucket("!Quest"), "@");
        let mut index = json!({"123395":{"name":"Arknights"}, "2":{"name":"Arknights: Endfield"}});
        assert_eq!(gamedb_id(&index, "ARKNIGHTS"), Some(123395));
        assert_eq!(gamedb_id(&index, "Ark"), None);
        index["3"] = json!({"name":"Arknights™"});
        assert_eq!(gamedb_id(&index, "Arknights"), None);
        let mut row = json!({"id":123395,"name":"Arknights","slug":"arknights",
            "cover":{"url":"//images.igdb.com/igdb/image/upload/t_thumb/co4uni.jpg"}});
        let info = gamedb_info(&row, "Arknights", 123395).unwrap();
        assert_eq!(
            info.image.as_deref(),
            Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co4uni.jpg")
        );
        assert_eq!(
            info.link.as_deref(),
            Some("https://www.igdb.com/games/arknights")
        );
        assert!(gamedb_info(&row, "Arknights", 2).is_none());
        assert!(gamedb_info(&row, "Arknights: Endfield", 123395).is_none());
        row["cover"]["url"] = json!("https://example.com/image.jpg");
        assert!(gamedb_info(&row, "Arknights", 123395).is_none());
        row["cover"] = Value::Null;
        assert!(gamedb_info(&row, "Arknights", 123395).is_none());
    }

    #[tokio::test]
    #[ignore = "contacts public metadata catalogs"]
    async fn live_catalogs() {
        let c = Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent(concat!(
                "AIO-RPC/",
                env!("CARGO_PKG_VERSION"),
                " (desktop presence)"
            ))
            .build()
            .unwrap();
        let results = [
            (
                &["AniList"][..],
                anime(&c, "Frieren", None)
                    .await
                    .map(Option::unwrap_or_default),
            ),
            (&["IMDb"][..], movie(&c, "Arrival", Some(2016)).await),
            (&["TVmaze"][..], show(&c, "Severance", None, Some(1)).await),
            (
                &["Steam"][..],
                steam_game(&c, "Hades").await.map(Option::unwrap_or_default),
            ),
            (
                &["Kitsu"][..],
                kitsu(&c, "Frieren", None)
                    .await
                    .map(Option::unwrap_or_default),
            ),
            (
                &["Steam"][..],
                cheapshark(&c, "Hades").await.map(Option::unwrap_or_default),
            ),
            (
                &["IGDB"][..],
                gamedb(&c, "Arknights").await.map(Option::unwrap_or_default),
            ),
            (
                &["App Store"][..],
                itunes_game(&c, "Arknights")
                    .await
                    .map(Option::unwrap_or_default),
            ),
            (
                &["Wikipedia"][..],
                wikipedia_game(&c, "Arknights")
                    .await
                    .map(Option::unwrap_or_default),
            ),
            (
                &["IMDb"][..],
                cinemeta(&c, "series", "Severance", Some(2022)).await,
            ),
            (
                &["Apple Music", "Deezer", "MusicBrainz"][..],
                music(&c, "ハルジオン", "YOASOBI").await,
            ),
            (
                &["YouTube"][..],
                youtube(
                    &c,
                    "Frieren: Beyond Journey's End | OFFICIAL TRAILER",
                    "Crunchyroll",
                )
                .await,
            ),
            (
                &["Apple Music", "Deezer", "MusicBrainz"][..],
                music(&c, "One More Time", "Daft Punk").await,
            ),
        ];
        let mut failures = Vec::new();
        for (services, result) in results {
            if !result.as_ref().is_ok_and(|info| {
                info.service
                    .as_deref()
                    .is_some_and(|s| services.contains(&s))
                    && info.image.is_some()
                    && info.link.is_some()
            }) {
                failures.push(format!("{services:?} {result:?}"));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
