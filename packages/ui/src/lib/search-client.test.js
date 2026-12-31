import { test } from 'node:test';
import assert from 'node:assert/strict';
import { searchClient } from './search-client.js';
const session = { user: { id: 'local' }, access_token: 'test' };
test('one lookup per account, promote partial results and budget cloud fallback', async () => {
  let time = 0, calls = 0;
  const client = searchClient({
    now: () => time,
    request: async (_, opts) => {
      calls++;
      return Response.json({ music: [{ title: 'example' }], partial: JSON.parse(opts.body).quick });
    },
  });
  await Promise.all(
    Array.from({ length: 100 }, () => client.lookup(session, 'demo', null, { quick: true })),
  );
  assert.equal(calls, 1);
  await client.lookup(session, 'DeMo');
  await client.lookup(session, 'demo');
  assert.equal(calls, 2);
  await client.lookup({ ...session, user: { id: 'other' } }, 'demo');
  assert.equal(calls, 3);
  for (let i = 0; i < 6; i++) assert.ok(client.allowFallback());
  assert.ok(!client.allowFallback());
  time += 60001;
  assert.ok(client.allowFallback());
});
test('aborting stale suggestions does not silence the next request', async () => {
  let count = 0;
  const client = searchClient({
    request: (_, opts) => {
      if (++count > 1) return Response.json({ music: [] });
      return new Promise((_, reject) =>
        opts.signal.addEventListener('abort', () => reject(Error('aborted')))
      );
    },
  });
  const c = new AbortController();
  const first = client.lookup(session, 'first', null, { quick: true, signal: c.signal });
  c.abort();
  assert.equal(await first, null);
  assert.deepEqual((await client.lookup(session, 'second')).items, []);
});
