/**
 * Canales IPC entre el renderer (UI) y el main (Node).
 * @module main/ipc
 */

import { ipcMain, app, BrowserWindow, dialog } from 'electron';
import { readFile } from 'node:fs/promises';
import { createJwtVerifier } from '@ritmiq/server-core/auth-jwt';
import { musicAccount, youtubeSession } from '@ritmiq/server-core/music-account';
import { join } from 'node:path';
import { mkdirSync, statSync, existsSync, unlinkSync, chmodSync, renameSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { pipeline } from 'node:stream/promises';
import { createWriteStream } from 'node:fs';
import { getMetadata, downloadAudio, getStreamUrl, search } from '@ritmiq/yt/ytdlp';
import { translateYtdlpError } from '@ritmiq/yt';
import { cleanYoutubeTitle, cleanUploader } from '@ritmiq/core';
import {
  upsertTrack, listTracks,
  registerSharedAudio, sharedAudioStats, clearSharedAudio,
  findSharedAudio,
} from '@ritmiq/db/sqlite';
import { copyFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { createCortex } from './cortex.js';
import { normalizeDashFile } from '@ritmiq/server-core/dash-duration';
import { cloudflared, getStoredToken, setStoredToken, getCustomUrl, setCustomUrl } from './cloudflared.js';
import {
  getYtDlpPath, getYtDlpUserDataPath,
  getOrCreateAccessToken, regenerateAccessToken,
  detectJsRuntime,
  approveDevice, rejectPairRequest, revokeDevice, renameDevice,
  listDevices, listPairRequests, getDeviceActivity, forgetDevice,
  invalidateDeviceCookies,
} from '@ritmiq/server-core';

const YT_RE = /(?:youtube\.com\/watch\?v=|youtu\.be\/|youtube\.com\/shorts\/)([\w-]{11})/;
const ID_RE = /^[\w-]{11}$/;

function isYoutubeRef(s) {
  return YT_RE.test(s) || ID_RE.test(s);
}

/**
 * Aplica la utility de cleaning canonica al meta antes de pasarlo a
 * persistTrack. NO muta el original — devuelve un objeto nuevo con
 * `title` y `uploader` (o `artist`) limpios.
 *
 * Idempotente: si ya viene limpio, no cambia nada.
 *
 * Ver packages/core/src/clean-track-meta/ para los patrones aplicados.
 *
 * @param {object} meta  Forma cruda: { id, title, uploader, artist?,
 *                                       duration, thumbnail, album?, ... }
 * @returns {object} Mismo shape con title/uploader/artist normalizados.
 */
function cleanMetaInPlace(meta) {
  if (!meta || typeof meta !== 'object') return meta;
  const rawTitle = meta.title ?? '';
  const rawUploader = meta.uploader ?? meta.artist ?? null;
  const cleaned = cleanYoutubeTitle({ rawTitle, rawUploader });
  return {
    ...meta,
    title: cleaned.title || rawTitle,
    uploader: cleaned.artist ?? cleanUploader(rawUploader) ?? rawUploader,
    // Si tenemos un meta.artist explicito de fuente confiable (ej.
    // Spotify), lo respetamos por encima de la heuristica.
    artist: meta.artist ?? cleaned.artist ?? cleanUploader(rawUploader) ?? rawUploader,
  };
}

/**
 * Replica un track venido de Supabase a la SQLite local, preservando los
 * campos por-dispositivo (is_downloaded, file_path).
 *
 * Maneja "ID drift": si SQLite ya tiene este (user_id, yt_id) bajo otro
 * UUID (de sesión anterior), migra el ID al canónico de Supabase
 * actualizando las FKs (playlist_tracks, play_history) y preservando el
 * estado local de descarga.
 *
 * @param {import('better-sqlite3').Database} db
 * @param {any} track
 */
function syncRemoteTrack(db, track) {
  if (!track?.id) return false;

  // Caso A: ya está bajo el mismo id.
  const sameId = db
    .prepare('SELECT is_downloaded, file_path FROM tracks WHERE id = ?')
    .get(track.id);
  if (sameId) {
    upsertTrack(db, {
      ...track,
      isDownloaded: !!sameId.is_downloaded,
      filePath: sameId.file_path,
    });
    return true;
  }

  // Caso B: existe con OTRO id pero mismo (user_id, yt_id) → migrar.
  if (track.ytId) {
    const dup = db.prepare(/* sql */ `
      SELECT id, is_downloaded, file_path
      FROM tracks WHERE user_id = ? AND yt_id = ?
    `).get(track.userId, track.ytId);

    if (dup) {
      const migrate = db.transaction(() => {
        // Reasignar FKs antes de borrar la fila vieja
        // (playlist_tracks tiene ON DELETE CASCADE).
        db.prepare('UPDATE playlist_tracks SET track_id = ? WHERE track_id = ?')
          .run(track.id, dup.id);
        db.prepare('UPDATE play_history    SET track_id = ? WHERE track_id = ?')
          .run(track.id, dup.id);
        db.prepare('DELETE FROM tracks WHERE id = ?').run(dup.id);
        upsertTrack(db, {
          ...track,
          isDownloaded: !!dup.is_downloaded,
          filePath: dup.file_path,
        });
      });
      migrate();
      return true;
    }
  }

  // Caso C: no existe en absoluto.
  upsertTrack(db, { ...track, isDownloaded: false, filePath: null });
  return true;
}

/**
 * @param {Object} ctx
 * @param {import('better-sqlite3').Database} ctx.db
 * @param {{ port: number|null }} ctx.lan
 * @param {string} ctx.accessToken  Token Bearer para clientes externos.
 */
export function registerIpc({ db, lan, accessToken }) {
  const cortex = createCortex();
  const binary = getYtDlpPath();
  // Cookies + JS runtime + cache para yt-dlp.
  // Ver `cookies-detect.js` y `ytdlp-wrapper.js` para el "por qué".
  const jsRuntime = detectJsRuntime();
  const cacheDir = join(app.getPath('userData'), 'yt-dlp-cache');
  try { mkdirSync(cacheDir, { recursive: true }); } catch {}
  const ytOpts = {
    binary,
    cookiesFromBrowser: undefined,
    cookiesFile: undefined,
    jsRuntime: jsRuntime ?? undefined,
    cacheDir,
  };
  const verifier = createJwtVerifier({supabaseUrl:process.env.VITE_SUPABASE_URL});
  const personal = musicAccount(db,(id,cookiesFile)=>getMetadata(id,{...ytOpts,cookiesFile}));
  let activeJwt=null;
  async function identity() {
    const token=activeJwt;
    if(!token || !verifier.isConfigured()) return null;
    const user=await verifier.verify(token);
    return token===activeJwt && user?.payload?.role==='authenticated' ? user.userId : null;
  }
  async function remoteAccount(body) {
    if (!activeJwt) throw new Error('Inicia sesión para vincular tu cuenta.');
    const r=await fetch('https://ritmiq.org/v2/account',{
      method:'POST',redirect:'error',signal:AbortSignal.timeout(15000),
      headers:{'Content-Type':'application/json',Authorization:`Bearer ${activeJwt}`},
      body:JSON.stringify(body),
    });
    if(!r.ok) throw new Error('Vinculación de Cortex no disponible.');
    return r.json();
  }
  ipcMain.handle('yt:account',async(event,scope,action)=>{
    if (!['local','cortex'].includes(scope) || !['link','status','unlink'].includes(action)) throw new Error('Acción inválida');
    const token=activeJwt;
    const owner=await identity();
    if(!owner) throw new Error('Se requiere una cuenta verificada.');
    const body={action};
    if(action==='link'){
      const {filePaths,canceled}=await dialog.showOpenDialog(BrowserWindow.fromWebContents(event.sender),{
        title:scope==='local'?'Guardar en el llavero local':'Enviar a Cortex por HTTPS',
        properties:['openFile'],filters:[{name:'Sesión de YouTube',extensions:['txt']}],
      });
      if(canceled) return null;
      const info=statSync(filePaths[0]);
      if(!info.isFile() || info.size>48000) throw new Error('Archivo inválido o demasiado grande.');
      body.session=youtubeSession(await readFile(filePaths[0],'utf8'));
      if(!body.session) throw new Error('Selecciona un archivo Netscape exclusivo de YouTube.');
    }
    if(activeJwt!==token) throw new Error('La sesión cambió.');
    const state=scope==='local'?await personal(body,owner):await remoteAccount(body);
    return {linked:state?.linked===true};
  });
  async function metadata(input,userId) {
    const video=ID_RE.test(input)?input:String(input).match(YT_RE)?.[1];
    if(!video || !activeJwt) return getMetadata(input,ytOpts);
    const owner=await identity();
    if(!owner || (userId && userId!==owner)) return getMetadata(input,ytOpts);
    const token=activeJwt;
    const body={action:'metadata',video};
    let result=await personal(body,owner);
    if(!result?.linked && token===activeJwt) result=await remoteAccount(body).catch(()=>null);
    if(token!==activeJwt) throw new Error('La sesión cambió.');
    return result?.metadata?.id===video ? result.metadata : getMetadata(input,ytOpts);
  }
  if (jsRuntime) console.log(`[ipc] yt-dlp js-runtime: ${jsRuntime}`);
  else console.log('[ipc] yt-dlp SIN runtime JS — instala Deno o Node para reproducción fiable');

  ipcMain.handle('app:info', () => ({
    version: app.getVersion(),
    lanPort: lan.port,
    audioDir: getAudioDir(),
    ytdlpPath: binary,
    accessToken,
  }));

  // Toggle del cache global de URLs (Fase 1). El renderer llama a este
  // handler cuando el user activa/desactiva el switch en Ajustes ->
  // Reproduccion. Surte efecto en la siguiente resolucion de yt-dlp sin
  // reiniciar la app.
  ipcMain.handle('settings:setPublishUrlCache', async (_e, enabled) => {
    const mod = await import('@ritmiq/server-core');
    if (typeof mod.setPublishUrlCacheEnabled === 'function') {
      mod.setPublishUrlCacheEnabled(!!enabled);
    }
    return { ok: true, enabled: !!enabled };
  });

  // Stats observable del cache global. El renderer la lee desde
  // PlaybackSection.jsx cada ~5s para mostrar al usuario:
  //   - cuantas URLs ha publicado este desktop
  //   - cuando fue la ultima exitosa
  //   - si hay un error reciente
  //   - si esta skipped por falta de token (o de URL de Supabase)
  // La info es 100% local (in-memory en el main process); no se reporta
  // a Supabase ni a ningun servicio externo.
  ipcMain.handle('settings:getPublishStats', async () => {
    const mod = await import('@ritmiq/server-core');
    if (typeof mod.getPublishStats === 'function') {
      return mod.getPublishStats();
    }
    return null;
  });

  // Recibe el JWT del usuario autenticado en Supabase (sincronizado por
  // el renderer al login, al refresh automatico, y al logout con null).
  // Sin esto el publish-stream-url Edge devuelve 401 invalid token
  // porque exige user JWT real, no acepta ANON_KEY.
  ipcMain.handle('settings:setSupabaseToken', async (_e, token) => {
    activeJwt=typeof token==='string'?token:null;
    const mod = await import('@ritmiq/server-core');
    if (typeof mod.setSupabaseUserJwt === 'function') {
      mod.setSupabaseUserJwt(token);
    }
    return { ok: true, hasToken: !!token };
  });

  // Invalida el cache local de URLs resueltas del LAN server. El usuario
  // lo dispara desde el panel del toggle "Compartir resoluciones" cuando
  // quiere ver el siguiente publish en vivo sin esperar 30min de TTL.
  // Devuelve cuantas entradas borro.
  ipcMain.handle('lan:clearStreamCache', async () => {
    const mod = await import('@ritmiq/server-core');
    if (typeof mod.clearStreamCache === 'function') {
      return { ok: true, cleared: mod.clearStreamCache() };
    }
    return { ok: false, cleared: 0 };
  });

  // ─── Cloudflare Tunnel ───────────────────────────────────────────────
  ipcMain.handle('tunnel:status', () => ({
    ...cloudflared.state,
    hasToken: Boolean(getStoredToken()),
    customUrl: getCustomUrl(),
  }));

  ipcMain.handle('tunnel:setCustomUrl', (_e, url) => {
    setCustomUrl(url);
    // Si está conectado, refleja la URL custom en el estado actual.
    if (url && cloudflared.state.status === 'connected') {
      cloudflared.setState({ url });
    }
    return { ...cloudflared.state, hasToken: Boolean(getStoredToken()), customUrl: url };
  });

  ipcMain.handle('tunnel:setToken', async (_e, token) => {
    setStoredToken(token);
    if (token) {
      await cloudflared.restart();
    } else {
      await cloudflared.stop();
    }
    return { ...cloudflared.state, hasToken: Boolean(getStoredToken()) };
  });

  ipcMain.handle('tunnel:start', async (_e, opts) => {
    await cloudflared.start(opts ?? {});
    return { ...cloudflared.state, hasToken: Boolean(getStoredToken()) };
  });

  ipcMain.handle('tunnel:startQuick', async () => {
    await cloudflared.start({ mode: 'quick' });
    return { ...cloudflared.state, hasToken: Boolean(getStoredToken()) };
  });

  ipcMain.handle('tunnel:stop', async () => {
    await cloudflared.stop();
    return { ...cloudflared.state, hasToken: Boolean(getStoredToken()) };
  });

  // Suscripción a cambios de estado del tunnel: el preload registra un
  // listener que reenvía eventos al renderer.
  cloudflared.onChange((state) => {
    for (const win of BrowserWindow.getAllWindows()) {
      try {
        win.webContents.send('tunnel:state', {
          ...state,
          hasToken: Boolean(getStoredToken()),
        });
      } catch {}
    }
  });

  // ─── Access token (Bearer) ───────────────────────────────────────────
  ipcMain.handle('auth:token', () => getOrCreateAccessToken());
  ipcMain.handle('auth:regenerateToken', () => regenerateAccessToken());

  ipcMain.handle('yt:metadata', (_e, idOrUrl) => metadata(idOrUrl));

  // yt:streamUrl — bypass directo a yt-dlp usado por audio-source.js
  // -> resolveCloudStream cuando el track es ephemeral (no esta en
  // SQLite local). Antes este handler NO publicaba al cache global
  // porque solo resolveCached() del lan-server.js tenia el hook. Ahora
  // tambien publicamos aqui: el toggle "Compartir resoluciones"
  // funciona independiente de por que ruta yt-dlp se invoque.
  ipcMain.handle('yt:streamUrl', async (_e, idOrUrl) => {
    const url = await getStreamUrl(idOrUrl, ytOpts);
    try {
      // Extraer ytId del input. Si viene como URL completa, parsear.
      // getStreamUrl acepta ambos formatos.
      let ytId = String(idOrUrl ?? '').trim();
      const ytUrlMatch = ytId.match(/(?:v=|youtu\.be\/|\/embed\/)([\w-]{11})/);
      if (ytUrlMatch) ytId = ytUrlMatch[1];
      if (ytId && /^[\w-]{11}$/.test(ytId) && url) {
        const mod = await import('@ritmiq/server-core');
        mod.publishResolvedUrl?.(ytId, url);
      }
    } catch {
      /* fire-and-forget: no afectar la respuesta del IPC */
    }
    return url;
  });

  ipcMain.handle('yt:search', async (_e, query) => search(query, { ...ytOpts, max: 15 }));

  // Información y actualización del binario yt-dlp.
  ipcMain.handle('ytdlp:info', async () => {
    const path = getYtDlpPath();
    let version = null;
    try {
      const r = spawnSync(path, ['--version'], { encoding: 'utf8' });
      version = r.stdout?.trim() || null;
    } catch {}
    return { path, version };
  });

  ipcMain.handle('ytdlp:update', async () => updateYtDlpBinary());

  ipcMain.handle('library:list', (_e, userId) => listTracks(db, userId));

  ipcMain.handle('library:addFromYoutube', async (_e, payload) => {
    const { idOrUrl, userId } = payload;
    const meta = await metadata(idOrUrl,userId);
    // Limpieza canonica antes de persistir: cubre el caso de pegar URL
    // de YouTube directo (no pasa por Edge search-youtube). Ver
    // packages/core/src/clean-track-meta/.
    return persistTrack(db, cleanMetaInPlace(meta), userId);
  });

  // Añadir a partir de un resultado de búsqueda (ya tenemos metadata, sin re-fetch).
  ipcMain.handle('library:addFromMetadata', async (_e, payload) => {
    const { meta, userId } = payload;
    // El meta puede venir ya limpio de Edge search-youtube, pero
    // aplicamos la utility otra vez por idempotencia (es no-op si ya
    // esta limpio) y para defender ante caches viejos del PWA.
    return persistTrack(db, cleanMetaInPlace(meta), userId);
  });

  ipcMain.handle('library:syncRemote', (_e, track) => syncRemoteTrack(db, track));

  ipcMain.handle('library:deleteRemote', (_e, trackId) => {
    db.prepare('DELETE FROM tracks WHERE id = ?').run(trackId);
    return true;
  });

  // Update parcial de metadata de un track en SQLite local. Usado por
  // library.updateMeta (renderer) cuando el user edita title/artist/album
  // desde EditTrackDialog. NO modifica file_path ni is_downloaded.
  //
  // El UPDATE remoto a Supabase lo hace el renderer via pushTrack en
  // paralelo; el Realtime trigger NO se dispara aqui porque esta es la
  // copia espejo local — el renderer ya tiene los datos optimisticos.
  ipcMain.handle('library:update', (_e, payload) => {
    const { trackId, patch } = payload ?? {};
    if (!trackId || !patch || typeof patch !== 'object') {
      throw new Error('library:update requiere { trackId, patch }');
    }
    // Construir UPDATE solo con los campos presentes en patch.
    const fields = [];
    const values = [];
    if (typeof patch.title === 'string') {
      fields.push('title = ?');
      values.push(patch.title);
    }
    if (patch.artist !== undefined) {
      fields.push('artist = ?');
      values.push(patch.artist);
    }
    if (patch.album !== undefined) {
      fields.push('album = ?');
      values.push(patch.album);
    }
    if (patch.coverUrl !== undefined) {
      if (patch.coverUrl !== null && (typeof patch.coverUrl !== 'string' ||
          !/^https?:\/\//i.test(patch.coverUrl))) throw new Error('Portada inválida.');
      fields.push('cover_url = ?');
      values.push(patch.coverUrl);
    }
    if (typeof patch.metadataEdited === 'boolean') {
      fields.push('metadata_edited = ?');
      values.push(Number(patch.metadataEdited));
    }
    if (fields.length === 0) return false;
    fields.push('updated_at = ?');
    values.push(new Date().toISOString());
    values.push(trackId);
    const sql = `UPDATE tracks SET ${fields.join(', ')} WHERE id = ?`;
    const r = db.prepare(sql).run(...values);
    return r.changes > 0;
  });

  ipcMain.handle('library:download', async (e, payload) => {
    // Acepta string (id) o { trackId, fallback?: Track }. El fallback
    // permite que el renderer envíe la fila completa si la SQLite local
    // aún no la tiene (típico tras importar via Spotify, donde el track
    // vive en Supabase pero quizás no se replicó a SQLite).
    const trackId = typeof payload === 'string' ? payload : payload?.trackId;
    const fallback = typeof payload === 'object' ? payload?.fallback : null;
    if (typeof trackId !== 'string' || !/^[\w-]{1,100}$/.test(trackId)) throw new Error('trackId inválido');

    let row = db.prepare('SELECT * FROM tracks WHERE id = ?').get(trackId);

    // Si no está y tenemos fallback, sincronizamos via la lógica de
    // syncRemote (que maneja "ID drift": si el track ya existía con
    // otro UUID por mismo yt_id, migra al UUID canónico).
    if (!row && fallback) {
      try {
        await syncRemoteTrack(db, fallback);
        row = db.prepare('SELECT * FROM tracks WHERE id = ?').get(trackId);
      } catch (err) {
        console.warn('[library:download] failed to sync fallback', err);
      }
    }

    if (!row || row.source !== 'youtube' || !row.yt_id) {
      throw new Error('Esta canción no se puede descargar (no tiene origen YouTube válido).');
    }
    if (fallback && (fallback.userId !== row.user_id || fallback.ytId !== row.yt_id)) {
      throw new Error('La canción pertenece a otra biblioteca.');
    }
    const dir = getAudioDir();
    const out = join(dir, `${row.id}`);
    const progress = pct => {
      try { e.sender.send('library:download:progress', { trackId, pct }); } catch {}
    };

    // ── CACHE COMPARTIDO FIRST ──────────────────────────────────────────
    // Antes saltabamos directo a yt-dlp aunque otro user (o sesion vieja)
    // ya tuviese el archivo en shared_audio. Resultado: re-fetch innecesario
    // y si YouTube ahora bloquea el video, fallo total cuando teniamos copia
    // local valida. Replicamos aqui el flow del endpoint LAN /download/.
    try {
      const cached = findSharedAudio(db, row.yt_id);
      if (cached && cached.filePath && existsSync(cached.filePath)) {
        // Copiar el archivo cacheado al audio dir del owner para que
        // file_path local apunte a un archivo del owner (semantica clara:
        // shared_audio es indice global, audio/ es coleccion del owner).
        const ext = cached.filePath.match(/\.(\w+)$/)?.[1] ?? 'm4a';
        const finalPath = `${out}.${ext}`;
        if (cached.filePath !== finalPath) {
          const temp = `${finalPath}.${randomUUID()}.part`;
          try {
            copyFileSync(cached.filePath, temp);
            if (ext === 'm4a') await normalizeDashFile(temp);
            renameSync(temp, finalPath);
          } finally {
            if (existsSync(temp)) unlinkSync(temp);
          }
        }
        db.prepare(/* sql */ `
          UPDATE tracks SET is_downloaded = 1, file_path = ?, updated_at = ?
          WHERE id = ?
        `).run(finalPath, new Date().toISOString(), row.id);
        console.log(`[ipc] library:download ${row.yt_id} CACHE HIT -> ${finalPath}`);
        return finalPath;
      }
    } catch (err) {
      console.warn('[ipc] cache lookup failed, falling back to yt-dlp:', err?.message);
    }

    // Complete files already on this computer need no network. For other
    // tracks prefer Cortex, falling back to the existing independent engine.
    const finalPath = `${out}.m4a`;
    const delivery = await cortex.download({
      trackId, video: row.yt_id, destination: finalPath, progress,
      token: payload?.deviceToken, session: activeJwt, mode: payload?.serverMode,
    });
    if (!delivery) {
      try {
        await downloadAudio(row.yt_id, out, { ...ytOpts, format: 'm4a', onProgress: progress });
      } catch (err) {
        throw new Error(translateYtdlpError(err));
      }
      await normalizeDashFile(finalPath);
    }
    db.prepare(/* sql */ `
      UPDATE tracks SET is_downloaded = 1, file_path = ?, updated_at = ?
      WHERE id = ?
    `).run(finalPath, new Date().toISOString(), row.id);
    // Indexar también en cache compartido para que otras cuentas que
    // tengan este mismo ytId reciban el archivo sin re-descargar.
    try {
      const size = statSync(finalPath).size;
      registerSharedAudio(db, {
        ytId: row.yt_id,
        filePath: finalPath,
        mime: 'audio/mp4', // m4a (AAC)
        size,
      });
    } catch (err) {
      console.warn('[ipc] registerSharedAudio failed:', err.message);
    }
    progress(100);
    return delivery?.receipt ? { filePath: finalPath, receipt: delivery.receipt } : finalPath;
  });

  // ─── Cache compartido (admin) ───────────────────────────────────────
  ipcMain.handle('sharedCache:stats', () => sharedAudioStats(db));
  ipcMain.handle('sharedCache:clear', () => clearSharedAudio(db));

  ipcMain.handle('library:undownload', async (_e, trackId) => {
    const row = db.prepare('SELECT * FROM tracks WHERE id = ?').get(trackId);
    if (!row) return false;
    if (row.file_path && existsSync(row.file_path)) {
      try { unlinkSync(row.file_path); } catch {}
    }
    db.prepare(/* sql */ `
      UPDATE tracks SET is_downloaded = 0, file_path = NULL, updated_at = ?
      WHERE id = ?
    `).run(new Date().toISOString(), trackId);
    return true;
  });

  ipcMain.handle('library:fileSize', async (_e, trackId) => {
    const row = db.prepare('SELECT file_path FROM tracks WHERE id = ?').get(trackId);
    if (!row?.file_path || !existsSync(row.file_path)) return 0;
    try { return statSync(row.file_path).size; } catch { return 0; }
  });

  // Estadisticas de descargas locales: cuantas canciones y cuanto pesan en
  // disco. Recorre los tracks descargados del usuario y suma los tamanos
  // reales del filesystem en una sola llamada (evita N IPC de fileSize).
  // Devuelve tambien el tamano por trackId para mostrarlo en cada fila.
  ipcMain.handle('library:downloadsStats', async (_e, userId) => {
    let rows;
    if (userId) {
      rows = db.prepare(
        'SELECT id, file_path FROM tracks WHERE user_id = ? AND is_downloaded = 1 AND file_path IS NOT NULL'
      ).all(userId);
    } else {
      rows = db.prepare(
        'SELECT id, file_path FROM tracks WHERE is_downloaded = 1 AND file_path IS NOT NULL'
      ).all();
    }
    let totalSize = 0;
    let count = 0;
    const sizeByTrack = {};
    for (const r of rows) {
      if (!r.file_path || !existsSync(r.file_path)) continue;
      let size = 0;
      try { size = statSync(r.file_path).size; } catch { continue; }
      sizeByTrack[r.id] = size;
      totalSize += size;
      count += 1;
    }
    return { count, totalSize, sizeByTrack };
  });

  // ── PLAYLISTS ────────────────────────────────────────────────────────
  ipcMain.handle('playlists:list', (_e, userId) => {
    // Orden: sort_key DESC (mayor = más arriba, gobernado por drag + uso),
    // y created_at como desempate estable.
    return db.prepare('SELECT * FROM playlists WHERE user_id = ? ORDER BY sort_key DESC, created_at')
      .all(userId)
      .map(rowToPlaylist);
  });

  // Reordena la LISTA de playlists reasignando sort_key. Recibe los ids en el
  // orden deseado (índice 0 = arriba) y asigna sort_key decreciente.
  ipcMain.handle('playlists:reorderList', (_e, { orderedIds }) => {
    if (!Array.isArray(orderedIds)) return { ok: false };
    const stmt = db.prepare('UPDATE playlists SET sort_key = ? WHERE id = ?');
    const base = Date.now();
    const tx = db.transaction((ids) => {
      ids.forEach((id, i) => stmt.run(base - i, id));
    });
    tx(orderedIds);
    return { ok: true };
  });

  ipcMain.handle('playlists:upsert', (_e, playlist) => {
    const now = new Date().toISOString();
    db.prepare(/* sql */ `
      INSERT INTO playlists (id, user_id, name, is_offline, cover_url, created_at, updated_at, visibility, source_playlist_id, source_owner_id)
      VALUES (@id, @userId, @name, @isOffline, @coverUrl, @createdAt, @updatedAt, @visibility, @sourcePlaylistId, @sourceOwnerId)
      ON CONFLICT(id) DO UPDATE SET
        name = excluded.name,
        is_offline = excluded.is_offline,
        cover_url = excluded.cover_url,
        updated_at = excluded.updated_at,
        visibility = excluded.visibility,
        source_playlist_id = excluded.source_playlist_id,
        source_owner_id = excluded.source_owner_id
    `).run({
      id: playlist.id,
      userId: playlist.userId,
      name: playlist.name,
      isOffline: playlist.isOffline ? 1 : 0,
      coverUrl: playlist.coverUrl ?? null,
      createdAt: playlist.createdAt ?? now,
      updatedAt: now,
      visibility: playlist.visibility ?? 'private',
      sourcePlaylistId: playlist.sourcePlaylistId ?? null,
      sourceOwnerId: playlist.sourceOwnerId ?? null,
    });
    return playlist;
  });

  ipcMain.handle('playlists:delete', (_e, playlistId) => {
    db.prepare('DELETE FROM playlists WHERE id = ?').run(playlistId);
    return true;
  });

  ipcMain.handle('playlists:tracks', (_e, playlistId) => {
    return db.prepare(/* sql */ `
      SELECT t.*, pt.position
      FROM playlist_tracks pt
      JOIN tracks t ON t.id = pt.track_id
      WHERE pt.playlist_id = ?
      ORDER BY pt.position
    `).all(playlistId).map(rowToTrack);
  });

  ipcMain.handle('playlists:addTrack', (_e, { playlistId, trackId }) => {
    const max = db.prepare('SELECT COALESCE(MAX(position),-1) AS m FROM playlist_tracks WHERE playlist_id = ?')
      .get(playlistId);
    db.prepare(/* sql */ `
      INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position)
      VALUES (?, ?, ?)
    `).run(playlistId, trackId, max.m + 1);
    return true;
  });

  ipcMain.handle('playlists:removeTrack', (_e, { playlistId, trackId }) => {
    db.prepare('DELETE FROM playlist_tracks WHERE playlist_id = ? AND track_id = ?')
      .run(playlistId, trackId);
    return true;
  });

  ipcMain.handle('playlists:reorder', (_e, { playlistId, orderedTrackIds }) => {
    const tx = db.transaction((ids) => {
      ids.forEach((trackId, position) => {
        db.prepare(/* sql */ `
          UPDATE playlist_tracks SET position = ?
          WHERE playlist_id = ? AND track_id = ?
        `).run(position, playlistId, trackId);
      });
    });
    tx(orderedTrackIds);
    return true;
  });

  // ─── Devices (Modelo Y: pareo de PWAs) ──────────────────────────────
  ipcMain.handle('devices:list', () => listDevices(db));
  ipcMain.handle('devices:pending', () => listPairRequests(db));
  ipcMain.handle('devices:approve', (_e, deviceId) => {
    // Mueve la pair_request -> devices y emite device_token. Lee la fila
    // pendiente para obtener display_name + supabase_user_id + cookies.
    const pending = db.prepare(
      'SELECT display_name, supabase_user_id, cookies_blob FROM pair_requests WHERE device_id = ?'
    ).get(deviceId);
    if (!pending) throw new Error('pair_request not found or expired');
    const token = approveDevice(db, {
      deviceId,
      displayName: pending.display_name,
      supabaseUserId: pending.supabase_user_id,
      cookiesBlob: pending.cookies_blob,
    });
    return { ok: true, deviceToken: token };
  });
  ipcMain.handle('devices:reject', (_e, deviceId) => {
    rejectPairRequest(db, deviceId);
    return { ok: true };
  });
  ipcMain.handle('devices:revoke', (_e, deviceId) => {
    revokeDevice(db, deviceId);
    invalidateDeviceCookies(deviceId);
    return { ok: true };
  });
  ipcMain.handle('devices:forget', (_e, deviceId) => {
    forgetDevice(db, deviceId);
    invalidateDeviceCookies(deviceId);
    return { ok: true };
  });
  ipcMain.handle('devices:rename', (_e, { deviceId, name }) => {
    renameDevice(db, deviceId, String(name));
    return { ok: true };
  });
  ipcMain.handle('devices:activity', (_e, { deviceId, limit }) =>
    getDeviceActivity(db, deviceId, Number(limit) || 50)
  );

  // Notificacion en vivo cuando llega un pair_request: subscribe al
  // hook expuesto por lan-server y reenvia al renderer + notification.
  try {
    lan.onPairRequest?.((pairReq) => {
      for (const win of BrowserWindow.getAllWindows()) {
        try { win.webContents.send('devices:pair-request', pairReq); } catch {}
      }
      try {
        const { Notification } = require('electron');
        if (Notification.isSupported()) {
          new Notification({
            title: 'Ritmiq · Nueva solicitud de pareo',
            body: `${pairReq.displayName} pide acceso · PIN ${pairReq.pin}`,
          }).show();
        }
      } catch {}
    });
  } catch (err) {
    console.warn('[ipc] could not subscribe to pair-request events:', err?.message);
  }

  ipcMain.handle('playlists:contents', (_e, userId) => {
    // Devuelve mapa { playlistId: [trackId,…] } para todas las playlists del usuario.
    const rows = db.prepare(/* sql */ `
      SELECT pt.playlist_id, pt.track_id, pt.position
      FROM playlist_tracks pt
      JOIN playlists p ON p.id = pt.playlist_id
      WHERE p.user_id = ?
      ORDER BY pt.position
    `).all(userId);
    /** @type {Record<string,string[]>} */
    const out = {};
    for (const r of rows) {
      if (!out[r.playlist_id]) out[r.playlist_id] = [];
      out[r.playlist_id].push(r.track_id);
    }
    return out;
  });
}

function rowToPlaylist(r) {
  return {
    id: r.id,
    userId: r.user_id,
    name: r.name,
    isOffline: !!r.is_offline,
    coverUrl: r.cover_url ?? null,
    createdAt: r.created_at,
    updatedAt: r.updated_at,
    sortKey: r.sort_key ?? 0,
    visibility: r.visibility ?? 'private',
    sourcePlaylistId: r.source_playlist_id ?? null,
    sourceOwnerId: r.source_owner_id ?? null,
  };
}

function persistTrack(db, meta, userId) {
  // Si ya existe (mismo yt_id para ese user), reusar.
  const existing = db
    .prepare('SELECT * FROM tracks WHERE user_id = ? AND yt_id = ?')
    .get(userId, meta.id);
  if (existing) return rowToTrack(existing);

  /** @type {import('@ritmiq/core/types').Track} */
  const track = {
    id: randomUUID(),
    userId,
    source: 'youtube',
    ytId: meta.id,
    title: meta.title,
    artist: meta.artist ?? meta.uploader ?? null,
    album: meta.album ?? null,
    durationSeconds: meta.duration ?? null,
    coverUrl: meta.thumbnail ?? null,
    filePath: null,
    isDownloaded: false,
    createdAt: new Date().toISOString(),
  };
  upsertTrack(db, track);
  return track;
}

function rowToTrack(r) {
  return {
    id: r.id,
    userId: r.user_id,
    source: r.source,
    ytId: r.yt_id,
    title: r.title,
    artist: r.artist,
    metadataEdited: !!r.metadata_edited,
    album: r.album,
    durationSeconds: r.duration_seconds,
    coverUrl: r.cover_url,
    filePath: r.file_path,
    isDownloaded: !!r.is_downloaded,
    createdAt: r.created_at,
  };
}

function getAudioDir() {
  const dir = join(app.getPath('userData'), 'audio');
  mkdirSync(dir, { recursive: true });
  return dir;
}

/**
 * Descarga la última release de yt-dlp a userData/bin/yt-dlp (que tiene
 * prioridad sobre el binario empaquetado/dev en getYtDlpPath). YouTube rompe
 * la extracción cada pocas semanas y yt-dlp publica releases frecuentes; sin
 * esto, la descarga de canciones falla con 403/PO-token aunque la reproducción
 * (por el servidor 24/7, ya actualizado) funcione. Best-effort: si no hay red,
 * conserva el binario existente. Valida el binario nuevo antes de dejarlo.
 * @returns {Promise<{ path: string, version: string|null }>}
 */
export async function updateYtDlpBinary() {
  const platform = process.platform;
  const target = platform === 'win32'  ? 'yt-dlp.exe'
               : platform === 'darwin' ? 'yt-dlp_macos'
               : 'yt-dlp';
  const url = `https://github.com/yt-dlp/yt-dlp/releases/latest/download/${target}`;
  const out = getYtDlpUserDataPath();
  const tmp = `${out}.new`;

  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) throw new Error(`Descarga falló: HTTP ${res.status}`);
  if (!res.body) throw new Error('Respuesta vacía');

  await pipeline(res.body, createWriteStream(tmp));
  if (platform !== 'win32') chmodSync(tmp, 0o755);
  // Validar que el binario nuevo responde antes de reemplazar.
  const check = spawnSync(tmp, ['--version'], { encoding: 'utf8' });
  if (check.status !== 0 || !check.stdout?.trim()) {
    try { unlinkSync(tmp); } catch {}
    throw new Error('binario yt-dlp descargado inválido');
  }
  try { unlinkSync(out); } catch {}
  renameSync(tmp, out);
  return { path: out, version: check.stdout.trim() };
}

export { isYoutubeRef };
