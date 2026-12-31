#!/usr/bin/env node
/**
 * Ritmiq Server — servicio headless 24/7 que corre el LAN server
 * (búsqueda/resolución/stream/descarga de YouTube vía yt-dlp) fuera de
 * Electron. Comparte TODA la lógica con la app desktop a través de
 * `@ritmiq/server-core`; aquí solo va el bootstrap del entorno headless.
 *
 * Arranque:
 *   RITMIQ_DATA_DIR=/var/lib/ritmiq \
 *   RITMIQ_STREAM_SIGNING_SECRET=... \
 *   node apps/server/src/index.js
 *
 * Ver apps/server/README.md para el despliegue con systemd.
 *
 * @module @ritmiq/server
 */
import { loadEnv } from './env.js';
import { maintenance } from '@ritmiq/server-core/maintenance';
loadEnv();

import {
  setHost, initDb, getOrCreateAccessToken, startLanServer, setSupabaseUserJwt,
} from '@ritmiq/server-core';
import { CloudflaredManager, getStoredToken } from '@ritmiq/server-core/cloudflared';
import { resolveDataDir, resolvePort } from './config.js';
import { publishServerEndpoint, clearServerEndpoint, getOwnerAccessToken, fetchPrefetchTargets, fetchArtTargets, setCloudTransport } from './endpoint-registry.js';

