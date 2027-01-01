/**
 * Servidor HTTP local que sirve audio a otros dispositivos en la misma WiFi.
 * Anuncia el servicio vía mDNS como `_ritmiq._tcp.local`.
 *
 * Endpoints:
 *   GET /health                       → { ok: true, version }
 *   GET /stream/:trackId              → audio/* (file local o stream yt-dlp)
 *
 * @module main/lan-server
 */

import http from 'node:http';
import { cpus } from 'node:os';
import { Readable, PassThrough } from 'node:stream';
import { createReadStream, statSync, existsSync, mkdirSync, readdirSync, unlink } from 'node:fs';
import { join } from 'node:path';
import { Bonjour } from 'bonjour-service';
import { dataSubdir } from './host.js';
import { getStreamUrl, getMetadata, search, downloadAudio, isNativeM4aUrl } from '@ritmiq/yt/ytdlp';
import { normalizeDashFile } from './dash-duration.js';
import { attachDelivery, catalogWorker } from './music-catalog.js';
import { createMetrics } from './metrics.js';
import { maintenance } from './maintenance.js';
import { cortexApi, ticket, videoId } from './cortex-api.js';
import { musicSearch } from './music-search.js';
import { workload, nextJob, Busy } from './workload.js';
import { traffic } from './traffic.js';
import { cloudMeter } from './cloud-meter.js';
let cloudFetch=(...args)=>fetch(...args);
import { metadataCache } from './metadata-cache.js';
import { musicAccount, youtubeSession } from './music-account.js';
import { catalogue } from './catalogue.js';
import { listening } from './listening.js';
import { translateYtdlpError } from '@ritmiq/yt';
import { resolveStreamUrlInnertube } from '@ritmiq/yt/innertube';
import {
  findSharedAudio, registerSharedAudio,
  sharedAudioStats, clearSharedAudio,
  findSharedAudioBulk,
  isAccountAllowed, listAllowedAccounts, addAllowedAccount, removeAllowedAccount,
  listAccessRequests, recordAccessRequest,
} from '@ritmiq/db/sqlite';
import { getYtDlpPath } from './ytdlp-path.js';
import { detectJsRuntime } from './cookies-detect.js';
import { createHmac, timingSafeEqual } from 'node:crypto';
import {
  createPairRequest, approveDevice, rejectPairRequest,
  revokeDevice, renameDevice, getPairStatus,
  findDeviceByToken, listDevices, listPairRequests,
  logActivity, pruneOldActivity, updateDeviceCookies, clearDeviceCookies,
  getDeviceActivity,
  listDevicesForUser, listPairRequestsForUser, getDeviceOwnerUserId,
} from './devices.js';
import { withSession, invalidateDeviceCookies, encryptCookies } from './device-cookies.js';
import { createProgressiveAudio, durationFromUrl, byteRange } from './progressive-audio.js';
import { open } from 'node:fs/promises';
import { pipeline } from 'node:stream/promises';
import {
  startLoginSession, getLoginStatus, stopLoginSession, isDockerAvailable,
} from './youtube-login.js';
import { createJwtVerifier } from './auth-jwt.js';
import { createArtResolver } from './art-resolver.js';
import { createLyricsSync } from './lyrics-sync.js';
import {
  ensureAdminSchema, buildAdminState, inviteEmail, removeInvite, isEmailInvited,
  dismissAccessRequest, isNewAccessRequest,
} from './admin.js';
import { ADMIN_PAGE_HTML } from './admin-page.js';
import { createWhisper } from './whisper-align.js';
import { execFileSync } from 'node:child_process';

/**
 * Cache global de URLs (Fase 1): publica a Supabase Edge cada resolucion
 * exitosa de yt-dlp. Toggle via env var + override en runtime (IPC).
 * Cuando NO esta activo, todo funciona exactamente como antes — el cache
 * local sigue siendo el unico path de reuso.
 *
 * El override en runtime es necesario para que el toggle de Settings
 * UI surta efecto sin reiniciar la app. Se mantiene null hasta que el
 * renderer hace IPC con su valor; mientras tanto vale la env var.
 *
 * @type {boolean|null}
 */
let publishUrlCacheRuntime = null;

export function setPublishUrlCacheEnabled(enabled) {
  publishUrlCacheRuntime = !!enabled;
}

function publishUrlCacheEnabled() {
  if (publishUrlCacheRuntime !== null) return publishUrlCacheRuntime;
  const v = String(process.env.RITMIQ_PUBLISH_URL_CACHE ?? 'false').toLowerCase();
  return v === 'true' || v === '1' || v === 'yes' || v === 'on';
}

// FASE 4: toggle del acelerador InnerTube. Default OFF.
//
// Motivo del default OFF (verificado 2026-08): YouTube endureció InnerTube y
// los clients IOS/ANDROID/WEB responden 400/403 sin PO tokens desde IPs de
// datacenter/residenciales normales. Intentarlo solo añadiría ~1.7s de
// latencia antes de caer a yt-dlp. El código queda listo (bien encapsulado,
// con fallback robusto a yt-dlp) para REACTIVARLO en caliente con
// RITMIQ_INNERTUBE_ACCEL=true si YouTube afloja o si integramos PO tokens.
// Cuando funciona, ahorra 1-3s por resolución (~200-600ms vs yt-dlp).
function innertubeAccelEnabled() {
  const v = String(process.env.RITMIQ_INNERTUBE_ACCEL ?? 'false').toLowerCase();
  return v === 'true' || v === '1' || v === 'yes' || v === 'on';
}

/**
 * Telemetria del cache global — solo en memoria, NO se persiste ni se
 * reporta a Supabase. Sirve para que la UI del toggle pueda mostrar
 * "X publicaciones hoy, ultima hace Y" y avisar si falta token.
 *
 * Antes este modulo era una caja negra; si el publish fallaba en
 * silencio (token vacio, 401, 500 transitorio) el usuario nunca se
 * enteraba. Con esto el toggle puede ser honesto sobre su estado.
 *
 * @type {{
 *   attempts: number,
 *   successes: number,
 *   failures: number,
 *   lastSuccessAt: number|null,
 *   lastError: { message: string, at: number }|null,
 *   skippedReason: 'no_token'|'no_url'|'toggle_off'|null,
 *   hasToken: boolean,
 *   hasUrl: boolean,
 * }}
 */
const publishStats = {
  attempts: 0,
  successes: 0,
  failures: 0,
  lastSuccessAt: null,
  lastError: null,
  skippedReason: null,
  hasToken: false,
  hasUrl: false,
};

/**
 * JWT del usuario autenticado, sincronizado desde el renderer via IPC
 * settings:setSupabaseToken cada vez que la sesion cambia.
 *
 * Necesario porque la Edge Function publish-stream-url valida con
 * auth.getUser() — exige JWT de USUARIO real, no acepta el ANON_KEY.
 * Antes el main intentaba publicar con ANON_KEY -> 401 invalid token.
 *
 * Null hasta que el renderer haga el primer push. El gate de publish
 * lo trata como skippedReason: 'no_session'.
 *
 * @type {string|null}
 */
let supabaseUserJwt = null;

/** Setter llamado desde IPC tras login/refresh/logout del renderer. */
export function setSupabaseUserJwt(token) {
  supabaseUserJwt = token && typeof token === 'string' ? token : null;
  // Cuenta de servicio del propio servidor (sub del JWT): se aprueba sola y
  // no aparece en el panel como "quiere entrar".
  try {
    const sub = JSON.parse(Buffer.from(String(token).split('.')[1], 'base64url').toString('utf8'))?.sub;
    if (sub) serviceUserIds.add(String(sub));
  } catch { /* token opaco */ }
}

/** user_id de las cuentas de servicio (servidor@…). */
const serviceUserIds = new Set();

/**
 * Aviso push al administrador de una solicitud de acceso nueva (función
 * Supabase notify-access-request, solo invocable por cuentas de servidor).
 */
async function notifyAccessRequest({ supabaseUserId, email, displayName }) {
  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY ?? '';
  const admins = String(process.env.RITMIQ_ADMIN_USER_IDS ?? '').split(',').map((x) => x.trim()).filter(Boolean);
  if (!SUP || !ANON || !supabaseUserJwt || admins.length === 0) return;
  const adminUrl = (process.env.RITMIQ_ADMIN_URL || 'https://ritmiq.org/admin').trim();
  for (const to of admins) {
    try {
      const r = await cloudFetch(`${SUP}/functions/v1/notify-access-request`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', apikey: ANON, Authorization: `Bearer ${supabaseUserJwt}` },
        body: JSON.stringify({ toUserId: to, requesterId: supabaseUserId, email, name: displayName, adminUrl }),
      });
      if (!r.ok) console.warn('[admin] aviso push falló', r.status, (await r.text().catch(() => '')).slice(0, 120));
    } catch (e) {
      console.warn('[admin] aviso push falló:', e?.message ?? e);
    }
  }
}

export function getPublishStats() {
  // Recalcula has* en cada llamada por si las envs se cargaron tarde.
  publishStats.hasUrl = !!(process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL);
  publishStats.hasToken = !!supabaseUserJwt;
  return {
    ...publishStats,
    toggleEnabled: publishUrlCacheEnabled(),
    streamCacheSize: streamCacheRef?.size ?? 0,
    hasSession: !!supabaseUserJwt,
  };
}

/**
 * Referencia module-level al streamCache del LAN server, expuesta por
 * startLanServer al iniciar. Permite que getPublishStats reporte cuantas
 * URLs estan cacheadas en memoria, y que clearStreamCache permita al
 * usuario forzar invalidacion para probar la cadena yt-dlp -> publish
 * sin esperar 30min de TTL.
 *
 * @type {Map<string, any>|null}
 */
let streamCacheRef = null;

/**
 * Invalida todo el cache local de URLs resueltas. La siguiente vez que
 * se pida cualquier ytId disparara getStreamUrl (yt-dlp) y, si el toggle
 * esta ON, dispara publishToGlobalCache. Util para "ver el publish en
 * vivo" sin tener que reproducir canciones nuevas.
 *
 * @returns {number} cantidad de entradas eliminadas
 */
export function clearStreamCache() {
  if (!streamCacheRef) return 0;
  const n = streamCacheRef.size;
  streamCacheRef.clear();
  return n;
}

/**
 * API publica para que otras rutas (IPC yt:streamUrl, library:download,
 * etc.) puedan publicar URLs resueltas al cache global sin tener que
 * conocer el detalle del gate del toggle ni del TTL.
 *
 * Antes solo publishToGlobalCache se llamaba desde dentro del closure
 * de startLanServer (resolveCached -> hook tras getStreamUrl OK). El
 * problema: el IPC handler yt:streamUrl en ipc.js invoca getStreamUrl
 * directamente bypaseando ese hook -> tracks ephemeral (busqueda
 * fresca en desktop) nunca publicaban porque audio-source.js los
 * routea por resolveCloudStream -> api.ytStreamUrl -> IPC, no por LAN.
 *
 * Esta funcion expone el hook a esos call sites para que el publish
 * ocurra independientemente de la ruta de entrada a yt-dlp.
 *
 * @param {string} ytId
 * @param {string} url     URL fresca de googlevideo recien resuelta
 * @param {number} [ttlMs] TTL del cache local (default 30min). Sirve
 *                         para calcular expires_at coherente con el
 *                         cache de memoria del LAN server.
 */
export function publishResolvedUrl(ytId, url, ttlMs = 30 * 60 * 1000) {
  if (!publishUrlCacheEnabled()) {
    if (!publishStats.skippedReason) publishStats.skippedReason = 'toggle_off';
    return;
  }
  if (!ytId || !url) return;
  const expiresAt = Date.now() + ttlMs;
  // Fire-and-forget: no esperamos, no propagamos. publishToGlobalCache
  // ya wrap-ea con try/catch interno y actualiza publishStats.
  publishToGlobalCache(ytId, url, expiresAt).catch((err) => {
    console.warn(`[lan-server] publishResolvedUrl fallo (no fatal): ${err?.message ?? err}`);
  });
}

/**
 * Publica metadata del track al diccionario global tracks_global.
 * Llamado tras download exitoso en library:download IPC.
 *
 * Usa el JWT del usuario logueado (supabaseUserJwt) — la Edge
 * publish-track-meta lo exige (auth.getUser). Sin sesion, no publica.
 *
 * Fire-and-forget. Dedupe in-memory en metaPublishedYtIds (cada
 * arranque del main process empieza vacio — la Edge ya wrap-ea con
 * UPSERT idempotente asi que duplicados de boots distintos no hacen
 * dano).
 *
 * @param {{ytId: string, title: string, artist?: string, album?: string,
 *          coverUrl?: string, durationSeconds?: number}} meta
 */
