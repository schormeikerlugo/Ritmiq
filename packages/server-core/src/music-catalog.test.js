import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { attachDelivery, catalogWorker } from './music-catalog.js';

test('only a complete GET with a valid library ID issues a delivery', () => {
  const receipts = [];
  const id = '10000000-0000-4000-8000-000000000001';
  for (const [method, status, range, event, track] of [
    ['HEAD',200,null,'finish',id], ['GET',206,'bytes=0-9','finish',id],
    ['GET',502,null,'finish',id], ['GET',200,null,'close',id],
    ['GET',200,null,'finish','yt:Example1234'], ['GET',200,null,'finish',id],
  ]) {
    const res = Object.assign(new EventEmitter(), { statusCode: status,
      setHeader(key, value) { this[key] = value; }, getHeader: () => '1024' });
    attachDelivery({ method, headers: { range } }, res, track, 'Example1234', async p => receipts.push(p));
    res.emit(event);
    if (receipts.length) assert.equal(res['X-Ritmiq-Delivery'], receipts[0].p_token);
  }
  assert.equal(receipts.length, 1);
  assert.equal(receipts[0].p_track, id);
});

test('failed work remains pending until artwork and lyrics are refreshed', async () => {
  const done = [];
  let busy = true;
  const run = catalogWorker({
    rpc: async (_, p) => p.p_done ? done.push(p.p_done) : [{ revision: 'v1', title: 'Me Pregunto' }],
    lookup: async t => ({ title: t.title }),
    art: { recheck: async () => {} },
    lyrics: { recheck: async t => {
      assert.equal(t.lrc.title, 'Me Pregunto');
      if (busy) throw new Error('busy');
    } },
  });
  await assert.rejects(run, /busy/);
  assert.deepEqual(done, []);
  busy = false;
  await run();
  assert.deepEqual(done, ['v1']);
});
