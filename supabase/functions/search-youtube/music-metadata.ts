// Optional enrichment for Native. Retain descriptive metadata only.
import { INNERTUBE_CONTEXT_MUSIC, nodeText } from "../_shared/innertube.ts";

type Ref = {
  title: string;
  artist: string;
  album: string;
  seconds: number;
  source: string;
  isrc?: string;
};
const cache = new Map<
  string,
  { until: number; value: ReturnType<typeof collect> }
>();
const last = new Map<string, number>();

async function request(url: URL, init: RequestInit = {}) {
  const r = await fetch(url, {
    ...init,
    signal: AbortSignal.timeout(1400),
    redirect: "error",
  });
  if (!r.ok) throw new Error("metadata unavailable");
  return r.json();
}

export function extractSongs(data: any) {
  const sections = data?.contents?.tabbedSearchResultsRenderer?.tabs?.[0]
    ?.tabRenderer?.content?.sectionListRenderer?.contents ?? [];
  const songs = [];
  for (const section of sections) {
    for (const entry of section?.musicShelfRenderer?.contents ?? []) {
      const v = entry.musicResponsiveListItemRenderer;
      const cols = v?.flexColumns?.map((c: any) =>
        c.musicResponsiveListItemFlexColumnRenderer?.text
      );
      const endpoint = cols?.[0]?.runs?.[0]?.navigationEndpoint?.watchEndpoint;
      const id = v?.playlistItemData?.videoId ?? endpoint?.videoId;
      const type = endpoint?.watchEndpointMusicSupportedConfigs
        ?.watchEndpointMusicConfig?.musicVideoType;
      if (
        !id || !/^[\w-]{11}$/.test(id) ||
        (type && type !== "MUSIC_VIDEO_TYPE_ATV")
      ) continue;
      const title = nodeText(cols?.[0]);
      const runs = cols?.[1]?.runs ?? [];
      const artist = runs.find((r: any) =>
        r.navigationEndpoint?.browseEndpoint?.browseId?.startsWith("UC")
      )?.text ??
        runs[0]?.text;
      const album = runs.find((r: any) =>
        r.navigationEndpoint?.browseEndpoint?.browseId?.startsWith("MPRE")
      )?.text ?? "";
      const clock = runs.map((r: any) =>
        r.text
      ).find((s: string) =>
        /^\d{1,2}:\d\d(?::\d\d)?$/.test(s)
      );
      const duration = clock
        ? clock.split(":").reduce(
          (n: number, s: string) => n * 60 + Number(s),
          0,
        )
        : null;
      if (title && artist) {
        songs.push({
          id,
          title,
          uploader: artist,
          album,
          duration,
          musicTrack: true,
        });
      }
      if (songs.length === 12) return songs;
    }
  }
  return songs;
}

export function catalogReferences(provider: string, data: any): Ref[] {
  const refs: Ref[] = [];
  for (
    const r of (data.results ?? data.data ?? data.recordings ?? []).slice(0, 10)
  ) {
    const title = r.trackName ?? r.title;
    const artist = r.artistName ?? r.artist?.name ??
      r["artist-credit"]?.[0]?.name;
    const seconds = Math.round(
      r.duration ?? ((r.trackTimeMillis ?? r.length) / 1000),
    );
    if (
      !title || !artist || !Number.isFinite(seconds) || seconds < 1 ||
      seconds > 86400
    ) continue;
    refs.push({
      title,
      artist,
      seconds,
      source: provider,
      isrc: r.isrc ?? r.isrcs?.[0],
      album: r.collectionName ?? r.album?.title ?? r.releases?.[0]?.title ?? "",
    });
  }
  return refs;
}

async function references(
  provider: string,
  endpoint: string,
  params: Record<string, string>,
  gap: number,
) {
  if (Date.now() - (last.get(provider) ?? 0) < gap) return [];
  last.set(provider, Date.now());
  const url = new URL(endpoint);
  url.search = new URLSearchParams({ ...params, limit: "8" }).toString();
  return catalogReferences(
    provider,
    await request(url, {
      headers: { "User-Agent": "Ritmiq/2.0 (https://ritmiq.org)" },
    }),
  );
}

async function collect(query: string, includeSongs: boolean) {
  const music = includeSongs
    ? request(
      new URL("https://music.youtube.com/youtubei/v1/search?prettyPrint=false"),
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          context: INNERTUBE_CONTEXT_MUSIC,
          query,
          params: "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D",
        }),
      },
    ).then(extractSongs).catch(() => [])
    : Promise.resolve([]);
  const refs = await Promise.all([
    references("iTunes", "https://itunes.apple.com/search", {
      term: query,
      entity: "song",
      media: "music",
    }, 3100),
    references("Deezer", "https://api.deezer.com/search", { q: query }, 500),
  ].map((p) => p.catch(() => [])));
  const list = refs.flat();
  if (!list.length) {
    const safe = query.replace(/[^\p{L}\p{N} ]/gu, " ").trim();
    if (safe) {
      list.push(
        ...await references(
          "MusicBrainz",
          "https://musicbrainz.org/ws/2/recording",
          { query: safe, fmt: "json" },
          1200,
        ).catch(() => []),
      );
    }
  }
  return { music: await music, references: list };
}

export function musicMetadata(input: string, includeSongs = true) {
  const query = input.trim().replace(/\s+/g, " ");
  const key = `${includeSongs}:${query.toLowerCase()}`;
  const previous = cache.get(key);
  if (previous && previous.until > Date.now()) return previous.value;
  if (cache.size >= 128) cache.delete(cache.keys().next().value!);
  const value = collect(query, includeSongs);
  cache.set(key, { value, until: Date.now() + 15 * 60_000 });
  return value;
}
