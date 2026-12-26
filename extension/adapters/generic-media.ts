import type { ActivityEvent } from "../../shared/event";
export type Reading = Omit<ActivityEvent, "source_id" | "browser">;
export type SiteAdapter = {
  host: string;
  context?: () => import("./streaming").Show | undefined;
  read: (media: HTMLMediaElement | undefined) => Reading | undefined;
};
export const clean = (s?: string | null) =>
  s?.replace(/\s+/g, " ").trim().slice(0, 200) || undefined;
export const text = (selector: string) =>
  clean(document.querySelector(selector)?.textContent);
export const meta = (key: string) =>
  clean(
    document.querySelector<HTMLMetaElement>(
      'meta[property="' +
        key +
        '"],meta[name="' +
        key +
        '"],meta[itemprop="' +
        key +
        '"]',
    )?.content,
  );
export function generic(m?: HTMLMediaElement): Reading | undefined {
  if (!m || m.ended || !m.currentSrc || m.readyState < 1) return;
  const md = navigator.mediaSession?.metadata;
  const image = md?.artwork.at(-1)?.src || meta("og:image");
  const live = m.duration === Infinity;
  return {
    provider: "web",
    site: location.hostname,
    category: m.tagName === "AUDIO" ? "music" : "video",
    title:
      clean(md?.title) ||
      meta("og:title") ||
      clean(document.title) ||
      location.hostname,
    subtitle: clean(md?.artist),
    album: clean(md?.album),
    artwork_url:
      image?.startsWith("https://") && image.length <= 512 ? image : undefined,
    is_playing: !m.paused && m.playbackRate > 0,
    is_live: live,
    position_secs: Math.max(0, m.currentTime),
    duration_secs: !live && m.duration > 0 ? m.duration : undefined,
    playback_rate: m.playbackRate > 0 ? m.playbackRate : 1,
  };
}
export function player(
  host: string,
  provider: string,
  category: Reading["category"],
  title: string,
  artist?: string,
): SiteAdapter {
  return {
    host,
    read(m) {
      const item = generic(m);
      if (!item) return;
      item.provider = provider;
      item.category = category;
      item.title = text(title) || item.title;
      item.subtitle = (artist && text(artist)) || item.subtitle;
      return item;
    },
  };
}
export function agent(
  host: string,
  provider: string,
  app: string,
  model: string,
  stop: string,
): SiteAdapter {
  return {
    host,
    read() {
      if (document.hidden) return;
      const choice = text(model);
      return {
        site: location.hostname,
        provider,
        app,
        category: "ai_agent",
        model: choice && choice.length < 64 ? choice : undefined,
        phase: document.querySelector(stop) ? "generating" : "idle",
        is_playing: true,
      };
    },
  };
}
