import { createHmac } from 'node:crypto';
import { gzip } from 'node:zlib';
import { promisify } from 'node:util';
const compress = promisify(gzip);

export const videoId = (v) => typeof v === 'string' && /^[\w-]{11}$/.test(v);
const uuid = (v) => typeof v === 'string' && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(v);

export function ticket({ track, video }, secret, now = Date.now()) {
  if (!secret || !videoId(video) || (!uuid(track) && track !== `yt:${video}`)) return null;
  const exp = Math.floor(now / 1000) + 300;
  const sig = createHmac('sha256', secret).update(`${track}|${video}|${exp}`).digest('base64url');
  return { yt: video, exp, sig };
}

// Each operation has a fixed name and a bounded request body. Identity never
// comes from the body, query parameters, or a forwarded address.
export function cortexApi({ verify, allowed, operations, touch = () => {} }) {
  const windows = new Map();
  return async (req, res, path) => {
    const reply = async (code, data) => {
      let payload = Buffer.from(JSON.stringify(data));
      const headers = {
        'Content-Type': 'application/json',
        'Cache-Control': 'private, no-store',
        Vary: 'Origin, Accept-Encoding',
      };
      if (
        code === 200 && payload.length >= 1024 &&
        ['/v2/music', '/v2/art', '/v2/recommendations'].includes(path) &&
        /(?:^|,)\s*gzip\s*(?:,|$)/i.test(req.headers['accept-encoding'] ?? '')
      ) {
        const zip = await compress(payload, { level: 3 });
        if (zip.length < payload.length) {
          payload = zip;
          headers['Content-Encoding'] = 'gzip';
        }
      }
      if (res.destroyed) return;
      res.writeHead(code, { ...headers, 'Content-Length': payload.length });
      res.end(payload);
    };
    if (req.method !== 'POST' || !Object.hasOwn(operations, path)) return reply(404, {});
    const bearer = /^Bearer ([^\s]+)$/i.exec(req.headers.authorization ?? '')?.[1];
    if (!bearer || bearer.length > 8192) return reply(401, {});
    try {
      const user = await verify(bearer);
      if (!uuid(user?.userId) || !allowed(user)) return reply(403, {});
      touch(user.userId);
      const now = Date.now();
      const key = `${user.userId}:${path}`;
      const window = windows.get(key);
      if (!window || window.until <= now) {
        if (windows.size >= 4096) windows.delete(windows.keys().next().value);
        windows.set(key, { until: now + 60_000, n: 1 });
      } else if (++window.n > 120) return reply(429, {});
      const chunks = [];
      let size = 0;
      for await (const chunk of req) {
        size += chunk.length;
        if (size > 65536) return reply(413, {});
        chunks.push(chunk);
      }
      let body;
      try {
        body = JSON.parse(Buffer.concat(chunks).toString());
      } catch {
        return reply(400, {});
      }
      if (!body || typeof body !== 'object' || Array.isArray(body)) return reply(400, {});
      const result = await operations[path](body, user.userId);
      return result == null ? reply(400, {}) : reply(200, result);
    } catch (error) {
      if (!res.headersSent) {
        if (error.retryAfter) res.setHeader('Retry-After', String(error.retryAfter));
        reply(503, error.retryAfter ? { busy: true } : {});
      }
    }
  };
}
