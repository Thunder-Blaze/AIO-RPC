import { defineBackground } from "wxt/utils/define-background";
import { browser } from "wxt/browser";
import { winners, type Tab } from "../arbitration";
import { embedded, type Show } from "../adapters/streaming";
import type { Event } from "../../shared/event";
export default defineBackground(() => {
  const tabs = new Map<string, Tab>();
  const shows = new Map<number, { show: Show; seen: number }>();
  const sent = new Map<string, string>();
  const family = /Firefox/.test(navigator.userAgent)
    ? "firefox"
    : /Edg\//.test(navigator.userAgent)
      ? "edge"
      : /OPR\//.test(navigator.userAgent)
        ? "opera"
        : navigator.userAgent.includes("Vivaldi")
          ? "vivaldi"
          : "brave" in navigator
            ? "brave"
            : "chrome";
  let socket: WebSocket | undefined,
    delay = 1000,
    next = 0,
    heartbeat = 0;
  function sync() {
    const now = Date.now();
    for (const [key, tab] of tabs) if (now - tab.seen > 30000) tabs.delete(key);
    for (const [id, item] of shows)
      if (now - item.seen > 30000) shows.delete(id);
    const selected = winners(
      Array.from(tabs, ([key, tab]) => {
        const [id, frame] = key.split(":");
        const context = frame !== "0" && shows.get(Number(id));
        return context
          ? { ...tab, reading: embedded(tab.reading, context.show) }
          : tab;
      }),
      now,
    );
    if (!socket || socket.readyState === WebSocket.CLOSED) {
      if (now < next || !selected.size) return;
      const ws = (socket = new WebSocket("ws://127.0.0.1:47621/ws/browser"));
      ws.onopen = () => {
        delay = 1000;
        sent.clear();
        sync();
      };
      ws.onmessage = (event) => {
        try {
          const reply = JSON.parse(String(event.data));
          if (reply?.error) console.warn("AIO-RPC daemon rejected event:", reply.error);
        } catch {
          /* Ignore unexpected non-JSON frames. */
        }
      };
      ws.onclose = () => {
        next = Date.now() + delay;
        delay = Math.min(delay * 2, 30000);
      };
      ws.onerror = () => ws.close();
      return;
    }
    if (socket.readyState !== WebSocket.OPEN) return;
    for (const group of ["media", "ai", "browser"]) {
      const row = selected.get(group);
      const source_id = "web:" + family + ":" + group;
      if (!row && !sent.has(group)) continue;
      const event: Event = row
        ? { ...row.reading, source_id, browser: family, ttl_secs: 35 }
        : { source_id, stop: true };
      const data = JSON.stringify(event);
      if (data === sent.get(group) && now - heartbeat < 10000) continue;
      socket.send(data);
      if (row) sent.set(group, data);
      else sent.delete(group);
    }
    if (now - heartbeat >= 10000) heartbeat = now;
    if (!selected.size) socket.close();
  }
  browser.runtime.onMessage.addListener((message, sender) => {
    const tab = sender.tab;
    if (message.kind !== "activity" || tab?.id == null || tab.incognito) return;
    const key = tab.id + ":" + (sender.frameId || 0);
    if (!sender.frameId) {
      if (message.show)
        shows.set(tab.id, { show: message.show, seen: Date.now() });
      else shows.delete(tab.id);
    }
    if (message.reading)
      tabs.set(key, {
        reading: message.reading,
        muted: !!message.muted,
        focused: !!tab.active && message.focused,
        audible: !!tab.audible,
        seen: Date.now(),
      });
    else tabs.delete(key);
    sync();
  });
  const remove = (id: number) => {
    shows.delete(id);
    for (const key of tabs.keys())
      if (key.startsWith(id + ":")) tabs.delete(key);
    sync();
  };
  browser.tabs.onRemoved.addListener(remove);
  browser.tabs.onUpdated.addListener((id, changes) => {
    if (changes.status === "loading") remove(id);
    if (changes.audible !== undefined) {
      for (const [key, t] of tabs)
        if (key.startsWith(id + ":")) t.audible = changes.audible;
      sync();
    }
  });
  setInterval(sync, 4000);
});
