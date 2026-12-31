import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { serveLocalFile } from './lan-server.js';

test('real HTTP ranges, HEAD, failed read, cancellation and 128 concurrent readers', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'ritmiq-ranges-'));
  const path = join(dir, 'calibration.wav');
  const audio = Buffer.alloc(1024 * 1024);
  for (let i = 0; i < audio.length; i++) audio[i] = i % 251;
  await writeFile(path, audio);
  const server = http.createServer((req, res) =>
    serveLocalFile(req, res, req.url === '/' ? path : `${path}.missing`)
  );
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(async () => {
    server.close();
    await rm(dir, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${server.address().port}/`;
  const get = (range) => fetch(url, { headers: { Range: `bytes=${range}` } });
  assert.equal((await fetch(url + 'missing')).status, 404);
  const head = await fetch(url, { method: 'HEAD' });
  assert.equal(Number(head.headers.get('content-length')), audio.length);
  assert.equal(head.body, null);
  for (const r of ['-0', '100-20', '1-2,4-5', '1048576-', '-']) assert.equal((await get(r)).status, 416);
  for (const r of ['-50', '1048526-9999999', '1048526-']) {
    const response = await get(r);
    assert.equal(response.status, 206);
    assert.ok(Buffer.from(await response.arrayBuffer()).equals(audio.subarray(-50)));
  }
  await (await fetch(url)).body.cancel();
  const times = [];
  await Promise.all(Array.from({ length: 128 }, async (_, i) => {
    const start = performance.now(), offset = i * 4096;
    const res = await get(`${offset}-${offset + 65535}`);
    const reader = res.body.getReader(), chunks = [];
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!chunks.length) times.push(performance.now() - start);
      chunks.push(value);
    }
    assert.ok(Buffer.concat(chunks).equals(audio.subarray(offset, offset + 65536)));
  }));
  times.sort((a, b) => a - b);
  console.log(
    '128 solicitudes simultáneas · primer byte p50/p95 ms',
    times[63].toFixed(2),
    times[121].toFixed(2),
  );
});
