import { Transform } from 'node:stream';
import { setTimeout as delay } from 'node:timers/promises';

// This is an application-level budget for remote file copies. Never buffer or
// throttle the player, HTTP range seeks, control messages or LAN transfers.
export function traffic(
  { now = () => performance.now(), sleep = delay, mbps = Number(process.env.RITMIQ_BACKGROUND_MBPS) } =
    {},
) {
  const capacity = Number.isFinite(mbps) && mbps > 0 ? mbps : 4;
  let playing = 0, downloads = 0, until = 0, pacedBytes = 0, next = 0;
  function active() {
    return playing > 0 || now() < until;
  }
  function attach(req, res, kind) {
    if (!['stream', 'download'].includes(kind) || req.method !== 'GET') return;
    const ip = req.socket?.remoteAddress?.replace(/^::ffff:/, '');
    const loopback = ip === '::1' || ip === '127.0.0.1';
    const remote = loopback
      ? !!req.headers['cf-ray']
      : !/^10\.|^192\.168\.|^172\.(1[6-9]|2\d|3[01])\./.test(ip ?? '');
    if (!remote) return;
    if (kind === 'stream') {
      playing++;
      res.once('close', () => {
        playing--;
        until = now() + 2000;
      });
      return;
    }
    downloads++;
    const stop = new AbortController();
    res.once('close', () => {
      downloads--;
      stop.abort();
    });
    res.pace = new Transform({
      transform(chunk, _encoding, done) {
        if (!active() || res.destroyed) return done(null, chunk);
        const time = now(), at = Math.max(time, next);
        next = at + chunk.length * 8 / (capacity * 1000);
        pacedBytes += chunk.length;
        if (at <= time) return done(null, chunk);
        sleep(at - time, undefined, { signal: stop.signal }).then(
          () => done(null, chunk),
          (err) => done(err),
        );
      },
    });
  }
  return {
    attach,
    snapshot: () => ({ playing, downloads, limited: active(), backgroundMbps: capacity, pacedBytes }),
  };
}
