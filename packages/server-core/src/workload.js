// Cold provider calls have finite budgets. Hits and joined requests never need
// a reservation. In particular, a search cannot wait behind audio or a batch.
export class Busy extends Error {
  constructor() {
    super('Busy');
    this.retryAfter = 2;
  }
}
export function workload(
  {
    report = () => {},
    now = Date.now,
    burst = 76,
    waitMs = 22000,
    limits = { search: [24, 3], quick: [6, 1], browse: [6, 2], registration: [3, 1],
      download: [4, 3], playback: [1, 1] },
  } = {},
) {
  const groups = new Map(
    Object.keys(limits).map((key) => [key, { active: 0, peak: 0, busy: 0, users: new Map() }]),
  );
  // Only the first outstanding search of a distinct authenticated account
  // can borrow a slot. One credit per second, no speculative work or imports.
  const borrowed = new Map();
  let credits = burst, last = now(), blockedUntil = 0;
  function reserve(owner) {
    const time = now();
    if (!owner || owner === 'legacy' || time < blockedUntil || time < (borrowed.get(owner) ?? 0)) {
      return false;
    }
    credits = Math.min(burst, credits + Math.max(0, time - last) / 1000);
    last = time;
    if (credits < 1) return false;
    credits--;
    for (const [id, expiry] of borrowed) if (expiry <= time) borrowed.delete(id);
    borrowed.set(owner, time + 60000);
    report('search.burst', 0);
    return true;
  }
  const pending = [];
  function drain() {
    const group = groups.get('download');
    const [max, perUser] = limits.download;
    while (group.active < max && pending.length) {
      // Oldest first among accounts with the fewest active preparations.
      let best = -1, fewest = perUser;
      for (const [i, job] of pending.entries()) {
        const n = group.users.get(job.owner) ?? 0;
        if (n < fewest) { best = i; fewest = n; }
      }
      if (best < 0) return;
      const [job] = pending.splice(best, 1);
      clearTimeout(job.timer);
      report('download.wait', now() - job.start);
      run('download', job.owner, job.task).then(job.resolve, job.reject);
    }
  }
  async function run(key, owner, task) {
    const group = groups.get(key);
    const [max, perUser] = limits[key];
    const own = group.users.get(owner) ?? 0;
    const borrow = key === 'search' && group.active >= max && group.active < max + burst && own === 0 &&
      reserve(owner);
    if ((group.active >= max && !borrow) || own >= perUser) {
      if (key === 'download' && pending.length < 24 &&
          pending.filter((job) => job.owner === owner).length < 8) {
        return new Promise((resolve, reject) => {
          const job = { owner, task, resolve, reject, start: now() };
          job.timer = setTimeout(() => {
            pending.splice(pending.indexOf(job), 1);
            group.busy++;
            report('download.wait', now() - job.start, 0, true);
            report('download.busy', 0, 0, true);
            reject(new Busy());
          }, waitMs);
          pending.push(job);
        });
      }
      group.busy++;
      report(`${key}.busy`, 0, 0, true);
      throw new Busy();
    }
    group.users.set(owner, own + 1);
    group.active++;
    group.peak = Math.max(group.peak, group.active);
    const start = performance.now();
    try {
      return await task();
    } catch (error) {
      if (key === 'search') blockedUntil = now() + 60000;
      throw error;
    } finally {
      const n = group.users.get(owner) - 1;
      if (n) group.users.set(owner, n);
      else group.users.delete(owner);
      group.active--;
      report(`${key}.duration`, performance.now() - start);
      if (key === 'download') drain();
    }
  }
  function snapshot() {
    return Object.fromEntries(
      [...groups].map((
        [key, { active, busy, peak, users }],
      ) => [key, {
        active,
        busy,
        peak,
        accounts: users.size,
        limit: limits[key][0],
        ...(key === 'download' ? { waiting: pending.length, perAccount: limits[key][1] } : {}),
        burst: key === 'search' ? burst : 0,
      }]),
    );
  }
  return { run, snapshot };
}

export function nextJob(queue, running, limit) {
  const counts = new Map();
  for (const job of running) counts.set(job.owner, 1 + (counts.get(job.owner) ?? 0));
  let best = -1;
  for (let i = 0; i < queue.length; i++) {
    const job = queue[i], current = queue[best];
    // Keep at least one slot for a click. Among peers prefer least active.
    if (job.priority < 7 && running.size >= Math.max(1, limit - 2)) continue;
    if (
      !current || job.priority > current.priority || (job.priority === current.priority &&
        (counts.get(job.owner) ?? 0) < (counts.get(current.owner) ?? 0))
    ) best = i;
  }
  if (best >= 0) return queue.splice(best, 1)[0];
}