async function main() {
  const dataDir = resolveDataDir();
  const port = resolvePort();

  // Host headless: sin safeStorage (requiere clave externa), sin binarios
  // empaquetados (yt-dlp/cloudflared vienen del PATH o RITMIQ_YTDLP_PATH).
  setHost({
    dataDir,
    safeStorage: null,
    resourcesBinDir: null,
    devBinDir: null,
  });

  console.log(`[ritmiq-server] dataDir: ${dataDir}`);

  const db = initDb();
  const accessToken = getOrCreateAccessToken();

  let lan;
  try {
    lan = await startLanServer({ port, db, accessToken, catalogServer: true });
    setCloudTransport(lan.cloudFetch);
  } catch (err) {
    console.error('[ritmiq-server] el LAN server no arrancó:', err?.message ?? err);
    process.exit(1);
  }

  console.log(`[ritmiq-server] listo en el puerto ${lan.port}`);
  console.log('[ritmiq-server] aprueba dispositivos con: ritmiq-admin approve <device_id>,');
  console.log('    el panel web /admin, o desde la app desktop (cada cuenta gestiona los suyos).');

  // ── Sesión de dueño → JWT para el cache global de URLs ─────────────────
  // El servidor headless no tiene renderer que llame a setSupabaseUserJwt.
  // Si hay credenciales de dueño (RITMIQ_OWNER_EMAIL/PASSWORD), obtenemos su
  // JWT y lo inyectamos al lan-server para habilitar:
  //   - LEER stream_url_cache global antes de yt-dlp (Fase 2), y
  //   - PUBLICAR URLs resueltas al global (Fase 1) para toda la red Ritmiq.
  // El JWT de Supabase caduca (~1h), así que lo refrescamos periódicamente.
  let jwtTimer = null;
  const syncOwnerJwt = async () => {
    try {
      const jwt = await getOwnerAccessToken();
      if (jwt) {
        setSupabaseUserJwt(jwt);
        console.log('[ritmiq-server] JWT del dueño sincronizado (cache global URL activo)');
      }
    } catch (e) {
      console.warn('[ritmiq-server] sync JWT del dueño falló:', e?.message ?? e);
    }
  };
  await syncOwnerJwt();
  // Refrescar cada 10 min (getOwnerAccessToken renueva si faltan <15 min).
  jwtTimer = setInterval(syncOwnerJwt, 10 * 60 * 1000);
  if (jwtTimer.unref) jwtTimer.unref();

  const timers = [];
  // ── Prefetch de bibliotecas (todas las cuentas) a shared-audio ─────────
  // El 87% de las reproducciones son repeticiones: con todo lo que está en
  // bibliotecas/historial ya en disco, suenan en ~0.5s. Cada ciclo encola como
  // máximo RITMIQ_PREFETCH_PER_CYCLE canciones (default 60) para no disparar
  // ráfagas de yt-dlp contra YouTube. RITMIQ_LIBRARY_PREFETCH=false lo apaga.
  if (String(process.env.RITMIQ_LIBRARY_PREFETCH ?? 'true').toLowerCase() !== 'false') {
    const perCycle = Number(process.env.RITMIQ_PREFETCH_PER_CYCLE) || 60;
    const runPrefetch = async () => {
      try {
        const ids = await fetchPrefetchTargets();
        if (ids.length === 0) return;
        const r = lan.prefetch(ids, { limit: perCycle });
        console.log(`[ritmiq-server] prefetch bibliotecas: ${ids.length} objetivo, ${r.missing} sin descargar, ${r.queued} encoladas (cola=${r.pending})`);
        return r.queued > 0;
      } catch (e) {
        console.warn('[ritmiq-server] prefetch bibliotecas falló:', e?.message ?? e);
      }
    };
    timers.push(maintenance(runPrefetch, { initial:60_000, minimum:600_000, maximum:6*3600_000 }));
  }

  // ── Portadas oficiales de las bibliotecas (art-resolver) ──────────────
  // Cada 10 min encola las canciones sin portada identificada (la cola hace
  // una búsqueda cada ~3 s). RITMIQ_ART_BACKFILL=false lo apaga.
  if (String(process.env.RITMIQ_ART_BACKFILL ?? 'true').toLowerCase() !== 'false' && lan.artEnqueue) {
    const runArt = async () => {
      try {
        const rep = await lan.artRepublish?.(300);
        if (rep) console.log(`[ritmiq-server] portadas: ${rep} republicadas en Supabase`);
        if (lan.artStats().pending > 50) return;
        const targets = await fetchArtTargets(150);
        if (targets.length === 0) return !!rep;
        const n = lan.artEnqueue(targets);
        const st = lan.artStats();
        console.log(`[ritmiq-server] portadas: ${targets.length} sin identificar, ${n} encoladas (encontradas ${st.found}, sin resultado ${st.none}, cola ${st.pending})`);
        return n > 0 || !!rep;
      } catch (e) {
        console.warn('[ritmiq-server] pasada de portadas falló:', e?.message ?? e);
      }
    };
    timers.push(maintenance(runArt, { initial:30_000, minimum:600_000, maximum:6*3600_000 }));
  }

  // ── Cloudflare Tunnel + publicación del endpoint 'server' ──────────────
  // Se activa si hay token de túnel (Named) configurado, o si se fuerza el
  // Quick Tunnel con RITMIQ_TUNNEL_MODE=quick.
  const tunnelMode = String(process.env.RITMIQ_TUNNEL_MODE ?? '').toLowerCase();
  const wantTunnel = tunnelMode === 'quick' || tunnelMode === 'named' || !!getStoredToken();
  if (wantTunnel) {
    const tunnel = new CloudflaredManager({ port: lan.port });
    tunnel.onChange((st) => {
      if (st.status === 'connected' && st.url) {
        const source = /\.trycloudflare\.com$/.test(st.url) ? 'quick'
                     : /\.cfargotunnel\.com$/.test(st.url) ? 'named' : 'custom';
        console.log(`[ritmiq-server] tunnel activo: ${st.url} (${source})`);
        publishServerEndpoint(st.url, source).catch((e) =>
          console.warn('[ritmiq-server] publish endpoint falló:', e?.message ?? e));
      } else if (st.status === 'error') {
        console.warn('[ritmiq-server] tunnel error:', st.error);
      }
    });
    tunnel.start({ mode: tunnelMode || 'auto' }).catch((e) =>
      console.warn('[ritmiq-server] tunnel start falló:', e?.message ?? e));
    lan._tunnel = tunnel;
  } else {
    console.log('[ritmiq-server] sin túnel (define RITMIQ_TUNNEL_TOKEN o RITMIQ_TUNNEL_MODE=quick para exponerlo fuera de la LAN)');
  }

  // Notificación de solicitudes de pareo (headless: log en consola). El
  // owner aprueba con la CLI `ritmiq-admin`.
  if (typeof lan.onPairRequest === 'function') {
    lan.onPairRequest((reqInfo) => {
      console.log(
        `[ritmiq-server] SOLICITUD DE PAREO: device_id=${reqInfo?.deviceId} ` +
        `nombre="${reqInfo?.displayName ?? ''}" PIN=${reqInfo?.pin ?? '?'}`
      );
      console.log('    Aprueba con: ritmiq-admin approve ' + reqInfo?.deviceId);
    });
  }

  const shutdown = async (sig) => {
    timers.forEach(t => t.stop());
    console.log(`[ritmiq-server] ${sig} — apagando…`);
    try { if (jwtTimer) clearInterval(jwtTimer); } catch {}
    try { await lan._tunnel?.stop?.(); } catch {}
    try { await clearServerEndpoint(); } catch {}
    try { await lan.stop?.(); } catch {}
    try { db.close?.(); } catch {}
    process.exit(0);
  };
  process.on('SIGINT', () => shutdown('SIGINT'));
  process.on('SIGTERM', () => shutdown('SIGTERM'));
  process.on('uncaughtException', (err) => console.error('[ritmiq-server] uncaughtException:', err));
  process.on('unhandledRejection', (r) => console.error('[ritmiq-server] unhandledRejection:', r));
}

main();
