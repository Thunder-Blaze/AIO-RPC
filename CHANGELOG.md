# Changelog

## Unreleased

- Discord cards now show Games, Songs, YouTube, Anime or Video above the actual title. Browser, editor and AI cards also use descriptive names. Explicit provider names still take precedence, and the dashboard previews the new wording.

## v0.0.1 — 2026-12-30

The first public release of AIO-RPC brings games, music, video, editors and AI tools together in Discord Rich Presence. Choose one activity by priority or publish several with separate Discord Application IDs. Preview cards locally before sharing anything with Discord.

### Getting started

1. Extract the Windows x64, Linux x64, macOS Apple silicon or macOS Intel archive. The macOS builds are experimental and lack native media, foreground window and tray support.
2. Copy `config.example.toml` to `config.toml`. Add your Discord Application ID as `client_id` for publishing, or leave it unset for preview mode.
3. Run `.\aio-rpc.exe config.toml` on Windows or `./aio-rpc config.toml` on Linux and macOS. Open [the local dashboard](http://127.0.0.1:47621).
4. Optionally extract the Chrome or Firefox MV3 ZIP. Load it unpacked in Chromium or select its manifest as a temporary add-on in Firefox or Zen.

See the [setup guide](https://github.com/Thunder-Blaze/AIO-RPC/blob/v0.0.1/README.md#quick-start) for Discord setup, integrations and privacy settings. Use `SHA256SUMS.txt` to verify the six downloadable archives.

### Presence and controls

- Added a Rust and Tokio daemon with a loopback HTTP and WebSocket API, expiring events, schema-derived TypeScript types and hot-reloading TOML configuration.
- Added priority selection, fallback on pause or expiry, and concurrent Discord IPC connections with reconnect backoff. Supported clients include Discord, Vesktop and arRPC.
- Added Playing, Listening, Watching and Competing cards with configurable member-list text, progress bars, artwork, clickable links and buttons.
- Built an embedded Svelte dashboard with live previews, source switches, priority ordering, pause controls, privacy settings, connection status and an event log. Added Windows and Linux tray controls.

### Activity sources

- Added Windows SMTC, Linux MPRIS and mpv IPC playback tracking, including pause, seek, playback rate and live streams.
- Added Chromium and Firefox extensions with multi-tab selection, native media deduplication and adapters for YouTube, music services, streaming sites and AI apps. Generic media detection covers embedded and open Shadow DOM players.
- Added editor and agent detection, project and Git branch context, Neovim and VS Code integrations, Zed tasks, and hooks for Claude Code, T3 Code and omp.
- Added Steam, Proton, Wine and manual game mappings. Extended detection to Unity, Unreal Engine and common launcher libraries, including Arknights and Endfield. Filtered launchers and helpers and kept detected games active across window switches.

### Artwork, links and privacy

- Added opt-in metadata lookups, media filename parsing and a local SQLite cache with separate expiry times for hits and misses.
- Added anime, TV and film lookups through AniList, Kitsu, Jikan, TVmaze, Cinemeta, iTunes Movies and optional TMDB and OMDb.
- Added iTunes music search with regional storefronts, Deezer, MusicBrainz, Cover Art Archive and optional Discogs. Improved artist and official release matching.
- Added clickable YouTube thumbnails and watch buttons. Native browser media can recover thumbnails by matching both title and channel. Other built-in media links point to catalogs and stores.
- Added Steam art and store links, CheapShark, GOG, LizardByte GameDB, the App Store and Wikipedia, plus optional RAWG, IGDB and SteamGridDB integrations. GameDB supplies IGDB covers without API credentials before the App Store fallback.
- Added provider, domain, application and repository filters. Filenames and chat titles are hidden by default, and online metadata starts disabled.

### Distribution and development

- Added manual release builds for four desktop targets and two browser extensions, with checksums, example configuration and bundled integrations.
- Added owner-approved tests for contributor pull requests, setup and security guides, Discord card screenshots and a pre-rendered Mermaid architecture diagram.