const metaPublishedYtIds = new Set();
export async function publishTrackMetaFromMain(meta) {
  if (!meta?.ytId || !meta.title) return;
  if (metaPublishedYtIds.has(meta.ytId)) return;
  metaPublishedYtIds.add(meta.ytId);

  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY ?? '';
  const JWT = supabaseUserJwt;
  if (!SUP || !ANON || !JWT) {
    // Sin alguno de estos no podemos publicar — quitamos del set para
    // que el siguiente download intente de nuevo cuando si se tenga.
    metaPublishedYtIds.delete(meta.ytId);
    return;
  }

  try {
    const res = await cloudFetch(`${SUP}/functions/v1/publish-track-meta`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${JWT}`,
        apikey: ANON,
      },
      body: JSON.stringify({
        ytId: meta.ytId,
        title: meta.title,
        artist: meta.artist ?? 'Desconocido',
        album: meta.album ?? null,
        coverUrl: meta.coverUrl ?? null,
        durationSeconds: typeof meta.durationSeconds === 'number'
          ? meta.durationSeconds
          : null,
      }),
    });
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      throw new Error(`HTTP ${res.status} ${text.slice(0, 120)}`);
    }
  } catch (err) {
    console.warn(`[lan-server] publishTrackMetaFromMain fallo (no fatal): ${err?.message ?? err}`);
    metaPublishedYtIds.delete(meta.ytId);
  }
}

/**
 * Publica una URL resuelta al cache global de Supabase.
 * Fire-and-forget: nunca propaga errores al caller.
 *
 * AUTENTICACION:
 *   Edge Function publish-stream-url valida con `userClient.auth.getUser()`,
 *   que solo acepta un JWT de USUARIO real autenticado contra Supabase Auth.
 *   El ANON_KEY del proyecto NO sirve: la function lo rechaza con 401
 *   "invalid token" (verificado live).
 *
 *   Por eso usamos `supabaseUserJwt`, sincronizado desde el renderer via
 *   IPC settings:setSupabaseToken cada vez que la sesion cambia (login,
 *   refresh automatico, logout). El header apikey lleva el ANON_KEY del
 *   proyecto (necesario para que el reverse proxy de Supabase Functions
 *   identifique el proyecto) y Authorization lleva el JWT del usuario.
 *
 *   Si no hay sesion, publishStats.skippedReason = 'no_session'.
 *
 * @param {string} ytId
 * @param {string} url
 * @param {number} expiresAtMs  Timestamp (Date.now() + TTL)
 */
/**
 * Publica el resultado de portada en Supabase `track_art` (PostgREST, JWT de
 * la cuenta del servidor; RLS solo deja escribir a `art_writers`).
 * @param {object} row  fila de art_cache
 */
async function publishTrackArt(row) {
  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY ?? '';
  if (!SUP || !ANON || !supabaseUserJwt) return;
  const res = await cloudFetch(`${SUP}/rest/v1/track_art?on_conflict=yt_id`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      apikey: ANON,
      Authorization: `Bearer ${supabaseUserJwt}`,
      Prefer: 'resolution=merge-duplicates,return=minimal',
    },
    body: JSON.stringify({
      yt_id: row.yt_id,
      status: row.status,
      source: row.source,
      score: row.score,
      matched_title: row.matched_title,
      matched_artist: row.matched_artist,
      album: row.album,
      cover_url: row.cover_url,
      cover_small_url: row.cover_small_url,
      artist_image_url: row.artist_image_url,
      updated_at: row.checked_at,
    }),
  });
  if (!res.ok) throw new Error(`track_art ${res.status} ${(await res.text().catch(() => '')).slice(0, 120)}`);
}

/** Publica una letra sincronizada por vídeo en Supabase `track_lyrics`. */
async function publishTrackLyrics(row) {
  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY ?? '';
  if (!SUP || !ANON || !supabaseUserJwt) throw new Error('sin sesión de servidor');
  const res = await cloudFetch(`${SUP}/rest/v1/track_lyrics?on_conflict=yt_id`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      apikey: ANON,
      Authorization: `Bearer ${supabaseUserJwt}`,
      Prefer: 'resolution=merge-duplicates,return=minimal',
    },
    body: JSON.stringify(row),
  });
  if (!res.ok) throw new Error(`track_lyrics ${res.status} ${(await res.text().catch(() => '')).slice(0, 120)}`);
}

async function publishToGlobalCache(ytId, url, expiresAtMs) {
  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY
    ?? process.env.SUPABASE_ANON_KEY
    ?? '';
  const USER_JWT = supabaseUserJwt;
  if (!SUP) { publishStats.skippedReason = 'no_url'; return; }
  if (!ANON) { publishStats.skippedReason = 'no_apikey'; return; }
  if (!USER_JWT) { publishStats.skippedReason = 'no_session'; return; }
  if (!ytId || !url || !expiresAtMs) return;

  publishStats.attempts++;
  publishStats.skippedReason = null;

  try {
    const expiresAt = new Date(expiresAtMs).toISOString();
    const res = await cloudFetch(`${SUP}/functions/v1/publish-stream-url`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        // Authorization: JWT del usuario logueado (Edge lo valida con
        // auth.getUser para asociar el publish a un user real).
        Authorization: `Bearer ${USER_JWT}`,
        // apikey: el ANON_KEY del proyecto, necesario para que el gateway
        // de Supabase Functions identifique el proyecto antes de rutear
        // a la Edge. Sin esto, el proxy devuelve 401 antes incluso de
        // ejecutar el codigo de la function.
        apikey: ANON,
      },
      body: JSON.stringify({
        ytId,
        url,
        contentType: 'audio/mp4',
        expiresAt,
        source: 'desktop',
      }),
    });
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      throw new Error(`HTTP ${res.status} ${text.slice(0, 120)}`);
    }
    publishStats.successes++;
    publishStats.lastSuccessAt = Date.now();
  } catch (err) {
    publishStats.failures++;
    publishStats.lastError = {
      message: String(err?.message ?? err).slice(0, 200),
      at: Date.now(),
    };
    // Re-throw para que el .catch() del caller registre en consola.
    throw err;
  }
}

/**
 * FASE 2: lee `stream_url_cache` global (vía Edge get-stream-url) para
 * reutilizar una URL de googlevideo que otro servidor/desktop ya resolvió
 * (dura ~5h). Evita invocar yt-dlp (~1-3s) en cache-miss local — útil sobre
 * todo tras reiniciar el contenedor (streamCache de memoria vacío) o para
 * tracks que otro usuario ya reprodujo.
 *
 * Devuelve `{ url, expiresAtMs }` en HIT, o null en MISS/error/desactivado.
 * Nunca lanza: cualquier fallo cae silenciosamente a la resolución yt-dlp.
 *
 * @param {string} ytId
 * @returns {Promise<{ url: string, expiresAtMs: number }|null>}
 */
async function readGlobalCachedUrl(ytId) {
  // Reutiliza el mismo toggle que el publish: si no publicamos al global,
  // tampoco lo consultamos (config coherente).
  if (!publishUrlCacheEnabled()) return null;
  const SUP = process.env.VITE_SUPABASE_URL ?? process.env.SUPABASE_URL ?? '';
  const ANON = process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY ?? '';
  const USER_JWT = supabaseUserJwt;
  if (!SUP || !ANON || !USER_JWT || !ytId) return null;

  try {
    // Timeout defensivo: la lectura del global no debe frenar el play más
    // que resolver con yt-dlp. Si tarda >1.5s, abortamos y seguimos con yt-dlp.
    const ac = new AbortController();
    const timer = setTimeout(() => ac.abort(), 1500);
    let res;
    try {
      res = await cloudFetch(
        `${SUP}/functions/v1/get-stream-url?ytId=${encodeURIComponent(ytId)}`,
        {
          method: 'GET',
          headers: { Authorization: `Bearer ${USER_JWT}`, apikey: ANON },
          signal: ac.signal,
        },
      );
    } finally { clearTimeout(timer); }
    if (!res.ok) return null; // 404 MISS u otro
    const data = await res.json().catch(() => null);
    if (!data?.url) return null;
    const expiresAtMs = data.expiresAt ? Date.parse(data.expiresAt) : 0;
    // Margen de seguridad: descartar si expira en <60s (evita servir una
    // URL que muere a mitad del play).
    if (!Number.isFinite(expiresAtMs) || expiresAtMs < Date.now() + 60_000) return null;
    return { url: data.url, expiresAtMs };
  } catch {
    return null; // red/abort/parse: fallback a yt-dlp
  }
}

/**
 * Orígenes permitidos para CORS. Se refleja el `Origin` del request si
 * coincide; si no, se cae a '*'. Modo permisivo aceptable porque
 * los endpoints sensibles requieren Bearer token.
 */
const ALLOWED_ORIGINS = [
  /^http:\/\/localhost(:\d+)?$/,
  /^http:\/\/127\.0\.0\.1(:\d+)?$/,
  /^http:\/\/192\.168\.\d+\.\d+(:\d+)?$/,
  /^http:\/\/10\.\d+\.\d+\.\d+(:\d+)?$/,
  /^https:\/\/.*\.vercel\.app$/,
  /^https:\/\/.*\.cfargotunnel\.com$/,
  /^https:\/\/.*\.trycloudflare\.com$/,
];

/**
 * @param {Object} opts
 * @param {number} opts.port
 * @param {import('better-sqlite3').Database} opts.db
 * @param {string} [opts.accessToken]  Token Bearer requerido para todas las
 *   rutas excepto /health. Si no se pasa, el server queda abierto.
 * @param {string} [opts.supabaseUrl]  Base URL del proyecto Supabase, para
 *   verificar JWT de usuarios vía JWKS. Default: env VITE_SUPABASE_URL.
 * @param {string} [opts.supabaseJwtSecret] Secreto HS256 legacy (opcional).
 * @param {boolean} [opts.requireAuthForPair] Exigir JWT válido en /pair.
 * @param {boolean} [opts.catalogServer] Procesar correcciones en el servidor 24/7.
 */
export async function startLanServer({
  port,
  db,
  accessToken,
  supabaseUrl,
  supabaseJwtSecret,
  requireAuthForPair,
  catalogServer = false,
}) {
  const ytBinary = getYtDlpPath();
  if(catalogServer && !accessToken) throw new Error('Falta el secreto de administración local');
  if(catalogServer) setPublishUrlCacheEnabled(false);
  const jsRuntime = detectJsRuntime();
  // Secret compartido con la Edge Function `sign-stream`. Sin esto el LAN
  // server no puede validar firmas y rechaza requests `/stream/` salvo
  // que ACCEPT_UNSIGNED esté activo (modo de compatibilidad temporal).
  const STREAM_SIGNING_SECRET = process.env.RITMIQ_STREAM_SIGNING_SECRET ?? null;
  try { ensureAdminSchema(db); } catch (e) { console.warn('[admin] esquema:', e?.message ?? e); }
  // Administradores (reciben el aviso push y salen como "Tú (dueño)").
  const ADMIN_USER_IDS = new Set(String(process.env.RITMIQ_ADMIN_USER_IDS ?? '')
    .split(',').map((x) => x.trim()).filter(Boolean));
  // Portadas oficiales + fotos de artista (art-resolver.js): caché en SQLite
  // e imágenes en <dataDir>/art/, publicadas en Supabase track_art.
  const art = createArtResolver({ db, dir: dataSubdir('art'), publish: publishTrackArt });
  const ACCEPT_UNSIGNED = !catalogServer &&
    String(process.env.RITMIQ_ACCEPT_UNSIGNED_STREAMS ?? '').toLowerCase() === 'true';
  if (!STREAM_SIGNING_SECRET) {
    console.warn('[lan-server] sin RITMIQ_STREAM_SIGNING_SECRET — firmas DESHABILITADAS');
  }
  if (ACCEPT_UNSIGNED) {
    console.warn('[lan-server] ACCEPT_UNSIGNED activo — se aceptan requests sin firma (modo compat)');
  }
  // Allowlist de cuentas Supabase de confianza (Fase 3c). Auto-aprueba el
  // pareo sin PIN. Formato: lista separada por comas de user_id (o email).
  const ALLOWED_USERS = new Set(
    String(process.env.RITMIQ_ALLOWED_USERS ?? '')
      .split(',')
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean)
  );
  if (ALLOWED_USERS.size > 0) {
    console.log(`[lan-server] allowlist activa (${ALLOWED_USERS.size} cuentas auto-aprobadas)`);
  }
  // ── Verificación de identidad Supabase (JWT) ───────────────────────
  // Permite confiar en el supabase_user_id de un cliente (viene del `sub`
  // de un token firmado por Supabase), en vez de aceptarlo autodeclarado.
  // Es la base del modelo de administración por cuenta (sub-admin).
  const supaUrl = supabaseUrl || process.env.VITE_SUPABASE_URL || '';
  const jwtSecret = supabaseJwtSecret || process.env.RITMIQ_SUPABASE_JWT_SECRET || null;
  const jwtVerifier = createJwtVerifier({
    supabaseUrl: supaUrl || undefined,
    hs256Secret: jwtSecret || undefined,
  });
  // Exigir login para parear. Por defecto ON cuando hay verificación
  // configurada; se puede forzar OFF con RITMIQ_REQUIRE_AUTH_FOR_PAIR=false.
  const REQUIRE_AUTH_FOR_PAIR = catalogServer || (requireAuthForPair ??
    (String(process.env.RITMIQ_REQUIRE_AUTH_FOR_PAIR ?? '').toLowerCase() === 'false'
      ? false
      : jwtVerifier.isConfigured()));
  if (jwtVerifier.isConfigured()) {
    console.log(
      `[lan-server] verificación JWT Supabase activa${REQUIRE_AUTH_FOR_PAIR ? ' (login requerido para parear)' : ''}`
    );
  } else {
    console.warn(
      '[lan-server] SIN verificación JWT (configura VITE_SUPABASE_URL) — supabase_user_id NO es confiable'
    );
  }
  // Cache persistente para yt-dlp (player.js, JS solvers, etc.). Sin esto
  // el AppImage monta en /tmp distinto cada arranque → yt-dlp re-descarga
  // 3-5MB de player.js cada vez. Pinneamos en userData.
  const cacheDir = dataSubdir('yt-dlp-cache');
  console.log(
    jsRuntime
      ? `[lan-server] yt-dlp js-runtime: ${jsRuntime} (override RITMIQ_YTDLP_JS_RUNTIME)`
      : '[lan-server] yt-dlp SIN runtime JS — algunos vídeos sólo darán storyboards. ' +
        'Instala Deno (sudo pacman -S deno) o Node (sudo pacman -S nodejs) para reproducción fiable'
  );
  const ytOpts = {
    binary: ytBinary,
    jsRuntime: jsRuntime ?? undefined,
    cacheDir,
    // m4a/AAC obligatorio: el LAN server sirve también al PWA (iOS Safari)
    // que NO decodifica opus/webm. Síntoma característico: la barra avanza
    // pero NO se escucha audio. Selector cae a `bestaudio` puro si m4a no
    // está disponible para ese vídeo concreto. Electron/Chromium reproduce
    // m4a sin problema, así que lo dejamos global.
    preferM4a: true,
  };
  // Letras sincronizadas por vídeo (lyrics-sync.js): subtítulos de YouTube y
  // Whisper. Se crea aquí porque necesita las opciones de yt-dlp del dueño.
  // Whisper (whisper.cpp; RX 570 vía Vulkan en el servidor 24/7): solo si el
  // binario existe (imagen Docker) y no está desactivado (RITMIQ_WHISPER=off).
  let whisper = null;
  const whisperBin = process.env.RITMIQ_WHISPER_BIN || 'whisper-cli';
  if (String(process.env.RITMIQ_WHISPER ?? 'on').toLowerCase() !== 'off') {
    try {
      execFileSync('sh', ['-c', `command -v ${whisperBin}`], { stdio: 'ignore' });
      whisper = createWhisper({
        modelsDir: dataSubdir('models'),
        binary: whisperBin,
        // Audio en disco; si no está, se pide la descarga y se espera (≤ 3 min).
        findAudio: async (ytId) => {
          for (let i = 0; i < 60; i++) {
            const f = findSharedAudio(db, ytId);
            if (f?.filePath) return f.filePath;
            if (i === 0) schedulePrewarmDownload(ytId, null);
            await new Promise((r) => setTimeout(r, 3000));
          }
          return null;
        },
      });
      console.log('[lan-server] Whisper disponible para sincronizar letras');
    } catch { /* sin whisper-cli: solo subtítulos de YouTube */ }
  }
  const lyricsSync = createLyricsSync({ db, ytOpts, publish: publishTrackLyrics, whisper });
  async function catalogRequest(path, body) {
    if (!supabaseUserJwt) throw new Error('sin sesión de servicio');
    const r = await cloudFetch(`${supaUrl}/${path}`, {
      method: body ? 'POST' : 'GET', signal: AbortSignal.timeout(20000),
      headers: { 'Content-Type': 'application/json', apikey: process.env.VITE_SUPABASE_ANON_KEY ?? process.env.SUPABASE_ANON_KEY,
        Authorization: `Bearer ${supabaseUserJwt}` },
      body: body && JSON.stringify(body),
    });
    if (!r.ok) throw new Error(`catálogo HTTP ${r.status}`);
    const text = await r.text();
    return text ? JSON.parse(text) : null;
  }
  const rpc = (name, body) => catalogRequest(`rest/v1/rpc/${name}`, body);
  const songs = catalogue(db);
  const listens = listening(db,songs);
  const syncCatalog = catalogWorker({ rpc, art, lyrics: lyricsSync, correct:songs.correct, lookup: t =>
    catalogRequest(`functions/v1/lyrics?${new URLSearchParams({
      title: t.title, artist: t.artist, duration: String(t.durationSeconds ?? 0),
    })}`) });
  const catalogTimer = catalogServer ? maintenance(
    () => supabaseUserJwt ? syncCatalog() : false,
    { initial:60_000, minimum:60_000, maximum:30*60_000 }
  ) : null;

  /**
   * Verifica si el request está autenticado. Acepta:
   *  - Header `Authorization: Bearer <token>`
   *  - Query string `?token=<token>`
   *  Útil porque <audio> no permite headers custom.
   */
  function isAuthorized(req, url) {
    if (!accessToken) return true; // server abierto si no hay token
    const auth = req.headers['authorization'];
    if (auth && auth.toLowerCase().startsWith('bearer ')) {
      const t = auth.slice(7).trim();
      if (t === accessToken) return true;
    }
    const qsToken = url.searchParams.get('token');
    if (qsToken && qsToken === accessToken) return true;
    return false;
  }

  // ── Modelo Y: device_token auth ────────────────────────────────────
  /** Extrae el Bearer token (o ?token=) del request. */
  function extractBearer(req, url) {
    const auth = req.headers['authorization'];
    if (auth && auth.toLowerCase().startsWith('bearer ')) {
      return auth.slice(7).trim();
    }
    const qsToken = url.searchParams.get('token');
    return qsToken || null;
  }

  /** Owner-only auth. */
  function isOwner(req, url) {
    if (!accessToken) return true;
    return extractBearer(req, url) === accessToken;
  }

  /**
   * Device-or-owner auth. Devuelve sentinel { owner: true } o DeviceRow.
   * @returns {{ owner: true } | import('./devices.js').DeviceRow | null}
   */
  function authorizeDeviceOrOwner(req, url) {
    const token = extractBearer(req, url);
    if (!token) return null;
    if (accessToken && token === accessToken) return { owner: true };
    const dev = findDeviceByToken(db, token);
    return dev ?? null;
  }

  /**
   * Autorización para administración por cuenta. Resuelve la identidad del
   * request en tres niveles y devuelve un principal admin:
   *   - owner (access-token)        → { owner:true }                (gestiona todo)
   *   - device_token válido         → { deviceId, userId }          (gestiona lo suyo)
   *   - JWT Supabase válido         → { userId }                    (gestiona lo suyo)
   * Devuelve null si no autoriza.
   * @returns {Promise<{owner:true}|{userId:string,deviceId?:string}|null>}
   */
  async function authorizeAdmin(req, url) {
    const token = extractBearer(req, url);
    if (!token) return null;
    if (accessToken && token === accessToken) return { owner: true };
    // device_token: identidad del propio dispositivo pareado.
    const dev = findDeviceByToken(db, token);
    if (dev) {
      return { userId: dev.supabase_user_id ?? null, deviceId: dev.device_id };
    }
    // JWT de Supabase: identidad de una cuenta (aún sin device concreto).
    if (jwtVerifier.isConfigured()) {
      const verified = await jwtVerifier.verify(token);
      if (verified) return { userId: verified.userId };
    }
    return null;
  }

  // Shared jobs and caches are never populated from personal sessions.
  function ytOptsFor(principal) {
    return { ...ytOpts, cookiesFile: undefined, cookiesFromBrowser: undefined,
      owner: principal?.supabase_user_id ?? principal?.device_id };
  }

  // ── Rate limit en pareo (5/min/IP) ─────────────────────────────────
  /** @type {Map<string, number[]>} */
  const pairRateMap = new Map();
  const PAIR_RATE_WINDOW_MS = 60 * 1000;
  const PAIR_RATE_MAX = 5;
  function pairRateLimit(ip) {
    if (!ip) return true;
    const now = Date.now();
    const arr = (pairRateMap.get(ip) ?? []).filter((t) => now - t < PAIR_RATE_WINDOW_MS);
    if (arr.length >= PAIR_RATE_MAX) return false;
    arr.push(now);
    pairRateMap.set(ip, arr);
    return true;
  }

  // ── Listeners para que el renderer del desktop reciba pair requests
  /** @type {Set<(req: { deviceId:string, displayName:string, pin:string }) => void>} */
  const pairListeners = new Set();
  function notifyOwnerNewPairRequest(payload) {
    for (const cb of pairListeners) { try { cb(payload); } catch {} }
  }
  function onPairRequest(cb) {
    pairListeners.add(cb);
    return () => pairListeners.delete(cb);
  }

  // Activity log rotation: prune al arrancar + cada 12h.
  try { pruneOldActivity(db, 5); } catch {}
  setInterval(() => {
    try { pruneOldActivity(db, 5); } catch {}
  }, 12 * 3600 * 1000).unref();

  // Cache compartido: directorio donde guardamos los m4a descargados a
  // demanda desde el endpoint /download. Distinto de userData/audio (que
  // es para descargas explícitas del usuario propietario del desktop):
  // estos archivos los puede consumir cualquier cuenta autorizada por
  // Supabase RLS vía firma HMAC. Persisten hasta que el user limpie con
  // el botón "Limpiar caché compartido" en Ajustes.
  const sharedAudioDir = dataSubdir('shared-audio');
  try { mkdirSync(sharedAudioDir, { recursive: true }); } catch {}

  /**
   * Coalescing de descargas: si llegan dos requests al mismo ytId, ambos
   * esperan al mismo yt-dlp. Sin esto descargaríamos N veces el mismo
   * archivo si varios clientes le dan play casi a la vez.
   * @type {Map<string, Promise<string>>}
   */
  const inflightDownloads = new Map();

  /**
   * Descarga el audio (m4a) a `sharedAudioDir`, registra en SQLite, y
   * devuelve la ruta absoluta. Si ya estaba en cache la devuelve directo.
   *
   * @param {string} ytId
   * @param {object} dlOpts  Heredados del ytOpts del LAN (cookies, runtime).
   * @returns {Promise<string>}
   */
  async function downloadSharedAudio(ytId, dlOpts, group = 'download') {
    const existing = findSharedAudio(db, ytId);
    if (existing) return existing.filePath;

    const inflight = inflightDownloads.get(ytId);
    if (inflight) {
      metrics.observe('download.joined',0);
      return inflight;
    }

    // Si ya hay una descarga progresiva de este ytId, esperarla en vez de
    // lanzar yt-dlp en paralelo sobre el mismo destino.
    const promise = workers.run(group,dlOpts?.owner ?? 'background',async () => {
      // A stream may have finished while this job was in the queue.
      const ready = findSharedAudio(db, ytId);
      if (ready) return ready.filePath;
      const prog = progressive.get(ytId);
      if (prog) {
        try { return await prog.finished; } catch { /* cae a yt-dlp */ }
      }
      const outBase = join(sharedAudioDir, ytId);
      const t0 = Date.now();
      console.log(`[lan-server] download ${ytId} START`);
      await downloadAudio(ytId, outBase, {
        ...ytOptsFor(),
        // m4a obligatorio: la PWA en iOS Safari no decodifica opus/webm.
        // El mismo archivo se sirve después al elemento <audio> sin
        // conversión, así que tiene que ser un contenedor compatible.
        format: 'm4a',
      });
      const finalPath = `${outBase}.m4a`;
      await normalizeDashFile(finalPath);
      let size = 0;
      try { size = statSync(finalPath).size; } catch {}
      registerSharedAudio(db, {
        ytId, filePath: finalPath, mime: 'audio/mp4', size,
      });
      console.log(`[lan-server] download ${ytId} OK en ${Date.now() - t0}ms (${size} bytes)`);
      return finalPath;
    }).finally(() => {
      inflightDownloads.delete(ytId);
    });

    inflightDownloads.set(ytId, promise);
    return promise;
  }

  // ── Servido PROGRESIVO compartido (2026-10) ─────────────────────────
  // En cache-miss se lanza UNA descarga por ytId (bloques de 10MB contra
  // googlevideo) a un `.part` propio, y todos los Range del cliente se
  // sirven desde ese archivo mientras crece. Reemplaza al proxy+tee anterior,
  // que abría una conexión nueva a googlevideo por cada Range de Safari y
  // cuyo `.part` chocaba con el de yt-dlp (la canción no quedaba en disco).
  // Ver progressive-audio.js.
  const FIRST_BYTE_TIMEOUT_MS = (() => {
    const v = Number(process.env.RITMIQ_PROXY_FIRST_BYTE_TIMEOUT_MS);
    return Number.isFinite(v) && v > 0 ? v : 4000;
  })();
  // Restos de descargas progresivas de un proceso anterior (reinicio a mitad).
  try {
    for (const f of readdirSync(sharedAudioDir)) {
      if (/\.prog-\d+-\d+\.part$/.test(f)) unlink(join(sharedAudioDir, f), () => {});
    }
  } catch { /* carpeta ilegible: no fatal */ }
  const progressive = createProgressiveAudio({
    dir: sharedAudioDir,
    firstByteTimeoutMs: FIRST_BYTE_TIMEOUT_MS,
    onComplete: (e) => {
      registerSharedAudio(db, { ytId: e.ytId, filePath: e.finalPath, mime: 'audio/mp4', size: e.total ?? 0 });
      console.log(`[lan-server] progressive ${e.ytId} guardado en disco (${e.total} bytes)`);
    },
  });

  /**
   * Arranca (o reutiliza) la descarga progresiva de una URL m4a nativa.
   * @param {string} ytId
   * @param {string} streamUrl
   * @param {object|null} dlOpts
   */
  function startProgressive(ytId, streamUrl, dlOpts) {
    return progressive.get(ytId) ?? progressive.start(ytId, streamUrl, {
      onUpstreamDead: async () => {
        streamCache.delete(ytId);
        return resolveCached(ytId, 10, dlOpts);
      },
    });
  }

  /**
   * Sirve un ytId: disco si existe; si no, descarga progresiva (m4a nativo)
   * con fallback a descarga+remux y, en último caso, proxy en vivo.
   *
   * @param {http.IncomingMessage} req
   * @param {http.ServerResponse} res
   * @param {string} ytId
   * @param {object|null} dlOpts  Opciones yt-dlp del solicitante (cookies).
   * @param {string} label        Prefijo de log (p. ej. `yt:<id>`).
   */
  async function serveYouTube(req, res, ytId, dlOpts, label) {
    const tStart = Date.now();
    try {
      const shared = findSharedAudio(db, ytId);
      if (shared?.filePath) {
        console.log(`[lan-server] stream ${label} SHARED HIT ${Date.now() - tStart}ms`);
        return serveLocalFile(req, res, shared.filePath);
      }
    } catch (err) {
      console.warn(`[lan-server] findSharedAudio fallo (no fatal): ${err?.message ?? err}`);
    }

    try {
      const inflightProg = progressive.get(ytId);
      const streamUrl = inflightProg ? inflightProg.url : await resolveCached(ytId, 10, dlOpts);
      if (isNativeM4aUrl(streamUrl)) {
        const entry = startProgressive(ytId, streamUrl, dlOpts);
        const r = await progressive.serve(req, res, entry);
        if (r === 'served') {
          console.log(`[lan-server] stream ${label} PROGRESSIVE ${Date.now() - tStart}ms range=${req.headers.range ?? '-'}`);
          return;
        }
        if (r === 'far') {
          console.log(`[lan-server] stream ${label} PROXY-SEEK range=${req.headers.range ?? '-'}`);
          return proxyAudio(req, res, entry.url, async () => {
            streamCache.delete(ytId);
            return resolveCached(ytId, 10, dlOpts);
          });
        }
        console.warn(`[lan-server] stream ${label} progresivo no listo (${entry.error?.message ?? 'timeout'}) → fallback`);
      } else {
        console.log(`[lan-server] stream ${label} no-m4a nativo → descarga+remux`);
      }
    } catch (err) {
      // Video permanentemente no disponible (borrado/privado/geo/etc):
      // NO reintentar con descarga. 404 claro; el cliente salta.
      if (err?.permanent || /video_unavailable/i.test(String(err?.message ?? err))) {
        console.log(`[lan-server] stream ${label} NO DISPONIBLE (fast-fail) ${Date.now() - tStart}ms`);
        res.writeHead(404, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ error: 'video_unavailable' }));
        return;
      }
      console.warn(`[lan-server] stream ${label} resolveCached falló (${err?.message ?? err}) → fallback a descarga`);
    }

    // Fallback bloqueante: descargar (+remux si hace falta) y servir.
    try {
      const filePath = await downloadSharedAudio(ytId, dlOpts, 'playback');
      console.log(`[lan-server] stream ${label} DOWNLOADED+SERVE ${Date.now() - tStart}ms`);
      return serveLocalFile(req, res, filePath);
    } catch (err) {
      console.warn(`[lan-server] stream ${label} download falló, fallback a proxy: ${err?.message ?? err}`);
      const streamUrl = await resolveCached(ytId, 10, dlOpts);
      return proxyAudio(req, res, streamUrl, async () => {
        streamCache.delete(ytId);
        return resolveCached(ytId, 10, dlOpts);
      });
    }
  }

  // ── Cola de descarga anticipada (prewarm con download=1, Fase D1) ───
  // Descargar el m4a completo es más pesado que resolver una URL, así que
  // usamos una cola dedicada de baja concurrencia. Convierte plays futuros en
  // instantáneos y permanentes (el archivo no expira como la URL de 30min).
  const PREWARM_DL_CONCURRENCY = (() => {
    let cores = 4;
    try { cores = cpus().length || 4; } catch {}
    return Math.max(1, Math.min(3, Math.floor(cores / 6)));
  })();
  // Límite de duración para la descarga ANTICIPADA (prewarm). No pre-descargar
  // mixes/álbumes/podcasts largos (que pesan 50-160MB y llenan disco) solos;
  // el usuario todavía puede descargarlos manualmente (play → download real).
  // Configurable con RITMIQ_PREWARM_MAX_DURATION_S (default 1800 = 30 min).
  const PREWARM_DL_MAX_DURATION_S = (() => {
    const v = Number(process.env.RITMIQ_PREWARM_MAX_DURATION_S);
    return Number.isFinite(v) && v > 0 ? v : 30 * 60;
  })();
  let prewarmDlRunning = 0;
  const prewarmDlQueue = [];
  const prewarmDlSeen = new Set(); // dedupe: no encolar el mismo ytId dos veces
  // Prefetch de bibliotecas (Fase 2): ids omitidos (largos) o fallidos no se
  // reintentan durante 24h para no gastar yt-dlp en cada ciclo.
  const PREFETCH_RETRY_MS = 24 * 60 * 60 * 1000;
  /** @type {Map<string, number>} */
  const prefetchSkipUntil = new Map();
  function pumpPrewarmDl() {
    while (prewarmDlRunning < PREWARM_DL_CONCURRENCY && prewarmDlQueue.length > 0) {
      const { ytId, dlOpts } = prewarmDlQueue.shift();
      prewarmDlRunning++;
      (async () => {
        if (findSharedAudio(db, ytId)) return;
        // Resolver la URL (p=1: un click real la desaloja) y usar su `dur=`
        // como guard de duración, sin una llamada extra a yt-dlp. Si es m4a
        // nativo, descarga progresiva directa desde googlevideo (más rápida
        // que yt-dlp, que re-resuelve); si no, yt-dlp con remux.
        const url = await resolveCached(ytId, 1, dlOpts);
        const dur = durationFromUrl(url);
        if (dur && dur > PREWARM_DL_MAX_DURATION_S) {
          console.log(`[lan-server] prewarm-download ${ytId} OMITIDO (${Math.round(dur / 60)}min > límite)`);
          prefetchSkipUntil.set(ytId, Date.now() + PREFETCH_RETRY_MS);
          return;
        }
        if (isNativeM4aUrl(url)) {
          await startProgressive(ytId, url, dlOpts).finished;
          return;
        }
        await downloadSharedAudio(ytId, dlOpts);
      })()
        .catch((e) => {
          const msg = String(e?.message ?? e);
          console.warn(`[lan-server] prewarm-download ${ytId} falló: ${msg}`);
          // Desalojado por un click real: no es un fallo del video.
          if (!/cancelled/i.test(msg)) prefetchSkipUntil.set(ytId, Date.now() + PREFETCH_RETRY_MS);
        })
        .finally(() => { prewarmDlRunning--; prewarmDlSeen.delete(ytId); pumpPrewarmDl(); });
    }
  }
  /**
   * @param {string} ytId
   * @param {object|null} dlOpts
   * @param {{ background?: boolean }} [opts]  background=true (prefetch de
   *   bibliotecas) va al final de la cola; lo pedido por un usuario (prewarm
   *   de búsqueda) se adelanta.
   */
  function schedulePrewarmDownload(ytId, dlOpts, { background = false } = {}) {
    if (!ytId) return false;
    // Ya cacheado en disco → nada que hacer.
    if (findSharedAudio(db, ytId)) return false;
    if (prewarmDlSeen.has(ytId)) return false;
    prewarmDlSeen.add(ytId);
    if (background) prewarmDlQueue.push({ ytId, dlOpts });
    else prewarmDlQueue.unshift({ ytId, dlOpts });
    pumpPrewarmDl();
    return true;
  }

  /**
   * Prefetch de bibliotecas (Fase 2): encola en segundo plano los ytIds que
   * aún no están en disco, en el orden recibido (prioridad del caller), con
   * un máximo por llamada para no disparar ráfagas de yt-dlp contra YouTube.
   *
   * @param {string[]} ytIds
   * @param {{ limit?: number }} [opts]
   * @returns {{ queued: number, missing: number, pending: number }}
   */
  function prefetch(ytIds, { limit = 60 } = {}) {
    const now = Date.now();
    let queued = 0;
    let missing = 0;
    for (const id of ytIds) {
      if (!/^[A-Za-z0-9_-]{11}$/.test(id)) continue;
      if (findSharedAudio(db, id)) continue;
      if ((prefetchSkipUntil.get(id) ?? 0) > now) continue;
      missing++;
      if (queued < limit && schedulePrewarmDownload(id, null, { background: true })) queued++;
    }
    return { queued, missing, pending: prewarmDlQueue.length + prewarmDlRunning };
  }

  // Cache en memoria de URLs de stream resueltas por yt-dlp.
  // Las URLs de googlevideo expiran a las ~6h; cacheamos 30 minutos para
  // estar muy holgados. Resolver yt-dlp tarda 1-3s (con ios player_client),
  // esto evita la espera en reproducciones repetidas / pre-resolves.
  /** @type {Map<string, { url: string, expiresAt: number, inflight?: Promise<string> }>} */
  const streamCache = new Map();
  // Expone el cache al module-level para que getPublishStats reporte
  // tamano y clearStreamCache pueda invalidarlo via IPC desde Settings.
  streamCacheRef = streamCache;
  const TTL_MS = 30 * 60 * 1000;

  // ── Cache de resultados de BÚSQUEDA por query (Fase A2) ─────────────
  // /yt/search lanza un yt-dlp completo (~2s). Cachear la lista de items por
  // query normalizada elimina ese coste en búsquedas repetidas (tabs, volver
  // atrás, misma búsqueda desde varios dispositivos). TTL corto: los
  // resultados de YouTube son bastante estables a corto plazo.
  /** @type {Map<string, { items: any[], expiresAt: number, inflight?: Promise<any[]> }>} */
  const searchCache = new Map();
  const SEARCH_TTL_MS = 10 * 60 * 1000;
  const SEARCH_CACHE_MAX = 200;
  const normalizeQuery = (q) => String(q).trim().toLowerCase().replace(/\s+/g, ' ');
  function pruneSearchCache() {
    if (searchCache.size <= SEARCH_CACHE_MAX) return;
    // Elimina las entradas más antiguas por expiresAt.
    const entries = [...searchCache.entries()].sort((a, b) => a[1].expiresAt - b[1].expiresAt);
    for (let i = 0; i < entries.length - SEARCH_CACHE_MAX; i++) {
      searchCache.delete(entries[i][0]);
    }
  }

  /**
   * Cola con concurrencia limitada para yt-dlp. En hardware con pocos cores,
   * demasiados procesos simultáneos hacen que un único yt-dlp pase de 2.8s a
   * 7+s por contención de CPU. Configurable vía RITMIQ_YTDLP_CONCURRENCY;
   * default escala con los cores disponibles (mitad de cores, acotado 3-8).
   * El servidor casero (16 cores) usa 8 → prewarms en paralelo sin penalizar
   * el click real, que además tiene prioridad y salta la cola.
   */
  const MAX_CONCURRENT = (() => {
    const env = Number(process.env.RITMIQ_YTDLP_CONCURRENCY);
    if (Number.isFinite(env) && env >= 1) return Math.min(env, 16);
    let cores = 4;
    try { cores = cpus().length || 4; } catch {}
    return Math.max(3, Math.min(8, Math.floor(cores / 2)));
  })();
  console.log(`[lan-server] yt-dlp concurrencia máxima: ${MAX_CONCURRENT}`);
  let running = 0;
  /** @type {Array<any>} jobs en cola esperando slot. */
  const waitQueue = [];
  /** @type {Set<any>} jobs actualmente corriendo (con yt-dlp activo). */
  const runningJobs = new Set();

  function scheduleNext() {
    if (running >= MAX_CONCURRENT) return;
    if (waitQueue.length === 0) return;
    const job = nextJob(waitQueue,runningJobs,MAX_CONCURRENT);
    if(!job)return;
    metrics.observe('audio.queue',performance.now()-job.enqueued);
    running++;
    runningJobs.add(job);
    job.run();
  }

  /**
   * Mata yt-dlp procesos corriendo con prioridad < umbral. El cache se
   * limpia para que un futuro request los vuelva a resolver. Solo se usa
   * cuando llega un click p=10 y aún hay prewarms ocupando los 2 slots.
   */
  function killLowPriorityRunning(threshold) {
    let killed = 0;
    for (const job of runningJobs) {
      if (job.priority < threshold) {
        try { job.childPromise?.kill?.(); } catch {}
        streamCache.delete(job.ytId);
        killed++;
      }
    }
    if (killed > 0) {
      console.log(`[lan-server] killed ${killed} low-prio running (umbral=${threshold})`);
    }
  }

  /**
   * Cuando llega un job de alta prioridad (stream real del usuario),
   * descartamos de la cola los de baja prioridad (auto-prewarm de search)
   * que aún no han empezado. El click es lo único que importa ahora; los
   * prewarms eran apuestas y ya perdieron.
   */
  function evictLowPriorityQueued(threshold) {
    const before = waitQueue.length;
    for (let i = waitQueue.length - 1; i >= 0; i--) {
      const j = waitQueue[i];
      if (j.priority < threshold) {
        waitQueue.splice(i, 1);
        // Marcar el inflight como cancelado limpiando el cache para que un
        // futuro request lo vuelva a intentar.
        streamCache.delete(j.ytId);
        // Resolver el promise con error para que cualquier await termine.
        j.cancel?.();
      }
    }
    const evicted = before - waitQueue.length;
    if (evicted > 0) {
      console.log(`[lan-server] evicted ${evicted} low-prio jobs (umbral=${threshold})`);
    }
  }

  /**
   * @param {string} ytId
   * @param {number} priority  10 = stream del usuario, 1 = prewarm background
   */
  function resolveCached(ytId, priority = 1, dlOpts = null) {
    const now = Date.now();
    const hit = streamCache.get(ytId);
    if (hit) {
      if (hit.url && hit.expiresAt > now) {
        console.log(`[lan-server] resolve ${ytId} CACHE HIT`);
        return Promise.resolve(hit.url);
      }
      if (hit.inflight) {
        console.log(`[lan-server] resolve ${ytId} INFLIGHT (esperando, p=${priority})`);
        // Si la prioridad subió (de prewarm a stream real), promover en cola
        // si aún no empezó.
        const queued = waitQueue.find((j) => j.ytId === ytId);
        if (queued && priority > queued.priority) queued.priority = priority;
        // FIX BUG 1: también promover prioridad en runningJobs. Sin esto,
        // killLowPriorityRunning(7) mataba el job del CLICK porque seguia
        // con p=5 (prewarm) en runningJobs, mientras waitQueue tenia p=10.
        // Resultado: HTTP 500 "cancelled" y reintento desde cero.
        for (const job of runningJobs) {
          if (job.ytId === ytId && priority > job.priority) {
            job.priority = priority;
          }
        }
        // CRÍTICO: si la promoción es a alta prioridad, también purgar la
        // cola y matar yt-dlp running de baja prio. Antes faltaba esto y el
        // click esperaba a que terminaran los prewarms corriendo.
        if (priority >= 7) {
          evictLowPriorityQueued(7);
          killLowPriorityRunning(7);
          // Si el job promovido estaba queued (no corriendo), darle slot ya.
          scheduleNext();
        }
        return hit.inflight;
      }
    }
    // Si entra un job de alta prioridad (click real del usuario),
    // limpiar la cola Y matar yt-dlp en ejecución de baja prio. Los
    // prewarms ya no importan; el click es lo único que importa.
    if (priority >= 7) {
      evictLowPriorityQueued(7);
      killLowPriorityRunning(7);
    }

    // Crear promise pendiente — encolar el yt-dlp respetando concurrencia.
    let resolveFn, rejectFn;
    const p = new Promise((res, rej) => { resolveFn = res; rejectFn = rej; });
    streamCache.set(ytId, { url: '', expiresAt: 0, inflight: p });

    const job = {
      ytId,
      owner:dlOpts?.owner ?? 'background',
      enqueued:performance.now(),
      priority,
      childPromise: null,   // promise de getStreamUrl (con .kill())
      cancel: () => rejectFn(new Error('cancelled (low priority evicted)')),
      run: async () => {
        const t0 = Date.now();
        console.log(`[lan-server] resolve ${ytId} START (p=${job.priority})`);
        try {
          // FASE 2: antes de invocar yt-dlp, ver si otro servidor/desktop ya
          // resolvió esta URL (stream_url_cache global, ~5h). HIT = ahorra
          // 1-3s de yt-dlp. Solo para prioridad de click real (>=7); en
          // prewarm de baja prioridad no vale la pena el round-trip. La
          // lectura tiene timeout de 1.5s y cae a yt-dlp si MISS/lento.
          if (job.priority >= 7) {
            const globalHit = await readGlobalCachedUrl(ytId);
            if (globalHit) {
              const dt = Date.now() - t0;
              console.log(`[lan-server] resolve ${ytId} GLOBAL-CACHE HIT en ${dt}ms`);
              // Cachear en memoria respetando el TTL real del global (acotado
              // a TTL_MS local para no exceder nuestra política de 30min).
              const expiresAt = Math.min(globalHit.expiresAtMs, Date.now() + TTL_MS);
              streamCache.set(ytId, { url: globalHit.url, expiresAt });
              resolveFn(globalHit.url);
              return; // no invocamos yt-dlp
            }
          }

          // FASE 4: acelerador InnerTube (estilo Demus). Antes de yt-dlp,
          // intentar resolver la URL m4a nativa vía la API InnerTube móvil
          // (~200-600ms vs 1-3s de yt-dlp). Frágil pero oportunista: si
          // funciona ahorramos segundos; si falla (null), caemos a yt-dlp
          // (robusto). Solo en clicks reales (p>=7). Toggle:
          // RITMIQ_INNERTUBE_ACCEL=false para desactivar.
          if (job.priority >= 7 && innertubeAccelEnabled()) {
            try {
              const itUrl = await resolveStreamUrlInnertube(ytId, { timeoutMs: 2500 });
              if (itUrl && isNativeM4aUrl(itUrl)) {
                const dt = Date.now() - t0;
                console.log(`[lan-server] resolve ${ytId} INNERTUBE HIT en ${dt}ms`);
                const expiresAt = Date.now() + TTL_MS;
                streamCache.set(ytId, { url: itUrl, expiresAt });
                resolveFn(itUrl);
                // Sembrar el global igual que el path yt-dlp.
                if (publishUrlCacheEnabled()) {
                  publishToGlobalCache(ytId, itUrl, expiresAt).catch(() => {});
                }
                return; // no invocamos yt-dlp
              }
            } catch { /* InnerTube falló → yt-dlp */ }
          }

          const cp = getStreamUrl(ytId, ytOptsFor());
          job.childPromise = cp;
          const url = await cp;
          const dt = Date.now() - t0;
          console.log(`[lan-server] resolve ${ytId} OK en ${dt}ms`);
          const expiresAt = Date.now() + TTL_MS;
          streamCache.set(ytId, { url, expiresAt });
          resolveFn(url);
          // FASE 1 CACHE GLOBAL: publicar al cache de Supabase para que
          // otros users sin LAN propio puedan reutilizar esta URL.
          // Fire-and-forget — si falla por red o auth, NO bloquea el
          // flujo local. Toggle via RITMIQ_PUBLISH_URL_CACHE env var.
          if (publishUrlCacheEnabled()) {
            publishToGlobalCache(ytId, url, expiresAt).catch((err) => {
              console.warn(`[lan-server] publish stream-url fallo (no fatal): ${err?.message ?? err}`);
            });
          } else {
            // Solo registrar el motivo si NO hay otro motivo de skip ya
            // anotado (no_token / no_url ganan en prioridad informativa).
            if (!publishStats.skippedReason) publishStats.skippedReason = 'toggle_off';
          }
        } catch (err) {
          console.warn(`[lan-server] resolve ${ytId} FAIL`, err.message);
          streamCache.delete(ytId);
          rejectFn(err);
        } finally {
          running--;
          runningJobs.delete(job);
          scheduleNext();
        }
      },
    };
    waitQueue.push(job);
    if (waitQueue.length > 1 || running >= MAX_CONCURRENT) {
      console.log(`[lan-server] resolve ${ytId} QUEUED (cola=${waitQueue.length}, running=${running})`);
    }
    scheduleNext();
    return p;
  }

  /**
   * Valida una firma HMAC emitida por la Edge Function `sign-stream`.
   * Centraliza autorización en Supabase: si Supabase aceptó al usuario
   * para este trackId (vía RLS), nos firmó la URL → reproducimos.
   *
   * Payload firmado: `${trackId}|${ytId}|${exp}`
   * Validez: 5 min (TTL en la Edge), permite Range requests largos sin
   *   re-firmar. Si caduca mid-stream, el siguiente Range falla y la PWA
   *   pedirá nueva firma.
   *
   * @param {string} trackId
   * @param {URLSearchParams} qs
   * @returns {{ ok: true, ytId: string|null } | { ok: false, reason: string }}
   */
  function validateStreamSignature(trackId, qs) {
    const sig = qs.get('sig');
    const exp = qs.get('exp');
    const yt  = qs.get('yt') ?? '';
    if (!sig || !exp) return { ok: false, reason: 'missing sig/exp' };

    const expN = parseInt(exp, 10);
    if (!Number.isFinite(expN)) return { ok: false, reason: 'bad exp' };
    if (Date.now() / 1000 > expN) return { ok: false, reason: 'expired' };

    if (!STREAM_SIGNING_SECRET) {
      return { ok: false, reason: 'server not configured' };
    }
    const payload = `${trackId}|${yt}|${expN}`;
    const expected = createHmac('sha256', STREAM_SIGNING_SECRET)
      .update(payload).digest('base64')
      .replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

    // Comparación constant-time.
    const a = Buffer.from(sig);
    const b = Buffer.from(expected);
    if (a.length !== b.length) return { ok: false, reason: 'bad signature' };
    if (!timingSafeEqual(a, b)) return { ok: false, reason: 'bad signature' };

    return { ok: true, ytId: yt || null };
  }

  const metrics = createMetrics();
  const usage=cloudMeter(db);
  if(catalogServer)cloudFetch=usage.measured;
  const bandwidth=traffic();
  const workers = workload({report:metrics.observe});
  const grantOwners=new Map();
  const replayTypes=new Map();
  const cached = metadataCache(db,{report:name=>metrics.observe(`metadata.${name}`,0)});
  const searchMusic = musicSearch({cached,songs,report:metrics.observe,workers});
  async function issueTicket(body,owner) {
    if(body.track===`yt:${body.video}` && !findSharedAudio(db,body.video)) return null;
    const out=ticket(body, STREAM_SIGNING_SECRET);
    if(out){
      if(grantOwners.size>=4096)grantOwners.delete(grantOwners.keys().next().value);
      grantOwners.set(out.sig, owner);
      const file=findSharedAudio(db,body.video);
      if(!body.track.startsWith('yt:') && file?.size>0 && file.size<=32*1024*1024 && file.filePath.endsWith('.m4a')){
        const key=body.video+':'+file.size;
        if(!replayTypes.has(key)){
          let handle;
          try{
            handle=await open(file.filePath,'r');
            const header=Buffer.alloc(16384);
            const {bytesRead}=await handle.read(header,0,header.length,0);
            const bytes=header.subarray(0,bytesRead);
            if(replayTypes.size>=1024)replayTypes.clear();
            replayTypes.set(key,bytes.toString('ascii',4,8)==='ftyp' && bytes.includes('mvex') && bytes.includes('mp4a'));
          }catch{ /* playback still works without local capture */ }
          finally{await handle?.close().catch(()=>{});}
        }
        if(replayTypes.get(key))out.replay='aac';
      }
    }
    return out;
  }
  const account=musicAccount(db,(id,cookiesFile)=>getMetadata(id,{...ytOptsFor(),cookiesFile}));
  const v2 = cortexApi({
    touch:metrics.touch,
    verify: async token => {
      const user = await jwtVerifier.verify(token);
      if (!user || !Number.isFinite(user.payload.exp) || user.payload.role !== 'authenticated') return null;
      return user;
    },
    allowed: ({userId, email}) => serviceUserIds.has(userId) || ADMIN_USER_IDS.has(userId)
      || ALLOWED_USERS.has(userId) || (email && ALLOWED_USERS.has(email.toLowerCase()))
      || isAccountAllowed(db, userId)
      || listDevicesForUser(db, userId).some(d => d.status === 'approved'),
    operations: {
      '/v2/plays': listens.record,
      '/v2/history': listens.history,
      '/v2/stats': listens.stats,
      '/v2/recommendations': listens.recommend,
      '/v2/account': (body,owner) => body.action==='metadata'
        ? workers.run('registration',owner,()=>account(body,owner)):account(body,owner),
      '/v2/ticket': issueTicket,
      '/v2/cache': ({ids}) => Array.isArray(ids) && ids.length > 0 && ids.length <= 100 && ids.every(videoId)
        ? {cached: [...findSharedAudioBulk(db,ids)]} : null,
      '/v2/tickets': async ({items},owner) => {
        if(!Array.isArray(items) || items.length<1 || items.length>5 ||
            items.some(item=>!item || typeof item.track!=='string' || !videoId(item.video)))return null;
        const grants=new Map();
        const tickets=await Promise.all(items.map(item=>{
          const key=item.track+':'+item.video;
          if(!grants.has(key))grants.set(key,issueTicket(item,owner));
          return grants.get(key);
        }));
        return {tickets};
      },
      '/v2/spotify': ({id}) => typeof id==='string' && /^[a-zA-Z0-9]{10,40}$/.test(id)
        ? fetchSpotifyPlaylist(`https://open.spotify.com/playlist/${id}`) : null,
      '/v2/art': ({ids}) => Array.isArray(ids) && ids.length<=100 && ids.every(videoId)
        ? [...new Set(ids)].map(id=>art.get(id)).filter(Boolean) : null,
      '/v2/metadata': async ({video},owner) => {
        if(!videoId(video)) return null;
        const known=songs.get(video);
        if(known) return known;
        const result=await cached('public-metadata',video,()=>workers.run('registration',owner,
          async()=>({items:[await getMetadata(video,ytOptsFor())]})),30*86400_000);
        return result.items[0];
      },
      '/v2/music': searchMusic,
    },
  });
  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url ?? '/', `http://localhost:${port}`);
      const category = /^\/v2\/(music|ticket|tickets|cache|metadata|plays|history|stats|recommendations|account|art|spotify)$/.exec(url.pathname)?.[1]
        ?? /^\/(stream|download|art|yt|v2|lyrics)\//.exec(url.pathname)?.[1];
      if (category && req.method !== 'OPTIONS') metrics.attach(res, category);
      if(catalogServer)bandwidth.attach(req,res,category);
      if (category === 'download') {
        const route = res.pace ? 'tunnel' : 'lan';
        const started = performance.now();
        res.once('close', () => {
          const failed = res.statusCode >= 400 || !res.writableFinished;
          metrics.observe(`download.${route}.${res.statusCode}`, performance.now()-started, 0, failed);
        });
      }

      // CORS — restringido a orígenes esperados (PWA Vercel + dev local).
      // Reflejamos el origin si pertenece a una lista blanca; si no, '*'
      // (modo permisivo para tooling/curl). Audio Range solicitudes desde
      // <audio> no envían Origin, así que '*' es necesario por defecto.
      const origin = req.headers.origin ?? '';
      const allowedOrigin = ALLOWED_ORIGINS.some((re) => re.test(origin)) ? origin : '*';
      res.setHeader('Access-Control-Allow-Origin', allowedOrigin);
      res.setHeader('Vary', 'Origin');
      res.setHeader('Access-Control-Allow-Headers', 'Range, Content-Type, Authorization');
      res.setHeader('Access-Control-Allow-Methods', 'GET, POST, OPTIONS');
      res.setHeader('Access-Control-Expose-Headers', 'Content-Range, Accept-Ranges, Content-Length, X-Ritmiq-Delivery');

      if (req.method === 'OPTIONS') {
        res.writeHead(204).end();
        return;
      }

      // Imágenes de portada/artista: públicas (un <img> no manda cabeceras) y
      // solo sirven lo ya cacheado. Sin archivo pero con resultado → CDN.
      const artMatch = url.pathname.match(/^\/art\/(track|artist)\/([A-Za-z0-9_-]{6,20})$/);
      if (artMatch && req.method === 'GET') {
        const [, kind, ytId] = artMatch;
        const size = url.searchParams.get('s') === '300' ? 300 : 1000;
        const fileKind = kind === 'artist' ? 'artist' : size === 300 ? 'cover300' : 'cover1000';
        const file = art.file(ytId, fileKind);
        if (file) {
          const st = statSync(file);
          res.writeHead(200, {
            'Content-Type': 'image/jpeg',
            'Content-Length': st.size,
            'Cache-Control': 'public, max-age=2592000, immutable',
          });
          createReadStream(file).pipe(res);
          return;
        }
        const row = art.get(ytId);
        const cdn = kind === 'artist' ? row?.artist_image_url
          : size === 300 ? (row?.cover_small_url ?? row?.cover_url) : row?.cover_url;
        if (cdn) { res.writeHead(302, { Location: cdn, 'Cache-Control': 'public, max-age=86400' }).end(); return; }
        res.writeHead(404, { 'Cache-Control': 'public, max-age=300' }).end();
        return;
      }

      if (catalogServer && url.pathname.startsWith('/v2/')) return await v2(req,res,url.pathname);
      if (url.pathname === '/health') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ok: true, service: 'ritmiq', version: '0.1.0', api:catalogServer ? 2 : 1,
          release:catalogServer?'beta39':'desktop', features:catalogServer?['music-index','batch','gzip','download-queue']:[] }));
        return;
      }

      // ── Panel de administración (owner-auth) ─────────────────────────
      // Página web para gestionar dispositivos desde el móvil sin SSH.
      // Autenticación por access-token del dueño (Bearer o ?token=).
      if (url.pathname === '/admin' || url.pathname === '/admin/') {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(ADMIN_PAGE_HTML);
        return;
      }
      if (url.pathname.startsWith('/admin/api/')) {
        if (!isOwner(req, url)) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: 'unauthorized' }));
          return;
        }
        if (url.pathname === '/admin/api/metrics' && req.method === 'GET') {
          res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
          return res.end(JSON.stringify({...metrics.snapshot(),cloud:usage.snapshot(),current:{...metrics.current(),workers:workers.snapshot(),traffic:bandwidth.snapshot(),
            resolutions:running,waiting:waitQueue.length,downloads:inflightDownloads.size,
            prewarm:prewarmDlQueue.length+prewarmDlRunning}}));
        }
        // GET /admin/api/state → dispositivos + solicitudes pendientes.
        if (url.pathname === '/admin/api/state' && req.method === 'GET') {
          const devices = listDevices(db).map((d) => ({
            device_id: d.device_id,
            display_name: d.display_name,
            supabase_user_id: d.supabase_user_id,
            status: d.status,
            has_cookies: !!(d.cookies_updated_at),
            last_seen_at: d.last_seen_at,
            approved_at: d.approved_at,
          }));
          const pending = listPairRequests(db).map((p) => ({
            device_id: p.device_id,
            display_name: p.display_name,
            supabase_user_id: p.supabase_user_id,
            pin: p.pin,
            requested_at: p.requested_at,
          }));
          // Cuentas: aprobadas (allowlist) + solicitudes de acceso pendientes.
          let accounts = [];
          let accessRequests = [];
          try { accounts = listAllowedAccounts(db); } catch {}
          try { accessRequests = listAccessRequests(db); } catch {}
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ devices, pending, accounts, accessRequests }));
          return;
        }
        // GET /admin/api/overview → estado agrupado por persona (panel nuevo).
        if (url.pathname === '/admin/api/overview' && req.method === 'GET') {
          // La cuenta de servicio, si tenía solicitud, queda aprobada.
          for (const uid of serviceUserIds) { try { if (!isAccountAllowed(db, uid)) addAllowedAccount(db, { supabaseUserId: uid, note: 'servicio' }); } catch {} }
          const st = buildAdminState(db, { ownerIds: ADMIN_USER_IDS, serviceIds: serviceUserIds, pairRequests: listPairRequests(db) });
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(st));
          return;
        }
        // POST /admin/api/{approve,reject,revoke,accounts/allow,accounts/revoke}
        if (req.method === 'POST') {
          const chunks = [];
          req.on('data', (c) => chunks.push(c));
          req.on('end', () => {
            try {
              const body = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
              // ── Gestión de cuentas (allowlist en caliente) ──────────────
              if (url.pathname === '/admin/api/accounts/allow') {
                const uid = String(body.supabase_user_id || '').trim();
                if (!uid) { res.writeHead(400).end('supabase_user_id required'); return; }
                addAllowedAccount(db, { supabaseUserId: uid, email: body.email ?? null, note: body.note ?? null });
                // Auto-aprobar cualquier pair_request pendiente de esa cuenta.
                try {
                  for (const pr of listPairRequests(db)) {
                    if (pr.supabase_user_id === uid) {
                      approveDevice(db, { deviceId: pr.device_id, displayName: pr.display_name, supabaseUserId: uid });
                    }
                  }
                } catch {}
                res.writeHead(200).end(JSON.stringify({ ok: true }));
                return;
              }
              if (url.pathname === '/admin/api/accounts/revoke') {
                const uid = String(body.supabase_user_id || '').trim();
                if (!uid) { res.writeHead(400).end('supabase_user_id required'); return; }
                if (ADMIN_USER_IDS.has(uid)) { res.writeHead(400).end('no se puede quitar al dueño'); return; }
                removeAllowedAccount(db, uid);
                // Quitar acceso = también sus dispositivos (antes seguían funcionando).
                try { for (const d of listDevices(db)) if (d.supabase_user_id === uid && d.status === 'approved') revokeDevice(db, d.device_id); } catch {}
                res.writeHead(200).end(JSON.stringify({ ok: true }));
                return;
              }
              if (url.pathname === '/admin/api/accounts/dismiss') {
                const uid = String(body.supabase_user_id || '').trim();
                if (!uid) { res.writeHead(400).end('supabase_user_id required'); return; }
                dismissAccessRequest(db, uid);
                try { for (const pr of listPairRequests(db)) if (pr.supabase_user_id === uid) rejectPairRequest(db, pr.device_id); } catch {}
                res.writeHead(200).end(JSON.stringify({ ok: true }));
                return;
              }
              if (url.pathname === '/admin/api/invite') {
                try {
                  const uid = inviteEmail(db, body.email);
                  if (uid) addAllowedAccount(db, { supabaseUserId: uid, email: String(body.email).trim().toLowerCase(), note: 'invitación' });
                  res.writeHead(200, { 'Content-Type': 'application/json' });
                  res.end(JSON.stringify({ ok: true, approvedNow: !!uid }));
                } catch (e) {
                  res.writeHead(400).end(String(e?.message ?? e));
                }
                return;
              }
              if (url.pathname === '/admin/api/invite/remove') {
                removeInvite(db, body.email);
                res.writeHead(200).end(JSON.stringify({ ok: true }));
                return;
              }
              // ── Gestión de dispositivos ─────────────────────────────────
              const id = String(body.device_id || '');
              if (!id) { res.writeHead(400).end('device_id required'); return; }
              if (url.pathname === '/admin/api/approve') {
                const pend = listPairRequests(db).find((r) => r.device_id === id);
                const token = approveDevice(db, {
                  deviceId: id,
                  displayName: pend?.display_name ?? id,
                  supabaseUserId: pend?.supabase_user_id ?? null,
                });
                res.writeHead(200, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ ok: true, deviceToken: token }));
              } else if (url.pathname === '/admin/api/reject') {
                rejectPairRequest(db, id);
                res.writeHead(200).end(JSON.stringify({ ok: true }));
              } else if (url.pathname === '/admin/api/revoke') {
                revokeDevice(db, id);
                res.writeHead(200).end(JSON.stringify({ ok: true }));
              } else {
                res.writeHead(404).end('not found');
              }
            } catch (err) {
              res.writeHead(500).end('internal error');
            }
          });
          return;
        }
        res.writeHead(405).end('method not allowed');
        return;
      }

      // ── Administración POR CUENTA (owner o sub-admin) ────────────────
      // A diferencia de /admin/api/* (owner-only, panel web global), estos
      // endpoints admiten JWT de Supabase o device_token: cada cuenta ve y
      // gestiona SOLO sus propios dispositivos. El owner puede con todos.
      if (url.pathname.startsWith('/devices/')) {
        const principal = await authorizeAdmin(req, url);
        if (!principal) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: 'unauthorized' }));
          return;
        }
        const isAdminOwner = principal.owner === true;
        const myUserId = isAdminOwner ? null : principal.userId;

        // GET /devices/mine → devices + pending de la cuenta (o todos si owner).
        if (url.pathname === '/devices/mine' && req.method === 'GET') {
          const devices = isAdminOwner
            ? listDevices(db)
            : listDevicesForUser(db, myUserId);
          const pending = isAdminOwner
            ? listPairRequests(db)
            : listPairRequestsForUser(db, myUserId);
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({
            owner: isAdminOwner,
            userId: myUserId ?? null,
            devices: devices.map((d) => ({
              device_id: d.device_id,
              display_name: d.display_name,
              supabase_user_id: d.supabase_user_id,
              status: d.status,
              has_cookies: !!d.cookies_updated_at,
              last_seen_at: d.last_seen_at,
              approved_at: d.approved_at,
            })),
            pending: pending.map((p) => ({
              device_id: p.device_id,
              display_name: p.display_name,
              supabase_user_id: p.supabase_user_id,
              pin: p.pin,
              requested_at: p.requested_at,
              has_cookies: !!p.has_cookies,
            })),
          }));
          return;
        }

        // POST /devices/{approve,reject,revoke,rename}  { device_id, ... }
        if (req.method === 'POST') {
          const chunks = [];
          req.on('data', (c) => chunks.push(c));
          req.on('end', () => {
            try {
              const body = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
              const id = String(body.device_id || '');
              if (!id) { res.writeHead(400).end('device_id required'); return; }
              // Verificación de pertenencia para sub-admins.
              if (!isAdminOwner) {
                const ownerId = getDeviceOwnerUserId(db, id);
                if (!myUserId || ownerId !== myUserId) {
                  res.writeHead(403, { 'Content-Type': 'application/json' });
                  res.end(JSON.stringify({ error: 'forbidden: not your device' }));
                  return;
                }
              }
              if (url.pathname === '/devices/approve') {
                const pend = listPairRequests(db).find((r) => r.device_id === id);
                const token = approveDevice(db, {
                  deviceId: id,
                  displayName: pend?.display_name ?? id,
                  supabaseUserId: pend?.supabase_user_id ?? (isAdminOwner ? null : myUserId),
                });
                res.writeHead(200, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ ok: true, deviceToken: token }));
              } else if (url.pathname === '/devices/reject') {
                rejectPairRequest(db, id);
                res.writeHead(200).end(JSON.stringify({ ok: true }));
              } else if (url.pathname === '/devices/revoke') {
                revokeDevice(db, id);
                try { invalidateDeviceCookies(id); } catch {}
                res.writeHead(200).end(JSON.stringify({ ok: true }));
              } else if (url.pathname === '/devices/rename') {
                renameDevice(db, id, String(body.name || ''));
                res.writeHead(200).end(JSON.stringify({ ok: true }));
              } else {
                res.writeHead(404).end('not found');
              }
            } catch (err) {
              console.error('[lan-server] /devices error', err);
              res.writeHead(500).end('internal error');
            }
          });
          return;
        }
        res.writeHead(405).end('method not allowed');
        return;
      }

      // ── Pareo: endpoints publicos con rate-limit ─────────────────────
      // Permiten a una PWA solicitar pareo y consultar el estado sin
      // necesidad de token (no lo tienen todavia). Rate-limit por IP.
      if (url.pathname === '/pair' && req.method === 'POST') {
        const clientIp = String(
          req.headers['x-forwarded-for']?.split(',')[0]?.trim() ||
          req.socket.remoteAddress || ''
        );
        if (!pairRateLimit(clientIp)) {
          res.writeHead(429, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: 'rate limited' }));
          return;
        }
        const chunks = [];
        req.on('data', (c) => chunks.push(c));
        req.on('end', async () => {
          try {
            const body = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
            const { device_id, display_name, supabase_user_id, pin, cookies_b64 } = body;
            if (!device_id || !display_name || !pin) {
              res.writeHead(400).end('device_id, display_name, pin required');
              return;
            }
            // Identidad de la cuenta: SIEMPRE del JWT verificado si viene uno.
            // El supabase_user_id del body es autodeclarado y no confiable; solo
            // se usa como fallback si NO se exige login (modo abierto/legacy).
            let trustedUserId = null;
            let trustedEmail = null;
            const bearer = extractBearer(req, url);
            if (bearer && bearer !== accessToken && jwtVerifier.isConfigured()) {
              const verified = await jwtVerifier.verify(bearer);
              if (verified) { trustedUserId = verified.userId; trustedEmail = verified.email ?? null; }
            }
            if (REQUIRE_AUTH_FOR_PAIR && !trustedUserId) {
              res.writeHead(401, { 'Content-Type': 'application/json' });
              res.end(JSON.stringify({ error: 'login required to pair' }));
              return;
            }
            const effectiveUserId = trustedUserId
              ? trustedUserId
              : (REQUIRE_AUTH_FOR_PAIR ? null : (supabase_user_id ? String(supabase_user_id) : null));
            // Cifrar cookies (si vienen) antes de guardarlas en el pair_request.
            if (cookies_b64) return res.writeHead(400).end('Vincula la sesión después de aprobar el dispositivo.');
            const cookiesBlob = null;
            const out = createPairRequest(db, {
              deviceId: String(device_id),
              displayName: String(display_name),
              supabaseUserId: effectiveUserId,
              email: trustedEmail,
              pin: String(pin),
              cookiesBlob,
              clientIp,
              allowedUsers: ALLOWED_USERS,
              // Allowlist gestionable en caliente (tabla allowed_accounts),
              // cuentas de servicio e invitaciones por correo (allowed_emails).
              isAllowed: (uid) => {
                try {
                  if (isAccountAllowed(db, uid)) return true;
                  if (serviceUserIds.has(uid) || (trustedEmail && isEmailInvited(db, trustedEmail))) {
                    addAllowedAccount(db, { supabaseUserId: uid, email: trustedEmail ?? null, note: serviceUserIds.has(uid) ? 'servicio' : 'invitación' });
                    if (trustedEmail) removeInvite(db, trustedEmail);
                    return true;
                  }
                  return false;
                } catch { return false; }
              },
            });
            if (out.status === 'pending' && effectiveUserId && isNewAccessRequest(db, effectiveUserId)) {
              notifyAccessRequest({ supabaseUserId: effectiveUserId, email: trustedEmail, displayName: String(display_name) });
            }
            if (out.status === 'pending') {
              notifyOwnerNewPairRequest({
                deviceId: String(device_id),
                displayName: String(display_name),
                pin: String(pin),
              });
            }
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify(out));
          } catch (err) {
            console.error('[lan-server] /pair error', err);
            res.writeHead(500).end('internal error');
          }
        });
        return;
      }
      if (url.pathname === '/pair/status' && req.method === 'GET') {
        const deviceId = url.searchParams.get('device_id');
        if (!deviceId) { res.writeHead(400).end('device_id required'); return; }
        const st = getPairStatus(db, deviceId);
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(st));
        return;
      }

      // Resto de rutas: requieren autenticación si hay accessToken configurado.
      //
      // EXCEPCIONES (no requieren token Bearer):
      //   1. /stream/* y /download/* con `?sig=...&exp=...` — se autorizan
      //      por firma HMAC validada despues contra STREAM_SIGNING_SECRET.
      //      La PWA en navegador puede no tener token en localStorage pero
      //      sí obtiene URLs firmadas via Edge sign-stream.
      //   2. En modo ACCEPT_UNSIGNED (compat): se bypasea el token check
      //      para /yt/*, /stream/*, /download/*. La autorización real se
      //      hace mas adentro (sig HMAC o presencia en SQLite local).
      //      Esto es necesario porque la PWA en PC carga desde Vercel y a
      //      veces no tiene el token sincronizado en localStorage —
      //      sintoma clasico: 401 en /yt/prewarm o /download/ aunque la
      //      sesion Supabase sea valida.
      const isSignedStreamRequest =
        (url.pathname.startsWith('/stream/') || url.pathname.startsWith('/download/')) &&
        url.searchParams.has('sig') && url.searchParams.has('exp');
      const isCompatExempt =
        ACCEPT_UNSIGNED && (
          url.pathname.startsWith('/yt/') ||
          url.pathname.startsWith('/stream/') ||
          url.pathname.startsWith('/download/') ||
          url.pathname === '/shared-cache/check' ||
          url.pathname === '/art/resolve' ||
          url.pathname === '/art/candidates' ||
          url.pathname === '/lyrics/sync' ||
          // Import de Spotify: solo lee el embed público de una playlist, igual
          // que /yt/search (antes daba 401 a quien buscaba sin device_token).
          url.pathname === '/spotify/playlist'
        );
      // Modelo Y: ademas del owner token, aceptamos device_token aprobado
      // para todos los endpoints de musica (/yt/*, /stream/*, /download/*,
      // /cookies/upload). La fila del device la usan los handlers para
      // decidir cookies y registrar activity.
      const isMusicEndpoint =
        url.pathname.startsWith('/yt/') ||
        url.pathname.startsWith('/stream/') ||
        url.pathname.startsWith('/download/') ||
        url.pathname === '/cookies/upload' ||
        url.pathname.startsWith('/youtube/link') ||
        url.pathname === '/youtube/unlink' ||
        url.pathname === '/shared-cache/check' ||
        url.pathname === '/art/resolve' ||
        url.pathname === '/art/candidates' ||
        url.pathname === '/lyrics/sync' ||
        // Import de Spotify: solo scrapea el embed público de una playlist, no
        // expone datos privados. Aceptar device_token (no solo owner) para que
        // cualquier cuenta aprobada pueda importar (antes daba 401 a no-owners).
        url.pathname === '/spotify/playlist';
      const principal = isMusicEndpoint ? authorizeDeviceOrOwner(req, url) : null;
      if(principal?.supabase_user_id)metrics.touch(principal.supabase_user_id);
      const isDeviceAuth = isMusicEndpoint && principal != null;
      if (!isSignedStreamRequest && !isCompatExempt && !isDeviceAuth && !isAuthorized(req, url)) {
        res.writeHead(401, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ error: 'unauthorized' }));
        return;
      }

      if (url.pathname === '/yt/search') {
        const q = url.searchParams.get('q');
        if (!q) { res.writeHead(400).end('q required'); return; }
        if (catalogServer) {
          try {
            const result=await searchMusic({query:q},principal?.supabase_user_id ?? principal?.device_id ?? 'legacy');
            if (!result) return res.writeHead(400).end();
            res.writeHead(200,{'Content-Type':'application/json','Cache-Control':'private, no-store'});
            return res.end(JSON.stringify({items:result.music.slice(0,20)}));
          } catch {
            return res.writeHead(503,{'Retry-After':'2'}).end();
          }
        }
        const opts = ytOptsFor(principal);
        const cacheKey = normalizeQuery(q);
        const now = Date.now();

        // 1) Cache HIT: resultados vigentes → responder al instante (evita ~2s).
        let items;
        const hit = searchCache.get(cacheKey);
        if (hit && hit.items && hit.expiresAt > now) {
          items = hit.items;
        } else if (hit && hit.inflight) {
          // 2) Misma búsqueda ya en curso → compartir la promesa (dedupe).
          try { items = await hit.inflight; } catch { items = null; }
        }

        if (!items) {
          // 3) MISS: lanzar yt-dlp una sola vez y publicar la promesa inflight.
          // max=15: el PWA aplica dedupe contra la biblioteca local y se
          // queda con un minimo de 8 visibles aunque haya solapamiento.
          const p = search(q, { ...opts, max: 15 });
          searchCache.set(cacheKey, { items: null, expiresAt: 0, inflight: p });
          try {
            items = await p;
            searchCache.set(cacheKey, { items, expiresAt: Date.now() + SEARCH_TTL_MS });
            pruneSearchCache();
          } catch (err) {
            searchCache.delete(cacheKey);
            throw err;
          }
        }

        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ items }));

        return;
      }

      // Permite al cliente "calentar" el cache antes de pulsar play.
      // Prioridad MEDIA — el usuario ya mostró intención (touch/hover sobre
      // el resultado), pero todavía no es un stream comprometido.
      //
      // `&download=1` (Fase D1): además de resolver la URL, DESCARGA el m4a
      // completo a shared-audio/ en background. Ventaja: el archivo no expira
      // (la URL sí, a los 30min) y se sirve en ~4ms permanentemente. Se hace
      // con baja concurrencia para no saturar disco/red.
      if (url.pathname === '/yt/prewarm') {
        const ytId = url.searchParams.get('q');
        if (!videoId(ytId)) { res.writeHead(400).end('video id required'); return; }
        const wantDownload = url.searchParams.get('download') === '1';
        // Dedupe: si ya hay archivo cacheado o URL vigente/inflight, el prewarm
        // no aporta nada → evitamos re-encolar yt-dlp (los "resolve START"
        // redundantes que se veían en los logs tras cada CACHE HIT).
        const alreadyFile = (() => { try { return !!findSharedAudio(db, ytId); } catch { return false; } })();
        const cachedUrl = streamCache.get(ytId);
        const urlReady = cachedUrl && cachedUrl.url && cachedUrl.expiresAt > Date.now();
        const urlInflight = cachedUrl && !urlReady && cachedUrl.inflight;
        // Con wait=1 una resolución EN VUELO no basta: antes se respondía 204
        // al instante y el /stream volvía a esperar a yt-dlp (iOS abortaba).
        // resolveCached(…, 10) se engancha al inflight y lo promueve.
        if (alreadyFile || urlReady || (urlInflight && url.searchParams.get('wait') !== '1')) {
          res.writeHead(204).end();
          return;
        }
        // FIX iOS: `wait=1` ESPERA a que la URL quede resuelta (en el
        // streamCache) antes de responder. El cliente móvil llama a esto con
        // await ANTES de asignar <audio>.src, garantizando que cuando iOS
        // pida bytes el primer byte llegue en ~1s (URL ya lista) en vez de
        // ~4s (yt-dlp en frío) → iOS ya no aborta la reproducción de tracks
        // nuevos. Prioridad alta (10) porque es un play real inminente.
        const wantWait = url.searchParams.get('wait') === '1';
        if (wantDownload) {
          schedulePrewarmDownload(ytId, ytOptsFor(principal));
          res.writeHead(204).end();
        } else if (wantWait) {
          try {
            await resolveCached(ytId, 10, ytOptsFor(principal));
            res.writeHead(204).end();
          } catch (err) {
            // Si falla la resolución, 204 igual — el /stream reintentará.
            res.writeHead(204).end();
          }
        } else {
          resolveCached(ytId, 5).catch(() => {});
          res.writeHead(204).end();
        }
        return;
      }

      // Portadas: encolar canciones para identificar (la que suena, prioridad).
      // Body: { items: [{ ytId, title, artist, durationSeconds }], priority? }
      // Responde lo ya conocido para no esperar a Supabase.
      if (url.pathname === '/art/resolve' && req.method === 'POST') {
        const chunks = [];
        let size = 0;
        req.on('data', (c) => { size += c.length; if (size < 256 * 1024) chunks.push(c); });
        req.on('end', () => {
          try {
            const body = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
            const items = (Array.isArray(body.items) ? body.items : []).slice(0, 200)
              .filter((t) => t && typeof t.ytId === 'string' && /^[A-Za-z0-9_-]{6,20}$/.test(t.ytId));
            const queued = art.enqueue(items, { priority: !!body.priority });
            const known = {};
            for (const t of items) {
              const r = art.get(t.ytId);
              if (r) known[t.ytId] = r;
            }
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ queued, pending: art.pending(), known }));
          } catch {
            res.writeHead(400).end('bad json');
          }
        });
        return;
      }

      // Letra sincronizada con el audio de este vídeo (subtítulos/Whisper).
      // Body: { ytId, title, artist, durationSeconds, lrc: { synced, plain, duration } }
      if (url.pathname === '/lyrics/sync' && req.method === 'POST') {
        const chunks = [];
        let size = 0;
        req.on('data', (c) => { size += c.length; if (size < 512 * 1024) chunks.push(c); });
        req.on('end', () => {
          try {
            const b = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
            if (typeof b.ytId !== 'string' || !/^[A-Za-z0-9_-]{6,20}$/.test(b.ytId)) { res.writeHead(400).end('ytId'); return; }
            const queued = lyricsSync.enqueue({
              ytId: b.ytId, title: String(b.title ?? ''), artist: String(b.artist ?? ''),
              durationSeconds: Number(b.durationSeconds) || null,
              lrc: b.lrc && typeof b.lrc === 'object' ? {
                synced: typeof b.lrc.synced === 'string' ? b.lrc.synced.slice(0, 200_000) : null,
                plain: typeof b.lrc.plain === 'string' ? b.lrc.plain.slice(0, 200_000) : null,
                duration: Number(b.lrc.duration) || null,
              } : null,
            });
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ queued, job: lyricsSync.job(b.ytId) ?? null, pending: lyricsSync.pending() }));
          } catch {
            res.writeHead(400).end('bad json');
          }
        });
        return;
      }

      // "Buscar portada": candidatos para elegir a mano.
      if (url.pathname === '/art/candidates' && req.method === 'GET') {
        const title = url.searchParams.get('title') ?? '';
        if (!title) { res.writeHead(400).end('title required'); return; }
        try {
          const { query, candidates } = await art.findCandidates({
            title,
            artist: url.searchParams.get('artist') ?? '',
            durationSeconds: Number(url.searchParams.get('duration')) || null,
          });
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ query, candidates: candidates.slice(0, 8) }));
        } catch (e) {
          res.writeHead(502, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: String(e?.message ?? e) }));
        }
        return;
      }

      // Subida de cookies por device. Requiere device_token (no acepta owner
      // porque el owner ya tiene cookiesFromBrowser activas).
      if (url.pathname === '/cookies/upload' && req.method === 'POST') {
        if (!principal || principal.owner === true) {
          res.writeHead(403, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: 'device_token required' }));
          return;
        }
        const chunks = [];
        req.on('data', (c) => chunks.push(c));
        req.on('end', () => {
          try {
            const body = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
            const b64 = body.cookies_b64;
            if (!b64) { res.writeHead(400).end('cookies_b64 required'); return; }
            const text = Buffer.from(String(b64), 'base64').toString('utf8');
            if (text.length > 1024 * 1024) {
              res.writeHead(413).end('cookies too large');
              return;
            }
            // Cifrar antes de persistir (safeStorage / AES-GCM / plain:).
            const clean=youtubeSession(text);
            if (!clean) return res.writeHead(400).end('Solo se admite una sesión de YouTube.');
            const blob = encryptCookies(clean);
            updateDeviceCookies(db, principal.device_id, blob);
            invalidateDeviceCookies(principal.device_id);
            logActivity(db, {
              deviceId: principal.device_id, action: 'cookies_upload',
              meta: { size: text.length },
            });
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ ok: true }));
          } catch (err) {
            console.error('[lan-server] /cookies/upload error', err);
            res.writeHead(500).end('internal error');
          }
        });
        return;
      }

      // ─── Login de YouTube por navegador (Fase 3b) ──────────────────────
      // Requiere device_token. Orquesta un contenedor noVNC bajo demanda.

      // POST /youtube/link/start → { novncPort, status } o 503 si no hay Docker.
      if (url.pathname === '/youtube/link/start' && req.method === 'POST') {
        if (!principal || principal.owner === true) {
          res.writeHead(403).end(JSON.stringify({ error: 'device_token required' }));
          return;
        }
        (async () => {
          try {
            if (!(await isDockerAvailable())) {
              res.writeHead(503, { 'Content-Type': 'application/json' });
              res.end(JSON.stringify({ error: 'docker no disponible en el servidor' }));
              return;
            }
            const out = await startLoginSession({
              deviceId: principal.device_id,
              deviceToken: extractBearer(req, url),
              serverPort: actualPort,
            });
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify(out));
          } catch (e) {
            res.writeHead(500, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: String(e?.message ?? e) }));
          }
        })();
        return;
      }

      // GET /youtube/link/status → { status, novncPort }
      if (url.pathname === '/youtube/link/status' && req.method === 'GET') {
        if (!principal || principal.owner === true) {
          res.writeHead(403).end(JSON.stringify({ error: 'device_token required' }));
          return;
        }
        (async () => {
          const hasCookies = (deviceId) => {
            try {
              const row = db.prepare('SELECT cookies_blob FROM devices WHERE device_id = ?').get(deviceId);
              return !!(row && row.cookies_blob && row.cookies_blob.length > 0);
            } catch { return false; }
          };
          const out = await getLoginStatus(principal.device_id, hasCookies);
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(out));
        })();
        return;
      }

      // POST /youtube/unlink → borra cookies del device + detiene sesión.
      if (url.pathname === '/youtube/unlink' && req.method === 'POST') {
        if (!principal || principal.owner === true) {
          res.writeHead(403).end(JSON.stringify({ error: 'device_token required' }));
          return;
        }
        (async () => {
          try {
            clearDeviceCookies(db, principal.device_id);
            invalidateDeviceCookies(principal.device_id);
            await stopLoginSession(principal.device_id);
            logActivity(db, { deviceId: principal.device_id, action: 'youtube_unlink' });
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ ok: true }));
          } catch (e) {
            res.writeHead(500, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: String(e?.message ?? e) }));
          }
        })();
        return;
      }

      // ─── CONTEXTO HISTÓRICO: endpoint /yt/streamurl ────────────────────
      // Diseñamos este endpoint para que el cliente pudiera asignar la URL
      // DIRECTA de googlevideo a `audio.src` y bypassear el proxy (mucho
      // más rápido: -300ms TTFB × decenas de Range requests de Safari).
      // PERO las URLs de googlevideo están firmadas con la IP del PC; al
      // intentarlo desde el iPhone vía Tunnel, googlevideo respondía 403
      // y el cliente caía al fallback proxy. Se hacía doble round-trip y
      // resultaba MÁS lento que el camino directo al proxy.
      //
      // Endpoint eliminado en commit de limpieza. Se conserva este
      // comentario para que futuras iteraciones (signed URLs, mismo-mesh
      // vía Tailscale, etc.) sepan que ya se intentó y por qué falla.
      // El código original está en git history en el commit de Cambio 4.
      // ──────────────────────────────────────────────────────────────────

      if (url.pathname === '/yt/metadata') {
        const idOrUrl = url.searchParams.get('q');
        if (!idOrUrl) { res.writeHead(400).end('q required'); return; }
        const personal = principal?.cookies_blob;
        if (personal && !videoId(idOrUrl)) return res.writeHead(400).end('video id required');
        const meta = personal
          ? await withSession(personal, cookiesFile => getMetadata(idOrUrl, { ...ytOptsFor(), cookiesFile }))
          : await getMetadata(idOrUrl, ytOptsFor());
        res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control':'private, no-store' });
        res.end(JSON.stringify(meta));
        return;
      }

      // Importación de playlists públicas de Spotify (sin OAuth).
      // Lee el embed público y extrae name + tracks. Funciona con
      // cualquier URL share de spotify (open.spotify.com/playlist/<id>...).
      if (url.pathname === '/spotify/playlist') {
        const spUrl = url.searchParams.get('url');
        if (!spUrl) { res.writeHead(400).end('url required'); return; }
        try {
          const data = await fetchSpotifyPlaylist(spUrl);
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(data));
        } catch (err) {
          console.error('[lan-server] spotify error', err);
          res.writeHead(502, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: String(err?.message ?? err) }));
        }
        return;
      }

      // ─── Cache compartido: check bulk de ytIds ──────────────────────────
      // Devuelve subset de ytIds que estan en shared_audio. Usado por la
      // PWA tras un search para mostrar badge 'En cache del PC' en los
      // resultados que se reproducirian al instante. Cap 100 ids/request.
      if (url.pathname === '/shared-cache/check' && req.method === 'GET') {
        const ytParam = url.searchParams.get('yt') ?? '';
        const ytIds = ytParam.split(',').map((s) => s.trim()).filter(Boolean);
        const cached = findSharedAudioBulk(db, ytIds);
        res.writeHead(200, {
          'Content-Type': 'application/json',
          // Pequeño cache HTTP para que repetir el mismo search no spamee.
          'Cache-Control': 'private, max-age=30',
        });
        res.end(JSON.stringify({ cached: Array.from(cached) }));
        return;
      }

      // ─── Cache compartido: stats + clear ───────────────────────────────
      // Endpoints administrativos para la UI (botón "Limpiar caché
      // compartido"). Requieren Bearer token (ya validado arriba); no
      // requieren firma HMAC porque no exponen audio.
      if (url.pathname === '/shared-cache') {
        if (req.method === 'GET') {
          const s = sharedAudioStats(db);
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(s));
          return;
        }
        if (req.method === 'DELETE') {
          const r = clearSharedAudio(db);
          console.log(`[lan-server] shared-cache clear: ${r.removed} files, ${r.freedBytes} bytes`);
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(r));
          return;
        }
        res.writeHead(405).end('method not allowed');
        return;
      }

      // ─── Descarga rápida vía yt-dlp ────────────────────────────────────
      // La PWA pide aquí en lugar de /stream para obtener el archivo
      // entero (paralelismo HTTP de yt-dlp) en lugar de un proxy en vivo
      // limitado al bitrate del audio. Si el archivo ya está en cache
      // compartido se sirve instantáneamente (cualquier user benefició).
      // Bloqueante: la respuesta espera a que yt-dlp termine. Para la
      // PWA equivale a un fetch que tarda 2-5s en empezar a recibir
      // bytes y luego entrega el archivo a velocidad de transferencia
      // local — mucho más rápido que el proxy actual.
      if (url.pathname.startsWith('/download/')) {
        const trackId = decodeURIComponent(url.pathname.slice('/download/'.length));
        if (trackId.startsWith('yt:') && !isDeviceAuth) return res.writeHead(403).end();
        const sigCheck = validateStreamSignature(trackId, url.searchParams);
        const localRow = db.prepare('SELECT * FROM tracks WHERE id = ?').get(trackId);

        let ytId = null;
        // Modelo Y: device autorizado puede pedir descarga indicando ytId
        // por query string (su track no esta en la SQLite del owner).
        const ytFromQs = url.searchParams.get('yt');
        if (sigCheck.ok) {
          ytId = sigCheck.ytId || localRow?.yt_id || null;
        } else if (principal && (principal.owner !== true || !catalogServer)) {
          ytId = ytFromQs || localRow?.yt_id || null;
        } else if (ACCEPT_UNSIGNED && (localRow?.source === 'youtube' && localRow.yt_id)) {
          ytId = localRow.yt_id;
        } else if (ACCEPT_UNSIGNED && ytFromQs) {
          ytId = ytFromQs;
        } else {
          const status = sigCheck.reason === 'expired' ? 401 : 403;
          res.writeHead(status, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: sigCheck.reason ?? 'unauthorized' }));
          return;
        }
        if (!videoId(ytId)) {
          res.writeHead(404).end('source unavailable');
          return;
        }

        if (catalogServer && supabaseUserJwt && url.searchParams.get('confirm') === '1') {
          attachDelivery(req, res, trackId, ytId, payload => rpc('music_delivered', payload));
        }
        // Hit en cache compartido — servimos archivo y listo.
        const cached = findSharedAudio(db, ytId);
        const route = res.pace ? 'tunnel' : 'lan';
        const sendFile = async path => {
          if (res.destroyed) return;
          const start = performance.now();
          await serveLocalFile(req,res,path);
          metrics.observe(`download.${route}.transfer`,performance.now()-start,0,
            res.statusCode>=400 || !res.writableFinished);
        };
        if (cached) {
          metrics.observe(`download.${route}.hit`,0);
          if (principal && principal.owner !== true) {
            try { logActivity(db, { deviceId: principal.device_id, action: 'download_cached', trackId, ytId }); } catch {}
          }
          return sendFile(cached.filePath);
        }

        // Miss → descargar con yt-dlp. Coalesce: si otro cliente pide el
        // mismo ytId al mismo tiempo, esperan ambos al mismo trabajo.
        try {
          const filePath = await downloadSharedAudio(ytId, ytOptsFor(principal ?? {
            supabase_user_id:grantOwners.get(url.searchParams.get('sig'))}));
          if (principal && principal.owner !== true) {
            try { logActivity(db, { deviceId: principal.device_id, action: 'download', trackId, ytId }); } catch {}
          }
          return sendFile(filePath);
        } catch (err) {
          if(res.destroyed)return;
          if(err instanceof Busy)return res.writeHead(503,{'Retry-After':String(err.retryAfter)}).end();
          console.warn(`[lan-server] download ${ytId} FAIL`, err.message);
          res.writeHead(502, { 'Content-Type': 'application/json' });
          // Opcion B: mensaje user-friendly. El stderr crudo de yt-dlp se
          // queda en el log del desktop para diagnostico, no se manda al
          // navegador.
          res.end(JSON.stringify({ error: translateYtdlpError(err) }));
          return;
        }
      }

      if (url.pathname.startsWith('/stream/')) {
        const trackId = decodeURIComponent(url.pathname.slice('/stream/'.length));

        // Track efímero: el id viene como "yt:<ytId>". Antes de invocar
        // yt-dlp (que tarda 1-6s), comprobamos si la cancion ya esta
        // descargada localmente en este desktop:
        //
        //   1. tracks(yt_id = ytId, is_downloaded = 1) — descargada por
        //      el OWNER de este desktop. Caso comun: el user reproduce
        //      desde su PWA una cancion que ya tiene en disco.
        //   2. shared_audio(yt_id = ytId) — cualquier archivo indexado
        //      por la app (incluye Library propia, no solo cache compartido).
        //
        // BUG ANTERIOR: el path ephemeral iba DIRECTO a resolveCached →
        // yt-dlp invocado innecesariamente cuando el archivo estaba
        // en disco. Esto pasaba siempre que la PWA pedia un track por
        // ?yt:<ytId> y el owner ya lo tenia descargado — el ID interno
        // de tracks() no se conoce desde la PWA, asi que cae al prefijo
        // efimero pero el archivo SI existe localmente.
        if (trackId.startsWith('yt:')) {
          const ytId = trackId.slice(3);
          if (!videoId(ytId)) return res.writeHead(400).end();
          if (!isDeviceAuth && !isCompatExempt) {
            const signature=validateStreamSignature(trackId,url.searchParams);
            if(!signature.ok || signature.ytId!==ytId) return res.writeHead(403).end();
            const cached=findSharedAudio(db,ytId);
            if (!cached) return res.writeHead(404).end();
            return serveLocalFile(req,res,cached.filePath);
          }
          const tStart = Date.now();

          // 1. Tracks descargados del owner (lookup por yt_id).
          try {
            const localRow = db
              .prepare('SELECT file_path FROM tracks WHERE yt_id = ? AND is_downloaded = 1 LIMIT 1')
              .get(ytId);
            if (localRow?.file_path && existsSync(localRow.file_path)) {
              console.log(`[lan-server] stream yt:${ytId} LOCAL HIT (owner download) ${Date.now() - tStart}ms`);
              return serveLocalFile(req, res, localRow.file_path);
            }
          } catch (err) {
            console.warn(`[lan-server] lookup tracks by yt_id fallo (no fatal): ${err?.message ?? err}`);
          }

          // 2-3. shared_audio o descarga progresiva (ver serveYouTube).
          return serveYouTube(req, res, ytId, ytOptsFor(principal), `yt:${ytId}`);
        }

        // ── Autorización: firma HMAC emitida por Edge `sign-stream` ───────
        //
        // Path principal: la PWA llamó a `/functions/v1/sign-stream` con su
        // JWT (RLS validó que el track es del user) y recibió URL firmada.
        // Aquí solo validamos la firma — autorización ya hecha en Supabase.
        //
        // El payload firmado incluye `ytId`, así podemos resolver yt-dlp
        // SIN consultar nuestra SQLite ni Supabase. Multi-tenant gratis.
        const sigCheck = validateStreamSignature(trackId, url.searchParams);

        // SQLite local (path rápido — owner del desktop). Útil tanto para
        // tracks descargados como cuando la firma falta y ACCEPT_UNSIGNED
        // está activo.
        const localRow = db.prepare('SELECT * FROM tracks WHERE id = ?').get(trackId);

        // Path A: firma HMAC valida → sigCheck.ok = true
        // Path B: device_token aprobado → principal != null
        // Path C: ACCEPT_UNSIGNED y track en SQLite local
        const ytFromQs = url.searchParams.get('yt');
        // DIAGNOSTIC: facilita ver por que un /stream fallo (4xx) cuando
        // hay nuevos devices reportando "code 4" en la PWA.
        console.log(
          `[lan-server] /stream/${trackId} ` +
          `principal=${principal ? (principal.owner ? 'owner' : `device:${principal.device_id?.slice(0, 8)}`) : 'none'} ` +
          `sigOk=${sigCheck.ok} ` +
          `ytFromQs=${ytFromQs ? ytFromQs : '-'} ` +
          `localRow=${localRow ? `yt=${localRow.yt_id ?? '-'}/dl=${!!localRow.is_downloaded}` : '-'}`
        );

        // Path A: firma HMAC
        if (sigCheck.ok) {
          const ytId = sigCheck.ytId || localRow?.yt_id;
          if (localRow?.yt_id === ytId && localRow?.is_downloaded && localRow.file_path && existsSync(localRow.file_path)) {
            return serveLocalFile(req, res, localRow.file_path);
          }
          if (ytId) return serveYouTube(req, res, ytId, {
            owner:grantOwners.get(url.searchParams.get('sig'))}, `${trackId} ytId=${ytId}`);
          res.writeHead(404).end('source unavailable');
          return;
        }

        // Path B: device pareado (Modelo Y). El device conoce el ytId.
        if (principal && (principal.owner !== true || !catalogServer)) {
          const ytId = ytFromQs || localRow?.yt_id || null;
          if (!videoId(ytId)) {
            res.writeHead(404).end('source unavailable (no ytId)');
            return;
          }
          // SQLite local (track del owner descargado).
          if (localRow?.is_downloaded && localRow.file_path && existsSync(localRow.file_path)) {
            return serveLocalFile(req, res, localRow.file_path);
          }
          const action = findSharedAudio(db, ytId) ? 'stream_shared' : 'stream';
          if (!principal.owner) {
            try { logActivity(db, { deviceId: principal.device_id, action, trackId, ytId }); } catch {}
          }
          return serveYouTube(req, res, ytId, ytOptsFor(principal), `${trackId} (device) ytId=${ytId}`);
        }

        // Path C: compat ACCEPT_UNSIGNED (legacy PWA sin firma ni device).
        if (ACCEPT_UNSIGNED && localRow) {
          if (localRow.is_downloaded && localRow.file_path && existsSync(localRow.file_path)) {
            return serveLocalFile(req, res, localRow.file_path);
          }
          if (localRow.source === 'youtube' && localRow.yt_id) {
            return serveYouTube(req, res, localRow.yt_id, null, `${trackId} ytId=${localRow.yt_id}`);
          }
        }
        // ACCEPT_UNSIGNED + ytId por query (sin localRow): util cuando un
        // device legacy sin pairing trae el ytId en la URL.
        if (ACCEPT_UNSIGNED && ytFromQs) {
          return serveYouTube(req, res, ytFromQs, null, `${trackId} ytId=${ytFromQs}`);
        }

        // Rechazo: firma inválida y no hay fallback.
        const status = sigCheck.reason === 'expired' ? 401 : 403;
        console.warn(`[lan-server] /stream/${trackId} rechazado: ${sigCheck.reason}`);
        res.writeHead(status, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ error: sigCheck.reason }));
        return;
      }

      res.writeHead(404).end('not found');
    } catch (err) {
      console.error('[lan-server]', err);
      res.writeHead(500).end('internal error');
    }
  });

  // Intentar el puerto preferido; si está ocupado probar los siguientes.
  // Esto evita crashes si hay otra instancia de Ritmiq corriendo.
  const actualPort = await listenWithFallback(server, port, 5);
  console.log(`[lan-server] listening on :${actualPort}`);

  // Anuncio mDNS
  let bonjour = null;
  let advert = null;
  try {
    if (port!==0) {
    bonjour = new Bonjour();
    advert = bonjour.publish({
      name: 'Ritmiq',
      type: 'ritmiq',
      protocol: 'tcp',
      port: actualPort,
      txt: { version: '0.1.0' },
    });
    }
  } catch (err) {
    console.warn('[lan-server] mDNS no disponible:', err.message);
  }

  return {
    port: actualPort,
    cloudFetch:usage.measured,
    /** Suscribe al renderer a nuevos pair requests (para notificacion + UI). */
    onPairRequest,
    /** Prefetch de bibliotecas a shared-audio (servidor 24/7). */
    prefetch,
    /** Portadas: encolar canciones (pasada periódica de bibliotecas). */
    artEnqueue: (tracks) => art.enqueue(tracks, { background: true }),
    artStats: () => ({ ...art.stats, pending: art.pending() }),
    artRepublish: (limit) => art.republish(limit),
    stop: async () => {
      catalogTimer?.stop();
      try { advert?.stop?.(); } catch {}
      try { bonjour?.destroy(); } catch {}
      await new Promise((r) => server.close(r));
    },
  };
}

