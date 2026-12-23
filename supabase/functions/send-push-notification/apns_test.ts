import { strict as assert } from 'node:assert';
import { createClient } from 'npm:@supabase/supabase-js@2.45.0';
import { exportPKCS8, generateKeyPair, jwtVerify } from 'npm:jose@6.1.3';
import { deliverApple, sendApple } from './apns.ts';

const device = {
  environment: 'development' as const,
  token: '01'.repeat(32),
  updated_at: '2026-01-01T00:00:00Z',
};

Deno.test('APNs: entorno, tema, caducidad y aviso sin datos privados', async () => {
  for (const environment of ['development', 'production'] as const) {
    const host = environment === 'development' ? 'api.sandbox.push.apple.com' : 'api.push.apple.com';
    const result = await deliverApple({ ...device, environment }, 'test', 'jam_invite', async (url, opts) => {
      assert.equal(String(url), `https://${host}/3/device/${device.token}`);
      const headers = new Headers(opts?.headers);
      assert.equal(headers.get('apns-topic'), 'org.ritmiq.ios');
      assert.equal(headers.get('apns-push-type'), 'alert');
      assert.equal(headers.get('apns-expiration'), '0');
      assert.equal(headers.get('authorization'), 'bearer test');
      assert.deepEqual(JSON.parse(String(opts?.body)), {
        aps: { alert: { title: 'Ritmiq', body: 'Tienes una invitación a una Jam.' }, sound: 'default' },
      });
      return new Response(null, { status: 200 });
    });
    assert.equal(result, 'sent');
  }
});

Deno.test('APNs: conserva registros renovados y rechazos temporales', async () => {
  for (const [status, date, expected] of [
    [410, '2025-12-01', 'failed'], [410, '2026-04-01', 'expired'], [429, '2026-04-01', 'failed'],
  ] as const) {
    const result = await deliverApple(device, 'test', 'share', async () =>
      Response.json({ reason: 'Unregistered', timestamp: Date.parse(date) }, { status }));
    assert.equal(result, expected);
  }
});

Deno.test('APNs: solo envía al destinatario con una clave de prueba y activación explícita', async () => {
  const { privateKey, publicKey } = await generateKeyPair('ES256', { extractable: true });
  const values = {
    APNS_ENABLED: 'false', APNS_KEY_ID: 'test-key', APNS_TEAM_ID: 'test-team',
    APNS_PRIVATE_KEY: await exportPKCS8(privateKey),
  };
  const previous = Object.keys(values).map((key) => [key, Deno.env.get(key)] as const);
  let queries = 0;
  const svc = createClient('https://ritmiq.invalid', 'test', {
    auth: { persistSession: false, autoRefreshToken: false },
    global: { fetch: async (target) => {
      queries++;
      const url = new URL(String(target));
      assert.equal(url.pathname, '/rest/v1/ios_push_devices');
      assert.equal(url.searchParams.get('user_id'), 'eq.owner');
      return Response.json([device]);
    } },
  });
  try {
    for (const [k, v] of Object.entries(values)) Deno.env.set(k, v);
    assert.equal((await sendApple(svc, 'owner', 'share')).sent, 0);
    assert.equal(queries, 0);
    Deno.env.set('APNS_ENABLED', 'true');
    const result = await sendApple(svc, 'owner', 'share', async (_, options) => {
      const jwt = new Headers(options?.headers).get('authorization')!.slice(7);
      const verified = await jwtVerify(jwt, publicKey, { issuer: 'test-team', algorithms: ['ES256'] });
      assert.equal(verified.protectedHeader.kid, 'test-key');
      return new Response(null, { status: 200 });
    });
    assert.deepEqual(result, { sent: 1, total: 1, errors: 0 });
    assert.equal(queries, 1);
  } finally {
    for (const [k, v] of previous) {
      if (v === undefined) Deno.env.delete(k);
      else Deno.env.set(k, v);
    }
  }
});
