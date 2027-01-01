import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Busy, nextJob, workload } from './workload.js';

test('one slow account cannot starve search, registration or another account', async () => {
  const w = workload();
  let release;
  const task = () => new Promise((r) => release = r);
  const gate = task();
  const downloading = Array.from({length: 3}, () => w.run('download', 'a', () => gate));
  const waiting = w.run('download', 'a', () => 42);
  assert.equal(w.snapshot().download.waiting, 1);
  assert.equal(await w.run('playback', 'a', () => 9), 9);
  assert.equal(await w.run('download', 'b', () => 10), 10);
  assert.equal(await w.run('search', 'a', () => 1), 1);
  await assert.rejects(w.run('registration', 'a', async () => {
    throw Error('offline');
  }));
  release();
  await Promise.all(downloading);
  assert.equal(await waiting, 42);
  assert.equal(w.snapshot().registration.active, 0);
  assert.equal(w.snapshot().download.accounts, 0);
  assert.equal(w.snapshot().download.busy, 0);
});
test('download wait is finite and expired tasks never start', async () => {
  const w = workload({waitMs: 15, limits: {download: [1,1]}});
  let release, ran = false;
  const active = w.run('download', 'A', () => new Promise(r => release = r));
  const queued = Array.from({length:8}, () => w.run('download', 'A', () => ran = true));
  await assert.rejects(w.run('download', 'A', () => ran = true), Busy);
  await Promise.all(queued.map(p => assert.rejects(p, Busy)));
  release();
  await active;
  assert.equal(w.snapshot().download.waiting, 0);
  assert.equal(ran,false);
});
test('96 cold tracks split across two clients on the same account', async () => {
  const w = workload();
  let next = 0, saved = 0;
  const client = async () => {
    while (next < 96) {
      next++;
      await w.run('download','same',() => new Promise(resolve => setTimeout(resolve, 5)));
      saved++;
    }
  };
  await Promise.all(Array.from({length:6}, client));
  assert.equal(saved,96);
  assert.equal(w.snapshot().download.peak,3);
  assert.equal(w.snapshot().download.busy,0);
});
test('audio scheduler reserves capacity and rotates accounts at equal priority', () => {
  const queue = [{ owner: 'a', priority: 10 }, { owner: 'b', priority: 10 }, {
    owner: 'c',
    priority: 1,
  }];
  const running = new Set([{ owner: 'a' }]);
  assert.equal(nextJob(queue, running, 3).owner, 'b');
  assert.equal(nextJob(queue, running, 3).owner, 'a');
  assert.equal(nextJob(queue, running, 3), undefined);
  assert.equal(nextJob(queue, new Set(), 3).owner, 'c');
});

test('burst is bounded, not reusable for a second request or after upstream failure', async () => {
  let time = 1, release;
  const gate = new Promise((done) => {
    release = done;
  });
  const w = workload({ now: () => time, burst: 2, limits: { search: [1, 3] } });
  const first = w.run('search', 'a', () => gate);
  try {
    await assert.rejects(w.run('search', 'a', async () => 1), Busy);
    assert.equal(await w.run('search', 'b', async () => 2), 2);
    await assert.rejects(w.run('search', 'b', async () => 1), Busy);
    await w.run('search', 'c', async () => 3);
    await assert.rejects(w.run('search', 'd', async () => 1), Busy);
    time += 1100;
    await assert.rejects(
      w.run('search', 'd', async () => {
        throw Error('offline');
      }),
      /offline/,
    );
    time += 2000;
    await assert.rejects(w.run('search', 'e', async () => 1), Busy);
    time += 60001;
    assert.equal(await w.run('search', 'b', async () => 2), 2);
  } finally {
    release();
    await first;
  }
});
