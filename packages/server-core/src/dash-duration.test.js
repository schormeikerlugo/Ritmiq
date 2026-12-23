import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { dashDurationOffset, normalizeDashFile } from './dash-duration.js';
import { createProgressiveAudio } from './progressive-audio.js';

const word = n => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };
function box(name, ...parts) {
  const data = Buffer.concat(parts);
  return Buffer.concat([word(data.length + 8), Buffer.from(name), data]);
}
function fixture(handler = 'soun', samples = 0) {
  const media = box('mdia',
    box('mdhd', Buffer.alloc(12), word(44100), word(88200), word(0)),
    box('hdlr', Buffer.alloc(8), Buffer.from(handler), word(0)),
    box('minf', box('stbl', box('stts', word(0), word(samples)))));
  const segment = box('moof', Buffer.alloc(18000, 42));
  return Buffer.concat([
    box('ftyp', Buffer.from('dash'), word(0)),
    box('moov', box('mvex', box('trex')), box('trak', media)),
    box('sidx', word(0), word(1), word(44100), word(0), word(0), word(1),
      word(segment.length), word(88200), word(0)), segment,
  ]);
}
test('only empty audio initialization tracks with a matching complete index qualify', () => {
  const data = fixture();
  assert.equal(dashDurationOffset(data, data.length), data.indexOf('mdhd') + 20);
  assert.equal(dashDurationOffset(data, data.length - 1), null);
  for (const other of [fixture('vide'), fixture('soun', 1)]) {
    assert.equal(dashDurationOffset(other, other.length), null);
  }
  for (let i = 0; i < data.indexOf('moof') + 4; i++) {
    assert.equal(dashDurationOffset(data.subarray(0, i), data.length), null);
  }
  data.writeUInt32BE(1, data.indexOf('sidx') + 32);
  assert.equal(dashDurationOffset(data, data.length), null);
});
test('new downloads and progressive fragments keep all bytes except the duplicate duration', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'rq-dash-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const data = fixture();
  const expected = Buffer.from(data);
  expected.writeUInt32BE(0, expected.indexOf('mdhd') + 20);
  const path = join(dir, 'complete.m4a');
  await writeFile(path, data);
  assert.equal(await normalizeDashFile(path), true);
  assert.equal(await normalizeDashFile(path), false);
  assert.deepEqual(await readFile(path), expected);
  const progressive = createProgressiveAudio({ dir, fetchImpl: async () => new Response(
    new ReadableStream({ start(c) {
      c.enqueue(data.subarray(0, 15)); c.enqueue(data.subarray(15, 96)); c.enqueue(data.subarray(96)); c.close();
    } }), { headers: { 'Content-Length': String(data.length) } }) });
  const entry = progressive.start('test', 'http://localhost');
  assert.deepEqual(await readFile(await entry.finished), expected);
});
