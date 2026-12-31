// One-way, idempotent reconciliation for accounts approved on this Cortex.
// Run at the repository root with node --env-file=.env.local. No data files
// or access tokens on the command line. The default operation is read-only.
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';

const apply = process.argv.includes('--apply');
const ref = readFileSync('supabase/.temp/project-ref', 'utf8').trim();
if (
  !/^[a-z0-9]{20}$/.test(ref) || process.env.SUPABASE_PROJECT_REF !== ref ||
  !process.env.SUPABASE_ACCESS_TOKEN
) throw new Error('Verifica el proyecto enlazado.');

async function sql(query) {
  const res = await fetch(`https://api.supabase.com/v1/projects/${ref}/database/query`, {
    method: 'POST',
    redirect: 'error',
    signal: AbortSignal.timeout(45000),
    headers: {
      Authorization: `Bearer ${process.env.SUPABASE_ACCESS_TOKEN}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({ query, read_only: true }),
  });
  if (!res.ok) throw new Error(`Consulta de solo lectura: HTTP ${res.status}`);
  return res.json();
}

// Executed inside the service, with its own database and existing runtime.
async function reconcile() {
  const fs = require('node:fs');
  const data = JSON.parse(fs.readFileSync(0, 'utf8'));
  if (new URL(process.env.VITE_SUPABASE_URL).hostname !== data.ref + '.supabase.co') throw Error();
  const db = require('better-sqlite3')('/data/ritmiq.sqlite', {
    fileMustExist: true,
    readonly: !data.apply,
  });
  const approved = new Set(
    db.prepare(`SELECT supabase_user_id FROM allowed_accounts
    UNION SELECT supabase_user_id FROM devices WHERE status='approved'`).pluck().all(),
  );
  for (const key of ['RITMIQ_ADMIN_USER_IDS', 'RITMIQ_ALLOWED_USERS']) {
    for (const id of (process.env[key] || '').split(',')) approved.add(id.trim());
  }
  const accounts = [...approved].filter((v) => typeof v === 'string' && /^[a-f0-9-]{36}$/i.test(v));
  if (!data.rows) return { accounts };
  if (!data.rows.every((row) => approved.has(row.user_id))) throw Error();
  if (data.apply) {
    process.umask(0o077);
    const backup = '/data/history-before-' + Date.now() + '.sqlite';
    await db.backup(backup);
    const check = require('better-sqlite3')(backup, { readonly: true, fileMustExist: true });
    if (check.pragma('integrity_check', { simple: true }) !== 'ok') throw Error();
    check.close();
  }
  const get = db.prepare('SELECT * FROM listening_history WHERE owner=? AND id=?');
  const put = data.apply
    ? db.prepare(`INSERT INTO listening_history
    (owner,id,track_id,yt_id,title,artist,duration_seconds,duration_played_seconds,played_at)
    VALUES (@user_id,@id,@track_id,@yt_id,@title,@artist,@duration_seconds,@duration_played_seconds,@played_at)
    ON CONFLICT(owner,id) DO UPDATE SET duration_played_seconds=excluded.duration_played_seconds
    WHERE excluded.duration_played_seconds>listening_history.duration_played_seconds`)
    : null;
  const sync = db.transaction(() => {
    let missing = 0, updated = 0, longer = 0, seconds = 0;
    for (const row of data.rows) {
      row.played_at = new Date(row.played_at).toISOString();
      const old = get.get(row.user_id, row.id);
      if (!old) missing++;
      else {
        if (old.yt_id !== row.yt_id || Date.parse(old.played_at) !== Date.parse(row.played_at)) {
          throw Error();
        }
        if (old.duration_played_seconds < row.duration_played_seconds) updated++;
        if (old.duration_played_seconds > row.duration_played_seconds) longer++;
      }
      if (put && (!old || old.duration_played_seconds < row.duration_played_seconds)) put.run(row);
      const saved = put ? get.get(row.user_id, row.id) : old;
      if (put && (!saved || saved.duration_played_seconds < row.duration_played_seconds)) throw Error();
      seconds += saved?.duration_played_seconds ?? 0;
    }
    return { checked: data.rows.length, missing, updated, longer, seconds };
  });
  return data.apply ? sync.immediate() : sync();
}

function remote(args) {
  const code =
    `(${reconcile.toString()})().then(r=>console.log(JSON.stringify(r))).catch(()=>process.exit(1))`;
  const p = spawnSync('ssh', [
    '-oBatchMode=yes',
    '-oStrictHostKeyChecking=yes',
    '-oUpdateHostKeys=no',
    '-oForwardAgent=no',
    '-oConnectTimeout=6',
    'cortex',
    `docker exec -i ritmiq-server node -e '${code.replaceAll("'", "'\\''")}'`,
  ], { input: JSON.stringify({ ref, ...args }), encoding: 'utf8', timeout: 90000 });
  if (p.status !== 0) {
    throw new Error('No se pudo verificar el historial en Cortex. Operación interrumpida.');
  }
  return JSON.parse(p.stdout);
}

const { accounts } = remote({});
if (
  !accounts.length || !accounts.every((id) => /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(id))
) {
  throw new Error('No se pudo delimitar la lista de cuentas.');
}
const filter = `user_id in (${accounts.map((id) => `'${id}'`).join(',')})`;
const [counts] = await sql(`select count(*) events,count(distinct user_id) accounts,
  coalesce(sum(duration_played_seconds),0) seconds, (select count(*) from public.play_history) total
  from public.play_history where ${filter}`);
console.log('Origen:', counts);
const rows = [];
let last = '';
while (rows.length < counts.events) {
  const page = await sql(`select id,user_id,track_id,yt_id,title,artist,duration_seconds,
    coalesce(duration_played_seconds,0) duration_played_seconds,played_at
    from public.play_history where ${filter} ${
    last ? `and id>'${last}'::uuid` : ''
  } order by id limit 750`);
  if (!page.length) throw new Error('Lectura incompleta. Reintenta la conciliación.');
  rows.push(...page);
  last = page.at(-1).id;
  if (!/^[a-f0-9-]{36}$/i.test(last)) throw Error('Identificador no válido.');
}
if (
  rows.length !== Number(counts.events) || new Set(rows.map((r) => r.id)).size !== rows.length ||
  rows.reduce((sum, row) => sum + row.duration_played_seconds, 0) !== Number(counts.seconds)
) {
  throw new Error('El historial cambió durante la lectura. Reintenta la conciliación.');
}
const result = remote({ rows, apply });
console.log(apply ? 'Resultado de escritura:' : 'Simulación:', result);
if (apply) {
  const verification = remote({ rows, apply: false });
  if (verification.missing || verification.updated || verification.seconds < counts.seconds) {
    throw new Error('La comprobación posterior requiere revisión.');
  }
  console.log('Verificación independiente:', verification);
}
