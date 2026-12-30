# AIO-RPC

![Version](https://img.shields.io/badge/version-0.0.1-0f172a?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-2024%20edition-dea584?style=flat-square&logo=rust&logoColor=white)
![Tokio](https://img.shields.io/badge/async-Tokio-2b2b2b?style=flat-square)
![TypeScript](https://img.shields.io/badge/TypeScript-5.9-3178c6?style=flat-square&logo=typescript&logoColor=white)
![Svelte](https://img.shields.io/badge/Svelte-5-ff3e00?style=flat-square&logo=svelte&logoColor=white)
![WXT](https://img.shields.io/badge/extension-WXT%20MV3-46c2cb?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-1f2937?style=flat-square)

Local, cross-platform Discord Rich Presence daemon for Windows and Linux. It aggregates activity from native media players, browsers, games, code editors, and AI coding agents into a single priority-driven hub with an embedded web dashboard and system tray control.

[Download the latest release](https://github.com/Thunder-Blaze/AIO-RPC/releases/latest) · [Quick start](#quick-start) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## Screenshots

![AIO-RPC Dashboard Overview](docs/screenshots/dashboard.jpg)

| YouTube | Music | Games |
| :---: | :---: | :---: |
| ![Discord Rich Presence watching YouTube](docs/screenshots/discord-youtube.png) | ![Discord Rich Presence listening to music](docs/screenshots/discord-music.png) | ![Discord showing Arknights with game artwork and elapsed time](docs/screenshots/discord-arknights.png) |

## Overview

- **Single & multi-slot publishing** — pick the highest-priority active source (`single` mode) or maintain independent Discord IPC connections keyed by Application ID (`multi` mode).
- **Modern Discord IPC** — custom framing supporting `Playing`, `Listening`, `Watching`, and `Competing` activity types, `status_display_type`, live `start`/`end` progress bars, HTTPS external artwork, clickable details/artwork links, and up to two buttons.
- **Native OS watchers** — Windows SMTC and Linux MPRIS2, `mpv` JSON IPC, Steam/Proton/Wine game matching, and foreground window/process + Git root detection.
- **Cross-browser MV3 extension** — built with WXT for Chromium and Firefox/Gecko (including Zen). Includes adapters for YouTube, YouTube Music, Spotify Web, SoundCloud, Twitch, Netflix, Crunchyroll, Prime Video, Apple Music, Bandcamp, ChatGPT, Claude, Gemini, Perplexity, and a global video/anime detector supporting embedded iframes and open Shadow DOM players.
- **Opt-in metadata enrichment** — resolves games, anime, TV series, movies, and music cover art and canonical DB/store links with multi-API fallback chains, cached locally in SQLite.
- **Privacy by default** — hides filenames and AI chat titles out of the box, supports repo/app/domain allowlists and denylists, and suppresses third-party metadata lookups until enabled. Only YouTube links directly to the page you are watching; all other categories link strictly to canonical database or store sites.
- **Embedded control panel & tray** — Svelte 5 dashboard served at `http://127.0.0.1:47621` with live card preview, drag-and-drop priority order, pause toggle, extension/Discord status, and event log. Left-click the tray icon to open the dashboard; right-click for **Open Dashboard** and **Quit AIO-RPC**.

## Architecture

![Browser, native and editor events pass through local privacy and priority rules to the Discord IPC pool. The dashboard and optional metadata cache connect to the same engine.](docs/architecture.svg)

[Mermaid source](docs/architecture.mmd)

| Path | Role |
| --- | --- |
| `crates/core` | Activity models, JSON Schema generation, TOML hot-reload config, privacy filters, priority engine, card rendering |
| `crates/discord-ipc` | Binary IPC framing, socket/named-pipe discovery (Discord, Vesktop/arRPC, Flatpak, Snap), reconnect pool |
| `crates/providers` | Windows SMTC, Linux MPRIS2, `mpv` IPC, foreground window, process, Git, and game watchers |
| `crates/metadata` | Media filename parser, multi-API catalog resolvers (Steam, CheapShark, GOG, GameDB, App Store, Wikipedia, RAWG, IGDB, SteamGridDB, AniList, Kitsu, Jikan/MAL, TVmaze, Cinemeta, Apple TV, TMDB, OMDb, iTunes, Deezer, MusicBrainz, Discogs), SQLite cache |
| `crates/daemon` | Tokio daemon, Axum HTTP/WS API, embedded UI assets, Windows & Linux tray menus |
| `extension` | WXT Manifest V3 extension targeting Chromium and Firefox/Gecko |
| `ui` | Svelte 5 + Vite control dashboard (pre-built into `ui/dist` for Cargo-only builds) |
| `integrations` | Optional hooks and plugins for Neovim, VS Code/Cursor/Windsurf, Zed, Claude Code, Oh My Pi, and T3 Code |
| `shared` | TypeScript types generated from Rust schemas (`bun scripts/types.ts`) |

## Quick Start

### Install a release

1. Download the [archive for your platform](https://github.com/Thunder-Blaze/AIO-RPC/releases/latest) and extract it. Windows and Linux builds target x64. macOS builds target Apple silicon and Intel and are experimental. Native macOS media, foreground detection and tray controls are unavailable.
2. Copy `config.example.toml` to `config.toml` in the extracted directory. Follow [Discord setup](#discord-setup) to publish or leave the Application ID unset for a local preview.
3. In that directory, run `.\aio-rpc.exe config.toml` on Windows or `./aio-rpc config.toml` on Linux and macOS. Open the [dashboard](http://127.0.0.1:47621).
4. For browser activity, download the separate Chrome or Firefox MV3 ZIP and follow [Browser extension](#browser-extension).

### Build prerequisites

- **Rust** (stable, edition 2024) — Windows requires MSVC + Windows SDK; Linux requires a C compiler and linker. SQLite is bundled.
- **Bun** (and Node.js 20+ for editor/agent hook scripts) — only needed to rebuild `ui`, `extension`, or regenerate types.

### Build & Run

```sh
cp config.example.toml config.toml
cargo run --locked -p aio-rpc -- config.toml
```

On PowerShell:

```powershell
Copy-Item config.example.toml config.toml
cargo run --locked -p aio-rpc -- config.toml
```

For a release binary:

```sh
cargo build --release --locked -p aio-rpc
```

To rebuild all components (dashboard, daemon, generated TS types, and browser extensions):

```sh
bun install --frozen-lockfile
bun run --cwd ui build
cargo build --release --locked -p aio-rpc
bun scripts/types.ts
bun run --cwd extension build
```

The daemon binds to `127.0.0.1:47621`. Open [http://127.0.0.1:47621](http://127.0.0.1:47621) or click the tray icon. Without a `client_id`, the daemon runs in local preview mode. Set `AIO_RPC_HEADLESS=1` to disable the tray icon. Shut down cleanly via `Ctrl+C`, `SIGTERM` (Linux), or **Quit AIO-RPC** in the tray menu — Discord presence is cleared on exit.

## Discord Setup

The card header uses the activity name, such as **Playing Games**, **Watching YouTube**, **Watching Anime**, **Watching Video** or **Listening to Songs**. The next line shows the game, video, series or track title. Discord controls the wording and layout. The screenshots above show the original v0.0.1 headers.

Set `name` under a provider such as `[providers.game]` to override its header. Use just the name, without the verb. The separate `status_display_type` option controls the member list.

1. Create an application in the [Discord Developer Portal](https://discord.com/developers/applications) and copy its numeric **Application ID**. Keep secrets and tokens out of `config.toml`.
2. Add `client_id` at the top level of `config.toml` (before any `[table]` header):

```toml
mode = "single" # or "multi"
client_id = "123456789012345678"
```

3. For concurrent cards, set `mode = "multi"` and assign distinct Application IDs per category or provider:

```toml
mode = "multi"
client_id = "123456789012345678"

[client_ids]
music = "234567890123456789"
video = "345678901234567890"

[providers.nvim]
client_id = "456789012345678901"
status_display_type = 2
name = "Neovim"
```

Precedence is `provider.client_id` → `client_ids.<category>` → top-level `client_id`. Each distinct ID gets its own reconnecting IPC worker (1s–60s backoff).

- **Windows** probes `\\.\pipe\discord-ipc-0..9`.
- **Linux** probes `$XDG_RUNTIME_DIR`, `/tmp`, Flatpak Discord/Vesktop, Snap, and arRPC sockets.

## Browser Extension

For a release build, extract the extension ZIP and use that directory in place of the output folder below. For a source build, run the following command after installing dependencies.

```sh
bun run --cwd extension build
```

- **Chromium**: `chrome://extensions` → Developer mode → **Load unpacked** → `extension/.output/chrome-mv3`
- **Firefox / Zen**: `about:debugging#/runtime/this-firefox` → **Load Temporary Add-on…** → `extension/.output/firefox-mv3/manifest.json` *(temporary add-ons clear on browser restart)*

Refresh open media tabs after loading or reloading. The extension ignores incognito/private windows, prioritizes audible playing tabs, and connects to `ws://127.0.0.1:47621/ws/browser` only while active. Its options page also supports an opt-in list of exact hostnames for hostname-only browsing presence.

To pin WebSocket writes to one extension install, set `AIO_RPC_EXTENSION_ORIGIN` to its exact `chrome-extension://...` or `moz-extension://...` origin before starting the daemon.

## Media & Metadata

- **`mpv`**: launch with `--input-ipc-server=/tmp/mpvsocket` (Linux) or `--input-ipc-server=\\.\pipe\mpvsocket` (Windows), or set `sources.mpv_socket` in `config.toml`.
- **Online metadata**: disabled by default. Enable **Online metadata** in the dashboard (**Sources**) or set `metadata = true` under `[sources]`. When enabled, titles/artists/seasons/years are cached in `aio-rpc/metadata.sqlite` under the OS cache directory (7 days for hits, 15 minutes for misses).

| Media / Source | Catalog Fallback Chain |
| --- | --- |
| Games | Detected Steam games get Steam CDN art + **View on Steam** immediately. Otherwise: **Steam Store Search** → **CheapShark** (upgrades to Steam if `steamAppID` exists) → **GOG Catalog** → **[LizardByte GameDB](https://github.com/LizardByte/GameDB)** (keyless IGDB covers and links) → **iTunes App Store** (512×512 icon, covers cross-platform/gacha games like Arknights) → optional `RAWG_API_KEY` ([RAWG](https://rawg.io/apidocs)) → optional `IGDB_CLIENT_ID` + `IGDB_ACCESS_TOKEN` ([IGDB](https://api-docs.igdb.com/)) → optional `STEAMGRIDDB_API_KEY` ([SteamGridDB](https://www.steamgriddb.com/api/v2)) → **Wikipedia** summary fallback. |
| Anime | **AniList** → **Kitsu** → **Jikan (MyAnimeList)** — cover art, canonical title, episode count (`Episode 4 of 28`), and catalog button. |
| TV series | Optional `TMDB_API_KEY` ([TMDB](https://developer.themoviedb.org/reference/search-tv)) → **TVmaze** (upgrades Japanese animation to AniList/Kitsu/MAL) → **Cinemeta Series** (IMDb) → optional `OMDB_API_KEY` (IMDb). |
| Movies | Optional `TMDB_API_KEY` ([TMDB](https://developer.themoviedb.org/reference/search-tv)) → **Cinemeta** (IMDb) → **iTunes Movies** (Apple TV) → optional `OMDB_API_KEY` (IMDb). |
| Music | **iTunes Search** (automatically retries `JP`/`CN`/`KR` storefronts for CJK titles) → **Deezer** → **MusicBrainz + Cover Art Archive** (aliases, multi-artist matching, prefers `Official` releases) → optional `DISCOGS_TOKEN` ([Discogs](https://www.discogs.com/developers)). |

Browser SMTC sessions without an artist/album default to **Watching** rather than **Listening**, and episode titles detected via SMTC/MPRIS can also enrich via TVmaze/AniList even when the browser extension is disconnected. Map extra sites under `[domains]` (e.g. `"anime.example.org" = "anime"`). Only YouTube attaches a direct playback button (`Watch on YouTube`); all other categories link to canonical database or store pages rather than the exact streaming site.

## Games

With online metadata enabled, AIO-RPC checks [GameDB](https://github.com/LizardByte/GameDB) before the App Store. It requests a small title index and then the matching game record. A unique title and matching ID yield an IGDB cover and **View on IGDB** link. Ambiguous results, missing covers and network errors leave the App Store fallback available.

Foreground **Steam** games are matched from local Steam library manifests on Windows and Linux (plus `SteamAppId` on Linux for Steam/Proton) and automatically receive header artwork and a **View on Steam** button.

Non-Steam games are also auto-detected when focused via Unity (`<Game>_Data/` / `UnityPlayer.dll`), Unreal Engine (`Binaries/Win64`), and common launcher library directories (e.g. `Games`, `YostarGames`, `GRYPHLINK`, `HoYoPlay`, `Epic Games`, `GOG Galaxy`, `Riot Games`, `XboxGames`), while skipping launchers, updaters, and crash handlers. Detected games stay active when you alt-tab until the process exits, and games without artwork/links are enriched via the metadata resolver when `sources.metadata = true`.

For custom names, artwork, Steam IDs, or deferral, add explicit mappings under `[games."<executable>"]` (see [config.example.toml](config.example.toml)). Set `defer_to_discord = true` to suppress a mapped game.

## Editor & AI Agent Integrations

- **Neovim 0.10+** (requires `curl`):

```lua
vim.opt.rtp:append('/absolute/path/AIO-RPC/integrations/nvim')
require('aio_rpc').setup({ filenames = false })
```

- **VS Code / Cursor / Windsurf**: load `integrations/vscode` as a dev extension or copy it into your editor's extensions directory as `aio-rpc-local.aio-rpc-0.0.1`. Toggle `aioRpc.shareFilename` only if wanted.
- **Zed**: merge [integrations/zed-tasks.json](integrations/zed-tasks.json) into `.zed/tasks.json`, update the script path, and run **AIO-RPC · Share workspace**. Set `AIO_RPC_FILES=1` to share basenames.
- **Claude Code**: merge [integrations/claude-settings.json](integrations/claude-settings.json) into your Claude settings with updated absolute paths (forward slashes on Windows). Only `cwd`, model, event name, and tool category are forwarded.
- **Oh My Pi (`omp`)**: load `integrations/omp.ts` with its adjacent `lib.mjs` (e.g. `omp -e /absolute/path/integrations/omp.ts`).
- **T3 Code / CLI agents**: invoke [integrations/hook.mjs](integrations/hook.mjs) (Node.js 20+) from lifecycle hooks or pass JSON on stdin (`turn.started`, `tool.started`, `turn.completed`, `thread.closed`):

```sh
node /absolute/path/integrations/hook.mjs t3 planning
node /absolute/path/integrations/hook.mjs t3 editing
node /absolute/path/integrations/hook.mjs t3 waiting
node /absolute/path/integrations/hook.mjs t3 stop
```

Replace `t3` with `codex`, `opencode`, `omp`, `aider`, or `claude`. An optional trailing argument sets the model name.

## Local API

All endpoints listen on loopback only (`127.0.0.1:47621`) with no auth; do not expose the port externally. Request bodies are capped at 32 KiB, unknown JSON fields are rejected, and active sources are capped at 512.

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/presence/push` | Submit an activity update or `{ "source_id": "...", "stop": true }` |
| `POST /v1/events/editor` | Submit `editor` updates and stops |
| `POST /v1/events/agent` | Submit `ai_agent` updates and stops |
| `GET /v1/presence` | Current selected cards (JSON array) |
| `GET /v1/status` | Category states, connected Discord IDs, and `browser_connected` |
| `GET /v1/config` · `PATCH /v1/config` | Read or update settings in `config.toml` |
| `GET /v1/schema` | Rust-generated JSON schemas (`event`, `config`) |
| `WS /ws/browser` | Browser extension event ingestion (120s idle timeout) |
| `WS /v1/stream` | Live card selection stream |
| `WS /v1/log` | Live daemon status event log (no titles or prompts) |

Example push:

```sh
curl -i http://127.0.0.1:47621/v1/presence/push \
  -H 'Content-Type: application/json' \
  -d '{
    "source_id": "music:demo",
    "provider": "player",
    "category": "music",
    "title": "Night Drive",
    "subtitle": "Example Artist",
    "position_secs": 30,
    "duration_secs": 210,
    "ttl_secs": 45
  }'
```

Valid HTTP pushes return `204`. Categories: `game`, `video`, `anime`, `ai_agent`, `editor`, `music`, `browser`. Activity types: `playing`, `listening`, `watching`, `competing`. Agent phases: `planning`, `editing`, `running_tools`, `testing`, `thinking`, `generating`, `waiting`, `idle`.

## Configuration & Privacy

`config.toml` hot-reloads on save; invalid edits keep the last valid config active. See [config.example.toml](config.example.toml) for all fields.

- **Priority order**: active sources → background/idle agents → paused media. Within a tier, `priority` order wins.
- **Per-provider options** under `[providers.<key>]`: `enabled`, `client_id`, `name`, `activity_type`, `status_display_type` (`0` = app name, `1` = state, `2` = details), `idle_timeout_secs` (default `90`), `pause_timeout_secs` (default `0`), `icon_url`, `title_cleaner` (regex).
- **Filtering**: `allowed_providers`, `ignored_providers` (takes precedence), `privacy.ignored_apps`, `privacy.ignored_repos`, `privacy.private_repos`, `privacy.ignored_domains` (exact host + subdomains, including artwork and button URLs).
- **Redaction**: `hide_filenames`, `hide_chat_titles`, and `hide_private_repos` default to `true`. Editor and agent cards strip producer-supplied links, buttons, subtitles, and artwork URLs.

## Verification

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run check
bun test extension/tests integrations
cargo build --locked -p aio-rpc
bun scripts/smoke.ts
```

`scripts/smoke.ts` starts an isolated daemon without the tray, native providers, or Discord ID (requires port `47621` free).
