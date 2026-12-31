import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { cortexApi, ticket } from './cortex-api.js';

const userId = '10101010-1010-4010-8010-101010101010';
test('only approved JWT identities; bounded body and rate, no ownership from caller', async (t) => {
  const api = cortexApi({
    verify: async (token) => token === 'ok' ? { userId } : null,
    allowed: (user) => user.userId === userId,
    operations: { '/v2/test': (_, owner) => ({ owner }) },
  });
  const server = http.createServer((req, res) => api(req, res, req.url));
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(() => server.close());
  const send = (token, body = '{}') =>
    fetch(`http://127.0.0.1:${server.address().port}/v2/test`, {
      method: 'POST',
      headers: token ? { authorization: `Bearer ${token}` } : {},
      body,
    });
  assert.equal((await send('')).status, 401);
  assert.equal((await send('wrong')).status, 403);
  assert.equal((await send('ok', '[')).status, 400);
  assert.equal((await send('ok', 'x'.repeat(70000))).status, 413);
  assert.deepEqual(await (await send('ok', '{"user":"other"}')).json(), { owner: userId });
  for (let i = 0; i < 117; i++) assert.equal((await send('ok')).status, 200);
  assert.equal((await send('ok')).status, 429);
});
test('short-lived ticket binds track and video', () => {
  const data = { track: userId, video: 'abcdEFGH123' };
  const a = ticket(data, 'fixture', 1000);
  assert.equal(a.exp, 301);
  assert.notEqual(a.sig, ticket({ ...data, video: 'abcdEFGH124' }, 'fixture', 1000).sig);
  assert.equal(ticket({ ...data, video: 'invalid' }, 'fixture'), null);
  assert.equal(ticket(data, null), null);
});
