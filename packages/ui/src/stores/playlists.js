import { create } from 'zustand';
import { api, isDesktop } from '../lib/api.js';
import { supabase } from '../lib/supabase.js';
import {
  pullPlaylists, ensureFavorites, rowToPlaylist, pushPlaylist, deletePlaylistRemote,
  pullPlaylistContents, pushPlaylistTrack, removePlaylistTrackRemote,
  reorderPlaylistRemote, reorderPlaylistsRemote,
} from '../lib/sync.js';
import { tryOrQueue, purgeQueueForPlaylist, purgeQueueForPlaylistTrack } from '../lib/sync-queue.js';
import { randomId } from '../lib/id.js';
import { useLibraryStore } from './library.js';
import { useDownloadsStore } from './downloads.js';
import {
  cachePlaylists, cachePlaylistContents,
  getCachedPlaylists, getCachedPlaylistContents,
} from '../lib/local-downloads.js';
import { toast } from './toast.js';

function enqueueOfflineDownload(trackId) {
  try {
    const t = useLibraryStore.getState().tracks.find((x) => x.id === trackId);
    if (t && !t.isDownloaded) {
      useDownloadsStore.getState().enqueue([t]);
    }
  } catch {}
}

/**
 * @typedef {import('@ritmiq/core/types').Playlist} Playlist
 */

const FAVS_NAME = 'Favoritas';

/**
 * Comparador canónico de la lista de playlists: por `sortKey` DESC (drag +
 * uso; mayor = más arriba), con `createdAt` como desempate estable para las
 * que aún tienen sortKey 0 (playlists antiguas antes de la migración).
 * NOTA: "Favoritas" se pinea aparte en la UI (Sidebar/Library), no aquí.
 * @param {import('@ritmiq/core/types').Playlist} a
 * @param {import('@ritmiq/core/types').Playlist} b
 */
function sortPlaylists(a, b) {
  const ka = a.sortKey ?? 0;
  const kb = b.sortKey ?? 0;
  if (kb !== ka) return kb - ka;
  return String(a.createdAt ?? '').localeCompare(String(b.createdAt ?? ''));
}

