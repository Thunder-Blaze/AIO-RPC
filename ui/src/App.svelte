<script lang="ts">
  import { onMount } from "svelte";
  import {
    Activity,
    LayoutDashboard,
    Layers,
    ShieldCheck,
    Terminal,
    AudioLines,
    Pause,
    Play,
    ArrowUp,
    ArrowDown,
    GripVertical,
    Radio,
    MonitorPlay,
    Music2,
    Gamepad2,
    Clapperboard,
    Globe2,
    Bot,
    Code2,
    Settings2,
    ChevronRight,
    PlugZap,
    Trash2,
  } from "@lucide/svelte";
  import type { Category, PresenceConfig } from "../../shared/config";
  type Card = {
    category: Category;
    client_id: string | null;
    activity: {
      type: number;
      name?: string;
      details: string;
      state?: string;
      assets?: {
        large_image?: string;
        large_url?: string;
        small_image?: string;
        large_text?: string;
      };
      timestamps?: { start: number; end?: number };
      buttons?: { label: string; url: string }[];
    };
  };
  const sections = [
    ["Overview", LayoutDashboard],
    ["Sources", Layers],
    ["Privacy", ShieldCheck],
    ["Event log", Terminal],
    ["Applications", Settings2],
  ] as const;
  const labels = {
    game: "Games",
    video: "Video",
    music: "Music",
    editor: "Editors",
    ai_agent: "AI agents",
    anime: "Anime",
    browser: "Browser",
  };
  const icons = {
    game: Gamepad2,
    video: MonitorPlay,
    music: Music2,
    editor: Code2,
    ai_agent: Bot,
    anime: Clapperboard,
    browser: Globe2,
  };
  const native = {
    media: "System media",
    mpv: "mpv IPC",
    desktop: "Editors & agents",
    games: "Game detection",
    metadata: "Online metadata",
  };
  const privacy = {
    hide_filenames: "Hide filenames",
    hide_chat_titles: "Hide chat titles",
    hide_private_repos: "Hide private repositories",
  };
  const lists = {
    ignored_domains: "Ignored domains",
    ignored_apps: "Ignored applications",
    ignored_repos: "Ignored repositories",
    private_repos: "Private repositories",
  };
  const providers =
    "mpv smtc mpris youtube youtube-music spotify apple soundcloud bandcamp twitch netflix crunchyroll anime-web prime web chatgpt claude gemini perplexity nvim vscode zed editor agent t3 omp codex game".split(
      " ",
    );
  let cfg = $state<PresenceConfig>({}),
    page = $state("Overview"),
    online = $state(false),
    now = $state(Date.now() / 1000),
    error = $state(""),
    busy = $state(false);
  let cards = $state<Card[]>([]),
    logs = $state<{ at: string; text: string }[]>([]),
    drag = $state(-1);
  let priority = $derived(cfg.priority || []);
  type Status = {categories:Partial<Record<Category,"active"|"background"|"paused">>,connected_ids:string[],browser_connected?:boolean};
  let status=$state<Status>({categories:{},connected_ids:[],browser_connected:false});
  let statusVersion=0;
  async function readStatus(){
    const version=++statusVersion;
    try{
      const data=await (await fetch("/v1/status")).json();
      if(version===statusVersion)status=data;
    }catch{ /* Reconnect refreshes both status and configuration. */ }
  }
  let configVersion=0;
  async function read() {
    const version=++configVersion;
    try {
      const response = await fetch("/v1/config");
      if(response.ok){
        const latest=await response.json();
        if(version===configVersion && !busy)cfg=latest;
      }
    } catch {
      online = false;
    }
  }
  async function change(path: string[], value: unknown) {
    if (busy) return;
    configVersion++;
    busy = true;
    error = "";
    try {
      const response = await fetch("/v1/config", {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ path, value }),
      });
      if (!response.ok) throw Error();
      cfg = await response.json();
    } catch {
      error = "Could not save. Check the value and config.toml permissions.";
    } finally {
      busy = false;
    }
  }
  function move(from: number, to: number) {
    if (from < 0 || to < 0 || to >= priority.length || from === to) return;
    const copy = [...priority];
    copy.splice(to, 0, ...copy.splice(from, 1));
    drag = -1;
    void change(["priority"], copy);
  }
  function log(text: string) {
    logs = [
      { at: new Date().toLocaleTimeString("en-GB"), text },
      ...logs,
    ].slice(0, 80);
  }
  function time(s: number) {
    return (
      Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0")
    );
  }
  onMount(() => {
    let done = false;
    const sockets = new Set<WebSocket>();
    function connect(name: string) {
      if (done) return;
      const ws = new WebSocket("ws://" + location.host + "/v1/" + name);
      sockets.add(ws);
      ws.onopen = () => {
        void readStatus();
        if (name === "stream") {
          online = true;
          log("Daemon connected");
          void read();
        }
      };
      ws.onmessage = ({ data }) => {
        if (name === "stream") {cards = JSON.parse(data);void readStatus();}
        else {
          log(data);
          if(data==="Activity changed"||data.startsWith("Discord ")||data.startsWith("Browser extension "))void readStatus();
          if (data === "Settings reloaded") void read();
        }
      };
      ws.onclose = () => {
        sockets.delete(ws);
        if (name === "stream") {
          online = false;
          cards = [];
          status={categories:{},connected_ids:[],browser_connected:false};
        }
        if (!done) setTimeout(() => connect(name), 2500);
      };
    }
    connect("stream");
    connect("log");
    const timer = setInterval(() => (now = Date.now() / 1000), 1000);
    return () => {
      done = true;
      clearInterval(timer);
      sockets.forEach((ws) => ws.close());
    };
  });
