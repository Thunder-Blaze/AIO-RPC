import { player } from "./generic-media";
const base = player(
  "twitch.tv",
  "twitch",
  "video",
  '[data-a-target="stream-title"]',
  '[data-a-target="stream-header"] h1',
);
export default {
  ...base,
  read(m?: HTMLMediaElement) {
    const e = base.read(m);
    if (e && /^\/[\w]+\/?$/.test(location.pathname)) {
      e.is_live = true;
      e.duration_secs = undefined;
    }
    return e;
  },
};
