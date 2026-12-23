import { importPKCS8, SignJWT } from 'npm:jose@6.1.3';
import type { SupabaseClient } from 'npm:@supabase/supabase-js@2.45.0';

type Device = { token: string; environment: 'development' | 'production'; updated_at: string };
let cached: { jwt: string; expires: number } | undefined;

async function providerToken() {
  const now = Math.floor(Date.now() / 1000);
  if (cached && cached.expires > now) return cached.jwt;
  const kid = Deno.env.get('APNS_KEY_ID');
  const issuer = Deno.env.get('APNS_TEAM_ID');
  const key = Deno.env.get('APNS_PRIVATE_KEY')?.replace(/\\n/g, '\n');
  if (!kid || !issuer || !key) throw new Error('APNs configuration incomplete');
  const jwt = await new SignJWT({}).setProtectedHeader({ alg: 'ES256', kid })
    .setIssuer(issuer).setIssuedAt(now).sign(await importPKCS8(key, 'ES256'));
  cached = { jwt, expires: now + 2400 };
  return jwt;
}

export async function deliverApple(device: Device, jwt: string, type: unknown, send = fetch) {
  const host = device.environment === 'development' ? 'api.sandbox.push.apple.com' : 'api.push.apple.com';
  // Avoid exposing sender details, messages or invitation codes on a locked or shared iPhone.
  const body = type === 'streak_reminder' ? 'Revisa tu racha de hoy.' :
    type === 'jam_invite' ? 'Tienes una invitación a una Jam.' : 'Tienes novedades en Ritmiq.';
  const response = await send(`https://${host}/3/device/${device.token}`, {
    method: 'POST',
    headers: {
      authorization: `bearer ${jwt}`, 'apns-topic': 'org.ritmiq.ios',
      'apns-push-type': 'alert', 'apns-priority': '10', 'apns-expiration': '0',
      'content-type': 'application/json',
    },
    body: JSON.stringify({ aps: { alert: { title: 'Ritmiq', body }, sound: 'default' } }),
    signal: AbortSignal.timeout(6000),
    redirect: 'error',
  });
  if (response.ok) return 'sent';
  if (response.status === 410) {
    const data = await response.json().catch(() => null);
    if (data?.reason === 'Unregistered' && typeof data.timestamp === 'number' &&
        Date.parse(device.updated_at) <= data.timestamp) return 'expired';
  }
  return 'failed';
}

export async function sendApple(svc: SupabaseClient, owner: string, type: unknown, send = fetch) {
  const empty = { sent: 0, total: 0, errors: 0 };
  if (Deno.env.get('APNS_ENABLED') !== 'true') return empty;
  try {
    const { data, error } = await svc.from('ios_push_devices')
      .select('token,environment,updated_at').eq('user_id', owner);
    if (error) return { ...empty, errors: 1 };
    if (!data?.length) return empty;
    const jwt = await providerToken();
    const results = await Promise.allSettled(data.map(async (device) => {
      const result = await deliverApple(device, jwt, type, send);
      if (result === 'expired') {
        await svc.from('ios_push_devices').delete().eq('user_id', owner)
          .eq('token', device.token).eq('environment', device.environment).eq('updated_at', device.updated_at);
      }
      return result;
    }));
    return {
      sent: results.filter((r) => r.status === 'fulfilled' && r.value === 'sent').length,
      total: results.length,
      errors: results.filter((r) => r.status === 'rejected' || r.value === 'failed').length,
    };
  } catch {
    // Never log a device URL, credential or private notification body.
    return { ...empty, errors: 1 };
  }
}
