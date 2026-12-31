import { encryptCookies, withSession } from './device-cookies.js';
import { videoId } from './cortex-api.js';

// Accept only a deliberately supplied Netscape export restricted to YouTube.
export function youtubeSession(input) {
  if (typeof input !== 'string' || Buffer.byteLength(input) > 48000 || input.includes('\0')) return null;
  const rows = [];
  for (const line of input.split(/\r?\n/)) {
    if (!line || (line.startsWith('#') && !line.startsWith('#HttpOnly_'))) continue;
    const fields = line.replace(/^#HttpOnly_/, '').split('\t');
    if (
      fields.length !== 7 || !/^\.?(?:www\.|music\.)?youtube\.com$/i.test(fields[0]) ||
      !/^\d+$/.test(fields[4]) || !fields[5] || !fields[6]
    ) return null;
    rows.push(line);
  }
  return rows.length ? `# Netscape HTTP Cookie File\n${rows.join('\n')}\n` : null;
}

export function musicAccount(db, metadata) {
  db.exec('CREATE TABLE IF NOT EXISTS music_session(owner TEXT PRIMARY KEY, encrypted BLOB NOT NULL)');
  const lookup = db.prepare('SELECT encrypted FROM music_session WHERE owner=?');
  return async ({ action, session, video }, owner) => {
    if (action === 'link') {
      const clean = youtubeSession(session);
      if (!clean) return null;
      const encrypted = encryptCookies(clean);
      db.prepare('INSERT OR REPLACE INTO music_session VALUES(?,?)').run(owner, encrypted);
      return { linked: true };
    }
    if (action === 'unlink') {
      db.prepare('DELETE FROM music_session WHERE owner=?').run(owner);
      return { linked: false };
    }
    const row = lookup.get(owner);
    if (action === 'status') return { linked: !!row };
    if (action !== 'metadata' || !videoId(video)) return null;
    if (!row) return { linked: false };
    const result = await withSession(Buffer.from(row.encrypted), (path) => metadata(video, path));
    if (result?.id !== video) return null;
    const { id, title, uploader, duration, thumbnail } = result;
    return { linked: true, metadata: { id, title, uploader, duration, thumbnail } };
  };
}
