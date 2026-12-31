// Real HTTP, SQLite, compression and request limits, fake identity + provider.
// No production traffic and no real accounts. Each wave starts simultaneously.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import http from 'node:http';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as delay } from 'node:timers/promises';
import { catalogue } from './catalogue.js';
import { musicSearch } from './music-search.js';
import { metadataCache } from './metadata-cache.js';
import { workload } from './workload.js';
import { cortexApi } from './cortex-api.js';
import { createMetrics } from './metrics.js';

test('10/25/50/100 accounts: hot hits, shared miss, unique misses and isolated registrations', async (t) => {
  const db = new DatabaseSync(':memory:'), metrics = createMetrics(), workers = workload();
  const accounts = Array.from({ length: 100 }, () => randomUUID());
  const songs = catalogue(db), cached = metadataCache(db);
  let upstream = 0;
  let waveWorker = workers;
  const lookup = musicSearch({
    songs,
    cached,
    workers: { run: (...args) => waveWorker.run(...args) },
    fetchPage: async ({ query }) => {
      upstream++;
      await delay(120);
      return {
        music: Array.from(
          { length: 15 },
          (_, i) => ({
            id: String(i).padStart(11, '0'),
            title: `Demo ${query} ${i}`,
            uploader: 'Calibración',
            duration: 180,
            album: 'Prueba de carga',
          }),
        ),
      };
    },
  });
  const api = cortexApi({
    verify: async (id) => ({ userId: id }),
    allowed: (u) => accounts.includes(u.userId),
    operations: { '/v2/music': lookup },
  });
  const server = http.createServer((req, res) => {
    metrics.attach(res, 'music');
    api(req, res, req.url);
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(() => {
    server.closeAllConnections();
    server.close();
    db.close();
  });
  const endpoint = `http://127.0.0.1:${server.address().port}/v2/music`;
  async function ask(id, query) {
    const start = performance.now();
    const r = await fetch(endpoint, {
      method: 'POST',
      headers: { Authorization: `Bearer ${id}`, 'Accept-Encoding': 'gzip' },
      body: JSON.stringify({ query }),
    });
    const body = await r.json();
    if (r.status === 200) {
      assert.equal(body.music.length, 15);
      assert.equal(r.headers.get('content-encoding'), 'gzip');
    } else {
      assert.equal(r.status, 503);
      assert.equal(body.busy, true);
      assert.equal(r.headers.get('retry-after'), '2');
    }
    return { ms: performance.now() - start, ok: r.ok };
  }
  const results = [];
  for (const n of [10, 25, 50, 100]) {
    // Independent capacity experiment at each tier, starting with full credits.
    waveWorker = workload();
    const wave = async (label, query) => {
      const before = upstream;
      const responses = await Promise.all(accounts.slice(0, n).map((id, i) => ask(id, query(i))));
      const ok = responses.filter((r) => r.ok).map((r) => r.ms).sort((a, b) => a - b);
      results.push({
        n,
        label,
        calls: upstream - before,
        served: ok.length,
        busy: n - ok.length,
        p50: Math.round(ok[Math.ceil(.50 * ok.length) - 1]),
        p95: Math.round(ok[Math.ceil(.95 * ok.length) - 1]),
      });
      return results.at(-1);
    };
    const identical = await wave('same', () => `same${n}`);
    assert.equal(identical.calls, 1);
    assert.equal(identical.served, n);
    let finish;
    const gate = new Promise((resolve) => {
      finish = resolve;
    });
    const held = ['registration', 'download'].map((key) => waveWorker.run(key, accounts[0], () => gate));
    try {
      const hits = await wave('hot', () => `same${n}`);
      assert.equal(hits.served, n);
      assert.equal(hits.calls, 0);
      const cold = await wave('cold', (i) => `unique${n}z${i}`);
      assert.equal(cold.served, n);
      assert.equal(cold.busy, 0);
      assert.ok(waveWorker.snapshot().search.peak <= 100);
      assert.equal(waveWorker.snapshot().search.active, 0);
    } finally {
      finish();
      await Promise.all(held);
    }
  }
  console.log('LOAD_JSON', JSON.stringify(results));
});
