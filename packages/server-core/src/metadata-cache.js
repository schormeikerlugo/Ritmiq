import { createHash } from 'node:crypto';
import { Busy } from './workload.js';

const DAY = 86400_000;
export function metadataCache(
  db,
  { now = Date.now, report = () => {}, capacity = 128, limit = 64 * 1024 * 1024 } = {},
) {
  db.exec(`CREATE TABLE IF NOT EXISTS metadata_cache(
    key TEXT PRIMARY KEY, payload TEXT NOT NULL, bytes INTEGER NOT NULL,
    saved INTEGER NOT NULL, expires INTEGER NOT NULL, stale INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS metadata_by_age ON metadata_cache(saved)`);
  const read = db.prepare('SELECT * FROM metadata_cache WHERE key=?');
  const save = db.prepare('INSERT OR REPLACE INTO metadata_cache VALUES(?,?,?,?,?,?)');
  const trim = db.prepare(`DELETE FROM metadata_cache WHERE stale<? OR key IN
    (SELECT key FROM (SELECT key,sum(bytes) OVER(ORDER BY saved DESC,rowid DESC) AS total FROM metadata_cache)
     WHERE total>?)`);
  const hot = new Map(), pending = new Map(), cooldown = new Map();
  function remember(key, entry) {
    hot.delete(key);
    if (hot.size >= capacity) hot.delete(hot.keys().next().value);
    hot.set(key, entry);
  }
  function refresh(key, load, ttl) {
    if (pending.has(key)) {
      report('joined');
      return pending.get(key);
    }
    if (pending.size >= 128 || (cooldown.get(key) ?? 0) > now()) return Promise.reject(new Busy());
    const task = Promise.resolve().then(load).then((value) => {
      const empty = !value?.music?.length && !value?.albums?.length && !value?.items?.length;
      const saved = now(), expires = saved + (empty ? 900_000 : ttl);
      const stale = expires + (empty ? 0 : DAY);
      const payload = JSON.stringify(value), bytes = Buffer.byteLength(payload);
      if (bytes <= Math.min(512 * 1024, limit)) {
        save.run(key, payload, bytes, saved, expires, stale);
        trim.run(saved, limit);
        remember(key, { value, expires, stale });
      }
      cooldown.delete(key);
      return value;
    }).catch((err) => {
      if (err instanceof Busy) throw err;
      if (cooldown.size >= 256) cooldown.delete(cooldown.keys().next().value);
      cooldown.set(key, now() + 15000);
      throw err;
    }).finally(() => pending.delete(key));
    pending.set(key, task);
    return task;
  }
  return async function cached(namespace, query, load, ttl = DAY) {
    const key = createHash('sha256').update(JSON.stringify([namespace, query])).digest('hex');
    let entry = hot.get(key);
    const source = entry ? 'ram' : 'disk';
    if (!entry) {
      const row = read.get(key);
      if (row && row.stale > now() && row.saved <= now()) {
        try {
          entry = { value: JSON.parse(row.payload), expires: row.expires, stale: row.stale };
        } catch { /* overwrite corrupt row on the next successful read */ }
      }
    }
    if (entry && entry.stale > now()) {
      remember(key, entry);
      if (entry.expires <= now()) {
        report('stale');
        refresh(key, load, ttl).catch(() => {});
      } else report(source);
      return entry.value;
    }
    if (!pending.has(key)) report('miss');
    return refresh(key, load, ttl);
  };
}

export function musicTTL({ id, next }) {
  if (next) return 15 * 60_000;
  return id?.startsWith('MPRE') ? 30 * DAY : id ? 7 * DAY : DAY;
}
