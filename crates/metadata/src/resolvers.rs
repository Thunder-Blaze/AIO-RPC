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
    if let Ok(Some(info)) = deezer(c, title, artist).await {
        return Ok(info);
    }
    let data = response(c.get("https://musicbrainz.org/ws/2/recording/").query(&[
        ("query", term.trim()),
        ("fmt", "json"),
        ("limit", "5"),
    ]))
    .await?;
    Ok(musicbrainz_info(&data, title, artist).unwrap_or_default())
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
    let mut info = steam_game(c, title).await.ok().flatten().unwrap_or_default();
    if info.image.is_none()
        && info.link.is_none()
        && let Some(api_key) = env_key("RAWG_API_KEY")
        && let Ok(Some(rawg_match)) = rawg(c, &api_key, title).await
    {
        info = rawg_match;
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

pub async fn resolve(c: &Client, q: &Query) -> Result<Info> {
    match q {
        Query::Game(title, steam_id) => game(c, title, *steam_id).await,
        Query::Anime(title, season) => Ok(anime(c, title, *season).await?.unwrap_or_default()),
        Query::Music(title, artist) => music(c, title, artist).await,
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
                &["AniList"][..],
                anime(&c, "Frieren", None)
                    .await
                    .map(Option::unwrap_or_default),
            ),
            (&["IMDb"][..], movie(&c, "Arrival", Some(2016)).await),
            (&["TVmaze"][..], show(&c, "Severance", None, Some(1)).await),
            (
                &["Steam"][..],
                steam_game(&c, "Hades")
                    .await
                    .map(Option::unwrap_or_default),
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
