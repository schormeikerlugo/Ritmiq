import { create } from 'zustand';
import { api, isDesktop } from '../lib/api.js';
import { supabase } from '../lib/supabase.js';
import { pullTracks, pushTrack, deleteTrackRemote } from '../lib/sync.js';
import { tryOrQueue } from '../lib/sync-queue.js';
import { isEphemeralTrack } from '../lib/track-helpers.js';
import {
  listLocalIds, cacheTracks, getCachedTracks,
  getLastUserId, setLastUserId, clearMirrorForAccountSwitch,
} from '../lib/local-downloads.js';
import { useArtStore } from './art.js';
import { usePlayerStore } from './player.js';
import { toast } from './toast.js';

/**
 * @typedef {import('@ritmiq/core/types').Track} Track
 */

export const useLibraryStore = create((set, get) => ({
  /** @type {Track[]} */
  tracks: [],
  loading: false,
  error: null,

  async load() {
    set({ loading: true, error: null });
    try {
      const { data: { session } } = await supabase.auth.getSession();
      const userId = session?.user?.id;
      if (!userId) {
        // OFFLINE-FIRST: sin sesión accesible (p.ej. getSession devuelve null
        // por un refresh fallido sin red), NO vaciamos la librería. En PWA
        // hidratamos desde Dexie para que las descargas sigan visibles. Solo
        // limpiamos si realmente no hay nada cacheado.
        // FILTRADO POR USUARIO: hidratamos SOLO el espejo del último usuario
        // con sesión (meta.lastUserId) — sin esto se mezclaban bibliotecas de
        // cuentas distintas ("otra base de datos" en iOS).
        if (!isDesktop) {
          try {
            const lastUserId = await getLastUserId();
            const cached = await getCachedTracks(lastUserId ?? undefined);
            if (cached.length > 0) {
              const localIds = await listLocalIds();
              set({
                tracks: cached.map((t) => ({ ...t, isDownloaded: localIds.has(t.id), filePath: null })),
                loading: false,
              });
              return;
            }
          } catch (e) {
            console.warn('[library] hidratación offline sin sesión falló:', e?.message ?? e);
          }
        }
        set({ tracks: [], loading: false });
        return;
      }

      // PWA: hidratar primero desde Dexie para que la UI tenga contenido al instante (offline-first).
      if (!isDesktop) {
        try {
          // CAMBIO DE CUENTA: si el usuario difiere del último que cargó en
          // este dispositivo, limpiar el espejo (y descargas huérfanas) de
          // la cuenta anterior ANTES de hidratar — evita mostrar/mezclar
          // "otra base de datos".
          const lastUserId = await getLastUserId();
          if (lastUserId && lastUserId !== userId) {
            console.info('[library] cambio de cuenta detectado — limpiando espejo anterior');
            await clearMirrorForAccountSwitch(userId);
          }
          await setLastUserId(userId);

          const cached = await getCachedTracks(userId);
          if (cached.length > 0) {
            const localIds = await listLocalIds();
            set({
              tracks: cached.map((t) => ({ ...t, isDownloaded: localIds.has(t.id), filePath: null })),
            });
          }
        } catch (e) {
          console.warn('[library] cache hidratación falló:', e?.message ?? e);
        }
      }

      const local = isDesktop ? await api.libraryList(userId) : [];
      if (isDesktop && local.length) set({ tracks: local });
      let remote;
      try {
        remote = await pullTracks(userId);
      } catch (e) {
        // Sin red: aceptar el estado hidratado de cache.
        console.info('[library] sin red — usando cache local');
        set({ loading: false });
        return;
      }

      let merged = remote;
      if (isDesktop) {
        const localById = new Map(local.map((t) => [t.id, t]));
        const byId = new Map(remote.map((t) => [t.id, t]));

        // Replicar a SQLite cualquier track remoto que no esté en local
        // (típicamente añadido desde otro dispositivo). Esto garantiza que
        // el LAN server pueda servirlo y que la descarga IPC funcione.
        for (const r of remote) {
          const existing = localById.get(r.id);
          if (!existing || ['title','artist','album','coverUrl','metadataEdited','durationSeconds'].some(k => existing[k] !== r[k])) {
            try { await api.librarySyncRemote(r); } catch {}
          }
        }

        for (const lt of local) {
          const r = byId.get(lt.id);
          if (r) byId.set(lt.id, { ...r, isDownloaded: lt.isDownloaded, filePath: lt.filePath });
          else byId.set(lt.id, lt);
        }
        merged = [...byId.values()].sort((a, b) =>
          (b.createdAt ?? '').localeCompare(a.createdAt ?? '')
        );
      } else {
        // PWA: el flag is_downloaded vive en IndexedDB de este dispositivo.
        const localIds = await listLocalIds();
        merged = remote.map((t) => ({ ...t, isDownloaded: localIds.has(t.id) }));
      }

      set({ tracks: merged, loading: false });

      // PWA: persistir el espejo para el próximo arranque offline.
      // cacheTracks RECONCILIA (replace por usuario): elimina del espejo lo
      // que ya no exista en remoto — el fix del bug "otra base de datos".
      if (!isDesktop) {
        cacheTracks(remote, userId).catch(() => {});
      }
    } catch (err) {
      set({ error: String(err?.message ?? err), loading: false });
    }
  },

  /**
   * Persiste un track efímero (resultado de búsqueda) en Supabase + SQLite local.
   * Si el reproductor está reproduciendo ese track efímero, actualiza
   * `currentTrack` con el persistido para que los botones reaccionen.
   *
   * @param {Track} track  Track efímero (id "yt:<ytId>") o un Track normal
   * @returns {Promise<Track>} Track persistido (con UUID real)
   */
  async persistEphemeral(track) {
    const { data: { session } } = await supabase.auth.getSession();
    const userId = session?.user?.id;
    if (!userId) throw new Error('No hay sesión activa');

    if (!isEphemeralTrack(track)) {
      // Asegurar que está en remoto y local.
      await tryOrQueue(() => pushTrack(track), { kind: 'track.upsert', payload: track });
      return track;
    }

    const meta = {
      id: track.ytId ?? track.id.replace(/^yt:/, ''),
      title: track.title,
      uploader: track.artist,
      duration: track.durationSeconds,
      thumbnail: track.coverUrl,
    };

    // Tanto desktop (IPC + SQLite) como PWA (insert directo a Supabase) tienen
    // implementación válida en api.libraryAddFromMeta.
    const persisted = await api.libraryAddFromMeta({ meta, userId });

    // En desktop también empujamos a Supabase explícitamente (el IPC solo
    // toca SQLite local). En PWA ya quedó persistido por la propia función.
    if (isDesktop) {
      await tryOrQueue(() => pushTrack(persisted), { kind: 'track.upsert', payload: persisted });
    }

    set((s) => mergeTrack(s, persisted));

    // Si era el track sonando, hacemos un swap de identidad SIN reiniciar
    // la reproducción: patch directo en currentTrack + reemplazo en la cola
    // si está presente. `setCurrent` (= playNow) resetearía isPlaying y
    // positionSeconds — eso causaba que la canción "se pausara y se
    // volviera a repetir" al guardar en playlist.
    const playerState = usePlayerStore.getState();
    const cur = playerState.currentTrack;
    if (cur && cur.id === track.id) {
      const newQueue = playerState.queue.map((t) => (t.id === track.id ? persisted : t));
      playerState.patch({ currentTrack: persisted, queue: newQueue });
    }

    return persisted;
  },

  /**
   * Añade un track desde URL/ID de YouTube. Persiste en Supabase
   * (+ SQLite local en desktop). Errores propagan al caller.
   * @param {string} idOrUrl
   */
  async addFromYoutube(idOrUrl) {
    set({ error: null });
    const { data: { session } } = await supabase.auth.getSession();
    const userId = session?.user?.id;
    if (!userId) throw new Error('No hay sesión activa');
    const track = await api.libraryAdd({ idOrUrl, userId });
    if (isDesktop) await pushTrack(track);
    set((s) => mergeTrack(s, track));
    toast.success(`"${track.title}" añadida a tu biblioteca`, { icon: 'Library' });
    return track;
  },

  /**
   * Añade un track desde metadata (resultado de búsqueda). Persiste en
   * Supabase (+ SQLite local en desktop). Idempotente: si el (user_id, yt_id)
   * ya existe, devuelve la fila existente sin duplicar.
   * Errores de red propagan; errores de duplicado se silencian.
   * @param {{id:string,title:string,uploader?:string|null,duration?:number|null,thumbnail?:string|null}} meta
   */
  async addFromMeta(meta) {
    set({ error: null });
    const { data: { session } } = await supabase.auth.getSession();
    const userId = session?.user?.id;
    if (!userId) throw new Error('No hay sesión activa');
    const track = await api.libraryAddFromMeta({ meta, userId });
    if (isDesktop) await pushTrack(track);
    set((s) => mergeTrack(s, track));
    return track;
  },

  /** Borra un track de la biblioteca (remoto + local). */
  async remove(trackId) {
    const cur = get().tracks.find((t) => t.id === trackId);
    await tryOrQueue(
      () => deleteTrackRemote(trackId),
      { kind: 'track.delete', payload: { id: trackId } }
    );
    set((s) => ({ tracks: s.tracks.filter((t) => t.id !== trackId) }));
    toast.show({
      message: cur ? `"${cur.title}" eliminada de tu biblioteca` : 'Canción eliminada',
      icon: 'Trash2',
    });
  },

  /**
   * Borra varios tracks de la biblioteca en lote (un único toast agregado).
   * @param {string[]} trackIds
   */
  async removeMany(trackIds) {
    const ids = [...new Set(trackIds)].filter(Boolean);
    if (ids.length === 0) return;
    await Promise.all(ids.map((id) => tryOrQueue(
      () => deleteTrackRemote(id),
      { kind: 'track.delete', payload: { id } }
    )));
    const drop = new Set(ids);
    set((s) => ({ tracks: s.tracks.filter((t) => !drop.has(t.id)) }));
    const n = ids.length;
    toast.show({
      message: `${n} ${n === 1 ? 'canción eliminada' : 'canciones eliminadas'} de tu biblioteca`,
      icon: 'Trash2',
    });
  },

  /**
   * Encola la descarga a través de `useDownloadsStore`. Esto unifica el
   * comportamiento desktop/PWA y SIEMPRE muestra la barra de progreso
   * (DownloadProgress) y el spinner por fila — clave en PWA donde la
   * descarga es lenta porque pasa por IndexedDB.
   */
  async download(trackId) {
    const t = get().tracks.find((x) => x.id === trackId);
    if (!t) return;
    // import dinámico para evitar ciclo library ↔ downloads.
    const { useDownloadsStore } = await import('./downloads.js');
    useDownloadsStore.getState().enqueue([t]);
  },

  /** Borra el archivo local (desktop) o el blob de IndexedDB (PWA). */
  async undownload(trackId) {
    const cur = get().tracks.find((t) => t.id === trackId);
    await api.libraryUndownload(trackId);
    await get().load();
    toast.show({
      message: cur ? `Descarga de "${cur.title}" eliminada` : 'Descarga eliminada',
      icon: 'Trash2',
    });
  },

  /**
   * Quita varias descargas en lote. Hace un único `load()` al final
   * (en vez de uno por track) y emite un único toast agregado.
   * @param {string[]} trackIds
   */
  async undownloadMany(trackIds) {
    const ids = [...new Set(trackIds)].filter(Boolean);
    if (ids.length === 0) return;
    for (const id of ids) {
      try { await api.libraryUndownload(id); } catch {}
    }
    await get().load();
    const n = ids.length;
    toast.show({
      message: `${n} ${n === 1 ? 'descarga eliminada' : 'descargas eliminadas'}`,
      icon: 'Trash2',
    });
  },

  /**
   * Edita metadata de un track existente (title, artist, album).
   *
   * Aplica los cambios en este orden para que la UX sea instantánea:
   *   1. OPTIMISTIC: actualiza el store local + currentTrack + queue.
   *   2. Persiste a Supabase via pushTrack (con tryOrQueue offline).
   *   3. En desktop: replica a SQLite local via IPC library:update.
   *   4. Las correcciones compartidas requieren una decisión explícita
   *      y autorización en music_edit. Sin red, solo edición personal.
   *
   * Side effects en el player:
   *   - currentTrack se reemplaza si coincide id (refresca Player bar y
   *     NowPlaying view).
   *   - queue.map para reemplazar cualquier ocurrencia del id.
   *   - MediaSession.metadata se refresca via applyMediaSessionMetadata
   *     del player engine (se dispara automaticamente al cambiar
   *     currentTrack en el useEffect[currentTrack] de use-player).
   *
   * @param {string} trackId
   * @param {{title?: string, artist?: string|null, album?: string|null}} patch
   * @returns {Promise<import('@ritmiq/core').Track>}  Track actualizado.
   */
  async updateMeta(trackId, patch, { action = 'personal', version } = {}) {
    if (!trackId) throw new Error('trackId requerido');
    if (!patch || typeof patch !== 'object') throw new Error('patch invalido');

    const current = get().tracks.find((t) => t.id === trackId);
    if (!current) throw new Error('Track no encontrado en biblioteca');

    // Sanitizar patch: trim + null para vacios opcionales.
    const cleanPatch = {};
    if (typeof patch.title === 'string') {
      const t = patch.title.trim();
      if (!t) throw new Error('El titulo no puede estar vacio');
      cleanPatch.title = t.slice(0, 500);
    }
    if (patch.artist !== undefined) {
      const a = typeof patch.artist === 'string' ? patch.artist.trim() : null;
      cleanPatch.artist = a ? a.slice(0, 500) : null;
    }
    if (patch.album !== undefined) {
      const al = typeof patch.album === 'string' ? patch.album.trim() : null;
      cleanPatch.album = al ? al.slice(0, 500) : null;
    }
    // Portada elegida a mano ("Buscar portada"): una URL que no es miniatura
    // de YouTube gana siempre a la automática (lib/track-art.js).
    if (patch.coverUrl !== undefined) {
      const c = typeof patch.coverUrl === 'string' ? patch.coverUrl.trim() : '';
      if (c && !/^https?:\/\//.test(c)) throw new Error('URL de portada invalida');
      cleanPatch.coverUrl = c || null;
    }

    // Si no hubo cambios reales, no-op.
    const hasChange = Object.entries(cleanPatch).some(
      ([k, v]) => current[k] !== v,
    );
    if (!hasChange && action === 'personal') return current;

    let next = { ...current, ...cleanPatch, metadataEdited: true };
    if (version) {
      const { data, error } = await supabase.rpc('music_edit', {
        p_track: trackId, p_version: version, p_action: action, p_title: next.title,
        p_artist: next.artist ?? null, p_album: next.album ?? null, p_cover: next.coverUrl ?? null,
      });
      if (error || !data) throw new Error(error?.code === '40001'
        ? 'La canción cambió. Cierra y vuelve a abrir el editor.' : 'No se pudo guardar la corrección.');
      if (!get().tracks.some(t => t.id === trackId && t.userId === current.userId)) return;
      Object.assign(cleanPatch, { title: data.title, artist: data.artist, album: data.album, coverUrl: data.cover_url });
      next = { ...current, ...cleanPatch, metadataEdited: data.metadata_edited };
    } else if (action !== 'personal') throw new Error('Conéctate para modificar el catálogo.');

    // 1. OPTIMISTIC: actualizar store local INMEDIATAMENTE.
    set((s) => {
      const idx = s.tracks.findIndex((t) => t.id === trackId);
      if (idx < 0) return s;
      const arr = s.tracks.slice();
      arr[idx] = next;
      return { tracks: arr };
    });

    // 2. Sincronizar player state: currentTrack + queue. Esto refresca
    //    la barra del Player, NowPlaying y dispara MediaSession update
    //    via el useEffect[currentTrack] en use-player.
    const playerState = usePlayerStore.getState();
    const playerPatch = {};
    if (playerState.currentTrack?.id === trackId) {
      playerPatch.currentTrack = next;
    }
    if (Array.isArray(playerState.queue) && playerState.queue.some((t) => t.id === trackId)) {
      playerPatch.queue = playerState.queue.map((t) => (t.id === trackId ? next : t));
    }
    if (Object.keys(playerPatch).length > 0) {
      playerState.patch(playerPatch);
    }

    // 3. Persistir a Supabase (RLS owner-only). El UPDATE viaja por
    //    Realtime a otros devices del mismo user automaticamente.
    if (!version) await tryOrQueue(
      () => pushTrack(next),
      { kind: 'track.upsert', payload: next },
    );

    // 4. Replicar a SQLite local en desktop via IPC dedicado.
    if (isDesktop && typeof api.libraryUpdate === 'function') {
      try { await api.libraryUpdate(trackId, { ...cleanPatch, metadataEdited: next.metadataEdited }); } catch (err) {
        console.warn('[library.updateMeta] SQLite update failed (no fatal):', err?.message);
      }
    }

    if (!isDesktop) cacheTracks(get().tracks, current.userId).catch(() => {});
    if (next.ytId) useArtStore.getState()._lookup([next.ytId]).catch(() => {});
    toast.success('Cambios guardados', { icon: 'Check' });
    return next;
  },

  applyReviewed(items) {
    const changes = new Map(items.map(x => [x.id, x]));
    const replace = track => {
      const change = changes.get(track?.id);
      return change ? { ...track, title: change.proposed, artist: change.performer, metadataEdited: true } : track;
    };
    const tracks = get().tracks.map(replace);
    set({ tracks });
    const player = usePlayerStore.getState();
    player.patch({ currentTrack: replace(player.currentTrack), queue: player.queue.map(replace) });
    if (!isDesktop) cacheTracks(tracks, tracks[0]?.userId).catch(() => {});
    else for (const track of tracks) if (changes.has(track.id)) api.librarySyncRemote(track).catch(() => {});
  },

  reset() {
    set({ tracks: [], error: null });
  },

  /**
   * Aplica un evento Realtime (INSERT/UPDATE/DELETE) sobre la tabla `tracks`.
   * Los campos por-dispositivo (isDownloaded/filePath) NO se sobreescriben.
   */
  applyRemote({ eventType, new: row, old }) {
    if (eventType === 'DELETE') {
      const id = old?.id;
      if (!id) return;
      set((s) => ({ tracks: s.tracks.filter((t) => t.id !== id) }));
      // Replicar borrado a SQLite local en desktop.
      if (isDesktop) api.libraryDeleteRemote(id).catch(() => {});
      return;
    }
    if (!row) return;
    const incoming = remoteRowToTrack(row);
    set((s) => {
      const idx = s.tracks.findIndex((t) => t.id === incoming.id);
      if (idx >= 0) {
        const cur = s.tracks[idx];
        const next = s.tracks.slice();
        next[idx] = {
          ...incoming,
          isDownloaded: cur.isDownloaded,
          filePath: cur.filePath,
        };
        return { tracks: next };
      }
      return { tracks: [incoming, ...s.tracks] };
    });
    const updated = get().tracks.find(t => t.id === incoming.id);
    const player = usePlayerStore.getState();
    if (updated && (player.currentTrack?.id === updated.id || player.queue?.some(t => t.id === updated.id))) {
      player.patch({
        ...(player.currentTrack?.id === updated.id ? { currentTrack: updated } : {}),
        queue: player.queue.map(t => t.id === updated.id ? updated : t),
      });
    }
    // Replicar a SQLite local para que el LAN server pueda servir el track.
    if (isDesktop) api.librarySyncRemote(incoming).catch(() => {});
  },
}));

function remoteRowToTrack(r) {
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
    filePath: null,
    isDownloaded: false,
    createdAt: r.created_at,
  };
}

function mergeTrack(state, track) {
  const idx = state.tracks.findIndex((t) => t.id === track.id);
  if (idx >= 0) {
    const next = state.tracks.slice();
    next[idx] = track;
    return { tracks: next };
  }
  return { tracks: [track, ...state.tracks] };
}
