import { createClient } from '@supabase/supabase-js';

/**
 * @param {string} url
 * @param {string} anonKey
 * @param {boolean} [detectSessionInUrl] Solo en retornos de correo de la UI.
 */
export function createSupabase(url, anonKey, detectSessionInUrl = false, transport) {
  return createClient(url, anonKey, {
    ...(transport ? {global:{fetch:transport}} : {}),
    auth: {
      persistSession: true,
      autoRefreshToken: true,
      detectSessionInUrl,
    },
  });
}
