// Edge Function: aviso push al administrador de una solicitud de acceso nueva
// al servidor 24/7 ("Andrés quiere usar Ritmiq"). Al pulsar abre el panel.
//
// Solo la invocan cuentas de servidor (is_art_writer() = prefetch_principals),
// con su JWT. Envía vía send-push-notification (service role).
//
// Body: { toUserId, requesterId, email?, name?, adminUrl? }

import { createClient } from 'npm:@supabase/supabase-js@2.45.0';

const SUPABASE_URL = Deno.env.get('SUPABASE_URL')!;
const SUPABASE_ANON = Deno.env.get('SUPABASE_ANON_KEY')!;
const SERVICE_KEY = Deno.env.get('SUPABASE_SERVICE_ROLE_KEY')!;

const CORS = {
  'Access-Control-Allow-Origin': '*',
  'Access-Control-Allow-Headers': 'authorization, apikey, content-type',
  'Access-Control-Allow-Methods': 'POST, OPTIONS',
};
const json = (b: unknown, s = 200) => new Response(JSON.stringify(b), { status: s, headers: { ...CORS, 'content-type': 'application/json' } });

Deno.serve(async (req) => {
  if (req.method === 'OPTIONS') return new Response(null, { headers: CORS });
  if (req.method !== 'POST') return json({ error: 'method_not_allowed' }, 405);
  const auth = req.headers.get('authorization') ?? '';
  if (!auth.startsWith('Bearer ')) return json({ error: 'unauthorized' }, 401);

  // ¿Es una cuenta de servidor?
  const caller = createClient(SUPABASE_URL, SUPABASE_ANON, { global: { headers: { Authorization: auth } } });
  const { data: isWriter, error } = await caller.rpc('is_art_writer');
  if (error || isWriter !== true) return json({ error: 'forbidden' }, 403);

  let b: { toUserId?: string; requesterId?: string; email?: string | null; name?: string | null; adminUrl?: string };
  try { b = await req.json(); } catch { return json({ error: 'bad json' }, 400); }
  if (!b.toUserId || !b.requesterId) return json({ error: 'toUserId y requesterId requeridos' }, 400);

  const who = (b.email && b.email.split('@')[0]) || b.name || 'Alguien';
  const adminUrl = typeof b.adminUrl === 'string' && /^https:\/\//.test(b.adminUrl) ? b.adminUrl : 'https://ritmiq.org/admin';

  const r = await fetch(`${SUPABASE_URL}/functions/v1/send-push-notification`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${SERVICE_KEY}` },
    body: JSON.stringify({
      userId: b.toUserId,
      title: 'Nueva solicitud de acceso',
      body: `${who} quiere usar tu servidor de Ritmiq${b.email ? ` (${b.email})` : ''}`,
      data: { type: 'access_request', requesterId: b.requesterId, tag: `access_req:${b.requesterId}`, url: adminUrl },
    }),
  });
  return json({ ok: r.ok, status: r.status });
});
