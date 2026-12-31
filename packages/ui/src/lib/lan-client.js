/**
 * Cliente HTTP del servidor LAN de Electron.
 * Funciona desde desktop renderer (apuntando a 127.0.0.1:3939) y desde
 * la PWA en otro dispositivo (apuntando a la IP local del PC).
 *
 * El base URL se cachea en localStorage tras una verificación con /health.
 */

import { supabase } from './supabase.js';

const STORAGE_KEY = 'ritmiq:lan:baseUrl';
const TUNNEL_KEY = 'ritmiq:lan:tunnelUrl';       // endpoint desktop (túnel)
const SERVER_URL_KEY = 'ritmiq:lan:serverUrl';   // endpoint servidor 24/7 (túnel)
const SERVER_TOKEN_KEY = 'ritmiq:lan:serverToken'; // bearer del servidor 24/7
const TOKEN_KEY  = 'ritmiq:lan:accessToken';
const HEALTH = '/health';

const SUPABASE_URL = import.meta.env?.VITE_SUPABASE_URL ?? '';
const SUPABASE_ANON = import.meta.env?.VITE_SUPABASE_ANON_KEY ?? '';
// URL del servidor 24/7 por defecto (build-time). Hace que TODO cliente apunte
// al servidor central sin configuración manual. localStorage (poblado por
// tunnel_endpoints) tiene prioridad si existe, para permitir override dinámico.
const DEFAULT_SERVER_URL = (import.meta.env?.VITE_SERVER_URL ?? '').replace(/\/+$/, '');

// Dirección del MISMO servidor 24/7 en la red local (solo builds que la
// definen, p. ej. la app de Google TV). Si responde, se usa en lugar del túnel:
// primer byte ~10 ms en vez de ~600 ms y sin el límite de subida de casa. Si no
// responde (fuera de casa), se cae al túnel. Es el mismo host, así que el
// device_token del pareo sirve para ambas rutas.
const SERVER_LAN_URL = (import.meta.env?.VITE_SERVER_LAN_URL ?? '').replace(/\/+$/, '');
let serverLanOk = false;
let serverLanProbe = null;

/** Comprueba si el servidor responde por la red local (timeout corto). */
export function probeServerLan() {
  if (!SERVER_LAN_URL || typeof fetch === 'undefined') return Promise.resolve(false);
  if (serverLanProbe) return serverLanProbe;
  const ac = new AbortController();
  const t = setTimeout(() => ac.abort(), 1200);
  serverLanProbe = fetch(`${SERVER_LAN_URL}${HEALTH}`, { signal: ac.signal, cache: 'no-store' })
    .then((r) => r.ok)
    .catch(() => false)
    .then((ok) => {
      clearTimeout(t);
      if (ok !== serverLanOk) {
        serverLanOk = ok;
        try { window.dispatchEvent(new Event('ritmiq:server-mode-changed')); } catch {}
      }
      serverLanProbe = null;
      return ok;
    });
  return serverLanProbe;
}

if (SERVER_LAN_URL && typeof window !== 'undefined') {
  probeServerLan();
  window.addEventListener('online', () => { probeServerLan(); });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') probeServerLan();
  });
  setInterval(() => { probeServerLan(); }, 60_000);
}

/**
 * Cache de URLs firmadas por la Edge `sign-stream`. Las firmas tienen TTL
 * 5 min; mantenemos en cache `expiresAt - 30s` para no servir URLs que
 * podrían caducar mid-stream. Refresca solo cuando faltan <30s.
 *
 * @type {Map<string, { url: string, expiresAt: number }>}
 */
const signedCache = new Map();
const REFRESH_BUFFER_SEC = 30;

/**
 * Pide a la Edge Function `sign-stream` una URL firmada para `/stream/<trackId>`.
 * Centraliza autorización: Supabase valida el JWT y RLS verifica que el
 * track pertenezca al usuario. El LAN server solo valida la firma HMAC.
 *
 * Devuelve la URL completa lista para asignar a `<audio>.src`. Si la Edge
 * Function falla (Supabase caído, JWT caducado), devuelve null — el caller
 * debe manejar el error con UX apropiada.
 *
 * @param {string} trackId
 * @param {string} lanBaseUrl  Base URL del LAN server (LAN o Tunnel).
 * @returns {Promise<string|null>}
 */
