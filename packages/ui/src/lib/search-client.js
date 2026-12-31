// Public metadata only. Account boundaries and cancellations must not cause
// an automatic second request to a different provider.
export function searchClient({ request = fetch, now = Date.now } = {}) {
  const cache = new Map(), pending = new Map(), backoff = new Map(), budget = [];
  function allowFallback() {
    while (budget.length && now() - budget[0] >= 60000) budget.shift();
    if (budget.length >= 6) return false;
    budget.push(now());
    return true;
  }
  async function lookup(session, query, next, { quick = false, signal, bulk = false } = {}) {
    const user = session.user.id;
    const q = query.trim().normalize('NFC').replace(/\s+/g, ' ').toLowerCase();
    const key = JSON.stringify([user, q, next]);
    if (signal?.aborted) return null;
    const saved = cache.get(key);
    if (saved?.expires > now() && (quick || !saved.partial)) return saved.result;
    const previous = pending.get(key);
    if (previous && !previous.signal.aborted) {
      const data = await previous.task;
      if (signal?.aborted || quick || !data?.partial) return data?.result ?? null;
    }
    if ((backoff.get(user) ?? 0) > now()) return null;
    const controller = new AbortController();
    const abort = () => controller.abort();
    const timeout = setTimeout(abort, quick ? 2600 : 6500);
    signal?.addEventListener('abort', abort, { once: true });
    const task = (async () => {
      try {
        const r = await request('https://ritmiq.org/v2/music', {
          method: 'POST',
          redirect: 'error',
          signal: controller.signal,
          headers: {
            'Content-Type': 'application/json',
            Authorization: `Bearer ${session.access_token}`,
          },
          body: JSON.stringify({ query: q, next, quick, bulk }),
        });
        if (!r.ok) {
          if (r.status !== 400) {
            backoff.set(user, now() + ([401, 403, 404].includes(r.status) ? 120000 : 3000));
          }
          return null;
        }
        const data = await r.json();
        if (!Array.isArray(data.music) || controller.signal.aborted) return null;
        const result = {
          items: data.music,
          continuation: data.musicContinuation ? `music:${data.musicContinuation}` : null,
        };
        const entry = {
          result,
          partial: !!data.partial,
          expires: now() + (data.partial ? 60000 : next ? 300000 : 3600000),
        };
        if (cache.size >= 64) cache.delete(cache.keys().next().value);
        cache.set(key, entry);
        return entry;
      } catch {
        if (!signal?.aborted) backoff.set(user, now() + 5000);
        return null;
      } finally {
        clearTimeout(timeout);
        signal?.removeEventListener('abort', abort);
        if (pending.get(key)?.signal === controller.signal) pending.delete(key);
      }
    })();
    pending.set(key, { signal: controller.signal, task });
    return (await task)?.result ?? null;
  }
  return { lookup, allowFallback };
}
