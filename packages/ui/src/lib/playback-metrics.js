// Session-only diagnostics. Never persist track IDs or signed URLs.
const samples = [];
export function recordPlaybackMetric({ ms, origin, outcome = 'playing' }) {
  if (!Number.isFinite(ms) || ms < 0 || ms > 600_000) return;
  const source = ['local-file', 'local-blob', 'lan', 'cache-global-url', 'cloud-stream'].includes(origin)
    ? origin
    : 'other';
  samples.push({ ms: Math.round(ms), origin: source, error: outcome === 'error' });
  if (samples.length > 256) samples.shift();
}

export function playbackMetrics() {
  return samples.map((sample) => ({ ...sample }));
}
