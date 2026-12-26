import {
  clean,
  generic,
  meta,
  text,
  type Reading,
  type SiteAdapter,
} from "./generic-media";

export type Show = Pick<
  Reading,
  | "provider"
  | "site"
  | "category"
  | "title"
  | "subtitle"
  | "episode"
  | "season"
  | "year"
  | "extra"
>;
export const episodeTag =
  /\b(?:s(?:eason)?\s*(\d{1,2})\s*[-:,•]?\s*)?e(?:p(?:isode)?)?\.?\s*[:#-]?\s*(\d{1,4})\b/i;
const seasonTag = /\bs(?:eason)?\s*(\d{1,2})\b/i;

export function showInfo(
  provider: string,
  category: "anime" | "video",
  raw?: string,
  secondary?: string,
): Show | undefined {
  if (!raw) return;
  const label = raw
    .replace(/^(?:watch|stream)\s+/i, "")
    .replace(/\s+[|–—-]\s+(?:crunchyroll|netflix|prime video).*$/i, "");
  const match = secondary?.match(episodeTag) || label.match(episodeTag);
  const season =
    Number(
      match?.[1] ||
        label.match(seasonTag)?.[1] ||
        secondary?.match(seasonTag)?.[1],
    ) || undefined;
  const suffix = label.match(/\s[-–—]\s(\d{1,4})\b/);
  const episode =
    Number(
      match?.[2] ||
        secondary?.match(/^#?(\d{1,4})$/)?.[1] ||
        (category === "anime" && suffix?.[1]),
    ) || undefined;
  const year = Number(label.match(/\(((?:19|20)\d\d)\)/)?.[1]) || undefined;
  let title = label.split(episodeTag)[0].split(seasonTag)[0];
  if (
    category === "anime" ||
    (!label.match(episodeTag) && suffix && Number(suffix[1]) === episode)
  )
    title = title.replace(/\s[-–—]\s\d{1,4}\b.*$/, "");
  title = title
    .replace(/[\s:–—-]+$/, "")
    .replace(
      /\s*\((?:(?:19|20)\d\d|(?:english\s+)?(?:dub|sub)(?:bed)?)\)$/i,
      "",
    )
    .trim();
  if (
    !title ||
    /^(?:netflix|prime video|crunchyroll|hianime|hidive|animepahe|aniwatch)$/i.test(
      title,
    )
  )
    return;
  const subtitle = episode
    ? season
      ? "S" +
        String(season).padStart(2, "0") +
        "E" +
        String(episode).padStart(2, "0")
      : "Episode " + episode
    : secondary || year?.toString();
  return {
    provider,
    category,
    site: location.hostname,
    title,
    subtitle,
    season,
    episode,
    year,
  };
}

export function streaming(
  host: string,
  provider: string,
  category: "anime" | "video",
  titleSelector: string,
  episodeSelector: string,
): SiteAdapter {
  const context = (fallback?: string) => {
    const episode =
      clean(
        Array.from(document.querySelectorAll(episodeSelector))
          .map((n) => n.textContent)
          .join(" "),
      ) ||
      clean(
        document
          .querySelector(".ep-item.active[data-number]")
          ?.getAttribute("data-number"),
      );
    return showInfo(
      provider,
      category,
      text(titleSelector) ||
        meta("og:title") ||
        fallback ||
        clean(document.title),
      episode,
    );
  };
  return {
    host,
    context,
    read(media) {
      const item = generic(media);
      if (!item) return;
      const info = context(item.title ?? undefined);
      return info ? { ...item, ...info } : undefined;
    },
  };
}

// Only join timing from a generic child player. Do not forward its document title or URL.
export function embedded(item: Reading, show?: Show): Reading {
  const genericEmbed =
    item.provider === "web" ||
    (item.provider === "anime-web" && !item.episode && show?.episode != null);
  if (!show || !genericEmbed || item.category === "music" || item.is_live)
    return item;
  return {
    ...show,
    is_playing: item.is_playing,
    position_secs: item.position_secs,
    duration_secs: item.duration_secs,
    playback_rate: item.playback_rate,
    is_live: item.is_live,
    extra: item.site ? { ...show.extra, player_domain: item.site } : show.extra,
  };
}
