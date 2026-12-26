import { siteAdapter } from "../adapters";
import { browser } from "wxt/browser";
import { defineContentScript } from "wxt/utils/define-content-script";
function queryAllDeep<T extends Element>(selector: string): T[] {
  const results: T[] = [];
  const visit = (root: Document | ShadowRoot) => {
    for (const el of Array.from(root.querySelectorAll<T>(selector))) {
      results.push(el);
    }
    for (const el of Array.from(root.querySelectorAll("*"))) {
      if (el.shadowRoot) visit(el.shadowRoot);
    }
  };
  visit(document);
  return results;
}

export default defineContentScript({
  matches: ["https://*/*"],
  allFrames: true,
  matchAboutBlank: true,
  main(ctx) {
    const { read, context } = siteAdapter(location.hostname);
    let browsing = false;
    const configure = (list: unknown) => {
      browsing = Array.isArray(list) && list.includes(location.hostname);
      update();
    };
    let previous = "",
      last = 0;
    const update = () => {
      if (!ctx.isValid) return;
      const media = queryAllDeep<HTMLMediaElement>("video,audio").filter(
        (m) => !m.ended && m.readyState > 0,
      );
      const score = (m: HTMLMediaElement) =>
        (m.paused ? 0 : 10) + (m.muted ? 0 : 5) + (m.currentTime > 0 ? 1 : 0);
      const m = media.sort((a, b) => score(b) - score(a))[0];
      const reading =
        read(m) ??
        (browsing && window === window.top && !document.hidden
          ? {
              provider: "browsing",
              category: "browser",
              title: location.hostname,
              site: location.hostname,
            }
          : undefined);
      const message = {
        kind: "activity",
        show:
          window === window.top && context && queryAllDeep("iframe").length > 0
            ? context()
            : undefined,
        reading,
        focused: !document.hidden,
        muted: m?.muted,
      };
      const key = JSON.stringify(message);
      if (
        key === previous &&
        ((!reading && !message.show) || Date.now() - last < 9000)
      )
        return;
      previous = key;
      last = Date.now();
      void browser.runtime.sendMessage(message).catch(() => {});
    };
    for (const type of [
      "play",
      "pause",
      "ended",
      "seeked",
      "ratechange",
      "visibilitychange",
      "loadedmetadata",
    ]) {
      ctx.addEventListener(document, type, update, true);
    }
    ctx.setInterval(update, 3000);
    if (window === window.top) {
      void browser.storage.local
        .get("domains")
        .then((values) => configure(values.domains));
      const changed = (values: Record<string, { newValue?: unknown }>) => {
        if (values.domains) configure(values.domains.newValue);
      };
      browser.storage.onChanged.addListener(changed);
      ctx.onInvalidated(() =>
        browser.storage.onChanged.removeListener(changed),
      );
    }
    ctx.addEventListener(window, "pagehide", () => {
      void browser.runtime.sendMessage({ kind: "activity" }).catch(() => {});
    });
    update();
  },
});
