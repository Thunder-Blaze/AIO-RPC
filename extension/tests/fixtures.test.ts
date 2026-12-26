import { expect, test } from "bun:test";
import { Window } from "happy-dom";
import { adapter } from "../adapters";
import { clock } from "../adapters/spotify";
import { siteAdapter } from "../adapters";
import { embedded, showInfo } from "../adapters/streaming";

const video = {
  currentSrc: "blob:sample",
  readyState: 4,
  tagName: "VIDEO",
  currentTime: 130,
  duration: 1440,
  paused: false,
  playbackRate: 1.25,
} as HTMLMediaElement;

test("Crunchyroll series, season and episode are independent from the episode name", () => {
  const read = load(
    "https://www.crunchyroll.com/watch/abc",
    "<a data-t='series-title'>Frieren (English Dub)</a><h1>S1 E4 - The Land Where Souls Rest</h1>",
  );
  expect(read(video)).toMatchObject({
    category: "anime",
    title: "Frieren",
    season: 1,
    episode: 4,
    position_secs: 130,
  });
  expect(
    showInfo(
      "anime-web",
      "anime",
      "Watch One Piece Episode 1123 English Subbed | HiAnime",
    ),
  ).toMatchObject({ title: "One Piece", episode: 1123 });
});

test("generic embedded player uses the parent series and keeps the player clock", () => {
  const read = load(
    "https://hianime.to/watch/example",
    "<h1>Example</h1><a class='ep-item active' data-number='7'></a><iframe></iframe>",
  );
  expect(read(undefined)).toBeUndefined();
  const show = siteAdapter(location.hostname).context?.();
  const frame = load("https://player.example/", "<h1>Player</h1>")(video)!;
  const joined = embedded(frame, show);
  expect(joined).toMatchObject({
    site: "hianime.to",
    title: "Example",
    episode: 7,
    category: "anime",
    position_secs: 130,
    playback_rate: 1.25,
    extra: { player_domain: "player.example" },
  });
  expect(embedded(frame, undefined)).toEqual(frame);
  expect(
    embedded({ ...frame, provider: "anime-web", title: "Player" }, show),
  ).toMatchObject({
    site: "hianime.to",
    title: "Example",
    episode: 7,
    category: "anime",
  });
  expect(embedded({ ...frame, provider: "youtube" }, show).provider).toBe(
    "youtube",
  );
});

test("one global detector works across anime hosts, mirrors and unrecognized domains", () => {
  for (const [host, heading] of [
    ["animepahe.example", "Watch Frieren - 04 Online :: AnimePahe"],
    ["hianime.example", "Watch Frieren Episode 4 English Subbed | HiAnime"],
    ["aniwatchtv.example", "Frieren Ep. 4 - AniWatchTV"],
    [
      "unrelated.example",
      "Watch Frieren Season 1 Episode 4 English Dubbed | Unknown",
    ],
  ]) {
    const read = load("https://" + host + "/watch/title", "");
    document.title = heading;
    expect(read(video)).toMatchObject({
      title: "Frieren",
      episode: 4,
      category: "anime",
      provider: "anime-web",
    });
    expect(siteAdapter(host).context?.()).toMatchObject({
      title: "Frieren",
      episode: 4,
      category: "anime",
    });
  }
  const mirror = load("https://mirror.example/watch/title", "");
  document.title = "Frieren — 04 Online | Mirror";
  expect(mirror(video)).toMatchObject({
    title: "Frieren",
    episode: 4,
    category: "video",
    extra: { media_kind: "series" },
  });
});
test("global structured video detection skips ordinary videos and pages without playback", () => {
  const read = load(
    "https://stream.example/show",
    '<script type="application/ld+json">{"@type":"TVEpisode","genre":"Anime","partOfSeries":{"name":"Example"},"episodeNumber":12,"partOfSeason":{"seasonNumber":2}}</script>',
  );
  expect(read(undefined)).toBeUndefined();
  expect(read(video)).toMatchObject({
    title: "Example",
    category: "anime",
    season: 2,
    episode: 12,
  });
  const movie = load(
    "https://stream.example/movie",
    '<script type="application/ld+json">{"@type":"Movie","name":"Arrival","datePublished":"2016-11-11"}</script>',
  );
  expect(movie(video)).toMatchObject({
    title: "Arrival",
    category: "video",
    year: 2016,
    extra: { media_kind: "movie" },
  });
  const ordinary = load("https://blog.example/post", "<h1>Anime review</h1>");
  document.title = "Anime review";
  expect(ordinary(video)?.provider).toBe("web");
  expect(ordinary(video)?.extra).toBeUndefined();
});

test("Netflix and Prime distinguish a series from a movie", () => {
  const read = load(
    "https://www.netflix.com/watch/abc",
    '<div data-uia="video-title"><h4>Severance</h4><span>S2</span><span>E3</span></div>',
  );
  expect(read(video)).toMatchObject({
    provider: "netflix",
    title: "Severance",
    season: 2,
    episode: 3,
    subtitle: "S02E03",
  });
  const film = load(
    "https://www.primevideo.com/detail/abc",
    '<div class="atvwebplayersdk-title-text">Arrival (2016)</div>',
  )(video);
  expect(film).toMatchObject({ title: "Arrival", year: 2016 });
  expect(film?.episode).toBeUndefined();
});

function load(url: string, html: string) {
  const window = new Window({ url });
  window.document.body.innerHTML = html;
  Object.assign(globalThis, {
    document: window.document,
    location: window.location,
  });
  return adapter(window.location.hostname);
}
test("YouTube metadata, position, rate and canonical link", () => {
  const read = load(
    "https://www.youtube.com/watch?v=abcdefghijk&list=hidden",
    '<ytd-watch-metadata><h1><yt-formatted-string>Sample track</yt-formatted-string></h1></ytd-watch-metadata><div id="owner"><div id="channel-name"><a>Band - Topic</a></div></div>',
  );
  const event = read({
    currentSrc: "blob:sample",
    readyState: 4,
    tagName: "VIDEO",
    currentTime: 34,
    duration: 230,
    paused: false,
    playbackRate: 1.25,
  } as HTMLMediaElement);
  expect(event?.category).toBe("music");
  expect(event?.title).toBe("Sample track");
  expect(event?.subtitle).toBe("Band");
  expect(event?.position_secs).toBe(34);
  expect(event?.playback_rate).toBe(1.25);
  expect(event?.url).toBe("https://www.youtube.com/watch?v=abcdefghijk");
});
test("Spotify works without a page media element", () => {
  const read = load(
    "https://open.spotify.com/",
    '<a data-testid="context-item-link">Song</a><span data-testid="playback-position">1:23</span><button aria-label="Pause" data-testid="control-button-playpause"></button>',
  );
  const event = read(undefined);
  expect(event?.position_secs).toBe(83);
  expect(event?.is_playing).toBe(true);
  expect(clock("1:02:03")).toBe(3723);
});
test("AI adapter never forwards the document title or chat URL", () => {
  const read = load(
    "https://chatgpt.com/c/private",
    '<title>private</title><button data-testid="stop-button"></button>',
  );
  const row = read(undefined);
  expect(row?.phase).toBe("generating");
  expect(JSON.stringify(row)).not.toContain("private");
});