export const usePlaylistsStore = create((set, get) => ({
  /** @type {Playlist[]} */
  playlists: [],
  /** id de la playlist 'Favoritas' */
  favoritesId: null,
  /** @type {Record<string,string[]>}  trackIds por playlistId */
  contents: {},
  loading: false,
  error: null,

  async load() {
    set({ loading: true, error: null });
    try {
      const { data: { session } } = await supabase.auth.getSession();
      const userId = session?.user?.id;
      if (!userId) {
        set({ playlists: [], favoritesId: null, contents: {}, loading: false });
        return;
      }

      // ── 1. HIDRATAR desde Dexie inmediatamente (offline-first) ──
      // Si no hay red, este es el único origen de datos y la app sigue usable.
      if (!isDesktop) {
        try {
          const [cachedPls, cachedContents] = await Promise.all([
            getCachedPlaylists(),
            getCachedPlaylistContents(),
          ]);
          const ownPlaylists = cachedPls.filter((p) => p.userId === userId);
          if (ownPlaylists.length > 0) {
            const favs = ownPlaylists.find((p) => p.isFavorites)
              ?? ownPlaylists.find((p) => p.isFavorites === undefined && p.name === FAVS_NAME);
            set({
              playlists: ownPlaylists.sort(sortPlaylists),
              favoritesId: favs?.id ?? null,
              contents: Object.fromEntries(ownPlaylists.map((p) => [p.id, cachedContents[p.id] ?? []])),
            });
          }
        } catch (e) {
          console.warn('[playlists] cache hidratación falló:', e?.message ?? e);
        }
      }

      // ── 2. PULL desde Supabase y refrescar cache ──
      let remote, contents;
      try {
        remote = await pullPlaylists(userId);
        contents = await pullPlaylistContents();
      } catch (e) {
        // Sin internet: nos quedamos con lo hidratado de Dexie.
        console.info('[playlists] sin red — usando cache local');
        set({ loading: false });
        return;
      }

      // Asegurar 'Favoritas'
      let favs = remote.find((p) => p.isFavorites);
      if (!favs) {
        try {
          favs = await ensureFavorites();
          remote.unshift(favs);
        } catch (err) {
          // Si falla por FK (auth.users sin la fila), la sesión es inválida
          // → sign out automático para que el usuario vuelva a registrarse.
          const code = err?.code ?? err?.details ?? '';
          if (String(code).includes('23503') || String(err?.message ?? '').includes('foreign key')) {
            console.warn('[playlists] sesión inválida, cerrando sesión');
            await supabase.auth.signOut();
            set({ playlists: [], favoritesId: null, contents: {}, loading: false, error: 'Sesión expirada. Vuelve a iniciar sesión.' });
            return;
          }
          throw err;
        }
      }

      // Replicar a SQLite local en desktop
      if (isDesktop) {
        for (const p of remote) await api.playlistsUpsert(p);
      }

      set({
        playlists: remote.slice().sort(sortPlaylists),
        favoritesId: favs.id,
        contents,
        loading: false,
      });

      // Persistir cache para próximo arranque offline.
      if (!isDesktop) {
        cachePlaylists(remote).catch(() => {});
        cachePlaylistContents(contents).catch(() => {});
      }
    } catch (err) {
      set({ error: String(err?.message ?? err), loading: false });
    }
  },

  /** Crea una playlist nueva. */
  /**
   * Crea una playlist. `opts` opcional permite fijar visibilidad y origen
   * (para copias jaladas del perfil de un amigo).
   * @param {string} name
   * @param {{ visibility?: 'private'|'friends'|'public', coverUrl?: string|null, sourcePlaylistId?: string|null, sourceOwnerId?: string|null, silent?: boolean }} [opts]
   */
  async create(name, opts = {}) {
    const { data: { session } } = await supabase.auth.getSession();
    const userId = session?.user?.id;
    if (!userId) throw new Error('No hay sesión');
    const now = new Date().toISOString();
    /** @type {Playlist} */
    const p = {
      id: randomId(),
      userId,
      name,
      isOffline: false,
      coverUrl: opts.coverUrl ?? null,
      createdAt: now,
      updatedAt: now,
      visibility: opts.visibility ?? 'private',
      sourcePlaylistId: opts.sourcePlaylistId ?? null,
      sourceOwnerId: opts.sourceOwnerId ?? null,
      isFavorites: false,
    };
    await tryOrQueue(() => pushPlaylist(p), { kind: 'playlist.upsert', payload: p });
    if (isDesktop) await api.playlistsUpsert(p);
    set((s) => ({
      playlists: s.playlists.some((playlist) => playlist.id === p.id) ? s.playlists : [...s.playlists, p],
    }));
    if (!opts.silent) toast.success(`Playlist "${name}" creada`, { icon: 'ListMusic' });
    return p;
  },

  async applySavedSnapshot(playlist, trackIds) {
    set((s) => ({
      playlists: [...s.playlists.filter((p) => p.id !== playlist.id), playlist].sort(sortPlaylists),
      contents: { ...s.contents, [playlist.id]: trackIds },
    }));

    if (isDesktop) {
      await api.playlistsUpsert(playlist);
      for (const trackId of trackIds) await api.playlistsAddTrack({ playlistId: playlist.id, trackId });
      await api.playlistsReorder({ playlistId: playlist.id, orderedTrackIds: trackIds });
    } else {
      cachePlaylists(get().playlists).catch(() => {});
      cachePlaylistContents(get().contents).catch(() => {});
    }

    if (playlist.isOffline) trackIds.forEach(enqueueOfflineDownload);
  },

  /**
   * Cambia la visibilidad de una playlist (private|friends|public).
   * @param {string} id
   * @param {'private'|'friends'|'public'} visibility
   */
  async setVisibility(id, visibility) {
    const cur = get().playlists.find((p) => p.id === id);
    if (!cur) return;
    if (id === get().favoritesId) {
      toast.show({ message: 'Favoritas es siempre privada', icon: 'Lock' });
      return;
    }
    const next = { ...cur, visibility, updatedAt: new Date().toISOString() };
    await tryOrQueue(() => pushPlaylist(next), { kind: 'playlist.upsert', payload: next });
    if (isDesktop) await api.playlistsUpsert(next);
    set((s) => ({ playlists: s.playlists.map((p) => (p.id === id ? next : p)) }));
    const label = visibility === 'public' ? 'Pública' : visibility === 'friends' ? 'Solo amigos' : 'Privada';
    toast.success(`"${cur.name}" ahora es ${label}`, {
      icon: visibility === 'public' ? 'Globe' : visibility === 'friends' ? 'Users' : 'Lock',
    });
  },

  async rename(id, name) {
    const cur = get().playlists.find((p) => p.id === id);
    if (!cur) return;
    const next = { ...cur, name, updatedAt: new Date().toISOString() };
    await tryOrQueue(() => pushPlaylist(next), { kind: 'playlist.upsert', payload: next });
    if (isDesktop) await api.playlistsUpsert(next);
    set((s) => ({ playlists: s.playlists.map((p) => (p.id === id ? next : p)) }));
    toast.show({ message: `Renombrada a "${name}"`, icon: 'Pencil' });
  },

  async setOffline(id, isOffline) {
    const cur = get().playlists.find((p) => p.id === id);
    if (!cur) return;
    const next = { ...cur, isOffline, updatedAt: new Date().toISOString() };
    await tryOrQueue(() => pushPlaylist(next), { kind: 'playlist.upsert', payload: next });
    if (isDesktop) await api.playlistsUpsert(next);
    set((s) => ({ playlists: s.playlists.map((p) => (p.id === id ? next : p)) }));
    toast.show({
      message: isOffline
        ? `"${cur.name}" se descargará para offline`
        : `"${cur.name}" ya no estará offline`,
      icon: isOffline ? 'ArrowDownToLine' : 'Cloud',
    });
  },

  async setCover(id, coverUrl) {
    const cur = get().playlists.find((p) => p.id === id);
    if (!cur) return;
    const next = { ...cur, coverUrl, updatedAt: new Date().toISOString() };
    await tryOrQueue(() => pushPlaylist(next), { kind: 'playlist.upsert', payload: next });
    if (isDesktop) await api.playlistsUpsert(next);
    set((s) => ({ playlists: s.playlists.map((p) => (p.id === id ? next : p)) }));
    toast.success(
      coverUrl ? 'Portada actualizada' : 'Portada eliminada',
      { icon: coverUrl ? 'Check' : 'Trash2' },
    );
  },

  async remove(id) {
    if (id === get().favoritesId) throw new Error('No se puede borrar Favoritas');
    const cur = get().playlists.find((p) => p.id === id);

    // OPTIMISTA: quitar del store PRIMERO para que la UI reaccione al instante
    // y nunca quede bloqueada esperando la red (era una causa de "pantalla
    // negra": el modal quedaba con busy=true si el remoto tardaba/colgaba).
    set((s) => {
      const { [id]: _, ...rest } = s.contents;
      return { playlists: s.playlists.filter((p) => p.id !== id), contents: rest };
    });
    toast.show({
      message: cur ? `Playlist "${cur.name}" eliminada` : 'Playlist eliminada',
      icon: 'Trash2',
    });

    // Purgar de la cola cualquier op pendiente de esta playlist (upsert/tracks)
    // ANTES de encolar el delete. Sin esto, un `playlist.upsert` viejo (p.ej.
    // de crear/jalar/cambiar visibilidad mientras no había red) resucitaba la
    // playlist al drenar la cola tras el delete → "no se borra, reaparece".
    purgeQueueForPlaylist(id);

    // Persistencia best-effort (tryOrQueue encola si no hay red; si falla por
    // otra causa, no revierte la UI — la próxima sincronización reconcilia).
    try {
      await tryOrQueue(() => deletePlaylistRemote(id), { kind: 'playlist.delete', payload: { id } });
      if (isDesktop) await api.playlistsDelete(id);
    } catch (e) {
      console.error('[playlists] remove remoto falló', e);
    }
  },

  /** Añade un track a una playlist (idempotente). */
  async addTrack(playlistId, trackId) {
    const list = get().contents[playlistId] ?? [];
    if (list.includes(trackId)) return;
    const position = list.length;
    try {
      await tryOrQueue(
        () => pushPlaylistTrack(playlistId, trackId, position),
        { kind: 'playlist_track.add', payload: { playlistId, trackId, position } }
      );
    } catch (err) {
      // 409 (duplicate / FK race entre workers paralelos). Si el track ya
      // estaba o si el FK aún no resolvió, lo absorbemos como no-op
      // — la siguiente sincronización lo resolverá.
      const msg = String(err?.message ?? err ?? '');
      if (!msg.match(/duplicate|conflict|409/i)) throw err;
    }
    if (isDesktop) {
      try { await api.playlistsAddTrack({ playlistId, trackId }); } catch {}
    }
    set((s) => ({
      contents: { ...s.contents, [playlistId]: [...(s.contents[playlistId] ?? []), trackId] },
    }));

    // Toast — distingue Favoritas del resto de playlists.
    const pl = get().playlists.find((p) => p.id === playlistId);
    const isFavs = playlistId === get().favoritesId;
    toast.success(
      isFavs ? 'Añadida a Favoritas' : `Añadida a "${pl?.name ?? 'la playlist'}"`,
      { icon: isFavs ? 'Heart' : 'Check' },
    );

    // Si la playlist es offline, encolar descarga del track recien anadido.
    // Funciona tanto en desktop (IPC) como en PWA (IndexedDB blob).
    // (carga lazy para evitar ciclo: playlists -> library -> playlists)
    if (pl?.isOffline) {
      enqueueOfflineDownload(trackId);
    }
  },

  async removeTrack(playlistId, trackId) {
    // Quitar del store primero (optimista) y purgar cualquier add pendiente del
    // mismo track para que no reaparezca al drenar la cola.
    purgeQueueForPlaylistTrack(playlistId, trackId);
    set((s) => ({
      contents: {
        ...s.contents,
        [playlistId]: (s.contents[playlistId] ?? []).filter((id) => id !== trackId),
      },
    }));
    try {
      await tryOrQueue(
        () => removePlaylistTrackRemote(playlistId, trackId),
        { kind: 'playlist_track.remove', payload: { playlistId, trackId } }
      );
      if (isDesktop) await api.playlistsRemoveTrack({ playlistId, trackId });
    } catch (e) {
      console.error('[playlists] removeTrack remoto falló', e);
    }

    const pl = get().playlists.find((p) => p.id === playlistId);
    const isFavs = playlistId === get().favoritesId;
    toast.show({
      message: isFavs ? 'Quitada de Favoritas' : `Quitada de "${pl?.name ?? 'la playlist'}"`,
      icon: isFavs ? 'Heart' : 'Check',
    });
  },

  /**
   * Añade varios tracks a una playlist en una sola operación.
   * Optimistic + persistencia remota/SQLite por track, pero un único
   * `set` de estado y un único toast agregado.
   * @param {string} playlistId
   * @param {string[]} trackIds
   */
  async addTracks(playlistId, trackIds) {
    const existing = new Set(get().contents[playlistId] ?? []);
    // Dedup contra lo ya presente y contra duplicados en la entrada.
    const fresh = [];
    const seen = new Set();
    for (const id of trackIds) {
      if (!id || existing.has(id) || seen.has(id)) continue;
      seen.add(id);
      fresh.push(id);
    }
    if (fresh.length === 0) return;

    const basePos = existing.size;
    // Persistencia remota/SQLite por track. Absorbe 409 (duplicado/FK race).
    await Promise.all(fresh.map(async (trackId, i) => {
      const position = basePos + i;
      try {
        await tryOrQueue(
          () => pushPlaylistTrack(playlistId, trackId, position),
          { kind: 'playlist_track.add', payload: { playlistId, trackId, position } }
        );
      } catch (err) {
        const msg = String(err?.message ?? err ?? '');
        if (!msg.match(/duplicate|conflict|409/i)) throw err;
      }
      if (isDesktop) {
        try { await api.playlistsAddTrack({ playlistId, trackId }); } catch {}
      }
    }));

    set((s) => ({
      contents: {
        ...s.contents,
        [playlistId]: [...(s.contents[playlistId] ?? []), ...fresh],
      },
    }));

    const pl = get().playlists.find((p) => p.id === playlistId);
    const isFavs = playlistId === get().favoritesId;
    const n = fresh.length;
    toast.success(
      isFavs
        ? `${n} ${n === 1 ? 'canción añadida' : 'canciones añadidas'} a Favoritas`
        : `${n} ${n === 1 ? 'canción añadida' : 'canciones añadidas'} a "${pl?.name ?? 'la playlist'}"`,
      { icon: isFavs ? 'Heart' : 'Check' },
    );

    // Auto-download en lote si la playlist es offline.
    if (pl?.isOffline) {
      try {
        const libTracks = useLibraryStore.getState().tracks;
        const toDl = fresh
          .map((id) => libTracks.find((t) => t.id === id))
          .filter((t) => t && !t.isDownloaded);
        if (toDl.length) useDownloadsStore.getState().enqueue(toDl);
      } catch {}
    }
  },

  /**
   * Quita varios tracks de una playlist en una sola operación.
   * @param {string} playlistId
   * @param {string[]} trackIds
   */
  async removeTracks(playlistId, trackIds) {
    const present = new Set(get().contents[playlistId] ?? []);
    const targets = [...new Set(trackIds)].filter((id) => present.has(id));
    if (targets.length === 0) return;

    // Optimista + purga de adds pendientes ANTES del remoto (evita resurección
    // por la cola).
    const drop = new Set(targets);
    for (const trackId of targets) purgeQueueForPlaylistTrack(playlistId, trackId);
    set((s) => ({
      contents: {
        ...s.contents,
        [playlistId]: (s.contents[playlistId] ?? []).filter((id) => !drop.has(id)),
      },
    }));

    await Promise.all(targets.map(async (trackId) => {
      try {
        await tryOrQueue(
          () => removePlaylistTrackRemote(playlistId, trackId),
          { kind: 'playlist_track.remove', payload: { playlistId, trackId } }
        );
        if (isDesktop) await api.playlistsRemoveTrack({ playlistId, trackId });
      } catch (e) {
        console.error('[playlists] removeTracks remoto falló', e);
      }
    }));

    const pl = get().playlists.find((p) => p.id === playlistId);
    const isFavs = playlistId === get().favoritesId;
    const n = targets.length;
    toast.show({
      message: isFavs
        ? `${n} ${n === 1 ? 'canción quitada' : 'canciones quitadas'} de Favoritas`
        : `${n} ${n === 1 ? 'canción quitada' : 'canciones quitadas'} de "${pl?.name ?? 'la playlist'}"`,
      icon: isFavs ? 'Heart' : 'Check',
    });
  },

  /**
   * Añade o quita varios tracks de Favoritas en lote (un solo toast).
   * @param {string[]} trackIds
   * @param {boolean} add  true = añadir a favoritos, false = quitar
   */
  async toggleFavoriteMany(trackIds, add) {
    const { favoritesId, contents } = get();
    if (!favoritesId) return;
    const inFavs = new Set(contents[favoritesId] ?? []);
    const targets = add
      ? trackIds.filter((id) => !inFavs.has(id))
      : trackIds.filter((id) => inFavs.has(id));
    if (targets.length === 0) return;
    if (add) await get().addTracks(favoritesId, targets);
    else await get().removeTracks(favoritesId, targets);
  },

  /**
   * Reordena las pistas de una playlist (drag & drop).
   * Aplica optimistic update y persiste local + remoto.
   * @param {string} playlistId
   * @param {string[]} orderedTrackIds
   */
  async reorder(playlistId, orderedTrackIds) {
    // Optimistic
    set((s) => ({
      contents: { ...s.contents, [playlistId]: orderedTrackIds.slice() },
    }));
    try {
      if (isDesktop) await api.playlistsReorder({ playlistId, orderedTrackIds });
      await tryOrQueue(
        () => reorderPlaylistRemote(playlistId, orderedTrackIds),
        { kind: 'playlist_track.reorder', payload: { playlistId, orderedTrackIds } }
      );
    } catch (err) {
      console.error('[reorder] failed', err);
      // Reload contents on error to restore canonical order
      try {
        const fresh = await pullPlaylistContents();
        set({ contents: fresh });
      } catch {}
    }
  },

  /**
   * Reordena la LISTA de playlists (drag manual). `orderedIds` = ids en el
   * orden visible deseado (índice 0 = arriba). Asigna sort_key decreciente y
   * persiste. Optimistic.
   * @param {string[]} orderedIds
   */
  async reorderPlaylists(orderedIds) {
    if (!Array.isArray(orderedIds) || orderedIds.length === 0) return;
    const base = Date.now();
    const keyById = new Map(orderedIds.map((id, i) => [id, base - i]));
    set((s) => ({
      playlists: s.playlists
        .map((p) => (keyById.has(p.id) ? { ...p, sortKey: keyById.get(p.id) } : p))
        .sort(sortPlaylists),
    }));
    try {
      if (isDesktop) await api.playlistsReorderList({ orderedIds });
      await tryOrQueue(
        () => reorderPlaylistsRemote(orderedIds),
        { kind: 'playlist.reorderList', payload: { orderedIds } }
      );
    } catch (err) {
      console.error('[reorderPlaylists] failed', err);
    }
  },

  /**
   * Sube una playlist al TOPE de la lista (uso: se reprodujo de ella). Le
   * asigna el mayor sort_key (now) y reordena. Persiste como reorder de toda
   * la lista para mantener consistencia de claves.
   * @param {string} playlistId
   */
  bumpPlaylist(playlistId) {
    const { playlists } = get();
    if (!playlists.some((p) => p.id === playlistId)) return;
    // Si ya está arriba del todo, no hacer nada (evita escrituras redundantes).
    const sorted = playlists.slice().sort(sortPlaylists);
    if (sorted[0]?.id === playlistId) return;
    const orderedIds = [playlistId, ...sorted.filter((p) => p.id !== playlistId).map((p) => p.id)];
    get().reorderPlaylists(orderedIds);
  },

  /** Toggle favorito sobre un track ya persistido. */
  async toggleFavorite(trackId) {
    const { favoritesId, contents } = get();
    if (!favoritesId) return;
    const isFav = (contents[favoritesId] ?? []).includes(trackId);
    if (isFav) await get().removeTrack(favoritesId, trackId);
    else await get().addTrack(favoritesId, trackId);
  },

  isFavorite(trackId) {
    const { favoritesId, contents } = get();
    if (!favoritesId) return false;
    return (contents[favoritesId] ?? []).includes(trackId);
  },

  reset() {
    set({ playlists: [], favoritesId: null, contents: {}, error: null });
  },

  /**
   * Aplica un evento Realtime sobre la tabla `playlists`.
   * @param {{eventType:'INSERT'|'UPDATE'|'DELETE', new:any, old:any}} ev
   */
  applyRemotePlaylist({ eventType, new: row, old }) {
    if (eventType === 'DELETE') {
      const id = old?.id;
      if (!id) return;
      set((s) => {
        const { [id]: _drop, ...rest } = s.contents;
        return {
          playlists: s.playlists.filter((p) => p.id !== id),
          contents: rest,
          favoritesId: s.favoritesId === id ? null : s.favoritesId,
        };
      });
      if (isDesktop) api.playlistsDelete(id).catch(() => {});
      return;
    }
    if (!row) return;
    const incoming = rowToPlaylist(row);
    set((s) => {
      const idx = s.playlists.findIndex((p) => p.id === incoming.id);
      let playlists;
      if (idx >= 0) {
        const next = s.playlists.slice();
        next[idx] = incoming;
        playlists = next;
      } else {
        playlists = [...s.playlists, incoming];
      }
      return {
        playlists: playlists.sort(sortPlaylists),
        favoritesId: incoming.isFavorites ? incoming.id : s.favoritesId,
      };
    });
    if (isDesktop) api.playlistsUpsert(incoming).catch(() => {});
  },

  /**
   * Aplica un evento Realtime sobre `playlist_tracks`.
   * @param {{eventType:'INSERT'|'UPDATE'|'DELETE', new:any, old:any}} ev
   */
  applyRemotePlaylistTrack({ eventType, new: row, old }) {
    // Realtime no tiene filtro de propietario para esta tabla. Solo aplicar
    // eventos de las playlists propias que ya están en el store.
    const evPid = row?.playlist_id ?? old?.playlist_id;
    if (!evPid) return;
    const isMine = get().playlists.some((p) => p.id === evPid);
    if (!isMine) return;

    if (eventType === 'DELETE') {
      const playlistId = old?.playlist_id;
      const trackId = old?.track_id;
      if (!playlistId || !trackId) return;
      set((s) => ({
        contents: {
          ...s.contents,
          [playlistId]: (s.contents[playlistId] ?? []).filter((id) => id !== trackId),
        },
      }));
      if (isDesktop) api.playlistsRemoveTrack({ playlistId, trackId }).catch(() => {});
      return;
    }
    if (!row) return;
    const { playlist_id: pid, track_id: tid, position } = row;
    set((s) => {
      const cur = s.contents[pid] ?? [];
      const without = cur.filter((id) => id !== tid);
      const idx = Math.max(0, Math.min(position ?? without.length, without.length));
      const next = [...without.slice(0, idx), tid, ...without.slice(idx)];
      return { contents: { ...s.contents, [pid]: next } };
    });

    if (isDesktop && eventType === 'INSERT') {
      api.playlistsAddTrack({ playlistId: pid, trackId: tid }).catch(() => {});
    }

    // Si la playlist tiene modo offline activado, encolar descarga del nuevo
    // track también en este dispositivo (smart download).
    if (eventType === 'INSERT') {
      const pl = get().playlists.find((p) => p.id === pid);
      if (pl?.isOffline) enqueueOfflineDownload(tid);
    }
  },
}));
