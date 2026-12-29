import { generic, text, meta, type SiteAdapter } from "./generic-media";
export function music(channel: string, genre?: string) {
  return (
    /(?: - topic|vevo)$/i.test(channel) || genre?.toLowerCase() === "music"
  );
}
export default {
  host: "youtube.com",
  read(m) {
    const item = generic(m);
    const id =
      new URL(location.href).searchParams.get("v") ||
      location.pathname.match(/^\/(?:shorts|live)\/([\w-]+)/)?.[1];
    if (
      !item ||
      !id ||
      !/^[\w-]{11}$/.test(id) ||
      document.querySelector(".ad-showing")
    )
      return;
    const channel =
      text(
        "#owner #channel-name a, ytd-video-owner-renderer a.yt-simple-endpoint",
      ) ||
      item.subtitle ||
      "";
    const url = "https://www.youtube.com/watch?v=" + id;
    item.provider = "youtube";
    item.category = music(channel, meta("genre")) ? "music" : "video";
    item.title =
      text("ytd-watch-metadata h1 yt-formatted-string, h1.title") || item.title;
    item.subtitle = channel.replace(/ - Topic$/i, "") || undefined;
    item.is_live =
      item.is_live ||
      !!document.querySelector(
        ".html5-video-player.ytp-live,.html5-video-player.ytp-live-dvr",
      );
    if (item.is_live) item.duration_secs = undefined;
    item.url = url;
    item.large_url = url;
    item.buttons = [{ label: "Watch on YouTube", url }];
    item.artwork_url = "https://i.ytimg.com/vi/" + id + "/hqdefault.jpg";
    return item;
  },
} satisfies SiteAdapter;