/**
 * Intenta escuchar en `startPort`; si está ocupado, prueba los siguientes
 * hasta `tries` puertos. Devuelve el puerto que terminó funcionando.
 */
function listenWithFallback(server, startPort, tries = 5) {
  return new Promise((resolve, reject) => {
    let attempt = 0;
    const tryPort = (p) => {
      const onError = (err) => {
        if (err.code === 'EADDRINUSE' && attempt < tries) {
          attempt++;
          server.removeListener('error', onError);
          console.warn(`[lan-server] puerto :${p} ocupado, probando :${p + 1}`);
          tryPort(p + 1);
        } else {
          server.removeListener('error', onError);
          reject(err);
        }
      };
      server.once('error', onError);
      server.listen(p, p===0?'127.0.0.1':undefined, () => {
        server.removeListener('error', onError);
        resolve(server.address().port);
      });
    };
    tryPort(startPort);
  });
}

/**
 * Proxy de audio: el PC pide la URL real de googlevideo (que está atada a
 * su IP) y reenvía los bytes al cliente (PWA/iPhone). Soporta Range para
 * que el reproductor pueda hacer seek.
 *
 * @param {http.IncomingMessage} req
 * @param {http.ServerResponse} res
 * @param {string} upstreamUrl
 */
/**
 * @param {import('http').IncomingMessage} req
 * @param {import('http').ServerResponse} res
 * @param {string} upstreamUrl
 * @param {(() => Promise<string|null>)} [onUpstreamDead]  Callback opcional que
 *   devuelve una URL fresca cuando googlevideo responde 403/410 (URL caducada
 *   o inválida). Permite re-resolver una vez ANTES de propagar el error al
 *   cliente — evita el "code 4" y que quede una URL muerta cacheada.
 */
