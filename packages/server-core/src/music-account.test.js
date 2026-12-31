import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { setHost } from './host.js';
import { musicAccount } from './music-account.js';

test('private account metadata, explicit unlink, no plaintext storage or cross-profile reads', async () => {
  process.env.RITMIQ_COOKIES_KEY = 'isolated-fixture-key';
  setHost({ dataDir: tmpdir() });
  const db = new DatabaseSync(':memory:');
  let path;
  const action = musicAccount(db, (id, file) => {
    path = file;
    return { id, title: 'Example', secret: 'must-not-escape' };
  });
  const session = '.youtube.com\tTRUE\t/\tTRUE\t0\tTEST\tfake-value';
  const request = { action: 'metadata', video: 'test1234567' };
  assert.equal(
    await action({ action: 'link', session: session.replace('youtube', 'other') }, 'a'),
    null,
  );
  assert.deepEqual(await action({ action: 'link', session }, 'a'), { linked: true });
  assert.ok(
    !Buffer.from(db.prepare('select encrypted from music_session').get().encrypted).includes(
      'fake-value',
    ),
  );
  assert.deepEqual(await action(request, 'b'), { linked: false });
  assert.equal((await action(request, 'a')).metadata.secret, undefined);
  assert.ok(!existsSync(path));
  await action({ action: 'unlink' }, 'a');
  assert.deepEqual(await action(request, 'a'), { linked: false });
  db.close();
});
