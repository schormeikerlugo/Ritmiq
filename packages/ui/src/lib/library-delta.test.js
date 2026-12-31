import { test } from 'node:test';
import assert from 'node:assert/strict';
import { libraryDelta } from './library-delta.js';

test('one RPC for overlapping reads, then only changed rows, no cross-profile data', async () => {
  const cursors = [];
  const base = {
    rev: 4,
    owner: 'a',
    reset: true,
    replace: [],
    relists: [],
    ordering: ['l'],
    songs: [{ id: 'one', source: 'youtube', user_id: 'a', created_at: '2026-01-01' }],
    lists: [{ id: 'l', user_id: 'a', tracks: ['one'] }],
  };
  let data = base;
  const read = libraryDelta(async (n) => {
    cursors.push(n);
    return { data };
  });
  const [a, b] = await Promise.all([read('a'), read('a')]);
  assert.equal(a, b);
  a.contents.l.pop();
  data = { ...base, rev: 5, reset: false, ordering: null, songs: [], lists: [] };
  assert.deepEqual((await read('a')).contents.l, ['one']);
  data = { ...data, rev: 6, replace: ['one'] };
  await assert.rejects(read('a'), /incompleta/);
  data = { ...data, relists: ['l'], ordering: [] };
  assert.equal((await read('a')).songs.length, 0);
  assert.equal(await read('b'), null);
  assert.deepEqual(cursors, [-1, 4, 5, 5, -1]);
});
