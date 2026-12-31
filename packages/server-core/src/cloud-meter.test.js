import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { cloudMeter } from './cloud-meter.js';

test('persists monthly lower bounds, reports thresholds and ignores private data', async () => {
  const db = new DatabaseSync(':memory:');
  let date = new Date('2026-12-01T00:00:00Z');
  const options = {
    now: () => date,
    request: async () => new Response(null, { headers: { 'Content-Length': '1250000000' } }),
  };
  const meter = cloudMeter(db, options);
  for (const alert of [0, 50, 75, 90]) {
    await meter.measured('https://test.invalid/functions/v1/test?q=private');
    assert.equal(meter.snapshot().alert, alert);
  }
  assert.equal(cloudMeter(db, options).snapshot().edge, 4);
  assert.ok(!JSON.stringify(meter.snapshot()).includes('private'));
  date = new Date('2027-01-01T00:00:00Z');
  assert.equal(meter.snapshot().requests, 0);
  db.close();
});
