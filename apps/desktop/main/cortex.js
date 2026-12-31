import { randomUUID } from 'node:crypto';
import { createWriteStream } from 'node:fs';
import { rename, rm } from 'node:fs/promises';
import { pipeline } from 'node:stream/promises';
import { Transform } from 'node:stream';
import { normalizeDashFile } from '@ritmiq/server-core/dash-duration';

const HOME = 'http://192.168.50.10:3939';
const REMOTE = 'https://ritmiq.org';
const MAX_FILE = 512 * 1024 * 1024;
const UUID = /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i;

/** Reuse the LAN decision for a queue, including concurrent starts. */
export function createCortex({ fetchImpl = fetch, now = Date.now } = {}) {
  let expires = 0;
  let available = false;
  let checking;
  async function local() {
    if (now() < expires) return available;
    if (!checking) {
      checking = (async () => {
        try {
          const r = await fetchImpl(`${HOME}/health`, {
            signal: AbortSignal.timeout(1000), redirect: 'error',
          });
          const result = await r.json();
          available = r.ok && result.ok === true && result.service === 'ritmiq';
        } catch { available = false; }
        finally { expires = now() + 45000; checking = null; }
        return available;
      })();
    }
    return checking;
  }

  async function download({ trackId, video, destination, token, session, progress, mode }) {
    if (mode === 'prefer-desktop' || !UUID.test(trackId) || !/^[\w-]{11}$/.test(video)) return null;
    const [near, grant] = await Promise.all([
      local(),
      session ? fetchImpl(`${REMOTE}/v2/ticket`, {
        method: 'POST', redirect: 'error', signal: AbortSignal.timeout(4000),
        headers: { Authorization: `Bearer ${session}`, 'Content-Type': 'application/json' },
        body: JSON.stringify({ track: trackId, video }),
      }).then(r => r.ok ? r.json() : null).catch(() => null) : null,
    ]);
    const query = new URLSearchParams({ yt: video, confirm: '1' });
    const seconds = Math.floor(now() / 1000);
    if (grant?.yt === video && Number.isSafeInteger(grant.exp) && grant.exp > seconds &&
        grant.exp <= seconds + 360 && /^[\w-]{43}$/.test(grant.sig)) {
      query.set('sig', grant.sig);
      query.set('exp', String(grant.exp));
    }
    const hosts = near && (!session || query.has('sig')) ? [HOME, REMOTE] : [REMOTE];
    for (const host of hosts) {
      const tmp = `${destination}.${randomUUID()}.part`;
      const controller = new AbortController();
      const deadline = setTimeout(() => controller.abort(), 120000);
      try {
        // Only the two configured hosts can be contacted; never accept an
        // arbitrary URL from IPC or send a permanent credential over HTTP.
        const headers = host === REMOTE && token && !query.has('sig') ? { Authorization: `Bearer ${token}` } : {};
        const r = await fetchImpl(`${host}/download/${trackId}?${query}`, {
          headers, redirect: 'error', signal: controller.signal,
        });
        const size = Number(r.headers.get('content-length'));
        if (r.status !== 200 || !r.body || !Number.isSafeInteger(size) || size < 12 || size > MAX_FILE ||
            !/^(?:audio|video)\/(?:mp4|x-m4a|m4a)(?:;|$)/i.test(r.headers.get('content-type') ?? '')) {
          controller.abort();
          continue;
        }
        let received = 0, last = -1, prefix = Buffer.alloc(0);
        const validate = new Transform({
          transform(chunk, _, complete) {
            received += chunk.length;
            if (received > size) return complete(new Error('Tamaño inesperado'));
            if (prefix.length < 12) {
              prefix = Buffer.concat([prefix, chunk.subarray(0, 12 - prefix.length)]);
              if (prefix.length === 12 && prefix.toString('ascii', 4, 8) !== 'ftyp') {
                return complete(new Error('Cabecera M4A inválida'));
              }
            }
            const pct = Math.min(99, Math.floor(100 * received / size));
            if (pct > last) { last = pct; progress?.(pct); }
            complete(null, chunk);
          },
        });
        await pipeline(r.body, validate, createWriteStream(tmp, { flags: 'wx', mode: 0o600 }), {
          signal: controller.signal,
        });
        if (received !== size) throw new Error('Transferencia incompleta');
        await normalizeDashFile(tmp);
        await rename(tmp, destination);
        const receipt = r.headers.get('x-ritmiq-delivery');
        return { receipt: UUID.test(receipt ?? '') ? receipt : null, local: host === HOME };
      } catch (error) {
        if (['ENOSPC', 'EACCES', 'EROFS', 'EDQUOT'].includes(error?.code)) throw error;
        if (host === HOME) { available = false; expires = now() + 45000; }
      } finally {
        clearTimeout(deadline);
        controller.abort();
        await rm(tmp, { force: true });
      }
    }
    return null;
  }
  return { download };
}
