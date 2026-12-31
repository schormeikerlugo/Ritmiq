import { fetchMusic, normalizeMusic } from './music-index.js';
import { musicTTL } from './metadata-cache.js';
import { workload } from './workload.js';

// Both wire formats use the same normalized keys and the same public index.
// Neither path resolves audio nor accesses a user's linked music session.
export function musicSearch(
  { cached, songs, fetchPage = fetchMusic, report = () => {}, workers = workload() },
) {
  return async function lookup(body, owner) {
    const query = normalizeMusic(body);
    if (!query) return null;
    const started = performance.now();
    const indexed = () => query.query && !query.next ? songs.search(query.query) : [];
    if (body.quick === true && query.query && !query.next) {
      const music = indexed();
      if (music.length >= 3) {
        report('music.index', performance.now() - started);
        return { music: music.slice(0, 8), partial: true, musicContinuation: null };
      }
    }
    const page = await cached(
      'music-v1',
      query,
      async () => {
        const start = performance.now();
        try {
          const group = query.id || query.next || body.bulk === true
            ? 'browse'
            : body.quick === true
            ? 'quick'
            : 'search';
          const data = await workers.run(group, owner, () => fetchPage(query));
          report('music.provider', performance.now() - start);
          return songs.index(data);
        } catch (e) {
          report('music.provider', performance.now() - start, 0, true);
          throw e;
        }
      },
      musicTTL(query),
      owner,
    ).catch((error) => {
      const music = indexed();
      if (!music.length) throw error;
      report('music.recovered', performance.now() - started);
      return { music, partial: true, musicContinuation: null };
    });
    const result = songs.apply(page);
    report('music.lookup', performance.now() - started);
    return result;
  };
}
