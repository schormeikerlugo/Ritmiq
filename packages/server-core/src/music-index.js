// Public metadata only. Never forward a caller's headers or accept arbitrary URLs.
import { videoId } from './cortex-api.js';
const browse = (id) => typeof id === 'string' && /^(UC|VL|MPRE)[\w-]{8,156}$/.test(id);
const text = (v) => (v?.simpleText ?? v?.runs?.map((r) => r.text).join('') ?? '').slice(0, 512);
const nav = (v) => v?.navigationEndpoint?.browseEndpoint?.browseId;
const cover = (v) =>
  v?.musicThumbnailRenderer?.thumbnail?.thumbnails?.map((t) => t.url)
    .reverse().find((s) =>
      /^https:\/\/(?:lh3\.googleusercontent\.com|yt3\.googleusercontent\.com|yt3\.ggpht\.com|i\.ytimg\.com)\//
        .test(s) && s.length <= 2048
    ) ?? null;

function duration(s) {
  if (!/^(?:\d{1,2}:)?\d{1,3}:[0-5]\d$/.test(s)) return null;
  const fields = s.split(':').map(Number);
  if (fields.length === 3 && fields[1] >= 60) return null;
  const n = fields.reduce((a, b) => a * 60 + b, 0);
  return n > 0 && n <= 86400 ? n : null;
}

function song(row, collection) {
  const cols = row?.flexColumns?.map((c) => c.musicResponsiveListItemFlexColumnRenderer?.text);
  const title = text(cols?.[0]);
  const watch = cols?.[0]?.runs?.[0]?.navigationEndpoint?.watchEndpoint;
  const id = row?.playlistItemData?.videoId ?? watch?.videoId;
  const type = watch?.watchEndpointMusicSupportedConfigs?.watchEndpointMusicConfig?.musicVideoType;
  const omv = collection?.startsWith('MPRE') && type === 'MUSIC_VIDEO_TYPE_OMV';
  if (!title || !videoId(id) || (type && type !== 'MUSIC_VIDEO_TYPE_ATV' && !omv)) return null;
  const runs = cols.slice(1).flatMap((c) => c?.runs ?? []);
  const artist = runs.find((r) => browse(nav(r)) && nav(r).startsWith('UC'));
  const record = runs.find((r) => browse(nav(r)) && nav(r).startsWith('MPRE'));
  const seconds = [
    ...runs.map((r) => r.text),
    ...(row.fixedColumns ?? []).map((c) => text(c.musicResponsiveListItemFixedColumnRenderer?.text)),
  ]
    .map(duration).find(Boolean) ?? null;
  const image = cover(row.thumbnail);
  return {
    id,
    title,
    uploader: (artist?.text ?? (collection ? '' : runs[0]?.text) ?? '').slice(0, 256),
    artistId: nav(artist),
    album: record?.text?.slice(0, 256),
    albumId: nav(record),
    albumCover: image,
    thumbnail: image,
    duration: seconds,
    musicTrack: !omv,
    rawTitle: omv ? 'Official Music Video' : '',
  };
}

export function project(data, id) {
  const root = data.contents;
  const sections =
    root?.tabbedSearchResultsRenderer?.tabs?.[0]?.tabRenderer?.content?.sectionListRenderer?.contents ??
      root?.singleColumnBrowseResultsRenderer?.tabs?.[0]?.tabRenderer?.content?.sectionListRenderer
        ?.contents ??
      root?.twoColumnBrowseResultsRenderer?.secondaryContents?.sectionListRenderer?.contents;
  const continuation = data.continuationContents?.musicShelfContinuation;
  if (!Array.isArray(sections) && !continuation) throw new Error('Unrecognized catalogue');
  const albums = [], music = [], seen = new Set();
  let next, topId;
  for (const section of continuation ? [{ musicShelfRenderer: continuation }] : sections) {
    const shelf = section.musicShelfRenderer ?? section.musicPlaylistShelfRenderer;
    if (shelf && (!id?.startsWith('UC') || text(shelf.title) === 'Top songs')) {
      topId = shelf.bottomEndpoint?.browseEndpoint?.browseId;
      next = shelf.continuations?.[0]?.nextContinuationData?.continuation;
      for (const item of shelf.contents ?? []) {
        next ??= item.continuationItemRenderer?.continuationEndpoint?.continuationCommand?.token;
        const track = song(item.musicResponsiveListItemRenderer, id);
        if (track && !seen.has(track.id) && music.length < 200) {
          seen.add(track.id);
          music.push(track);
        }
      }
    }
    const carousel = section.musicCarouselShelfRenderer;
    const label = text(carousel?.header?.musicCarouselShelfBasicHeaderRenderer?.title);
    if (!['Albums', 'Singles', 'Singles & EPs'].includes(label)) continue;
    for (const item of carousel.contents ?? []) {
      const card = item.musicTwoRowItemRenderer, key = nav(card);
      if (
        !browse(key) || !key.startsWith('MPRE') || !text(card.title) || seen.has(key) ||
        albums.length >= 100
      ) continue;
      seen.add(key);
      albums.push({
        id: key,
        title: text(card.title),
        year: text(card.subtitle),
        single: label !== 'Albums',
        cover: cover(card.thumbnailRenderer),
        artist: '',
      });
    }
  }
  const header = data.header?.musicImmersiveHeaderRenderer;
  return {
    music,
    musicContinuation: typeof next === 'string' && next.length <= 8192 ? next : null,
    name: text(header?.title),
    portrait: cover(header?.thumbnail),
    albums,
    topId: browse(topId) && topId.startsWith('VL') ? topId : null,
  };
}

export function normalizeMusic({ query, id, next }) {
  if (id != null) return browse(id) ? { id } : null;
  if (typeof query !== 'string' || query.length > 160 || /@|https?:|[\\\0]|^\s*\//i.test(query)) {
    return null;
  }
  if (next != null && (typeof next !== 'string' || !next || next.length > 8192)) return null;
  const q = query.trim().normalize('NFC').replace(/\s+/g, ' ').toLowerCase();
  return q ? { query: q, next: next ?? null } : null;
}

export async function fetchMusic({ query, id, next }, request = fetch) {
  const url = new URL(`https://music.youtube.com/youtubei/v1/${id ? 'browse' : 'search'}`);
  url.searchParams.set('prettyPrint', 'false');
  if (next) {
    url.searchParams.set('continuation', next);
    url.searchParams.set('ctoken', next);
  }
  const body = id ? { browseId: id } : { query, params: 'EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D' };
  body.context = {
    client: { clientName: 'WEB_REMIX', clientVersion: '1.20240101.00.00', hl: 'en', gl: 'US' },
  };
  const r = await request(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    redirect: 'error',
    signal: AbortSignal.timeout(5500),
  });
  if (!r.ok) {
    await r.body?.cancel();
    throw new Error('Metadata unavailable');
  }
  const chunks = [];
  let n = 0;
  for await (const chunk of r.body) {
    n += chunk.length;
    if (n > 4 * 1024 * 1024) throw new Error('Oversized catalogue');
    chunks.push(chunk);
  }
  return project(JSON.parse(Buffer.concat(chunks).toString()), id);
}
