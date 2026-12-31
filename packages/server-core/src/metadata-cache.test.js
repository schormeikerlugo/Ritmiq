import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { metadataCache, musicTTL } from './metadata-cache.js';
import { normalizeMusic, project } from './music-index.js';

test('one request for 1000 concurrent readers, disk after restart, stale refresh and negative expiry', async () => {
  const db = new DatabaseSync(':memory:');
  let time = 0, calls = 0;
  const opts = { now: () => time, capacity: 2 };
  const read = metadataCache(db, opts);
  const q = normalizeMusic({ query: '  Demo   TRACK ' });
  assert.deepEqual(q, normalizeMusic({ query: 'demo track' }));
  const load = () => ({ music: [++calls] });
  const result = await Promise.all(Array.from({ length: 1000 }, () => read('songs', q, load, 500)));
  assert.equal(calls, 1);
  assert.ok(result.every((v) => v.music[0] === 1));
  const reopened = metadataCache(db, opts);
  assert.deepEqual(await reopened('songs', q, load), { music: [1] });
  time = 501;
  assert.deepEqual(await reopened('songs', q, load), { music: [1] });
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(await reopened('songs', q, load), { music: [2] });
  await reopened('negative', q, () => ({ music: [] }));
  time += 900001;
  assert.deepEqual(await reopened('negative', q, load), { music: [3] });
  assert.equal(musicTTL({ id: 'MPRE12345678' }), 30 * 86400000);
  assert.equal(musicTTL({ id: 'UC12345678' }), 7 * 86400000);
  db.close();
});

test('outage cooldown, hard disk budget, invalid input and malformed catalogue', async () => {
  const db = new DatabaseSync(':memory:');
  let time = 0;
  const cache = metadataCache(db, { limit: 96, now: () => time });
  await assert.rejects(cache('q', 1, () => {
    throw new Error('offline');
  }));
  await assert.rejects(cache('q', 1, () => ({ music: [1] })), /Busy/);
  time += 15001;
  for (let i = 0; i < 100; i++) await cache('q', i, () => ({ music: [i] }));
  assert.ok(db.prepare('SELECT sum(bytes) n FROM metadata_cache').get().n <= 96);
  for (const query of ['a@example.org', 'https://invalid', '', 'a'.repeat(161)]) {
    assert.equal(normalizeMusic({ query }), null);
  }
  assert.throws(() => project({}));
  db.close();
});
