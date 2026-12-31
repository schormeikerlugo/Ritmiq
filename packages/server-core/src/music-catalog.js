import { randomUUID } from 'node:crypto';

// The receipt is bound to the exact library row in Supabase. It never
// authorizes an edit on its own. No account credentials over the LAN.
export function attachDelivery(req, res, track, video, deliver) {
  if (req.method !== 'GET' || req.headers.range ||
      !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(track) ||
      !/^[a-zA-Z0-9_-]{11}$/.test(video)) return;
  const token = randomUUID();
  res.setHeader('X-Ritmiq-Delivery', token);
  res.setHeader('Cache-Control', 'private, no-store');
  res.once('finish', () => {
    if (res.statusCode !== 200 || !Number(res.getHeader('Content-Length'))) return;
    deliver({ p_token: token, p_track: track, p_yt: video })
      .catch(() => console.warn('[catalog] No se pudo confirmar la entrega.'));
  });
}

// Corrections come exclusively from the database, never from a public
// /art/resolve payload. A later decision has its own revision and survives
// an acknowledgment for the previous one.
export function catalogWorker({ rpc, art, lyrics, lookup, correct }) {
  let busy = false;
  return async function run() {
    if (busy) return;
    busy = true;
    try {
      const jobs = await rpc('music_jobs', {});
      for (const row of jobs) {
        correct?.(row);
        const track = { ytId: row.yt_id, title: row.title, artist: row.artist,
          durationSeconds: row.duration_seconds };
        const lrc = await lookup(track);
        await art.recheck(track);
        await lyrics.recheck({ ...track, lrc });
        await rpc('music_jobs', { p_done: row.revision });
      }
      return jobs.length > 0;
    } finally { busy = false; }
  };
}
