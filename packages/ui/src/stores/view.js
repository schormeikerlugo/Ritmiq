import { create } from 'zustand';
import { IS_TV } from '../lib/tv-nav.js';

/**
 * Restaura el estado persistido de queueOpen desde localStorage.
 *
 * Motivacion: en desktop la "cola siempre visible" es preferencia
 * personal del usuario. Antes el estado se perdia al recargar; ahora se
 * persiste y restaura al boot. Mobile ignora esto por completo \u2014 alli
 * la cola es modal full-screen, no panel lateral.
 *
 * Lectura defensiva: si localStorage no esta disponible (SSR, modo
 * incognito en algunos browsers) o el valor esta corrupto, default false.
 */
const QUEUE_OPEN_KEY = 'ritmiq.queue-open-desktop';
function loadQueueOpenInitial() {
  if (typeof localStorage === 'undefined') return false;
  // Solo aplica preferencia persistida en desktop. En mobile la cola
  // siempre arranca cerrada (es modal full-screen).
  if (typeof window !== 'undefined') {
    try {
      if (window.matchMedia?.('(max-width: 768px)').matches) return false;
    } catch {}
  }
  try {
    return localStorage.getItem(QUEUE_OPEN_KEY) === '1';
  } catch {
    return false;
  }
}
function persistQueueOpen(value) {
  if (typeof localStorage === 'undefined') return;
  // Solo persistimos cambios en desktop \u2014 mobile no debe contaminar el flag.
  if (typeof window !== 'undefined') {
    try {
      if (window.matchMedia?.('(max-width: 768px)').matches) return;
    } catch {}
  }
  try { localStorage.setItem(QUEUE_OPEN_KEY, value ? '1' : '0'); } catch {}
}

/**
 * Estado de navegación de la vista central.
 * - 'home'      → pantalla de inicio (recomendaciones futuras)
 * - 'library'   → todas las canciones guardadas
 * - 'playlist'  → una playlist concreta (usar `playlistId`)
 */

/**
 * @typedef {
 *   | { kind: 'home' }
 *   | { kind: 'library' }
 *   | { kind: 'downloads' }
 *   | { kind: 'settings' }
 *   | { kind: 'stats' }
 *   | { kind: 'friends' }
 *   | { kind: 'profile', userId: string }
 *   | { kind: 'playlist', playlistId: string }
 *   | { kind: 'ytPlaylist', ytPlaylistId: string }
 *   | { kind: 'search', query: string }
 *   | { kind: 'artist', name: string }
 *   | { kind: 'album', artist: string, album: string }
 *   | { kind: 'history' }
 * } View
 */

// Stack máximo de historial — suficiente para navegación normal sin acumular
// memoria si el usuario navega mucho dentro de una sesión.
const HISTORY_MAX = 30;

function navigateTo(set, get, view) {
  const cur = get().view;
  // No empujar al stack si vamos a la misma vista exacta.
  const sameView = JSON.stringify(cur) === JSON.stringify(view);
  if (sameView) {
    set({ view, sidebarOpen: false });
    return;
  }
  const stack = [...get().history, cur].slice(-HISTORY_MAX);
  set({ view, history: stack, sidebarOpen: false });
}