async function proxyAudio(req, res, upstreamUrl, onUpstreamDead) {
  /** @type {Record<string,string>} */
  const headers = {
    // Algunos servidores de googlevideo requieren UA reciente.
    'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 ' +
                  '(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36',
  };
  if (req.headers.range) headers['Range'] = String(req.headers.range);

  let upstream = await fetch(upstreamUrl, { headers });

  // URL de googlevideo muerta (403/410/401): re-resolver una vez con yt-dlp
  // y reintentar. Sin esto, el cliente recibía el 403 → "audio load failed
  // (code 4)" y la URL mala quedaba cacheada 30min (síntoma: hay que esperar
  // o saltar de canción y volver para que funcione).
  if ((upstream.status === 403 || upstream.status === 410 || upstream.status === 401)
      && typeof onUpstreamDead === 'function') {
    console.warn(`[lan-server] proxy upstream ${upstream.status} — re-resolviendo URL`);
    try {
      const fresh = await onUpstreamDead();
      if (fresh && fresh !== upstreamUrl) {
        upstream = await fetch(fresh, { headers });
      }
    } catch (e) {
      console.warn('[lan-server] re-resolve falló:', e?.message ?? e);
    }
  }

  // Si TRAS re-resolver googlevideo sigue rechazando (403/410/401), no es una
  // URL caducada sino un problema de acceso real (típicamente faltan cookies
  // válidas de YouTube para ese contenido). Devolvemos un error claro en vez
  // de propagar el 403 crudo (que el cliente muestra como "audio load failed
  // code 4" sin contexto).
  if (upstream.status === 403 || upstream.status === 410 || upstream.status === 401) {
    console.warn(`[lan-server] proxy upstream ${upstream.status} persistente — probable falta de cookies`);
    if (!res.headersSent) {
      res.writeHead(502, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({
        error: 'youtube_rejected',
        message: 'YouTube rechazó el stream (posible falta de cookies o contenido restringido).',
      }));
    }
    return;
  }

  // Pasamos los headers relevantes
  const passthrough = ['content-type', 'content-length', 'content-range', 'accept-ranges'];
  for (const h of passthrough) {
    const v = upstream.headers.get(h);
    if (v) res.setHeader(h, v);
  }

  // NOTA: anteriormente inyectábamos Content-Length/Content-Range derivados
  // del parámetro `clen` de la URL de googlevideo para que iOS lockscreen
  // mostrase el layout "música" con prev/next en lugar de podcast ±10s.
  // Esto producía duraciones infladas en PWA (tunnel): cuando googlevideo
  // respondía chunked con un segmento DASH parcial, declarábamos `clen`
  // como total → Safari computaba `duration ≈ clen / bitrate` y arrojaba
  // valores 2–3x los reales, con minutos de silencio audible al final.
  // Decisión: aceptar el layout ±10s en lockscreen a cambio de que la
  // duración sea siempre la real (leída del moov del MP4 por el cliente).
  console.log(
    `[lan-server] proxy ${req.method} status=${upstream.status} ` +
    `clientRange=${req.headers.range ?? '-'} ` +
    `upstreamCL=${upstream.headers.get('content-length') ?? '-'} ` +
    `upstreamCR=${upstream.headers.get('content-range') ?? '-'}`
  );

  if (!upstream.headers.get('accept-ranges')) {
    res.setHeader('Accept-Ranges', 'bytes');
  }
  // Forzar audio/mp4 si no viene tipo (Safari es muy estricto).
  if (!upstream.headers.get('content-type')) {
    res.setHeader('Content-Type', 'audio/mp4');
  }
  // Evitar que cachés intermedias guarden respuestas parciales (Range).
  // En PWA iOS, una respuesta 206 cacheada puede confundir al <audio>
  // cuando hace el siguiente Range request — síntoma: la barra avanza
  // pero el audio se queda mudo.
  res.setHeader('Cache-Control', 'no-store, no-transform');

  res.writeHead(upstream.status);

  if (!upstream.body) {
    res.end();
    return;
  }

  const nodeStream = Readable.fromWeb(upstream.body);
  // Si el cliente cierra (Safari abortando rangos al cambiar de track),
  // marcamos para suprimir el error de upstream que llega justo después
  // del destroy() — son aborts normales, no fallos reales del stream.
  let clientClosed = false;
  nodeStream.on('error', (err) => {
    if (clientClosed) return; // abort intencional, ignorar
    console.warn('[lan-server] proxy stream error', err.message);
    if (!res.headersSent) {
      try { res.writeHead(502); } catch {}
    }
    try { res.end(); } catch {}
  });
  res.on('close', () => {
    clientClosed = true;
    // Abortamos el upstream — el cliente ya no recibe bytes. Errores
    // posteriores en nodeStream (ECONNRESET, AbortError) son esperados.
    try { nodeStream.destroy(); } catch {}
  });
  nodeStream.pipe(res);
}

