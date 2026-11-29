/**
 * Wrapper Node.js para `yt-dlp`. Sólo se usa desde el proceso main de Electron.
 * Asume que el binario `yt-dlp` está en el PATH del sistema. En releases
 * empaquetaremos el binario como recurso de Electron.
 *
 * @module @ritmiq/yt/ytdlp
 */

import { spawn } from 'node:child_process';

/**
 * @typedef {Object} YtMetadata
 * @property {string} id
 * @property {string} title
 * @property {string|null} uploader
 * @property {number|null} duration
 * @property {string|null} thumbnail
 */

/**
 * @typedef {Object} YtDlpOpts
 * @property {string} [binary]    Path al binario yt-dlp. Default: 'yt-dlp'.
 * @property {string} [cookiesFromBrowser]  Si se pasa, añade
 *   `--cookies-from-browser <valor>`. Imprescindible para esquivar el bot
 *   check "Sign in to confirm you're not a bot" que YouTube aplica al
 *   cliente web por defecto desde 2024. **Si `cookiesFile` también está
 *   set, este se ignora** (cookiesFile es más rápido).
 * @property {string} [cookiesFile]  Path a archivo Netscape de cookies
 *   pre-exportado. Evita re-extraer cookies del navegador en cada llamada
 *   (~200-500ms ahorrados). Tiene prioridad sobre `cookiesFromBrowser`.
 * @property {string} [jsRuntime]  Si se pasa, añade `--js-runtimes <valor>`
 *   (p.ej. `'node:/usr/bin/node'` o `'deno'`). **Imprescindible desde
 *   yt-dlp 2025** para resolver signature/n challenges; sin runtime JS,
 *   YouTube devuelve solo storyboards. Auto-detectable con
 *   `detectJsRuntime()` de `main/cookies-detect.js`.
 * @property {boolean} [preferM4a]  Si `true`, selector restrictivo m4a-first
 *   (necesario para PWA iOS Safari). Default `false` — usa `bestaudio` puro,
 *   más permisivo: Electron/Chromium reproduce opus/webm sin problema.
 * @property {string} [cacheDir]  Path persistente para `--cache-dir`. yt-dlp
 *   cachea aquí player.js, JS solvers, etc. Pinneándolo al userData de la
 *   app evita re-descargarlo cada vez que el AppImage monta en una ruta
 *   /tmp distinta. Ahorra 300-1000ms a partir de la 2ª llamada.
 */

/**
 * Ejecuta yt-dlp y devuelve stdout como string.
 * @param {string[]} args
 * @param {YtDlpOpts} [opts]
 * @returns {Promise<string>}
 */
/* ── Sesión de YouTube limitada (rate-limit por cookies) ──────────────
 * Si YouTube limita la sesión de las cookies ("The current session has been
 * rate-limited by YouTube for up to an hour"), TODO falla con "Video
 * unavailable" aunque sin cookies funcione. Al detectarlo: 60 min sin cookies
 * y se reintenta la llamada sin ellas. Antes se marcaba la canción como no
 * disponible para siempre. */
const COOKIE_COOLDOWN_MS = 60 * 60_000;
let cookieCooldownUntil = 0;

/** ¿El error es la sesión limitada (no un vídeo realmente no disponible)? */
export function isSessionRateLimited(msg) {
  return /rate-limited|current session has been|try again later/i.test(String(msg ?? ''));
}
/** Estado del enfriamiento (para logs/admin). */
export function cookieCooldownInfo() {
  return { active: Date.now() < cookieCooldownUntil, until: cookieCooldownUntil };
}
const hasCookies = (o) => !!(o?.cookiesFile || o?.cookiesFromBrowser);
const withoutCookies = (o) => ({ ...(o ?? {}), cookiesFile: undefined, cookiesFromBrowser: undefined });

/**
 * Ejecuta `fn(opts)` respetando el enfriamiento; si falla por sesión limitada
 * con cookies, activa el enfriamiento y repite sin cookies.
 * @template T
 * @param {(o: any) => Promise<T>} fn
 * @param {any} opts
 * @returns {Promise<T>}
 */
