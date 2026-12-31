import { videoId } from './cortex-api.js';

// Only public song rows and administrator-approved corrections enter this table.
// No links to profiles, queries or user-supplied sessions.
export function catalogue(db, now = Date.now) {
  db.exec(`CREATE TABLE IF NOT EXISTS public_songs(
    video TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL,
    seconds INTEGER, album TEXT, approved INTEGER NOT NULL, checked INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS songs_artist ON public_songs(artist COLLATE NOCASE);
    CREATE INDEX IF NOT EXISTS songs_checked ON public_songs(checked)`);
  const put = db.prepare(`INSERT INTO public_songs VALUES(?,?,?,?,?,?,?)
    ON CONFLICT(video) DO UPDATE SET title=excluded.title,artist=excluded.artist,seconds=excluded.seconds,
    album=coalesce(excluded.album,public_songs.album),approved=excluded.approved,checked=excluded.checked
    WHERE public_songs.approved<=excluded.approved`);
  const one = db.prepare(`SELECT video id,title,artist uploader,seconds duration,album,approved
    FROM public_songs WHERE video=? AND (approved=1 OR checked>?)`);
  const artist = db.prepare(
    `SELECT video id,title,artist uploader,seconds duration,album FROM public_songs
    WHERE artist=? COLLATE NOCASE AND (approved=1 OR checked>?) AND seconds BETWEEN 30 AND 899
    ORDER BY approved DESC,checked DESC,video LIMIT 24`,
  );
  const trim = db.prepare(`DELETE FROM public_songs WHERE approved=0 AND (checked<? OR video IN
    (SELECT video FROM public_songs WHERE approved=0 ORDER BY checked DESC LIMIT -1 OFFSET 50000))`);
  const since = () => now() - 30 * 86400_000;
  function store(s, approved = 0) {
    if (!videoId(s.id) || !s.title || !s.uploader || s.musicTrack === false) return;
    put.run(
      s.id,
      s.title.slice(0, 512),
      s.uploader.slice(0, 256),
      Number.isFinite(s.duration) ? Math.round(s.duration) : null,
      s.album || null,
      approved,
      now(),
    );
  }
  return {
    get: (id) => one.get(id, since()),
    byArtist: (name) => artist.all(name, since()),
    correct: (row) =>
      store({
        id: row.yt_id,
        title: row.title,
        uploader: row.artist,
        duration: row.duration_seconds,
        album: row.album,
      }, 1),
    index(data) {
      db.exec('SAVEPOINT music_index');
      try {
        for (const row of data.music) store(row);
        trim.run(since());
        db.exec('RELEASE music_index');
      } catch (e) {
        db.exec('ROLLBACK TO music_index; RELEASE music_index');
        throw e;
      }
      return data;
    },
    apply(data) {
      const music = data.music.map((row) => {
        const known = one.get(row.id, since());
        return known?.approved ? { ...row, ...known, album: known.album || row.album } : row;
      });
      return { ...data, music };
    },
  };
}
