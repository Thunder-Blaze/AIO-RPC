import type { Reading } from "./adapters/generic-media";
export interface Tab {
  reading: Reading;
  audible: boolean;
  focused: boolean;
  muted: boolean;
  seen: number;
}
export function winners(tabs: Iterable<Tab>, now: number) {
  const result = new Map<string, Tab>();
  const score = (t: Tab) =>
    Number(t.reading.is_playing !== false) * 8 +
    Number(t.audible && !t.muted) * 4 +
    Number(t.focused) * 2 +
    Number(!t.muted);
  for (const t of tabs) {
    if (now - t.seen > 30000) continue;
    const ai = t.reading.category === "ai_agent";
    const browsing = t.reading.category === "browser";
    if ((ai || browsing) && !t.focused) continue;
    const group = ai ? "ai" : browsing ? "browser" : "media";
    const old = result.get(group);
    if (!old || score(t) > score(old)) result.set(group, t);
  }
  return result;
}