async function withCookieFallback(fn, opts) {
  const cooling = Date.now() < cookieCooldownUntil;
  const first = cooling ? withoutCookies(opts) : opts;
  try {
    return await fn(first);
  } catch (err) {
    const msg = `${err?.message ?? ''} ${err?.detail ?? ''}`;
    if (!cooling && hasCookies(opts) && isSessionRateLimited(msg)) {
      cookieCooldownUntil = Date.now() + COOKIE_COOLDOWN_MS;
      console.warn('[yt-dlp] YouTube limitó la sesión de las cookies: 60 min sin cookies');
      return fn(withoutCookies(opts));
    }
    throw err;
  }
}

function run(args, opts = {}) {
  const bin = opts.binary ?? 'yt-dlp';
  const child = spawn(bin, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  let stdout = '';
  let stderr = '';
  const promise = new Promise((resolve, reject) => {
    child.stdout.on('data', (b) => (stdout += b.toString()));
    child.stderr.on('data', (b) => (stderr += b.toString()));
    child.on('error', reject);
    child.on('close', (code, signal) => {
      if (signal === 'SIGTERM' || signal === 'SIGKILL') {
        reject(new Error(`yt-dlp killed (${signal})`));
        return;
      }
      if (code === 0) resolve(stdout);
      else reject(new Error(`yt-dlp exited ${code}: ${stderr}`));
    });
  });
  // Exponer el handle del proceso para poder matarlo si se cancela.
  promise.kill = () => { try { child.kill('SIGTERM'); } catch {} };
  return promise;
}

/**
 * Resuelve la URL directa del stream de audio (no descarga).
 *
 * Prefiere m4a/AAC porque iOS Safari NO puede decodificar opus/webm.
 * Selector: m4a → mp4 → cualquier audio AAC → fallback a bestaudio.
 *
 * @param {string} youtubeIdOrUrl
 * @param {YtDlpOpts} [opts]
 * @returns {Promise<string>}
 */
// Cache a nivel proceso del player_client que resolvió por última vez. Se
// prueba primero en la siguiente resolución para no repagar clients fallidos.
let winningClient = null;
export async function getStreamUrl(youtubeIdOrUrl, opts) {
  return withCookieFallback((o) => getStreamUrlOnce(youtubeIdOrUrl, o), opts);
}

async function getStreamUrlOnce(youtubeIdOrUrl, opts) {
  const url = normalizeUrl(youtubeIdOrUrl);
  // Selector m4a-first (para PWA iOS) o bestaudio puro (Electron/Chromium).
  // En Electron usamos `bestaudio` porque Chromium decodifica opus/webm
  // sin drama, y el selector m4a-first falla con "Requested format is not
  // available" en clients alternativos que necesitamos para evadir bot check.
  const fmt = opts?.preferM4a
    ? 'bestaudio[ext=m4a]/bestaudio[ext=mp4]/bestaudio[acodec^=mp4a]/bestaudio'
    : 'bestaudio';
  // Preferir cookies-file (instantáneo) sobre cookies-from-browser
  // (lento: 200-500ms por re-extracción).
  const cookieArgs = opts?.cookiesFile
    ? ['--cookies', opts.cookiesFile]
    : opts?.cookiesFromBrowser
      ? ['--cookies-from-browser', opts.cookiesFromBrowser]
      : [];
  const jsRuntimeArgs = opts?.jsRuntime
    ? ['--js-runtimes', opts.jsRuntime]
    : [];
  const cacheArgs = opts?.cacheDir ? ['--cache-dir', opts.cacheDir] : [];
  const baseArgs = [
    '-g',
    '--no-playlist',
    '--no-warnings',
    '--no-check-certificates',
    '--skip-download',
    // Tier 1 speed flags — ver `docs/playback-troubleshooting.md`.
    // NOTA: yt-dlp NO acepta `--lazy-extractors` (extractors ya son lazy
    // por defecto desde hace años). No reintroducir.
    '--no-mark-watched',     // ~50ms — no llamamos a YouTube de vuelta
    ...cacheArgs,            // cache persistente de player.js / JS solvers
    ...jsRuntimeArgs,
  ];

  /**
   * @param {string} f
   * @param {string|null} client
   * @param {boolean} useCookies  Si false, omite cookies aunque estén
   *   configuradas. Necesario para clients sin soporte de cookies
   *   (android_vr) que yt-dlp salta silenciosamente cuando hay `--cookies-from-browser`.
   */
  const build = (f, client, useCookies = true) => {
    const a = ['-f', f, ...baseArgs];
    if (useCookies) a.push(...cookieArgs);
    // `skip=dash,hls` evita parsear manifests alternativos (sólo nos
    // interesa audio progresivo). Combinable con player_client en la
    // misma flag `--extractor-args` separando con `;`.
    const xargs = client
      ? `youtube:player_client=${client};skip=dash,hls`
      : 'youtube:skip=dash,hls';
    a.push('--extractor-args', xargs);
    a.push(url);
    return a;
  };

  // ═════════════════════════════════════════════════════════════════════
  // CASCADA DE PLAYER_CLIENTS — Anti-bot + signature solving (2025+)
  // ═════════════════════════════════════════════════════════════════════
  //
  // ⚠️ MANTENIMIENTO: si la reproducción se rompe con uno de estos errores,
  // REVISA ESTA CASCADA antes de tocar otra cosa:
  //
  //   • "Requested format is not available" (incluso con -f bestaudio)
  //   • "Signature solving failed" / "n challenge solving failed"
  //   • "Sign in to confirm you're not a bot"
  //   • "Only images are available for download" (solo storyboards)
  //   • "Skipping client X since it does not support cookies"
  //
  // ── Por qué esta orden (2026-05) ─────────────────────────────────────
  //
  // yt-dlp 2025+ exige un runtime JavaScript (Deno o Node) para resolver
  // las firmas cifradas de URL de YouTube. Sin runtime JS, la mayoría de
  // clients devuelven SOLO storyboards (imágenes).
  //
  // PARADOJA CRÍTICA descubierta empíricamente:
  //   • CON cookies + cliente "android_vr" → yt-dlp salta android_vr
  //     porque "no soporta cookies", cae a clients web → fallan sin JS.
  //   • SIN cookies + cliente "android_vr" → YouTube devuelve 429 / bot check.
  //   • CON cookies + JS runtime + cliente normal → ✅ FUNCIONA.
  //
  // Por eso la estrategia óptima cambia según haya o no JS runtime:
  //
  //   A. SI hay JS runtime (deno o node): usar clients normales
  //      (default/web_safari/tv_embedded/mweb) CON cookies. Pueden
  //      resolver signatures → URLs reales de googlevideo.
  //
  //   B. SI NO hay JS runtime: caer a `android_vr` / `ios_music` SIN
  //      cookies. Es el único path que no requiere signature solving.
  //      Menos fiable porque YouTube puede tirar 429 sin cookies, pero
  //      es el último recurso.
  //
  // ── Diagnóstico cuando algo falle ─────────────────────────────────────
  //
  //   1. Verifica versión yt-dlp (debe ser < 30 días):
  //      $ <bin> --version
  //
  //   2. Replicar exactamente lo que hace la app (con JS runtime):
  //      $ <bin> --cookies-from-browser firefox \
  //          --js-runtimes node:/usr/bin/node \
  //          --extractor-args "youtube:player_client=default" \
  //          -F "https://www.youtube.com/watch?v=<ID>"
  //
  //   3. Si "Skipping unsupported client X" o "Skipping client X since
  //      it does not support cookies" → mira la cascada y reordena.
  //
  // Ver `docs/playback-troubleshooting.md` para más planes (PO Token,
  // youtubei.js, etc.).
  //
  // ── Cascada actual ───────────────────────────────────────────────────
  const hasJs = Boolean(opts?.jsRuntime);
  const attempts = hasJs
    ? [
        // CON JS runtime: clients normales pueden resolver signatures.
        // Mantenemos cookies para esquivar bot check.
        { fmt, client: 'default',     useCookies: true  },
        { fmt, client: 'web_safari',  useCookies: true  },
        { fmt, client: 'mweb',        useCookies: true  },
        // Fallback final si lo de arriba falla por formato:
        { fmt: 'bestaudio', client: null, useCookies: true },
        // Último recurso sin cookies. (2026-10) Fuera de la cascada:
        // `tv_embedded` (yt-dlp lo eliminó en 2026.02) y `android_vr`
        // (YouTube devuelve 403 en todos sus formatos desde 2026.08.17).
        { fmt, client: 'ios_music',   useCookies: false },
      ]
    : [
        // SIN JS runtime: SOLO los clients que no necesitan signature solving.
        { fmt, client: 'ios_music',   useCookies: false },
        // Intento desesperado con cookies por si algún client raro funciona:
        { fmt, client: 'mweb',        useCookies: true  },
        { fmt: 'bestaudio', client: null, useCookies: true },
      ];

  // OPTIMIZACIÓN: probar PRIMERO el player_client que resolvió la última vez
  // (cacheado a nivel proceso). Evita repagar los clients que fallan al inicio
  // de la cascada (ahorra ~0.5-1.5s cuando `default` no es el ganador). El
  // orden completo se mantiene como fallback, así que no reduce la robustez.
  const ordered = winningClient
    ? [
        ...attempts.filter((a) => a.client === winningClient),
        ...attempts.filter((a) => a.client !== winningClient),
      ]
    : attempts;

  let lastErr;
  for (const a of ordered) {
    try {
      const out = await run(build(a.fmt, a.client, a.useCookies ?? true), opts);
      winningClient = a.client; // recordar el ganador para la próxima
      return out.trim().split('\n')[0];
    } catch (err) {
      lastErr = err;
      const msg = err?.message ?? '';
      // Fallo PERMANENTE del video: no tiene sentido reintentar la cascada de
      // 7 clients (~15s perdidos). Cortamos de inmediato con un error claro.
      // Sesión limitada: no es un vídeo no disponible (ver withCookieFallback).
      if (isSessionRateLimited(msg)) { const e = new Error('session_rate_limited'); e.detail = msg; throw e; }
      const permanent =
        /This video is unavailable/i.test(msg) ||
        /Video unavailable/i.test(msg) ||
        /Private video/i.test(msg) ||
        /has been removed/i.test(msg) ||
        /account.*terminated/i.test(msg) ||
        /removed by the uploader/i.test(msg) ||
        /not available in your country/i.test(msg) ||
        /members-only/i.test(msg);
      if (permanent) {
        const e = new Error('video_unavailable');
        e.permanent = true;
        throw e;
      }
      const retryable =
        /Requested format is not available/i.test(msg) ||
        /Sign in to confirm/i.test(msg) ||
        /player_client/i.test(msg) ||
        /This video is not available/i.test(msg) ||
        /Only images are available/i.test(msg) ||      // signature solving falló
        /Signature solving failed/i.test(msg) ||
        /n challenge/i.test(msg);
      if (!retryable) throw err;
    }
  }
  throw lastErr;
}

/**
 * Obtiene metadata sin descargar.
 * @param {string} youtubeIdOrUrl
 * @param {YtDlpOpts} [opts]
 * @returns {Promise<YtMetadata>}
 */
export async function getMetadata(youtubeIdOrUrl, opts) {
  return withCookieFallback((o) => getMetadataOnce(youtubeIdOrUrl, o), opts);
}

async function getMetadataOnce(youtubeIdOrUrl, opts) {
  const url = normalizeUrl(youtubeIdOrUrl);
  const args = [
    '-J',
    '--no-playlist',
    '--no-warnings',
    '--no-mark-watched',
    // Mismo orden que la cascada de getStreamUrl — ver comentario allí.
    // `skip=dash,hls` evita manifests alternativos (no los usamos).
    '--extractor-args', 'youtube:player_client=default,web_safari,mweb,tv_embedded,android_vr,ios_music;skip=dash,hls',
  ];
  if (opts?.cacheDir) args.push('--cache-dir', opts.cacheDir);
  if (opts?.jsRuntime) args.push('--js-runtimes', opts.jsRuntime);
  if (opts?.cookiesFile) args.push('--cookies', opts.cookiesFile);
  else if (opts?.cookiesFromBrowser) args.push('--cookies-from-browser', opts.cookiesFromBrowser);
  args.push(url);
  const out = await run(args, opts);
  const j = JSON.parse(out);
  return {
    id: j.id,
    title: j.title,
    uploader: j.uploader ?? null,
    duration: j.duration ?? null,
    thumbnail: pickThumb(j),
  };
}

/**
 * Búsqueda orgánica en YouTube usando `ytsearchN:<query>` de yt-dlp.
 * Devuelve metadata ligera (sin extraer streams, mucho más rápido).
 *
 * @param {string} query
 * @param {YtDlpOpts & { max?: number }} [opts]
 * @returns {Promise<YtMetadata[]>}
 */
export async function search(query, opts = {}) {
  const max = opts.max ?? 10;
  const out = await run(
    [
      `ytsearch${max}:${query}`,
      '--flat-playlist',
      '--dump-json',
      '--no-warnings',
      '--skip-download',
    ],
    opts
  );
  const lines = out.split('\n').map((l) => l.trim()).filter(Boolean);
  /** @type {YtMetadata[]} */
  const results = [];
  for (const line of lines) {
    try {
      const j = JSON.parse(line);
      results.push({
        id: j.id,
        title: j.title,
        uploader: j.uploader ?? j.channel ?? null,
        duration: j.duration ?? null,
        thumbnail: pickThumb(j),
      });
    } catch {
      /* ignorar líneas no-JSON */
    }
  }
  return results;
}

/** @param {any} j */
function pickThumb(j) {
  if (j.thumbnail) return j.thumbnail;
  const arr = j.thumbnails;
  if (Array.isArray(arr) && arr.length) {
    // mejor disponible
    return arr[arr.length - 1].url ?? null;
  }
  return null;
}

/**
 * Descarga el audio a un archivo.
 *
 * Para destino **m4a** (PWA/iOS + servidor) descarga el stream m4a NATIVO
 * (itag 140, AAC ~128kbps) DIRECTAMENTE, sin `-x`/ffmpeg → ~2.4x más rápido y
 * sin coste de CPU (medido: 4.9s vs 11.9s). Solo re-encoda como *fallback* si
 * el vídeo no tiene m4a nativo, o para destinos opus/mp3 (desktop Chromium).
 *
 * @param {string} youtubeIdOrUrl
 * @param {string} outputPath  Ruta sin extensión (yt-dlp añade .m4a/.opus)
 * @param {YtDlpOpts & { format?: 'opus'|'m4a'|'mp3', onProgress?: (pct: number) => void }} [opts]
 * @returns {Promise<void>}
 */
export async function downloadAudio(youtubeIdOrUrl, outputPath, opts = {}) {
  return withCookieFallback((o) => downloadAudioOnce(youtubeIdOrUrl, outputPath, o), opts);
}

async function downloadAudioOnce(youtubeIdOrUrl, outputPath, opts = {}) {
  const url = normalizeUrl(youtubeIdOrUrl);
  const fmt = opts.format ?? 'opus';

  // Cascada de player_clients con REINTENTO. Antes se pasaban todos los
  // clients en una sola invocación (`player_client=default,web_safari,...`),
  // pero si el primero daba 403 en la descarga de bytes (firma caducada / PO
  // token) yt-dlp NO reintentaba con otro → la descarga fallaba aunque la
  // reproducción (getStreamUrl, que sí cascada) funcionara. Ahora probamos
  // client por client hasta que uno complete la descarga (mismo enfoque que
  // getStreamUrl). Los player-clients "unavailable" cortan de inmediato.
  const CLIENTS = ['default', 'web_safari', 'mweb', 'tv_embedded', 'android_vr', 'ios_music'];
  let lastErr;
  for (const client of CLIENTS) {
    try {
      await runDownloadOnce(youtubeIdOrUrl, outputPath, { ...opts, fmt, url, client });
      return; // descarga OK
    } catch (err) {
      lastErr = err;
      const msg = err?.message ?? '';
      if (isSessionRateLimited(msg)) { const e = new Error('session_rate_limited'); e.detail = msg; throw e; }
      // Video permanentemente no disponible: no probar más clients.
      if (/video is unavailable|Video unavailable|Private video|has been removed|removed by the uploader|account.*terminated|members-only/i.test(msg)) {
        const e = new Error('video_unavailable'); e.permanent = true; throw e;
      }
      // Reintentable (403/PO-token/firma/bot): probar el siguiente client.
      const retryable =
        /HTTP Error 403/i.test(msg) ||
        /PO Token/i.test(msg) ||
        /Sign in to confirm/i.test(msg) ||
        /Requested format is not available/i.test(msg) ||
        /Signature|n challenge|player_client/i.test(msg) ||
        /Only images are available/i.test(msg);
      if (!retryable) throw err; // error distinto → no seguir
    }
  }
  throw lastErr;
}

/**
 * Una sola invocación de descarga con UN player_client concreto.
 * @param {string} youtubeIdOrUrl
 * @param {string} outputPath
 * @param {YtDlpOpts & { fmt: string, url: string, client: string, onProgress?: (pct:number)=>void }} opts
 * @returns {Promise<void>}
 */
function runDownloadOnce(youtubeIdOrUrl, outputPath, opts) {
  const { fmt, url, client } = opts;
  const bin = opts.binary ?? 'yt-dlp';
  return new Promise((resolve, reject) => {
    const dlArgs = [
      '--no-playlist',
      '-o', `${outputPath}.%(ext)s`,
      '--newline',
      '--no-mark-watched',
      // Anti-throttle de googlevideo: descargar en chunks con Range resetea el
      // rate-limit por chunk. Sin esto, googlevideo estrangula la conexión
      // única tras los primeros MB (medido: 5.7s con chunks vs 12-32s sin).
      '--http-chunk-size', '1M',
    ];

    if (fmt === 'm4a') {
      // Descarga DIRECTA del m4a nativo (sin transcodificar). El selector
      // prioriza contenedor mp4/m4a con códec AAC; si no existe, cae a
      // `bestaudio` (webm/opus) y ENTONCES sí lo remuxeamos/transcodificamos
      // a m4a con `--remux-video` (remux si es compatible, transcode si no).
      dlArgs.push('-f', 'bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio[ext=mp4]/bestaudio');
      // `--remux-video m4a` NO re-encoda si el códec ya es AAC (solo cambia el
      // contenedor); solo transcodifica cuando es estrictamente necesario.
      dlArgs.push('--remux-video', 'm4a');
    } else {
      // opus/mp3 (desktop legacy): extracción con ffmpeg.
      dlArgs.push('-x', '--audio-format', fmt);
    }

    // UN solo player_client por invocación (permite reintentar con otro).
    dlArgs.push('--extractor-args', `youtube:player_client=${client}`);

    if (opts.cacheDir) dlArgs.push('--cache-dir', opts.cacheDir);
    if (opts.jsRuntime) dlArgs.push('--js-runtimes', opts.jsRuntime);
    if (opts.cookiesFile) dlArgs.push('--cookies', opts.cookiesFile);
    else if (opts.cookiesFromBrowser) dlArgs.push('--cookies-from-browser', opts.cookiesFromBrowser);
    dlArgs.push(url);
    const child = spawn(bin, dlArgs);
    let stderr = '';
    child.stderr.on('data', (b) => (stderr += b.toString()));
    child.stdout.on('data', (b) => {
      const m = /\[download\]\s+(\d+(?:\.\d+)?)%/.exec(b.toString());
      if (m && opts.onProgress) opts.onProgress(parseFloat(m[1]));
    });
    child.on('error', reject);
    child.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`yt-dlp exited ${code}: ${stderr}`));
    });
  });
}

