// Run against an isolated daemon with disabled watchers and no Discord ID.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import assert from "node:assert/strict";
import { Window } from "happy-dom";
const base = "http://127.0.0.1:47621";
const dir = await mkdtemp(join(tmpdir(), "aio-smoke-"));
const path = join(dir, "config.toml");
await writeFile(
  path,
  "[sources]\nmedia=false\ndesktop=false\ngames=false\nmpv=false\n",
);
const child = spawn(
  process.argv[2] ||
    "target/debug/aio-rpc" + (process.platform === "win32" ? ".exe" : ""),
  [path],
  {
    env: { ...process.env, AIO_RPC_HEADLESS: "1" },
    windowsHide: true,
    stdio: ["ignore", "pipe", "inherit"],
  },
);
async function until(fn: () => boolean | Promise<boolean>) {
  for (let i = 0; i < 120; i++) {
    if (await fn()) return;
    await Bun.sleep(50);
  }
  throw Error("Timed out waiting for " + fn.toString());
}
try {
  let ready = false;
  child.stdout.on("data", (buf) => {
    if (String(buf).includes("AIO-RPC listening")) ready = true;
  });
  await until(() => {
    if (child.exitCode !== null) throw Error("Isolated daemon did not start");
    return ready;
  });
  assert.equal((await fetch(base)).status, 200);
  const window = new Window({
    url: base,
    settings: {
      disableCSSFileLoading: true,
      disableJavaScriptFileLoading: true,
    },
  });
  const doc = window.document;
  doc.body.innerHTML = '<div id="app"></div>';
  const sockets: WebSocket[] = [];
  class Socket extends WebSocket {
    constructor(url: string) {
      super(url);
      sockets.push(this);
    }
  }
  Object.assign(globalThis, {
    window,
    customElements: window.customElements,
    SVGElement: window.SVGElement,
    HTMLMediaElement: window.HTMLMediaElement,
    HTMLInputElement: window.HTMLInputElement,
    document: doc,
    location: window.location,
    WebSocket: Socket,
    Node: window.Node,
    Element: window.Element,
    Text: window.Text,
    HTMLElement: window.HTMLElement,
    MutationObserver: window.MutationObserver,
    Comment: window.Comment,
    Document: window.Document,
    DocumentFragment: window.DocumentFragment,
    requestAnimationFrame: window.requestAnimationFrame.bind(window),
  });
  const original = globalThis.fetch;
  globalThis.fetch = ((path: string, opts?: RequestInit) =>
    original(new URL(path, base), opts)) as typeof fetch;
  const source = await (await fetch(base + "/dashboard.js")).text();
  await import(
    "data:text/javascript;base64," + Buffer.from(source).toString("base64")
  );
  await until(
    () =>
      doc.body.textContent.includes("Daemon online") &&
      doc.body.textContent.includes("Games"),
  );
  const input = new Socket("ws://127.0.0.1:47621/ws/browser");
  await once(input, "open");
  const reply = once(input, "message");
  input.send(
    JSON.stringify({
      provider: "youtube",
      category: "video",
      title: "Test video",
      source_id: "demo",
      site: "youtube.com",
      duration_secs: 200,
      position_secs: 40,
    }),
  );
  assert.equal(JSON.parse((await reply)[0].data).accepted, true);
  await until(() => doc.body.textContent.includes("Test video"));
  assert.equal(doc.querySelector("article small")?.textContent.trim(), "Watching YouTube");
  const agent = await fetch("/v1/events/agent",{
    method:"POST",headers:{"Content-Type":"application/json"},
    body:JSON.stringify({source_id:"agent",provider:"claude",category:"ai_agent",phase:"editing",app:"Mock agent"})
  });
  assert.equal(agent.status,204);
  await until(()=>doc.body.textContent.includes("active"));
  assert.ok(doc.body.textContent.includes("Test video"));
  const moveUp=async (category:string,rank:number)=>{
    const button=doc.querySelector<HTMLButtonElement>('[aria-label="Move '+category+' up"]');
    assert.ok(button && !button.disabled);
    button.click();
    await until(async()=> (await (await fetch('/v1/config')).json()).priority[rank]===category);
  };
  await moveUp("ai_agent",2);
  await moveUp("ai_agent",1);
  await until(()=>doc.body.textContent.includes("Mock agent"));
  await moveUp("video",1);
  await until(()=>doc.body.textContent.includes("Test video"));
  const click = (name: string) => {
    const button = [...doc.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === name,
    );
    assert.ok(button, "button not found: " + name);
    button.click();
  };
  click("Pause RPC");
  await until(
    () =>
      doc.body.textContent.includes("Presence paused") &&
      !doc.body.textContent.includes("Test video"),
  );
  click("Resume RPC");
  await until(() => doc.body.textContent.includes("Test video"));
  if (process.env.AIO_RPC_LIVE_CATALOGS === "1") {
    // The earlier priority test promoted the agent above anime.
    const stop = await fetch("/v1/events/agent", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ source_id: "agent", stop: true }),
    });
    assert.equal(stop.status, 204);
    const change = await fetch("/v1/config", {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({path: ["sources", "metadata"], value: true}),
    });
    assert.ok(change.ok);
    input.send(JSON.stringify({
      source_id: "demo", provider: "crunchyroll", site: "crunchyroll.com",
      category: "anime", title: "Frieren", episode: 4,
      duration_secs: 1440, position_secs: 240,
    }));
    await until(() => doc.body.textContent.includes("View on AniList"));
    assert.ok(doc.body.textContent.includes("Episode 4 of 28"));
    const url = "https://anilist.co/anime/154587";
    assert.equal(doc.querySelector("article > a")?.getAttribute("href"), url);
    assert.equal(doc.querySelector(".cover a")?.getAttribute("href"), url);
    assert.match(doc.querySelector("img.artwork")?.getAttribute("src") || "", /^https:\/\//);
    assert.ok(doc.querySelector("article progress"));
    console.log("Passed live AniList card, artwork, progress and both catalog links");
  }
  click("Privacy");
  await until(() => doc.body.textContent.includes("Hide filenames"));
  assert.ok(
    (await (await fetch(base + "/v1/config")).json()).privacy.hide_filenames,
  );
  for (const ws of sockets) ws.close();
  console.log(
    "Passed dashboard, browser ingestion, live preview, privacy controls and settings reload",
  );
} finally {
  if (child.exitCode === null) {
    child.kill();
    await once(child, "exit").catch(() => {});
  }
  await rm(path, { force: true });
  await import("node:fs/promises").then((fs) => fs.rmdir(dir));
}
process.exit(0);
