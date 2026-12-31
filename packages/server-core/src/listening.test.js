import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';
import { listening } from './listening.js';
import { catalogue } from './catalogue.js';

test('idempotent delivery, monotonically increasing time, private history and discovery', () => {
  const db = new DatabaseSync(':memory:');
  const songs = catalogue(db), api = listening(db, songs);
  const a = randomUUID(), b = randomUUID();
  const play = {
    id: randomUUID(),
    user_id: a,
    played_at: new Date().toISOString(),
    yt_id: 'abcdefghij1',
    title: 'Demo',
    artist: 'Artist',
    duration_played_seconds: 31,
  };
  const rows = [play];
  assert.equal(api.record({ rows }, b), null);
  assert.equal(api.record({ rows: [play, {}] }, a), null);
  assert.equal(api.stats({}, a).plays, 0);
  api.record({ rows }, a);
  api.record({ rows: [{ ...play, duration_played_seconds: 164 }] }, a);
  api.record({ rows }, a);
  assert.equal(api.stats({}, a).seconds, 164);
  assert.equal(api.history({}, a).length, 1);
  assert.equal(api.stats({}, b).seconds, 0);
  assert.equal(api.history({}, b).length, 0);
  songs.index({
    music: [1, 2].map((n) => ({
      id: 'abcdefghij' + n,
      title: 'Title',
      uploader: 'Artist',
      duration: 180,
    })),
  });
  assert.deepEqual(api.recommend({ kind: 'discover' }, a).tracks.map((t) => t.id), ['abcdefghij2']);
  assert.equal(api.recommend({ kind: 'discover' }, b).tracks.length, 0);
  db.close();
});