function saveGrant(session,base,track,video,grant) {
  const {exp,sig,yt,replay}=grant??{};
  const now=Math.floor(Date.now()/1000);
  if(yt!==video || !Number.isSafeInteger(exp)||exp<=now||exp>now+360||!/^[\w-]{43}$/.test(sig))return null;
  const url=`${base}/stream/${encodeURIComponent(track)}?${new URLSearchParams({exp,sig,yt})}${replay==='aac'?'&replay=aac':''}`;
  if(signedCache.size>=128)signedCache.delete(signedCache.keys().next().value);
  signedCache.set(JSON.stringify([session.user.id,base,track,video]),{url,expiresAt:exp});
  return url;
}

export async function primeTickets(tracks,base) {
  if(base!=='https://ritmiq.org')return;
  const {data:{session}}=await supabase.auth.getSession();
  if(!session)return;
  const items=tracks.filter(t=>t?.ytId&&!t.isDownloaded&&/^[\da-f-]{36}$/i.test(t.id))
    .map(t=>({track:t.id, video:t.ytId})).filter(({track,video})=>{
      const grant=signedCache.get(JSON.stringify([session.user.id,base,track,video]));
      return !grant || grant.expiresAt-Date.now()/1000<=REFRESH_BUFFER_SEC;
    }).slice(0,3);
  if(items.length<2)return;
  try{
    const response=await fetch(`${base}/v2/tickets`,{
      method:'POST',redirect:'error',signal:AbortSignal.timeout(3500),
      headers:{'Content-Type':'application/json',Authorization:`Bearer ${session.access_token}`},
      body:JSON.stringify({items}),
    });
    if(!response.ok)return;
    const {tickets}=await response.json();
    if(tickets?.length===items.length)items.forEach(({track,video},i)=>saveGrant(session,base,track,video,tickets[i]));
  }catch{ /* The ordinary single-track route remains available. */ }
}

