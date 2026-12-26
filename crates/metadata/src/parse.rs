use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub group: Option<String>,
    pub resolution: Option<String>,
    pub episode: Option<u32>,
    pub season: Option<u32>,
    pub year: Option<u32>,
    pub anime: bool,
}

macro_rules! pattern {
    ($name:ident,$pattern:literal) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("constant media pattern"));
    };
}
pattern!(GROUP, r"^\[([^\]]+)\]\s*");
pattern!(RES, r"(?i)\b(480p|720p|1080p|2160p|4k)\b");
pattern!(YEAR, r"\b((?:19|20)\d{2})\b");
pattern!(
    EP,
    r"(?i)(?:\bs(?:eason)?\s*(\d{1,2})\s*[-:]?\s*e(?:p(?:isode)?)?\s*|\b(?:ep(?:isode)?|e)\s*[-:#]?\s*|\s[-–—]\s)(\d{1,4})(?:v\d+)?\b"
);
pattern!(
    BARE_EP,
    r"(?i)\s\[?(\d{1,3})(?:v\d+)?\]?\s*(?:\[[^\]]+\]\s*)*$"
);
pattern!(
    ANIME_SUFFIX,
    r"(?i)\s+[\[(]?(?:english\s+)?(?:subbed|dubbed|sub|dub|dual audio)[\])]?\s*$"
);
pattern!(
    EXT,
    r"(?i)\.(mkv|mp4|m4v|webm|avi|mov|ts|flac|mp3|ogg|wav|m4a|opus)$"
);
pattern!(TAGS, r"\[[^\]]*\]|\([^)]*\)");

pub fn parse(filename: &str) -> Media {
    let base = filename.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = EXT.replace(base, "").replace(['.', '_'], " ");
    let group = GROUP.captures(&name).map(|c| c[1].to_owned());
    let resolution = RES.find(&name).map(|m| m.as_str().to_owned());
    let year = YEAR
        .find_iter(&name)
        .find(|m| m.start() > 0)
        .and_then(|m| m.as_str().parse().ok());
    let stripped = GROUP.replace(&name, "");
    let mut end = stripped.len();
    let mut episode = None;
    let mut season = None;
    if let Some(c) = EP.captures(&stripped)
        && !YEAR.is_match(&c[2])
    {
        episode = c[2].parse().ok();
        season = c.get(1).and_then(|s| s.as_str().parse().ok());
        end = c.get(0).unwrap().start();
    } else if group.is_some()
        && let Some(c) = BARE_EP.captures(&stripped)
    {
        episode = c[1].parse().ok();
        end = c.get(0).unwrap().start();
    }
    for m in RES.find_iter(&stripped).chain(YEAR.find_iter(&stripped)) {
        if m.start() > 0 {
            end = end.min(m.start());
        }
    }
    let clean = TAGS.replace_all(&stripped[..end], "");
    let title = ANIME_SUFFIX
        .replace(clean.trim_end(), "")
        .trim_matches([' ', '-', '–', '—', '[', '('])
        .to_string();
    let anime = episode.is_some()
        && (group.is_some()
            || (season.is_none() && [" - ", " – ", " — "].iter().any(|s| stripped.contains(s)))
            || ANIME_SUFFIX.is_match(stripped.trim_end()));
    Media {
        title: if title.is_empty() { name } else { title },
        group,
        resolution,
        year,
        season,
        episode,
        anime,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anime_release() {
        let item = parse("[Group] Frieren - 04v2 [1080p] [ABCD1234].mkv");
        assert!(item.anime);
        assert_eq!(item.title, "Frieren");
        assert_eq!(item.group.as_deref(), Some("Group"));
        assert_eq!(item.episode, Some(4));
        assert_eq!(item.resolution.as_deref(), Some("1080p"));
    }
    #[test]
    fn season_and_release_variants() {
        let show = parse("[Subs] Sample Season 2 Episode 11 [1080p].mkv");
        assert!(show.anime);
        assert_eq!(
            (show.title, show.season, show.episode),
            ("Sample".into(), Some(2), Some(11))
        );
        let bare = parse("[Subs] Sample 04 [720p].mkv");
        assert!(bare.anime);
        assert_eq!((bare.title, bare.episode), ("Sample".into(), Some(4)));
        assert_eq!(parse("One Piece - 1123.mkv").episode, Some(1123));
        assert_eq!(parse("Movie - 2020.mkv").episode, None);
    }
    #[test]
    fn shows_and_movies() {
        let item = parse("Show.Name.S01E05.720p.mkv");
        assert_eq!(
            (item.title, item.season, item.episode),
            ("Show Name".into(), Some(1), Some(5))
        );
        let movie = parse("Arrival (2016) [1080p].mp4");
        assert_eq!(movie.title, "Arrival");
        assert_eq!(movie.year, Some(2016));
        assert_eq!(parse("1917 (2019).mkv").title, "1917");
    }
}
