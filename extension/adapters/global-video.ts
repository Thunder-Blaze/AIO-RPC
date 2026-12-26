import { clean, generic, meta, text, type SiteAdapter } from "./generic-media";
import { episodeTag, showInfo, type Show } from "./streaming";

// Read only media fields. Do not forward the page URL, descriptions or JSON-LD.
type MediaSchema = {
  "@type"?: string;
  name?: string;
  episodeNumber?: string | number;
  partOfSeries?: { name?: string };
  partOfSeason?: { seasonNumber?: number };
  genre?: string | string[];
  datePublished?: string;
};
function schema(): MediaSchema | undefined {
  for (const node of Array.from(
    document.querySelectorAll('script[type="application/ld+json"]'),
  ).slice(0, 8)) {
    const source = node.textContent;
    if (!source || source.length > 100000) continue;
    try {
      const parsed = JSON.parse(source);
      const rows = Array.isArray(parsed)
        ? parsed
        : (parsed?.["@graph"] ?? [parsed]);
      if (!Array.isArray(rows)) continue;
      const found = rows.find((row) =>
        ["TVEpisode", "Episode", "TVSeries", "Movie"].includes(row?.["@type"]),
      );
      if (found) return found;
    } catch {
      /* Many sites emit incomplete markup during navigation. */
    }
  }
}
const dub =
  /\b(?:english\s+(?:sub|dub)|subbed|dubbed|dual audio|sub\s*[/&]\s*dub)\b/i;
function label(value?: string) {
  return clean(
    value
      ?.replace(/\s+(?:\||::|»)\s+.*$/, "")
      .replace(/(\s[-–—]\s\d{1,4})\s+(?:online\b|[-–—]\s).*$/i, "$1")
      .replace(
        /\s+(?:english\s+)?(?:subbed|dubbed|sub|dub)(?:\s+online)?(?:\s+.*)?$/i,
        "",
      ),
  );
}
function pageShow(fallback?: string): Show | undefined {
  const data = schema();
  const page = clean(document.title);
  const og = meta("og:title");
  const kind = meta("og:type");
  const structured = data?.["@type"];
  const movie = structured === "Movie" || kind === "video.movie";
  const series =
    structured === "TVEpisode" ||
    structured === "Episode" ||
    structured === "TVSeries" ||
    kind === "video.episode";
  const anime =
    /anime|(?:^|\.)ani(?:watch|stream|play|tv)/i.test(location.hostname) ||
    /\/anime\//i.test(location.pathname) ||
    /\banime\b/i.test(
      [
        meta("og:site_name"),
        meta("genre"),
        meta("keywords"),
        data?.genre,
        page,
        og,
      ].join(" "),
    ) ||
    dub.test(page || "") ||
    dub.test(og || "");
  const watching =
    /\/(?:watch|play|episode|ep|series|stream|anime)\//i.test(
      location.pathname,
    ) || /[?&](?:ep|episode)=\d{1,4}\b/i.test(location.search);
  if (!anime && !movie && !series && !watching) return;
  const primary =
    clean(
      document
        .querySelector("[data-series-title]")
        ?.getAttribute("data-series-title"),
    ) ||
    text(
      '[itemprop="partOfSeries"] [itemprop="name"],.series-title,.anime-title,.film-name',
    ) ||
    text("h1.title,h1");
  const current = document.querySelector(
    '[aria-current="true"][data-episode],.active[data-episode],.active[data-number],[itemprop="episodeNumber"],.ep-item.active .ssli-order,.current-episode,.episode-number',
  );
  const number =
    data?.episodeNumber ??
    current?.getAttribute("data-episode") ??
    current?.getAttribute("data-number") ??
    current?.getAttribute("content") ??
    clean(current?.textContent);
  const numeric =
    String(number ?? "").match(/^#?(\d{1,4})$/)?.[1] ||
    location.pathname.match(/\/(?:ep|episode)[/-](\d{1,4})(?:\/|$)/i)?.[1] ||
    location.search.match(/[?&](?:ep|episode)=(\d{1,4})\b/i)?.[1];
  const tagged = [String(number ?? ""), primary, page, og, fallback].find(
    (v) => v && episodeTag.test(v),
  );
  const suffix = [page, og, primary]
    .map((v) => label(v)?.match(/\s[-–—]\s(\d{1,4})$/)?.[1])
    .find(Boolean);
  const ep = numeric || suffix;
  const season = Number(
    data?.partOfSeason?.seasonNumber ?? tagged?.match(episodeTag)?.[1],
  );
  const secondary = ep
    ? (Number.isInteger(season) && season > 0 ? "S" + season + " " : "") +
      "E" +
      ep
    : tagged?.match(episodeTag)?.[0];
  // An anime-related word on a blog, profile or search page is insufficient.
  if (!movie && !series && !secondary && !(anime && watching)) return;
  const name =
    data?.partOfSeries?.name ??
    (movie || structured === "TVSeries" ? data?.name : undefined);
  const heading =
    primary && !/^(?:watch online|episode\b|e\d+\b|player\b)/i.test(primary)
      ? primary
      : undefined;
  const raw =
    (typeof name === "string" && clean(name)) ||
    heading ||
    og ||
    page ||
    fallback;
  const show = showInfo(
    "web",
    anime ? "anime" : "video",
    label(raw),
    secondary,
  );
  if (!show || !show.title || show.title === location.hostname) return;
  if (anime) show.provider = "anime-web";
  else show.extra = { media_kind: movie ? "movie" : "series" };
  if (
    movie &&
    typeof data?.datePublished === "string" &&
    /^\d{4}/.test(data.datePublished)
  )
    show.year = Number(data.datePublished.slice(0, 4));
  return show;
}
export function globalVideo(host: string): SiteAdapter {
  return {
    host,
    context: pageShow,
    read(media) {
      const item = generic(media);
      if (!item || item.category !== "video" || item.is_live) return item;
      const show = pageShow(item.title ?? undefined);
      return show ? { ...item, ...show } : item;
    },
  };
}
