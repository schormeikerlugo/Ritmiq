/**
 * Datos y acciones del panel /admin (cuentas y dispositivos), pensados para
 * una UX simple: una persona = una cuenta con sus dispositivos dentro.
 *
 * - Solicitudes "Quieren entrar": access_requests no aprobadas ni descartadas
 *   (si alguien descartado vuelve a intentarlo 3 días después, reaparece).
 * - Invitaciones por correo (allowed_emails): el correo queda aprobado de
 *   antemano; en su primer acceso se convierte en cuenta aprobada.
 * - Cuentas de servicio (el propio servidor) se aprueban solas y no salen.
 *
 * @module @ritmiq/server-core/admin
 */

const DISMISS_GRACE_DAYS = 3;

/** @param {import('better-sqlite3').Database} db */
export function ensureAdminSchema(db) {
  db.exec(/* sql */ `
    CREATE TABLE IF NOT EXISTS allowed_emails (
      email      TEXT PRIMARY KEY,
      invited_at TEXT NOT NULL
    );`);
  const cols = db.prepare('PRAGMA table_info(access_requests)').all().map((c) => c.name);
  if (cols.length && !cols.includes('dismissed_at')) {
    db.exec('ALTER TABLE access_requests ADD COLUMN dismissed_at TEXT');
  }
}

const normEmail = (e) => String(e ?? '').trim().toLowerCase();

/** ¿Hay invitación para este correo? */
export function isEmailInvited(db, email) {
  const e = normEmail(email);
  if (!e) return false;
  try { return !!db.prepare('SELECT 1 FROM allowed_emails WHERE email = ?').get(e); } catch { return false; }
}

export function inviteEmail(db, email) {
  const e = normEmail(email);
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(e)) throw new Error('correo inválido');
  db.prepare('INSERT INTO allowed_emails (email, invited_at) VALUES (?, ?) ON CONFLICT(email) DO NOTHING')
    .run(e, new Date().toISOString());
  // Si ya había pedido acceso con ese correo, aprobar su cuenta ya.
  const req = db.prepare('SELECT supabase_user_id FROM access_requests WHERE lower(email) = ?').get(e);
  return req?.supabase_user_id ?? null;
}

export function removeInvite(db, email) {
  db.prepare('DELETE FROM allowed_emails WHERE email = ?').run(normEmail(email));
}

export function dismissAccessRequest(db, supabaseUserId) {
  db.prepare('UPDATE access_requests SET dismissed_at = ? WHERE supabase_user_id = ?')
    .run(new Date().toISOString(), String(supabaseUserId));
}

/** Solicitud recién creada (1er intento): para avisar una sola vez. */
export function isNewAccessRequest(db, supabaseUserId) {
  try {
    const r = db.prepare('SELECT attempts, dismissed_at FROM access_requests WHERE supabase_user_id = ?').get(String(supabaseUserId));
    return !!r && r.attempts === 1;
  } catch { return false; }
}

/**
 * Estado del panel.
 * @param {import('better-sqlite3').Database} db
 * @param {{ ownerIds: Set<string>, serviceIds: Set<string>, pairRequests: any[] }} opts
 */
export function buildAdminState(db, { ownerIds, serviceIds, pairRequests }) {
  const devices = db.prepare(/* sql */ `
    SELECT device_id, display_name, supabase_user_id, status, approved_at, last_seen_at,
           cookies_updated_at IS NOT NULL AS has_cookies
    FROM devices WHERE status = 'approved' ORDER BY COALESCE(last_seen_at, approved_at) DESC`).all();
  // Último uso real: el registro de actividad es más fiel que last_seen_at.
  const lastAct = new Map(db.prepare(/* sql */ `
    SELECT device_id, MAX(created_at) AS at FROM device_activity GROUP BY device_id`).all()
    .map((r) => [r.device_id, r.at]));
  const byUser = new Map();
  for (const d of devices) {
    const last = [d.last_seen_at, lastAct.get(d.device_id)].filter(Boolean).sort().pop() ?? null;
    const dev = { device_id: d.device_id, name: d.display_name, last_used_at: last, approved_at: d.approved_at, has_cookies: !!d.has_cookies };
    const k = d.supabase_user_id ?? '';
    if (!byUser.has(k)) byUser.set(k, []);
    byUser.get(k).push(dev);
  }

  const allowed = db.prepare('SELECT supabase_user_id, email, approved_at FROM allowed_accounts').all();
  const requestRows = db.prepare(/* sql */ `
    SELECT supabase_user_id, email, display_name, first_seen_at, last_seen_at, attempts, dismissed_at
    FROM access_requests ORDER BY last_seen_at DESC`).all();
  const reqById = new Map(requestRows.map((r) => [r.supabase_user_id, r]));
  const allowedIds = new Set(allowed.map((a) => a.supabase_user_id));
  const emailOf = (uid) => allowed.find((a) => a.supabase_user_id === uid)?.email ?? reqById.get(uid)?.email ?? null;

  // Personas con acceso: allowlist + cualquiera con dispositivos aprobados.
  const ids = new Set([...allowedIds, ...[...byUser.keys()].filter(Boolean), ...ownerIds]);
  const people = [...ids]
    .filter((uid) => !serviceIds.has(uid))
    .map((uid) => {
      const devs = byUser.get(uid) ?? [];
      return {
        supabase_user_id: uid,
        email: emailOf(uid),
        is_owner: ownerIds.has(uid),
        in_allowlist: allowedIds.has(uid),
        approved_at: allowed.find((a) => a.supabase_user_id === uid)?.approved_at ?? devs[devs.length - 1]?.approved_at ?? null,
        last_used_at: devs.map((d) => d.last_used_at).filter(Boolean).sort().pop() ?? null,
        devices: devs,
      };
    })
    .sort((a, b) => (b.is_owner - a.is_owner) || String(b.last_used_at ?? '').localeCompare(String(a.last_used_at ?? '')));

  const now = Date.now();
  const waiting = requestRows
    .filter((r) => !allowedIds.has(r.supabase_user_id) && !serviceIds.has(r.supabase_user_id))
    .filter((r) => !r.dismissed_at || Date.parse(r.last_seen_at) - Date.parse(r.dismissed_at) > DISMISS_GRACE_DAYS * 86400_000)
    .map((r) => ({
      supabase_user_id: r.supabase_user_id,
      email: r.email,
      name: r.display_name,
      first_seen_at: r.first_seen_at,
      last_seen_at: r.last_seen_at,
      attempts: r.attempts,
      devices: pairRequests.filter((p) => p.supabase_user_id === r.supabase_user_id).map((p) => p.display_name),
    }));

  const invites = db.prepare('SELECT email, invited_at FROM allowed_emails ORDER BY invited_at DESC').all();
  // PIN: solo dispositivos sin cuenta (los de cuentas ya salen en "Quieren entrar").
  const pins = pairRequests
    .filter((p) => !p.supabase_user_id)
    .map((p) => ({ device_id: p.device_id, name: p.display_name, pin: p.pin, requested_at: p.requested_at }));
  const orphanDevices = byUser.get('') ?? [];

  return { waiting, people, invites, pins, orphanDevices, generatedAt: new Date(now).toISOString() };
}
