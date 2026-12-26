import { player, text, type SiteAdapter } from "./generic-media";
const base = player(
  "open.spotify.com",
  "spotify",
  "music",
  '[data-testid="context-item-link"]',
  '[data-testid="context-item-info-artist"]',
);
export function clock(s?: string) {
  if (!s || !/^\d+(?::\d{2}){1,2}$/.test(s)) return;
  return s.split(":").reduce((n, part) => n * 60 + Number(part), 0);
}
export default {
  ...base,
  read(m) {
    const current = base.read(m);
    if (current) return current;
    const title = text('[data-testid="context-item-link"]');
    const button = document.querySelector(
      '[data-testid="control-button-playpause"]',
    );
    if (!title || !button) return;
    const artwork = document.querySelector<HTMLImageElement>(
      '[data-testid="cover-art-image"] img, img[data-testid="cover-art-image"]',
    )?.src;
    return {
      site: location.hostname,
      provider: "spotify",
      category: "music",
      title,
      subtitle: text('[data-testid="context-item-info-artist"]'),
      position_secs: clock(text('[data-testid="playback-position"]')),
      duration_secs:
        clock(text('[data-testid="playback-duration"]')) || undefined,
      is_playing:
        navigator.mediaSession?.playbackState === "playing" ||
        button.getAttribute("aria-label") === "Pause",
      artwork_url: artwork?.startsWith("https://") ? artwork : undefined,
    };
  },
} satisfies SiteAdapter;
