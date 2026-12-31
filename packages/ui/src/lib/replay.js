// Temporary, account-scoped copies of signed library streams. Never touch
// audioBlobs, issue download receipts, or fetch a second copy for storage.
import Dexie from 'dexie';
const DAY = 86400000, MiB = 1024 * 1024;
const mime = 'audio/mp4; codecs="mp4a.40.2"';
const db = new Dexie('ritmiq-replay');
db.version(1).stores({ entries: 'key,owner,used', bodies: 'key' });
const issued = new Map();
let generation = 0;
const uuid = (s) => typeof s === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(s);
function cacheKey(owner, track) {
  if (
    !uuid(owner) || !uuid(track?.id) || !/^[-\w]{11}$/.test(track.ytId) ||
    (track.userId && track.userId !== owner)
  ) return null;
  return `${owner}:${track.id}:${track.ytId}`;
}
export async function replaySize(owner, clear = false) {
  if (!uuid(owner)) return 0;
  if (clear) generation++;
  const max = globalThis.window?.ritmiq ? 5120 : import.meta.env?.VITE_TARGET === 'tv' ? 512 : 256;
  const quota = await navigator.storage?.estimate?.().catch(() => null);
  const limit = Math.min(max * MiB, quota?.quota ? Math.floor(quota.quota * .15) : Infinity);
  return db.transaction('rw', db.entries, db.bodies, async () => {
    const entries = await db.entries.where('owner').equals(owner).sortBy('used');
    let size = 0;
    for (const row of entries.reverse()) {
      if (clear || row.expires <= Date.now() || size + row.size > limit) {
        await db.entries.delete(row.key);
        await db.bodies.delete(row.key);
        const url = issued.get(row.key);
        if (url) URL.revokeObjectURL(url);
        issued.delete(row.key);
      } else size += row.size;
    }
    return size;
  });
}
export async function replayURL(owner, track) {
  const key = cacheKey(owner, track);
  if (!key) return null;
  try {
    const row = await db.entries.get(key);
    if (!row || row.expires <= Date.now()) return null;
    if (Date.now() - row.used > 60000) await db.entries.update(key, { used: Date.now() });
    if (issued.has(key)) return issued.get(key);
    const value = await db.bodies.get(key);
    if (!value?.blob || value.blob.size !== row.size) return null;
    const url = URL.createObjectURL(value.blob);
    if (issued.size >= 6) {
      const first = issued.keys().next().value;
      URL.revokeObjectURL(issued.get(first));
      issued.delete(first);
    }
    issued.set(key, url);
    return url;
  } catch {
    return null;
  }
}
async function store(owner, key, blob, rev) {
  if (
    blob.size < 12 || blob.size > 32 * MiB || (await blob.slice(4, 8).text()) !== 'ftyp' ||
    rev !== generation
  ) return;
  await db.transaction('rw', db.entries, db.bodies, async () => {
    if (rev !== generation) return;
    await db.bodies.put({ key, blob });
    await db.entries.put({
      key,
      owner,
      size: blob.size,
      used: Date.now(),
      expires: Date.now() + 7 * DAY,
    });
  });
  await replaySize(owner);
}

// Only known fragmented AAC streams use MSE. Safari and nonfragmented MP4
// retain the platform's native range handling and background playback.
export function streamReplay(owner, track, source) {
  const key = cacheKey(owner, track);
  if (!key || !globalThis.MediaSource?.isTypeSupported?.(mime)) return null;
  const url = new URL(source);
  if (
    url.origin !== 'https://ritmiq.org' || url.pathname !== `/stream/${track.id}` ||
    url.searchParams.get('yt') !== track.ytId || !url.searchParams.has('sig') ||
    url.searchParams.get('replay') !== 'aac'
  ) return null;
  const media = new MediaSource(), playback = URL.createObjectURL(media);
  const abort = new AbortController(), rev = generation;
  const stop = () => {
    abort.abort();
    URL.revokeObjectURL(playback);
  };
  media.addEventListener('sourceclose', stop, { once: true });
  media.addEventListener('sourceopen', async () => {
    try {
      const buffer = media.addSourceBuffer(mime);
      const response = await fetch(url, {
        signal: abort.signal,
        redirect: 'error',
        credentials: 'omit',
      });
      const size = Number(response.headers.get('content-length'));
      if (
        response.status !== 200 || !response.body || !(size >= 12 && size <= 32 * MiB) ||
        !/^(?:audio|video)\/mp4/i.test(response.headers.get('content-type') ?? '')
      ) throw Error();
      const reader = response.body.getReader(), pieces = [];
      let total = 0;
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        total += value.byteLength;
        if (total > size) throw Error();
        pieces.push(value);
        await new Promise((resolve, reject) => {
          const end = () => {
              cleanup();
              resolve();
            },
            fail = () => {
              cleanup();
              reject(Error());
            };
          function cleanup() {
            buffer.removeEventListener('updateend', end);
            buffer.removeEventListener('error', fail);
            abort.signal.removeEventListener('abort', fail);
          }
          buffer.addEventListener('updateend', end);
          buffer.addEventListener('error', fail);
          abort.signal.addEventListener('abort', fail);
          try {
            buffer.appendBuffer(value);
          } catch {
            fail();
          }
        });
      }
      if (total !== size) throw Error();
      media.endOfStream();
      await store(owner, key, new Blob(pieces, { type: 'audio/mp4' }), rev).catch(() => {});
    } catch {
      abort.abort();
      if (media.readyState === 'open') {
        try {
          media.endOfStream('network');
        } catch {}
      }
    }
  }, { once: true });
  return { url: playback, stop };
}