</script>

{#snippet toggle(label: string, path: string[], on: boolean)}
  <button
    class="toggle row"
    disabled={!online || busy}
    role="switch"
    aria-checked={on}
    onclick={() => change(path, !on)}
  >
    <span>{label}</span><i class={{enabled:on}}></i>
  </button>
{/snippet}
{#snippet journal(limit: number)}
  {#each logs.slice(0, limit) as line}
    <div class="log row">
      <time>{line.at}</time><span class="dot"></span>{line.text}
    </div>
  {:else}<p>Waiting for events</p>{/each}
{/snippet}
<aside>
  <div class="brand"><b><AudioLines size={23} /></b>AIO-RPC</div>
  <nav>
    {#each sections as [title, Icon]}<button
        class={{current:page===title}}
        onclick={() => (page = title)}
      >
        <Icon size={18} />{title}
      </button>{/each}
  </nav>
  <div class="status">
    <div>
      <span class={["dot",{offline:!online}]}></span>{online
        ? "Daemon online"
        : "Reconnecting"}
    </div>
    {#if online}
      <div>
        <span class={["dot",{offline:!status.browser_connected}]}></span>{status.browser_connected
          ? "Extension connected"
          : "Extension idle"}
      </div>
    {/if}
    <code>127.0.0.1:47621</code>
  </div>
</aside>
<main>
  <header>
    <div>
      <small>LOCAL CONTROL</small>
      <h1>{page}</h1>
    </div>
    <button
      class="pause"
      disabled={!online || busy}
      onclick={() => change(["paused"], !cfg.paused)}
    >
      {#if cfg.paused}<Play size={16} />Resume RPC{:else}<Pause
          size={16}
        />Pause RPC{/if}
    </button>
  </header>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if page === "Overview"}
    <div class="grid">
      <section class="live">
        <div class="heading">
          <h2><Radio size={18} />Live presence</h2>
          <span class="tag">
            {cfg.paused
              ? "PAUSED"
              : !online
                ? "OFFLINE"
                : cards.length
                  ? "SELECTED"
                  : "IDLE"}
          </span>
        </div>
        {#each cards as card}
          {const a = $derived(card.activity)}
          {const Icon = $derived(icons[card.category])}
          <article>
            <small>
              {(
                {
                  0: "Playing",
                  2: "Listening to",
                  3: "Watching",
                  5: "Competing in",
                } as Record<number, string>
              )[a.type]} {a.name || labels[card.category]}
            </small>
            <div class="row track">
              <div class={["cover", {poster: !!a.assets?.large_url && (card.category === "anime" || card.category === "video")}]}>
                <Icon size={30} />
                {#if a.assets?.large_image}
                  {#key a.assets.large_image}
                    <img class="artwork"
                      alt={a.assets.large_text || ""}
                      referrerpolicy="no-referrer"
                      src={a.assets.large_image}
                      onerror={(event) => event.currentTarget.setAttribute("hidden","")}
                    />
                  {/key}
                  {#if a.assets.large_url}
                    <a class="art-link" aria-label={"Open artwork source for " + a.details}
                      target="_blank" rel="noreferrer" href={a.assets.large_url}></a>
                  {/if}
                {/if}
                {#if a.assets?.small_image}<img
                    class="badge"
                    src={a.assets.small_image}
                    alt=""
                  />{/if}
              </div>
              <div class="content">
                <strong>{a.details}</strong>
                <div>{a.state || ""}</div>
                {#if a.timestamps}
                  {const t = $derived(a.timestamps)}
                  {const elapsed = $derived(Math.max(0, now - t.start))}
                  {#if t.end}<progress max={t.end - t.start} value={elapsed}
                    ></progress>
                    <div class="times">
                      <span>
                        {time(Math.min(elapsed, t.end - t.start))}
                      </span><span>{time(t.end - t.start)}</span>
                    </div>
                  {:else}<time>{time(elapsed)} elapsed</time>{/if}
                {/if}
              </div>
            </div>
            {#each a.buttons || [] as button}<a
                target="_blank"
                rel="noreferrer"
                href={button.url}
              >
                {button.label}
              </a>{/each}
            <footer>
              {#if card.client_id}
                {#if status.connected_ids.includes(card.client_id)}
                  <span class="connected">Discord connected</span>
                {:else}
                  <span class="disconnected">Discord offline · Preview only</span>
                {/if}
                <div>Application {card.client_id}</div>
              {:else}Local preview only{/if}
            </footer>
          </article>
        {:else}
          <div class="empty">
            <div class="wave">
              {#each Array(49) as _, i}<i
                  style:height={6 +
                    Math.abs(Math.cos(i * 1.1) * Math.sin(i * 0.27)) *
                      68 *
                      (1 - Math.abs(24 - i) / 26) +
                    "px"}
                ></i>{/each}
            </div>
            <strong>
              {cfg.paused
                ? "Presence paused"
                : online
                  ? "Waiting for activity"
                  : "Connecting to daemon"}
            </strong>
            <p>
              {cfg.paused
                ? "Resume RPC to share your activity."
                : "Play media or open a supported app to see its card here."}
            </p>
          </div>
        {/each}
        <div class="mode">
          <span>Publishing mode</span>
          <div>
            {#each ["single", "multi"] as mode}<button
                disabled={busy || !online}
                class={{chosen:cfg.mode===mode}}
                onclick={() => change(["mode"], mode)}
              >
                {mode === "multi" ? "Multi" : "Single"}
              </button>{/each}
          </div>
        </div>
        {#if cfg.mode==="multi" && cfg.client_id && !Object.keys(cfg.client_ids||{}).length && !Object.values(cfg.providers||{}).some(p=>p.client_id)}
          <p class="hint">One application ID gives you one card. Add distinct IDs in Applications for concurrent cards.</p>
        {/if}
      </section>
      <section class="priority">
        <div class="heading">
          <h2><Layers size={18} />Priority</h2>
          <small>HIGHEST FIRST</small>
        </div>
        <div class="order">
          {#each priority as cat, index}
            {const Icon = $derived(icons[cat])}
            <div
              class="row reorder"
              role="listitem"
              draggable="true"
              ondragstart={(event) => {drag = index;event.dataTransfer?.setData("text/plain",cat)}}
              ondragover={(e) => e.preventDefault()}
              ondrop={(e) => {
                e.preventDefault();
                move(drag, index);
              }}
              ondragend={() => (drag = -1)}
            >
              <GripVertical size={15} /><time>0{index + 1}</time><Icon
                size={17}
              /><span>{labels[cat]}</span>
              {#if status.categories[cat]}
                <small class={["state",{winner:cards.some(c=>c.category===cat)}]}>
                  {cards.some(c=>c.category===cat) && status.categories[cat]==="active" ? "Selected" : status.categories[cat]}
                </small>
              {/if}
              <button
                aria-label={"Move " + cat + " up"}
                disabled={index === 0 || busy}
                onclick={() => move(index, index - 1)}
              >
                <ArrowUp size={14} />
              </button>
              <button
                aria-label={"Move " + cat + " down"}
                disabled={index === priority.length - 1 || busy}
                onclick={() => move(index, index + 1)}
              >
                <ArrowDown size={14} />
              </button>
            </div>
          {/each}
        </div>
        <p class="hint">Active sources take priority. Background agents and paused media are fallbacks.</p>
      </section>
      <section>
        <div class="heading">
          <h2><Terminal size={18} />Recent events</h2>
          <button onclick={() => (page = "Event log")}>
            View all<ChevronRight size={15} />
          </button>
        </div>
        {@render journal(5)}
      </section>
      <section>
        <div class="heading">
          <h2><PlugZap size={18} />Sources</h2>
          <button onclick={() => (page = "Sources")}>
            Manage<ChevronRight size={15} />
          </button>
        </div>
        {#each Object.entries(native).slice(0, 4) as [key, title]}{@render toggle(
            title,
            ["sources", key],
            !!cfg.sources?.[key as keyof typeof native],
          )}{/each}
      </section>
    </div>
  {:else if page === "Sources"}
    <section>
      <h2>Native sources</h2>
      <p>
        Online metadata looks up selected titles, years and artists on AniList,
        TVmaze, Cinemeta, Apple, MusicBrainz or TMDB to add cover art and catalog links.
      </p>
      {#each Object.entries(native) as [key, title]}{@render toggle(
          title,
          ["sources", key],
          !!cfg.sources?.[key as keyof typeof native],
        )}{/each}
    </section>
    <section>
      <h2>Providers</h2>
      <div class="providers">
        {#each [...new Set( [...providers, ...Object.keys(cfg.providers || {})] )] as key}
          {@render toggle(
            key,
            ["providers", key, "enabled"],
            cfg.providers?.[key]?.enabled !== false,
          )}
        {/each}
      </div>
    </section>
  {:else if page === "Privacy"}
    <section>
      <h2>Visibility</h2>
      {#each Object.entries(privacy) as [key, title]}{@render toggle(
          title,
          ["privacy", key],
          !!cfg.privacy?.[key as keyof typeof privacy],
        )}{/each}
    </section>
    <section>
      <h2>Filters</h2>
      <p>Separate entries with commas. Changes save when you leave a field.</p>
      {#each Object.entries(lists) as [key, label]}<label>
          {label}<input
            value={cfg.privacy?.[key as keyof typeof lists]?.join(", ") || ""}
            onchange={(e) =>
              change(
                ["privacy", key],
                e.currentTarget.value
                  .split(",")
                  .map((x) => x.trim())
                  .filter(Boolean),
              )}
          />
        </label>{/each}
    </section>
  {:else if page === "Applications"}
    <section>
      <h2>Discord application IDs</h2>
      <p>
        Leave the default blank for local previews. Use distinct IDs for
        simultaneous cards. Changes save on blur.
      </p>
      <label>
        Default application<input
          inputmode="numeric"
          value={cfg.client_id || ""}
          placeholder="Application ID"
          onchange={(e) => change(["client_id"], e.currentTarget.value.trim())}
        />
      </label>
      {#each priority as cat}<label>
          {labels[cat]}<input
            inputmode="numeric"
            value={cfg.client_ids?.[cat] || ""}
            placeholder="Use default"
            onchange={(e) =>
              change(["client_ids", cat], e.currentTarget.value.trim())}
          />
        </label>{/each}
    </section>
  {:else}
    <section>
      <div class="heading">
        <h2><Activity size={18} />Session events</h2>
        <button onclick={() => (logs = [])}><Trash2 size={15} />Clear</button>
      </div>
      {@render journal(80)}
    </section>
  {/if}
</main>

