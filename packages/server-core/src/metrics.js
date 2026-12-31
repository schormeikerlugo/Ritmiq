// Only bounded counters and timings. Never retain URLs, credentials or identities.
export function createMetrics() {
  const series = new Map();
  const active = new Map();
  const users = new Map();
  let cpu = process.cpuUsage(), sampledAt = performance.now(), used = 0;
  function touch(id) {
    if (!id) return;
    if (users.size >= 4096) users.delete(users.keys().next().value);
    users.set(id, performance.now());
  }
  const traffic = Array.from({ length: 10 }, () => ({ second: 0, bytes: 0 }));
  function recordBytes(bytes) {
    const second = Math.floor(performance.now() / 1000);
    const slot = traffic[second % traffic.length];
    if (slot.second !== second) {
      slot.second = second;
      slot.bytes = 0;
    }
    slot.bytes += bytes;
  }
  function observe(name, elapsed, bytes = 0, failed = false) {
    const s = series.get(name) ?? { count: 0, errors: 0, bytes: 0, recent: [] };
    s.recent[s.count++ % 256] = Math.round(elapsed * 100) / 100;
    s.bytes += bytes;
    if (failed) s.errors++;
    series.set(name, s);
  }
  function attach(res, name) {
    const start = performance.now();
    active.set(name, (active.get(name) ?? 0) + 1);
    let first = null, bytes = 0;
    for (const method of ['write', 'end']) {
      const original = res[method];
      res[method] = function (chunk, ...args) {
        if (typeof chunk === 'string' || ArrayBuffer.isView(chunk)) {
          const length = Buffer.byteLength(chunk);
          bytes += length;
          recordBytes(length);
          if (bytes && first === null) first = performance.now() - start;
        }
        return original.call(this, chunk, ...args);
      };
    }
    res.once('close', () => {
      active.set(name, active.get(name) - 1);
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
  function current() {
    const elapsed = performance.now() - sampledAt;
    if (elapsed > 1000) {
      const delta = process.cpuUsage(cpu);
      used = Math.round((delta.user + delta.system) / elapsed) / 10;
      cpu = process.cpuUsage();
      sampledAt = performance.now();
    }
    for (const [key, at] of users) if (performance.now() - at > 60000) users.delete(key);
    const now = Math.floor(performance.now() / 1000);
    const bytes = traffic.reduce((sum, s) => sum + (s.second > now - 10 ? s.bytes : 0), 0);
    return {
      active: Object.fromEntries(active),
      mbps10s: Number((bytes * 8 / 1e7).toFixed(3)),
      uptime: Math.floor(process.uptime()),
      accounts60s: users.size,
      cpu: used,
      rssMiB: Math.round(process.memoryUsage.rss() / 1048576),
    };
  }
  return { attach, observe, snapshot, current, touch };
}
