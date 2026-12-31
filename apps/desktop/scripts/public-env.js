// The main process only needs public configuration. Never package the
// monorepo's .env.production: it can contain server credentials.
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { loadEnv } from 'vite';

const env = loadEnv('production', resolve('../..'), 'VITE_');
const keys = ['VITE_SUPABASE_URL', 'VITE_SUPABASE_ANON_KEY', 'VITE_SERVER_URL'];
const rows = keys.map(key => {
  const value = env[key];
  if (!value || /[\r\n]/.test(value)) throw new Error(`Configuración inválida: ${key}`);
  return `${key}=${value}`;
});
mkdirSync('build', { recursive: true });
writeFileSync('build/desktop-public.env', rows.join('\n') + '\n');
