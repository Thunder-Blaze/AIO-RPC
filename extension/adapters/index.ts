import { player, agent, type SiteAdapter } from "./generic-media";
import { globalVideo } from "./global-video";
import { streaming } from "./streaming";
import youtube from "./youtube";
import music from "./youtube-music";
import spotify from "./spotify";
import soundcloud from "./soundcloud";
import twitch from "./twitch";
import netflix from "./netflix";
import crunchyroll from "./crunchyroll";
import chatgpt from "./chatgpt";
import claude from "./claude";
const adapters: SiteAdapter[] = [
  music,
  youtube,
  spotify,
  soundcloud,
  twitch,
  netflix,
  crunchyroll,
  chatgpt,
  claude,
  streaming(
    "primevideo.com",
    "prime",
    "video",
    ".atvwebplayersdk-title-text",
    ".atvwebplayersdk-subtitle-text",
  ),
  player(
    "music.apple.com",
    "apple",
    "music",
    ".lcd-meta__title",
    ".lcd-meta__secondary",
  ),
  player(
    "bandcamp.com",
    "bandcamp",
    "music",
    ".playing .track-title",
    "#name-section a",
  ),
  agent(
    "gemini.google.com",
    "gemini",
    "Gemini",
    "bard-mode-switcher",
    '[aria-label*="Stop response"]',
  ),
  agent(
    "perplexity.ai",
    "perplexity",
    "Perplexity",
    '[data-testid="model-selector"]',
    'button[aria-label="Stop"]',
  ),
];
export function siteAdapter(host: string): SiteAdapter {
  return (
    adapters.find((a) => host === a.host || host.endsWith("." + a.host)) ??
    globalVideo(host)
  );
}
export function adapter(host: string) {
  return siteAdapter(host).read;
}
