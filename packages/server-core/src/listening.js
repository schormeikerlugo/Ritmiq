import { videoId } from './cortex-api.js';

const uuid = (s) => typeof s === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(s);
const duration = (s) => Number.isSafeInteger(s) && s >= 0 && s <= 604800;
const field = (s) => typeof s === 'string' && s.length <= 512;

export function listening(db, songs) {
  db.exec(`CREATE TABLE IF NOT EXISTS listening_history(
    owner TEXT NOT NULL, id TEXT NOT NULL, track_id TEXT,yt_id TEXT,title TEXT NOT NULL,
    artist TEXT, duration_seconds INTEGER, duration_played_seconds INTEGER NOT NULL,
    played_at TEXT NOT NULL, PRIMARY KEY(owner,id));
    CREATE INDEX IF NOT EXISTS listening_recent ON listening_history(owner,played_at DESC,id DESC)`);
  const put = db.prepare(`INSERT INTO listening_history VALUES(?,?,?,?,?,?,?,?,?)
    ON CONFLICT(owner,id) DO UPDATE SET duration_played_seconds=max(excluded.duration_played_seconds,duration_played_seconds)`);
  const recent = db.prepare(
    `SELECT id,track_id,yt_id,title,artist,duration_seconds,duration_played_seconds,played_at
    FROM listening_history WHERE owner=? AND played_at>=? ORDER BY played_at DESC,id DESC LIMIT 500 OFFSET ?`,
  );
  const totals = db.prepare(`SELECT count(*) plays, coalesce(sum(duration_played_seconds),0) seconds,
    count(distinct yt_id) songs FROM listening_history WHERE owner=? AND played_at>=?`);
  const artists = db.prepare(`SELECT artist,count(*) plays FROM listening_history
    WHERE owner=? AND played_at>=? AND artist IS NOT NULL GROUP BY artist ORDER BY plays DESC,artist LIMIT 10`);
  function record({ rows }, owner) {
    if (
      !Array.isArray(rows) || !rows.length || rows.length > 50 ||
      rows.some((r) =>
        !r || r.user_id !== owner ||
        !uuid(r.id) || (r.track_id != null && !uuid(r.track_id)) ||
        (r.yt_id != null && !videoId(r.yt_id)) ||
        !field(r.title) || (r.artist != null && !field(r.artist)) ||
        !duration(r.duration_played_seconds) ||
        (r.duration_seconds != null && !duration(r.duration_seconds)) ||
        !Number.isFinite(Date.parse(r.played_at))
      )
    ) return null;
    db.exec('SAVEPOINT record_listens');
    try {
      for (const r of rows) {
        put.run(
          owner,
          r.id,
          r.track_id ?? null,
          r.yt_id ?? null,
          r.title,
          r.artist ?? null,
          r.duration_seconds ?? null,
          r.duration_played_seconds,
          new Date(r.played_at).toISOString(),
        );
      }
      db.exec('RELEASE record_listens');
      return { accepted: rows.length };
    } catch (e) {
      db.exec('ROLLBACK TO record_listens; RELEASE record_listens');
      throw e;
    }
  }
  function history({ since = 0, offset = 0 }, owner) {
    if (
      !Number.isSafeInteger(offset) || offset < 0 || offset > 100000 ||
      !Number.isFinite(new Date(since).getTime())
    ) return null;
    return recent.all(owner, new Date(since).toISOString(), offset);
  }
  function stats({ since = 0 }, owner) {
    if (!Number.isFinite(new Date(since).getTime())) return null;
    const start = new Date(since).toISOString();
    return { ...totals.get(owner, start), artists: artists.all(owner, start) };
  }
  function recommend({ seed = '', kind }, owner) {
    if (
      !field(seed) || !['mix-by-track', 'similar-artist', 'auto-genre-mix', 'discover'].includes(kind)
    ) return null;
    const top = artists.all(owner, new Date(Date.now() - 90 * 86400_000).toISOString());
    const known = new Set(recent.all(owner, '', 0).map((r) => r.yt_id));
    const names = seed ? [seed.split('::')[0]] : top.map((r) => r.artist);
    const tracks = [];
    for (const name of names) {
      for (const track of songs.byArtist(name)) {
        if (known.has(track.id)) continue;
        tracks.push(track);
        known.add(track.id);
        if (tracks.length === 16) return { tracks, seed: names[0] };
      }
    }
    return { tracks, seed: names[0] };
  }
  return { record, history, stats, recommend };
}
