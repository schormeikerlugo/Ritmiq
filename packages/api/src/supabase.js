import { createClient } from '@supabase/supabase-js';

/**
 * @param {string} url
 * @param {string} anonKey
 * @param {boolean} [detectSessionInUrl] Solo en retornos de correo de la UI.
 */
export function createSupabase(url, anonKey, detectSessionInUrl = false) {
  return createClient(url, anonKey, {
    auth: {
      persistSession: true,
      autoRefreshToken: true,
      detectSessionInUrl,
    },
  });
}
