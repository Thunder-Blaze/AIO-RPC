import { expect, test } from "bun:test";
import { winners, type Tab } from "../arbitration";
import { music } from "../adapters/youtube";
test("Topic channels and genre classification", () => {
  expect(music("Artist - Topic")).toBe(true);
  expect(music("Artist", "Music")).toBe(true);
  expect(music("News")).toBe(false);
});
test("audible playback wins over paused tabs and stale data", () => {
  const t: Tab = {
    seen: 41000,
    focused: true,
    audible: false,
    muted: false,
    reading: { provider: "web", category: "video", is_playing: false },
  };
  const live = {
    ...t,
    focused: false,
    audible: true,
    reading: { ...t.reading, is_playing: true },
  };
  expect(winners([t, live], 42000).get("media")).toEqual(live);
  expect(winners([live], 80000).size).toBe(0);
});
