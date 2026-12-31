import { test } from 'node:test';
import { EventEmitter } from 'node:events';
import { once } from 'node:events';
import assert from 'node:assert/strict';
import { traffic } from './traffic.js';

test('only concurrent tunnel downloads share bandwidth; local and playback stay immediate', async () => {
  let time = 0;
  const wait = [];
  const policy = traffic({ now: () => time, mbps: 4, sleep: async (ms) => wait.push(ms) });
  const req = {
    method: 'GET',
    headers: { 'cf-ray': 'fixture' },
    socket: { remoteAddress: '127.0.0.1' },
  };
  const play = new EventEmitter(),
    a = new EventEmitter(),
    b = new EventEmitter(),
    local = new EventEmitter();
  policy.attach(req, play, 'stream');
  policy.attach(req, a, 'download');
  policy.attach(req, b, 'download');
  policy.attach({ ...req, socket: { remoteAddress: '192.168.10.2' }, headers: {} }, local, 'download');
  assert.equal(local.pace, undefined);
  assert.equal(play.pace, undefined);
  for (const file of [a, b]) {
    file.pace.resume();
    file.pace.end(Buffer.alloc(16000));
    await once(file.pace, 'end');
    file.emit('close');
  }
  assert.deepEqual(wait, [32]);
  assert.equal(policy.snapshot().pacedBytes, 32000);
  play.emit('close');
  time += 2100;
  assert.equal(policy.snapshot().limited, false);
  assert.equal(policy.snapshot().downloads, 0);
});