/**
 * Extrae el ID de playlist de Spotify desde una URL share.
 *  - https://open.spotify.com/playlist/<id>?si=...
 *  - spotify:playlist:<id>
 * @param {string} input
 * @returns {string|null}
 */
function parseSpotifyPlaylistId(input) {
  if (!input) return null;
  let m = input.match(/playlist[:\/]([a-zA-Z0-9]{16,})/);
  if (m) return m[1];
  return null;
}

/**
 * Descarga el embed público y extrae nombre + lista de tracks.
 * No requiere OAuth (mismo método que demus.app).
 * Limitación: hasta 100 tracks por playlist en el embed público.
 *
 * @param {string} input  URL completa o ID
 * @returns {Promise<{name:string, description:string|null, coverUrl:string|null, tracks:Array<{title:string,artist:string,durationMs:number}>}>}
 */
async function fetchSpotifyPlaylist(input) {
  const id = parseSpotifyPlaylistId(input) ?? input.trim();
  if (!/^[a-zA-Z0-9]{16,}$/.test(id)) {
    throw new Error('No se reconoce un ID de playlist de Spotify en la URL');
  }
  const embedUrl = `https://open.spotify.com/embed/playlist/${id}`;
  const res = await fetch(embedUrl, {
    headers: {
      'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 ' +
                    '(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36',
      'Accept-Language': 'en-US,en;q=0.9',
    },
  });
  if (!res.ok) throw new Error(`Spotify embed ${res.status}`);
  const html = await res.text();
  const match = html.match(/<script id="__NEXT_DATA__"[^>]*>([\s\S]*?)<\/script>/);
  if (!match) throw new Error('No se encontró el bloque de datos en el embed');
  /** @type {any} */
  const json = JSON.parse(match[1]);
  const entity = json?.props?.pageProps?.state?.data?.entity;
  if (!entity) throw new Error('Estructura del embed inesperada');

  /** @type {Array<any>} */
  const trackList = entity.trackList ?? [];
  const tracks = trackList
    .filter((t) => t?.title && t?.subtitle)
    .map((t) => ({
      title: String(t.title).replace(/\u00a0/g, ' ').trim(),
      // El embed separa artistas con espacio duro ("KAROL G,\u00a0Judeline"):
      // normalizar para que la búsqueda en YouTube encuentre la canción.
      artist: String(t.subtitle).replace(/\u00a0/g, ' ').replace(/\s+/g, ' ').trim(),
      durationMs: Number(t.duration ?? 0),
    }));

  const coverUrl = entity.coverArt?.sources?.[0]?.url ?? null;

  return {
    name: String(entity.name ?? entity.title ?? 'Playlist de Spotify'),
    description: typeof entity.description === 'string' ? entity.description : null,
    coverUrl,
    tracks,
  };
}

