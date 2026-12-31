import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { createMetrics } from './metrics.js';
import { playbackMetrics, recordPlaybackMetric } from '../../ui/src/lib/playback-metrics.js';

test('bounded metrics, no identities in diagnostics', () => {
  const m = createMetrics();
  for (let i = 0; i < 512; i++) {
    m.observe('test', i, 3);
    recordPlaybackMetric({ ms: i, origin: 'signed-url', ytId: 'private-id' });
  }
  assert.deepEqual(m.snapshot().test, { count: 512, bytes: 1536, errors: 0, p50Ms: 383, p95Ms: 499 });
  assert.equal(playbackMetrics().length, 256);
  assert.doesNotMatch(JSON.stringify(playbackMetrics()), /private-id|signed-url/);
});

test('first write, transferred bytes and failed HTTP response counted separately', async (t) => {
  const m = createMetrics();
  const server = http.createServer((req, res) => {
    m.attach(res, 'stream');
    if (req.url === '/fail') return res.writeHead(401).end();
    res.write(Buffer.alloc(10));
    res.end('á');
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(() => server.close());
  for (const path of ['/', '/fail']) {
    await (await fetch(`http://127.0.0.1:${server.address().port}${path}`)).arrayBuffer();
  }
  assert.equal(m.snapshot().stream.bytes, 12);
  assert.equal(m.snapshot().stream.errors, 1);
  assert.equal(m.snapshot()['stream.firstWrite'].count, 1);
});