export async function getSignedStreamUrl(trackId, lanBaseUrl, video) {
  if (!trackId || !lanBaseUrl) return null;
  const { data: { session } } = await supabase.auth.getSession();
  if (!session) return null;
  const key=JSON.stringify([session.user.id,lanBaseUrl,trackId,video]);

  // Cache hit (si queda margen razonable).
  const cached = signedCache.get(key);
  const now = Math.floor(Date.now() / 1000);
  if (cached && cached.expiresAt - now > REFRESH_BUFFER_SEC) {
    return cached.url;
  }

  if (video && (lanBaseUrl === 'https://ritmiq.org' || (SERVER_LAN_URL && lanBaseUrl === SERVER_LAN_URL))) {
    try {
      const r=await fetch('https://ritmiq.org/v2/ticket',{
        method:'POST',redirect:'error',signal:AbortSignal.timeout(3500),
        headers:{'Content-Type':'application/json',Authorization:`Bearer ${session.access_token}`},
        body:JSON.stringify({track:trackId,video}),
      });
      if(r.ok){
        const url=saveGrant(session,lanBaseUrl,trackId,video,await r.json());
        if(url)return url;
      }
    }catch{ /* Existing deployments can still use sign-stream. */ }
  }
  if (!SUPABASE_URL) {
    console.warn('[lan-client] sign-stream: VITE_SUPABASE_URL no configurado');
    return null;
  }
  try {
    const r = await fetch(`${SUPABASE_URL}/functions/v1/sign-stream`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${session.access_token}`,
        apikey: SUPABASE_ANON,
      },
      body: JSON.stringify({
        trackId,
        lanBaseUrl,
      }),
    });
    if (!r.ok) {
      // 404: RLS bloqueó (track no es del user) o no existe.
      // 401: JWT inválido/caducado.
      console.warn(`[lan-client] sign-stream falló ${r.status} para ${trackId}`);
      return null;
    }
    const { url, expiresAt } = await r.json();
    if (signedCache.size>=128) signedCache.delete(signedCache.keys().next().value);
    signedCache.set(key, { url, expiresAt });
    return url;
  } catch (err) {
    console.warn('[lan-client] sign-stream error:', err?.message);
    return null;
  }
}

/** Limpia el cache de firmas (al cambiar de sesión). */
export function clearSignedStreamCache() {
  signedCache.clear();
}

/** @returns {string|null} */
export function getLanBaseUrlSync() {
  try { return localStorage.getItem(STORAGE_KEY); }
  catch { return null; }
}

/** @param {string|null} url */
export function setLanBaseUrl(url) {
  try {
    if (url) localStorage.setItem(STORAGE_KEY, url);
    else localStorage.removeItem(STORAGE_KEY);
  } catch {}
}

/** URL del tunnel Cloudflare (para acceso fuera de LAN). */
export function getTunnelUrlSync() {
  try { return localStorage.getItem(TUNNEL_KEY); } catch { return null; }
}

/** @param {string|null} url */
export function setTunnelUrl(url) {
  try {
    if (url) localStorage.setItem(TUNNEL_KEY, url);
    else localStorage.removeItem(TUNNEL_KEY);
  } catch {}
}

/** URL pública del SERVIDOR 24/7 (endpoint kind='server'). */
export function getServerUrlSync() {
  if (serverLanOk && SERVER_LAN_URL) return SERVER_LAN_URL;
  try {
    const stored = localStorage.getItem(SERVER_URL_KEY);
    if (stored) return stored;
  } catch { /* ignore */ }
  // Fallback al servidor por defecto del build (VITE_SERVER_URL).
  return DEFAULT_SERVER_URL || null;
}
/** Dirección LAN del servidor si responde ahora (app de TV en casa); si no, null. */
export function getServerLanUrlSync() {
  return serverLanOk && SERVER_LAN_URL ? SERVER_LAN_URL : null;
}

/** @param {string|null} url */
export function setServerUrl(url) {
  try {
    if (url) localStorage.setItem(SERVER_URL_KEY, url);
    else localStorage.removeItem(SERVER_URL_KEY);
  } catch {}
}
/** Bearer token del servidor 24/7 (puede diferir del desktop). */
export function getServerTokenSync() {
  try { return localStorage.getItem(SERVER_TOKEN_KEY); } catch { return null; }
}
/** @param {string|null} token */
export function setServerToken(token) {
  try {
    if (token) localStorage.setItem(SERVER_TOKEN_KEY, token);
    else localStorage.removeItem(SERVER_TOKEN_KEY);
  } catch {}
}

/**
 * Token Bearer para autenticarse contra el LAN server.
 *
 * Modelo Y: PRIORIZA device_token (clave `ritmiq:device:token`, emitido
 * tras pareo). Solo cae al access_token legacy (clave `ritmiq:lan:accessToken`)
 * cuando NO hay device_token — tipico de PWAs pre-pareo o herramientas
 * internas que copian-pegan el access-token del owner.
 */
export function getAccessTokenSync() {
  try {
    const deviceToken = localStorage.getItem('ritmiq:device:token');
    if (deviceToken) return deviceToken;
    return localStorage.getItem(TOKEN_KEY);
  } catch { return null; }
}

/** @param {string|null} token */
export function setAccessToken(token) {
  try {
    if (token) localStorage.setItem(TOKEN_KEY, token);
    else localStorage.removeItem(TOKEN_KEY);
  } catch {}
}

/**
 * Construye headers `Authorization: Bearer <token>` si hay token guardado.
 * Útil para llamadas vía `fetch()` (no para `<audio>` que no soporta headers).
 */
export function tokenFor(base) {
  if (!globalThis.window?.ritmiq) return getAccessTokenSync();
  try {
    const origin = new URL(base).origin;
    if (origin === getLanBaseUrlSync() && /^http:\/\/127\.0\.0\.1:\d+$/.test(origin)) {
      return localStorage.getItem(TOKEN_KEY);
    }
    if (origin === getServerUrlSync() && origin.startsWith('https://')) {
      return localStorage.getItem('ritmiq:device:token') || getServerTokenSync();
    }
  } catch { /* No credentials for an unknown destination. */ }
  return null;
}

export function authHeaders(base = preferredBase()) {
  const t = tokenFor(base);
  return t ? { Authorization: `Bearer ${t}` } : {};
}

/**
 * Añade el token como query string a una URL. Necesario para que el
 * `<audio>` element pueda autenticarse (no permite headers custom).
 * @param {string} url
 */
export function withTokenInUrl(url) {
  const t = tokenFor(url);
  if (!t || !url) return url;
  const sep = url.includes('?') ? '&' : '?';
  return `${url}${sep}token=${encodeURIComponent(t)}`;
}

/**
 * Verifica que un base URL responde correctamente al endpoint /health.
 * @param {string} baseUrl
 * @param {number} [timeoutMs]
 * @returns {Promise<boolean>}
 */
export async function pingLan(baseUrl, timeoutMs = 1500) {
  if (!baseUrl) return false;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    // /health es público, no requiere token. Lo usamos como sanity check.
    const res = await fetch(`${baseUrl.replace(/\/$/, '')}${HEALTH}`, {
      signal: ctrl.signal,
    });
    if (!res.ok) return false;
    const data = await res.json();
    return data?.ok === true && data?.service === 'ritmiq';
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Devuelve el primer base URL alcanzable en este orden:
 *   1. LAN local (rápido, mismas red)
 *   2. Cloudflare Tunnel (lento, funciona desde cualquier red)
 * @returns {Promise<string|null>}
 */
export async function getReachableLanBaseUrl() {
  const lan = getLanBaseUrlSync();
  const tunnel = getTunnelUrlSync();
  const server = getServerUrlSync();
  const mode = readServerModeSync();

  // Candidatos ordenados según el modo de conexión. Por defecto ('auto'/
  // 'prefer-server') el SERVIDOR 24/7 va primero (tiene cookies + yt-dlp);
  // en 'prefer-desktop' prioriza LAN/túnel del desktop. Antes esta función
  // NO incluía el servidor 24/7 → las descargas caían a Edge Functions (que
  // YouTube bloquea con 502 "descargas desde la nube"). Este es el fix.
  const ordered = mode === 'prefer-desktop'
    ? [[lan, 1500], [tunnel, 3000], [server, 3000]]
    : [[server, 3000], [lan, 1500], [tunnel, 3000]];

  for (const [url, timeout] of ordered) {
    if (url && (await pingLan(url, timeout))) return url;
  }
  return null;
}

/**
 * Auto-detección al iniciar la PWA: si la app fue cargada desde una IP de
 * LAN (ej. http://192.168.68.114:5173) probamos automáticamente el mismo
 * host en puerto 3939 (donde corre el LAN server de Electron).
 *
 * Si responde, guardamos la URL para que streaming/búsqueda funcionen sin
 * configuración manual. No se ejecuta en localhost ni en HTTPS público.
 *
 * @returns {Promise<string|null>}
 */
export async function autoDetectLanFromHost() {
  if (typeof window === 'undefined') return null;
  const cached = getLanBaseUrlSync();
  if (cached && (await pingLan(cached))) return cached;

  const host = window.location.hostname;
  if (!host) return null;
  if (host === '127.0.0.1' || host === 'localhost') return null;

  const isPrivateIp = /^(10\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.)/.test(host);
  const isMdns = host.endsWith('.local');
  if (!isPrivateIp && !isMdns) return null;

  const candidate = `${window.location.protocol}//${host}:3939`;
  if (await pingLan(candidate)) {
    setLanBaseUrl(candidate);
    return candidate;
  }
  return null;
}

/**
 * Lee el serverMode de forma síncrona desde localStorage (sin importar el
 * store para evitar ciclos). Default 'auto' = servidor primero.
 */
function readServerModeSync() {
  try {
    const raw = localStorage.getItem('ritmiq.settings.v1');
    if (raw) {
      const mode = JSON.parse(raw).serverMode;
      if (mode) return mode;
    }
  } catch {}
  return 'auto';
}

/**
 * Resuelve el base URL preferido para requests directos (search, prewarm,
 * shared-cache-check) de forma SÍNCRONA. Alinea la prioridad con el modo de
 * conexión: por defecto ('auto'/'prefer-server') el SERVIDOR 24/7 va primero,
 * porque es el host principal donde vive el caché optimizado. En
 * 'prefer-desktop' prioriza LAN/túnel del desktop.
 *
 * Si necesitas el que efectivamente responde con `pingLan`, usa
 * `getReachableLanBaseUrl` (asíncrono, con health-check).
 */
function preferredBase() {
  const lan = getLanBaseUrlSync();
  const desktop = getTunnelUrlSync();
  const server = getServerUrlSync();
  const mode = readServerModeSync();
  if (mode === 'prefer-desktop') {
    return lan || desktop || server || null;
  }
  // 'auto' (default), 'prefer-server', 'fastest': servidor primero.
  return server || lan || desktop || null;
}

/**
 * Búsqueda de YouTube vía LAN o tunnel.
 * @param {string} query
 */
export async function lanSearch(query) {
  const base = preferredBase();
  if (!base) throw new Error('LAN/Tunnel no configurado');
  const r = await fetch(`${base}/yt/search?q=${encodeURIComponent(query)}`, {
    headers: authHeaders(),
  });
  if (!r.ok) throw new Error(`LAN search ${r.status}`);
  const j = await r.json();
  return j.items ?? [];
}

/**
 * Metadata de un video por URL/ID.
 * @param {string} idOrUrl
 */
export async function lanMetadata(idOrUrl) {
  const base = preferredBase();
  if (!base) throw new Error('LAN/Tunnel no configurado');
  const r = await fetch(`${base}/yt/metadata?q=${encodeURIComponent(idOrUrl)}`, {
    headers: authHeaders(),
  });
  if (!r.ok) throw new Error(`LAN metadata ${r.status}`);
  return r.json();
}

/**
 * URL del stream de un track con el token incluido (para `<audio>`).
 * @param {string} trackId
 * @returns {string|null}
 */
export function lanStreamUrl(trackId) {
  const base = preferredBase();
  if (!base) return null;
  return withTokenInUrl(`${base}/stream/${encodeURIComponent(trackId)}`);
}

/**
 * Pre-calienta el cache de stream URL. Dedupe en cliente: cada ytId se
 * prewarmea como máximo una vez por sesión (5 min) para no encolar yt-dlp
 * múltiples veces si el usuario toca el mismo resultado varias veces.
 * @param {string} ytId
 */
const prewarmedAt = new Map();
const PREWARM_DEDUP_MS = 5 * 60 * 1000;
/**
 * @param {string} ytId
 * @param {{ download?: boolean, wait?: boolean, timeoutMs?: number }} [opts]
 *   download=true descarga el m4a completo en el servidor (permanente, play
 *   instantáneo). Úsalo solo para el resultado más probable (top-1).
 *   wait=true ESPERA (await) a que el servidor resuelva la URL antes de
 *   resolver la promesa — úsalo justo antes de reproducir en móvil para que
 *   el primer byte de iOS no tarde y aborte. timeoutMs acota la espera.
 * @returns {Promise<void>} resuelve cuando el prewarm termina (o timeout).
 */
export function prewarmStream(ytId, opts = {}) {
  const base = preferredBase();
  if (!base || !ytId) return Promise.resolve();
  const now = Date.now();
  // El modo wait NO comparte dedupe con el fire-and-forget: queremos poder
  // esperar la resolución aunque ya se haya lanzado un prewarm normal antes.
  const dedupKey = opts.wait ? `wait:${ytId}` : opts.download ? `dl:${ytId}` : ytId;
  const last = prewarmedAt.get(dedupKey);
  if (last && now - last < PREWARM_DEDUP_MS) return Promise.resolve();
  prewarmedAt.set(dedupKey, now);
  const dl = opts.download ? '&download=1' : '';
  const wait = opts.wait ? '&wait=1' : '';
  const ctrl = opts.wait ? new AbortController() : null;
  let timer = null;
  if (ctrl && opts.timeoutMs) timer = setTimeout(() => ctrl.abort(), opts.timeoutMs);
  return fetch(`${base}/yt/prewarm?q=${encodeURIComponent(ytId)}${dl}${wait}`, {
    headers: authHeaders(),
    signal: ctrl?.signal,
  }).catch(() => {}).finally(() => { if (timer) clearTimeout(timer); });
}

/**
 * Bulk-check de ytIds contra el cache `shared_audio` del desktop.
 * Devuelve un Set con los ytIds que estan en cache (reproducibles al
 * instante sin yt-dlp).
 *
 * Cache de sesion: cada ytId queda 60s para no spamear el endpoint en
 * busquedas repetidas (el user buscando "creep" cinco veces no genera
 * cinco round-trips). Cap a 100 ids por request (mismo cap server-side).
 *
 * Si no hay desktop alcanzable, devuelve Set vacio sin error.
 *
 * @param {string[]} ytIds
 * @returns {Promise<Set<string>>}
 */
const sharedCacheState = new Map(); // ytId -> { cached: boolean, at: number }
const SHARED_CACHE_TTL_MS = 60 * 1000;
export async function checkSharedCache(ytIds) {
  if (!Array.isArray(ytIds) || ytIds.length === 0) return new Set();
  const base = preferredBase();
  if (!base) return new Set();

  const now = Date.now();
  const known = new Set();
  const unknown = [];
  for (const id of ytIds) {
    if (!id) continue;
    const hit = sharedCacheState.get(id);
    if (hit && now - hit.at < SHARED_CACHE_TTL_MS) {
      if (hit.cached) known.add(id);
    } else {
      unknown.push(id);
    }
  }
  if (unknown.length === 0) return known;

  // Cap a 100 — coincide con el server-side cap. Si la PWA pidiera mas
  // (raro), tomamos los primeros 100 y descartamos el resto.
  const batch = unknown.slice(0, 100);
  try {
    const r = await fetch(
      `${base}/shared-cache/check?yt=${batch.map(encodeURIComponent).join(',')}`,
      { headers: authHeaders() }
    );
    if (!r.ok) return known;
    const body = await r.json();
    const cachedSet = new Set(body?.cached ?? []);
    // Persiste resultados (hits y misses) en el cache local de sesion.
    for (const id of batch) {
      const isCached = cachedSet.has(id);
      sharedCacheState.set(id, { cached: isCached, at: now });
      if (isCached) known.add(id);
    }
    return known;
  } catch {
    return known;
  }
}

// ─── CONTEXTO HISTÓRICO: fetchDirectStreamUrl ───────────────────────────
// Helper que pedía al lan-server la URL firmada directa de googlevideo
// para pasarla a `<audio>.src` y bypassear el proxy del Tunnel.
// Eliminado tras confirmar que googlevideo IP-locked rechaza la IP del
// iPhone con 403. El fallback al proxy duplica round-trips → peor latencia.
// Si en el futuro hay un mecanismo de re-firma de URL o se conecta por
// el mismo IP-mesh (Tailscale), reintroducir desde git history.
// ────────────────────────────────────────────────────────────────────────

/**
 * Keep-alive del Cloudflare Tunnel para evitar el cold start (~1-3s) que
 * sufre el primer request cuando el túnel ha estado idle. Hace un ping a
 * /health cada 45s mientras la PWA esté abierta. Solo se activa cuando hay
 * Tunnel configurado (no LAN local, que no necesita keep-alive).
 *
 * @returns {() => void} función para detener el keep-alive.
 */
export function startTunnelKeepalive() {
  if (typeof window === 'undefined') return () => {};
  let stopped = false;
  const tick = async () => {
    if (stopped) return;
    // Calienta el host que se usará realmente. Con 'auto' (default) el host
    // primario es el SERVIDOR 24/7 vía túnel; también calienta el túnel del
    // desktop si está. LAN local no necesita keep-alive.
    const server = getServerUrlSync();
    const tunnel = getTunnelUrlSync();
    const onLan = !!getLanBaseUrlSync();
    const targets = [];
    if (server) targets.push(server);
    if (tunnel && !onLan) targets.push(tunnel);
    await Promise.all(targets.map((base) =>
      fetch(`${base.replace(/\/$/, '')}/health`, {
        cache: 'no-store',
      }).catch(() => {})
    ));
  };
  // Primer ping inmediato para calentar el túnel al arrancar la PWA.
  tick();
  const id = setInterval(tick, 45_000);
  // También un ping al recuperar foco — iOS pausa timers en background.
  const onVisible = () => { if (document.visibilityState === 'visible') tick(); };
  document.addEventListener('visibilitychange', onVisible);
  return () => {
    stopped = true;
    clearInterval(id);
    document.removeEventListener('visibilitychange', onVisible);
  };
}

/** ¿Hay algún servidor disponible (24/7, PC por LAN o túnel)? */
export function hasServerSync() {
  return !!preferredBase();
}

/**
 * Obtiene los datos de una playlist pública de Spotify vía LAN/Tunnel.
 * @param {string} spotifyUrl
 */
export async function lanSpotifyPlaylist(spotifyUrl) {
  const base = preferredBase();
  if (!base) throw new Error('LAN/Tunnel no configurado');
  const r = await fetch(`${base}/spotify/playlist?url=${encodeURIComponent(spotifyUrl)}`, {
    headers: authHeaders(),
  });
  if (!r.ok) {
    const j = await r.json().catch(() => ({}));
    throw new Error(j.error ?? `LAN spotify ${r.status}`);
  }
  return r.json();
}

/**
 * Portadas: pide al servidor identificar canciones (art-resolver). Devuelve
 * lo que ya conoce (`known`, por ytId) o null si no hay servidor.
 * @param {Array<{ ytId: string, title?: string, artist?: string, durationSeconds?: number|null }>} items
 * @param {{ priority?: boolean }} [opts]
 */
export async function artResolve(items, opts = {}) {
  const base = preferredBase();
  if (!base || !items.length) return null;
  try {
    const r = await fetch(`${base}/art/resolve`, {
      method: 'POST',
      headers: { ...authHeaders(), 'Content-Type': 'application/json' },
      body: JSON.stringify({ items, priority: !!opts.priority }),
    });
    if (!r.ok) return null;
    return await r.json();
  } catch { return null; }
}

/**
 * "Buscar portada": candidatos (iTunes/Deezer) para una canción.
 * @param {{ title: string, artist?: string, durationSeconds?: number|null }} t
 */
export async function artCandidates(t) {
  const base = preferredBase();
  if (!base) throw new Error('Sin servidor disponible');
  const qs = new URLSearchParams({ title: t.title ?? '', artist: t.artist ?? '' });
  if (t.durationSeconds) qs.set('duration', String(Math.round(t.durationSeconds)));
  const r = await fetch(`${base}/art/candidates?${qs}`, { headers: authHeaders() });
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  return r.json();
}

/**
 * Letras: pide al servidor una versión sincronizada con el audio de este
 * vídeo (subtítulos de YouTube / Whisper). Responde enseguida; el resultado
 * aparece en Supabase `track_lyrics`.
 * @param {{ ytId: string, title: string, artist: string, durationSeconds: number|null, lrc: object }} body
 */
export async function lyricsSyncRequest(body) {
  const base = preferredBase();
  if (!base) return null;
  const r = await fetch(`${base}/lyrics/sync`, {
    method: 'POST',
    headers: { ...authHeaders(), 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return r.ok ? r.json() : null;
}