/**
 * @param {http.IncomingMessage} req
 * @param {http.ServerResponse} res
 * @param {string} filePath
 */
export async function serveLocalFile(req,res,filePath) {
  let file;
  try {
    file=await open(filePath,'r');
    const {size}=await file.stat();
    const range=byteRange(req.headers.range,size);
    if (!range) return res.writeHead(416,{'Content-Range':`bytes */${size}`}).end();
    const {start,end}=range;
    const mime={opus:'audio/ogg',m4a:'audio/mp4',mp3:'audio/mpeg',flac:'audio/flac',wav:'audio/wav'};
    const partial=req.headers.range!=null;
    res.writeHead(partial?206:200,{
      'Content-Type':mime[filePath.split('.').pop().toLowerCase()]??'application/octet-stream',
      'Content-Length':end-start+1,'Accept-Ranges':'bytes','Cache-Control':'private, no-store',
      ...(partial?{'Content-Range':`bytes ${start}-${end}/${size}`}:{})
    });
    if (req.method==='HEAD') return res.end();
    const source=file.createReadStream({start,end,highWaterMark:res.pace?16384:65536});
    if(res.pace)await pipeline(source,res.pace,res);
    else await pipeline(source,res);
  } catch (e) {
    if (!res.headersSent && !res.destroyed) res.writeHead(e.code==='ENOENT'?404:500).end();
    else res.destroy();
  } finally {await file?.close().catch(()=>{});}
}

// ─────────────────────────────────────────────────────────────────────
// Panel de administración (HTML autocontenido). Se sirve en GET /admin.
// El dueño pega su access-token; las llamadas a /admin/api/* lo mandan
// como Bearer. Sin dependencias externas.
// ─────────────────────────────────────────────────────────────────────
// Panel /admin: ver admin-page.js (ADMIN_PAGE_HTML).
