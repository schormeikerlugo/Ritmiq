/**
 * Singleton del cliente Supabase para la UI.
 * Lee URL y anon key de variables Vite (VITE_SUPABASE_URL / VITE_SUPABASE_ANON_KEY).
 *
 * Reescritura runtime: si la URL apunta a 127.0.0.1/localhost (caso típico
 * de Supabase local en dev) y la app corre desde otra IP de la LAN
 * (PWA en el móvil, por ejemplo 192.168.68.x), reemplazamos el host por
 * el de window.location. Así Supabase local se sirve desde el PC sin tocar
 * el .env y la PWA puede llegar.
 */

import { createSupabase } from '@ritmiq/api/supabase';

function resolveSupabaseUrl() {
  const env = import.meta.env.VITE_SUPABASE_URL ?? '';
  if (typeof window === 'undefined') return env;

  try {
    const u = new URL(env);
    const hostIsLoopback = u.hostname === '127.0.0.1' || u.hostname === 'localhost';
    const pageHost = window.location.hostname;
    const pageIsLoopback = pageHost === '127.0.0.1' || pageHost === 'localhost';

    // Si el env apunta a loopback y estamos en una IP de LAN, reescribimos.
    if (hostIsLoopback && !pageIsLoopback) {
      u.hostname = pageHost;
      return u.toString().replace(/\/$/, '');
    }
  } catch {
    /* env malformada, devolvemos tal cual */
  }
  return env;
}

const url = resolveSupabaseUrl();
const anonKey = import.meta.env.VITE_SUPABASE_ANON_KEY;

if (!url || !anonKey) {
  console.warn('[supabase] missing URL or anon key');
} else {
  console.info('[supabase] using', url);
}

// Capturar solo la intención antes de que el SDK limpie el fragmento.
function emailReturn() {
  if (typeof window === 'undefined' || !/^https?:$/.test(location.protocol)) return null;
  const params = new URLSearchParams(location.hash.slice(1));
  const type = params.get('type');
  const query = new URLSearchParams(location.search);
  if (query.has('error_code') && query.has('error')) {
    return { type: query.get('type'), invalid: true };
  }
  if (params.has('error_code') || params.has('error_description') || params.has('error')) {
    return { type, invalid: true };
  }
  if (location.hash === '#reset-password') return { type: 'recovery', invalid: true };
  if (!['signup', 'recovery', 'invite', 'magiclink', 'email_change'].includes(type)) return null;
  return { type, invalid: !params.has('access_token') || !params.has('refresh_token') };
}

const intent = emailReturn();
export const supabase = createSupabase(url ?? '', anonKey ?? '', !!intent && !intent.invalid);

async function resolveEmailReturn({ type, invalid }) {
  try {
    // initialize() comparte la promesa del constructor, también con React StrictMode.
    const { error } = await supabase.auth.initialize();
    if (!invalid && !error) {
      const { data } = await supabase.auth.getSession();
      const user = data.session?.user;
      if (user?.email_confirmed_at) return { type, user };
    }
  } catch {
    // Una sesión anterior nunca acredita que el nuevo enlace haya funcionado.
  } finally {
    const clean = new URL(location.href);
    clean.hash = '';
    for (const key of ['error', 'error_code', 'error_description', 'type', 'access_token', 'refresh_token']) {
      clean.searchParams.delete(key);
    }
    history.replaceState(history.state, '', clean);
  }
  return { type, user: null };
}

export const emailCallback = intent ? resolveEmailReturn(intent) : null;