/** @param {string} idOrUrl */
function normalizeUrl(idOrUrl) {
  if (idOrUrl.startsWith('http')) return idOrUrl;
  return `https://www.youtube.com/watch?v=${idOrUrl}`;
}

/**
 * Heurística: ¿la URL directa de googlevideo apunta a un formato de audio
 * m4a/AAC NATIVO? Determinante para el servido progresivo (Fase 1): iOS
 * Safari solo decodifica AAC/m4a, así que solo podemos proxear sin remux
 * cuando el formato origen ya es m4a. Si es opus/webm hay que descargar +
 * remuxear (camino bloqueante).
 *
 * Detección barata desde la propia URL (googlevideo la anota):
 *   - `mime=audio%2Fmp4` (o `audio/mp4`) en el query string.
 *   - itag de formatos audio AAC conocidos: 139/140/141 (m4a), 256/258
 *     (m4a HE-AAC/surround). Los itags opus (249/250/251) y webm se excluyen.
 *
 * @param {string} url  URL directa de googlevideo (de getStreamUrl).
 * @returns {boolean}
 */
export function isNativeM4aUrl(url) {
  if (typeof url !== 'string' || !url) return false;
  try {
    const u = new URL(url);
    const mime = decodeURIComponent(u.searchParams.get('mime') || '').toLowerCase();
    if (mime) return mime === 'audio/mp4';
    // Sin `mime` explícito: caer al itag conocido de AAC.
    const itag = Number(u.searchParams.get('itag'));
    const AAC_ITAGS = new Set([139, 140, 141, 256, 258]);
    return AAC_ITAGS.has(itag);
  } catch {
    // Fallback textual si no parsea como URL (defensivo).
    const s = url.toLowerCase();
    if (s.includes('mime=audio%2fmp4') || s.includes('mime=audio/mp4')) return true;
    return /[?&]itag=(139|140|141|256|258)(&|$)/.test(s);
  }
}
