import assert from 'node:assert/strict';
import { test } from 'node:test';
import { DatabaseSync } from 'node:sqlite';
import { catalogue } from './catalogue.js';
import { metadataCache } from './metadata-cache.js';
import { musicSearch } from './music-search.js';

test('normalized legacy, suggestions and v2 share a single metadata call', async () => {
  const db = new DatabaseSync(':memory:');
  let calls = 0;
  const lookup = musicSearch({
    cached: metadataCache(db),
    songs: catalogue(db),
    fetchPage: async (query) => {
      calls++;
      assert.deepEqual(query, { query: 'luz azul', next: null });
      return { music: [{ id: 'abcdefghijk', title: 'Luz azul', duration: 216, uploader: 'Ejemplo' }] };
    },
  });
  const [a, b] = await Promise.all([
    lookup({ query: ' Luz   Azul ', quick: true }, 'a'),
    lookup({ query: 'luz azul' }, 'b'),
  ]);
  assert.deepEqual(a, b);
  assert.equal(await lookup({ query: 'private@example.org' }, 'a'), null);
  assert.equal(calls, 1);
  db.close();
});

test('prefixes, diacritics, moderation, persistence and recovery on provider failure', async () => {
  const db = new DatabaseSync(':memory:');
  const index = catalogue(db);
  for (let i = 0; i < 20; i++) {
    index.index({
      music: Array.from({ length: 50 }, (_, j) => ({
        id: String(i * 50 + j).padStart(11, '0'),
        title: `Fiesta ${i} parte ${j}`,
        uploader: 'Águila',
        duration: 220,
      })),
    });
  }
  const songs = catalogue(db);
  let calls = 0;
  const lookup = musicSearch({
    cached: metadataCache(db),
    songs,
    fetchPage: async () => {
      calls++;
      throw Error('offline');
    },
  });
  const start = performance.now();
  for (let i = 0; i < 100; i++) {
    assert.equal((await lookup({ query: 'aguila fies', quick: true }, 'a')).music.length, 8);
  }
  console.log('FTS 1.000 pistas, media ms:', (performance.now() - start) / 100);
  assert.equal(calls, 0);
  assert.equal((await lookup({ query: 'aguila fies' }, 'a')).partial, true);
  assert.equal(calls, 1);
  songs.correct({ yt_id: '00000000000', title: 'Renombrada', artist: 'Nueva', duration_seconds: 210 });
  assert.equal(songs.search('nueva renomb')[0].approved, 1);
  assert.equal(songs.search('*** " OR (NEAR)').length, 0);
  db.exec('DELETE FROM public_songs');
  assert.deepEqual(songs.search('aguila'), []);
  db.close();
});
