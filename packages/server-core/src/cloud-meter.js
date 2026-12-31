// Monthly lower bound on traffic observed at the server. No user data, URLs or
// payloads are persisted. Missing Content-Length is explicitly counted.
export function cloudMeter(db, { request = fetch, now = () => new Date() } = {}) {
  db.exec(`CREATE TABLE IF NOT EXISTS cloud_usage (
    month TEXT PRIMARY KEY, requests INTEGER, edge INTEGER, bytes INTEGER, unknown INTEGER)`);
  const add = db.prepare(`INSERT INTO cloud_usage VALUES(?,1,?,?,?)
    ON CONFLICT(month) DO UPDATE SET requests=requests+1,edge=edge+excluded.edge,
    bytes=bytes+excluded.bytes,unknown=unknown+excluded.unknown`);
  const month = () => now().toISOString().slice(0, 7);
  async function measured(input, options) {
    const response = await request(input, options);
    try {
      const path = new URL(input?.url ?? input).pathname;
      const size = response.headers.get('content-length');
      add.run(
        month(),
        Number(path.startsWith('/functions/v1/')),
        Number(size) || 0,
        Number(size === null),
      );
    } catch { /* A counter must never turn a completed request into a retry. */ }
    return response;
  }
  function snapshot() {
    const row = db.prepare('SELECT * FROM cloud_usage WHERE month=?').get(month()) ??
      { month: month(), requests: 0, edge: 0, bytes: 0, unknown: 0 };
    const bytesLimit = Number(process.env.RITMIQ_SB_BYTES_QUOTA) || 5e9;
    const edgeLimit = Number(process.env.RITMIQ_SB_FUNCTION_QUOTA) || 500000;
    const fraction = Math.max(row.bytes / bytesLimit, row.edge / edgeLimit);
    return { ...row, bytesLimit, edgeLimit, alert: [90, 75, 50].find((n) => fraction >= n / 100) ?? 0 };
  }
  return { measured, snapshot };
}
