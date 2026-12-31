import { test } from 'node:test';
import assert from 'node:assert/strict';
import { maintenance } from './maintenance.js';
test('24h idle, one in-flight job, activity restores minimum, clean stop', async () => {
  let now = 0, next, runs = 0, active = false;
  const job = maintenance(async () => {
    runs++;
    return active;
  }, {
    initial: 1,
    minimum: 10,
    maximum: 360,
    schedule(fn, ms) {
      next = { fn, ms };
    },
  });
  while (now + next.ms <= 1440) {
    now += next.ms;
    await Promise.all([next.fn(), next.fn()]);
  }
  assert.equal(runs, 8);
  assert.equal(next.ms, 360);
  active = true;
  await next.fn();
  assert.equal(next.ms, 10);
  job.stop();
  await next.fn();
  assert.equal(runs, 9);
});
