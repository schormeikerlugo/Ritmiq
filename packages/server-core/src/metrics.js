// Only bounded counters and timings. Never retain URLs, credentials or identities.
export function createMetrics() {
  const series = new Map();
  function observe(name, elapsed, bytes = 0, failed = false) {
    const s = series.get(name) ?? { count: 0, errors: 0, bytes: 0, recent: [] };
    s.recent[s.count++ % 256] = Math.round(elapsed * 100) / 100;
    s.bytes += bytes;
    if (failed) s.errors++;
    series.set(name, s);
  }
  function attach(res, name) {
    const start = performance.now();
    let first = null, bytes = 0;
    for (const method of ['write', 'end']) {
      const original = res[method];
      res[method] = function (chunk, ...args) {
        if (typeof chunk === 'string' || ArrayBuffer.isView(chunk)) {
          bytes += Buffer.byteLength(chunk);
          if (bytes && first === null) first = performance.now() - start;
        }
        return original.call(this, chunk, ...args);
      };
    }
    res.once('close', () => {
      const failed = res.statusCode >= 400 || !res.writableFinished;
      if (first !== null && res.statusCode < 400) observe(`${name}.firstWrite`, first);
      observe(name, performance.now() - start, bytes, failed);
    });
  }
  function snapshot() {
    return Object.fromEntries([...series].map(([key, { count, errors, bytes, recent }]) => {
      const sorted = [...recent].sort((a, b) => a - b);
      const quantile = (p) => sorted[Math.ceil(sorted.length * p) - 1];
      return [key, { count, errors, bytes, p50Ms: quantile(.5), p95Ms: quantile(.95) }];
    }));
  }
  return { attach, observe, snapshot };
}