export const useViewStore = create((set, get) => ({
  /** @type {View} */
  view: { kind: 'home' },
  /** @type {View[]} historial para back. */
  history: [],
  /** Desktop: persistido en localStorage. Mobile: siempre false al boot. */
  queueOpen: loadQueueOpenInitial(),
  sidebarOpen: false, // móvil: overlay
  nowPlayingOpen: false, // mobile fullscreen player + desktop side panel
  /** Letras abiertas dentro de NowPlaying. Estado compartido para que el
   *  botón del Player (footer desktop) y el de NowPlaying lo controlen. */
  lyricsOpen: false,
  /** @type {null | 'account'}  Subvista interna de Ajustes (futuro:
   *  'devices', 'pairing', etc.). null = grid principal de Ajustes. */
  settingsSubview: null,

  /** @type {null | 'friends'|'activity'|'requests'|'search'|'inbox'}
   *  Pestaña inicial deseada al abrir FriendsView (deep-link / notif). La lee
   *  FriendsView al montar y luego se limpia. */
  friendsTab: null,
  /** @param {'friends'|'activity'|'requests'|'search'|'inbox'} tab */
  setFriendsTab: (tab) => set({ friendsTab: tab }),

  // Navegaciones "top-level" desde sidebar resetean el historial — el botón
  // "atrás" solo tiene sentido dentro de un flujo de navegación lateral
  // (search → artist → album).
  goHome:      () => set({ view: { kind: 'home' }, history: [], sidebarOpen: false }),
  goLibrary:   () => set({ view: { kind: 'library' }, history: [], sidebarOpen: false }),
  goDownloads: () => set({ view: { kind: 'downloads' }, history: [], sidebarOpen: false }),
  // Ajustes — view.kind 'settings'. goAccount mantiene el nombre por
  // backwards compat (Library header avatar lo usa) y redirige a Ajustes.
  goSettings:  () => set({ view: { kind: 'settings' }, settingsSubview: null, history: [], sidebarOpen: false }),
  goAccount:   () => set({ view: { kind: 'settings' }, settingsSubview: null, history: [], sidebarOpen: false }),
  /** @param {null|'account'} sub */
  setSettingsSubview: (sub) => set({ settingsSubview: sub }),
  goStats:     () => set({ view: { kind: 'stats' }, history: [], sidebarOpen: false }),
  goHistory:   () => set({ view: { kind: 'history' }, history: [], sidebarOpen: false }),
  /** @param {'friends'|'activity'|'requests'|'search'|'inbox'} [tab] */
  // Sidebar y BottomNav también pasan este handler directamente a onClick.
  // El evento de React no es una pestaña ni debe quedar en el store.
  goFriends: (tab) => set({
    view: { kind: 'friends' }, history: [], sidebarOpen: false,
    friendsTab: ['friends', 'activity', 'requests', 'search', 'inbox'].includes(tab) ? tab : 'friends',
  }),
  /** @param {string} userId */
  goProfile:   (userId) => navigateTo(set, get, { kind: 'profile', userId }),
  goSearchView: () => set({ view: { kind: 'search', query: '' }, history: [], sidebarOpen: false }),
  /** @param {string} playlistId */
  // TV: con historial, para que Atrás vuelva de la playlist a donde estabas
  // (Biblioteca, Inicio…). En móvil/escritorio es una sección principal.
  goPlaylist: (playlistId) => (IS_TV
    ? navigateTo(set, get, { kind: 'playlist', playlistId })
    : set({ view: { kind: 'playlist', playlistId }, history: [], sidebarOpen: false })),

  // Navegaciones "exploratorias" sí guardan historial → permiten back.
  /** @param {string} query */
  goSearch: (query) => navigateTo(set, get, { kind: 'search', query }),
  /** @param {string} name */
  goArtist: (name) => navigateTo(set, get, { kind: 'artist', name }),
  /** @param {string} artist @param {string} album */
  goAlbum: (artist, album) => navigateTo(set, get, { kind: 'album', artist, album }),
  /** @param {string} ytPlaylistId YouTube playlistId (no UUID). */
  goYtPlaylist: (ytPlaylistId) => navigateTo(set, get, { kind: 'ytPlaylist', ytPlaylistId }),

  /** Retrocede al view anterior si lo hay, sino va a home. */
  goBack: () => {
    const stack = get().history;
    if (stack.length === 0) {
      set({ view: { kind: 'home' }, history: [], sidebarOpen: false });
      return;
    }
    const next = stack[stack.length - 1];
    set({ view: next, history: stack.slice(0, -1), sidebarOpen: false });
  },

  toggleQueue: () => set((s) => {
    const next = !s.queueOpen;
    persistQueueOpen(next);
    return { queueOpen: next };
  }),
  closeQueue: () => {
    persistQueueOpen(false);
    return set({ queueOpen: false });
  },
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  closeSidebar:  () => set({ sidebarOpen: false }),
  openNowPlaying:  () => set({ nowPlayingOpen: true }),
  closeNowPlaying: () => set({ nowPlayingOpen: false }),
  toggleLyrics: () => set((s) => ({ lyricsOpen: !s.lyricsOpen })),
  setLyricsOpen: (v) => set({ lyricsOpen: !!v }),
  /** Abre NowPlaying y muestra las letras (botón del Player en desktop). */
  openLyrics: () => set({ nowPlayingOpen: true, lyricsOpen: true }),
}));
