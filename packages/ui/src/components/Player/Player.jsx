import { useState, useRef, useCallback } from 'react';
import { usePlayerStore } from '../../stores/player.js';
import { useLibraryStore } from '../../stores/library.js';
import { usePlaylistsStore } from '../../stores/playlists.js';
import { useViewStore } from '../../stores/view.js';
import { useJamStore } from '../../stores/jam.js';
import { isEphemeralTrack } from '../../lib/track-helpers.js';
import { SaveDialog } from '../SaveDialog/SaveDialog.jsx';
import { ShareToFriendModal } from '../ShareToFriendModal/ShareToFriendModal.jsx';
import { Icon } from '../Icon/Icon.jsx';
import { hapticTap } from '../../lib/haptics.js';
import { useLoadingBar, formatLoadingSeconds } from '../../lib/use-loading-bar.js';
import { IS_TV } from '../../lib/tv-nav.js';
import { TvConnectBlock } from '../Jam/TvConnect.jsx';
import styles from './Player.module.css';
import { TrackImg } from '../primitives/TrackImg.jsx';

function fmt(sec) {
  if (!Number.isFinite(sec)) return '0:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60).toString().padStart(2, '0');
  return `${m}:${s}`;
}

export function Player() {
  const local = usePlayerStore();
  const { shuffle, repeat, error, toggleShuffle, cycleRepeat } = local;

  const tracks = useLibraryStore((s) => s.tracks);
  const persistEphemeral = useLibraryStore((s) => s.persistEphemeral);
  const toggleFavorite = usePlaylistsStore((s) => s.toggleFavorite);
  const isFavorite = usePlaylistsStore((s) => s.isFavorite);
  const favoritesId = usePlaylistsStore((s) => s.favoritesId);
  const addTrack = usePlaylistsStore((s) => s.addTrack);
  const openNowPlaying = useViewStore((s) => s.openNowPlaying);
  const openLyrics = useViewStore((s) => s.openLyrics);
  const lyricsOpen = useViewStore((s) => s.lyricsOpen);
  const toggleLyrics = useViewStore((s) => s.toggleLyrics);
  const nowPlayingOpen = useViewStore((s) => s.nowPlayingOpen);
  const openJamModal = useJamStore((s) => s.openJamModal);
  const jamMode = useJamStore((s) => s.mode);
  // En una jam como GUEST, el host controla la reproduccion: los controles
  // de transporte locales (play/pausa/anterior/siguiente/scrub/shuffle/repeat)
  // se deshabilitan para no pelear con el sync. El guest sigue pudiendo
  // ajustar volumen, ver la letra y abrir el panel de la cola del jam.
  const isJamGuest = jamMode === 'guest';
  // Jam ALTAVOZ como invitado (p. ej. conectado a la TV con el QR): este
  // reproductor se convierte en el MANDO del altavoz. Muestra lo que suena
  // allí y sus botones le envían órdenes (requestControl), sin sonar aquí.
  const jamKind = useJamStore((s) => s.kind);
  const jamState = useJamStore((s) => s.state);
  const requestControl = useJamStore((s) => s.requestControl);
  const setSpeakerVolume = useJamStore((s) => s.setSpeakerVolume);
  const isRemote = isJamGuest && jamKind === 'speaker';
  const transportLocked = isJamGuest && !isRemote;
  const currentTrack = isRemote ? (jamState?.currentTrack ?? null) : local.currentTrack;
  const isPlaying = isRemote ? !!jamState?.isPlaying : local.isPlaying;
  const positionSeconds = isRemote ? (Number(jamState?.positionSeconds) || 0) : local.positionSeconds;
  const durationSeconds = isRemote ? (Number(jamState?.currentTrack?.durationSeconds) || 0) : local.durationSeconds;
  const volume = isRemote ? (jamState?.volume ?? local.volume) : local.volume;
  const togglePlay = isRemote ? () => requestControl(isPlaying ? 'pause' : 'play') : local.togglePlay;
  const next = isRemote ? () => requestControl('next') : local.next;
  const prev = isRemote ? () => requestControl('prev') : local.prev;
  const setVolume = isRemote ? setSpeakerVolume : local.setVolume;

  const [saveOpen, setSaveOpen] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);

  // Estado de scrub: cuando el usuario esta arrastrando, mostramos su
  // posicion tentativa en vez del positionSeconds real, asi la UI no
  // "salta hacia atras" entre el render del drag y el commit del seek.
  const [scrubPos, setScrubPos] = useState(null);
  const barRef = useRef(null);
  const draggingRef = useRef(false);

  const effectivePos = scrubPos != null ? scrubPos : positionSeconds;
  // Mientras carga la canción, la barra de tiempo hace de barra de carga.
  const loadingBar = useLoadingBar();
  const showLoading = loadingBar.phase !== 'idle';
  const progress = showLoading
    ? loadingBar.pct
    : durationSeconds
      ? Math.max(0, Math.min(100, (effectivePos / durationSeconds) * 100))
      : 0;

  /* ── Seek por click/drag en la barra de progreso ────────────────────
   * Antes el `<div className={styles.bar}>` solo tenia `cursor: pointer`
   * pero ningun handler — el click no hacia nada ni en PWA ni en Electron.
   * Usamos pointer events (cubren mouse + touch + pen en una sola API)
   * con setPointerCapture para que el drag fuera de la barra siga
   * actualizando posicion. El seek real se dispara via el mismo evento
   * `ritmiq:seek` que ya consume use-player.js -> backend.seek(). */
  const computeSecondsFromEvent = useCallback(
    (clientX) => {
      const el = barRef.current;
      if (!el || !durationSeconds) return null;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0) return null;
      const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
      return ratio * durationSeconds;
    },
    [durationSeconds],
  );

  const commitSeek = useCallback((sec) => {
    if (typeof sec !== 'number' || !Number.isFinite(sec)) return;
    if (isRemote) { requestControl('seek', sec); return; }
    window.dispatchEvent(
      new CustomEvent('ritmiq:seek', { detail: { seconds: sec } }),
    );
  }, [isRemote, requestControl]);

  const onBarPointerDown = useCallback(
    (e) => {
      if (!currentTrack || !durationSeconds) return;
      // Solo boton primario para mouse; touch/pen siempre OK.
      if (e.pointerType === 'mouse' && e.button !== 0) return;
      const sec = computeSecondsFromEvent(e.clientX);
      if (sec == null) return;
      draggingRef.current = true;
      setScrubPos(sec);
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        /* navegadores raros — seguimos sin capture */
      }
      e.preventDefault();
    },
    [currentTrack, durationSeconds, computeSecondsFromEvent],
  );

  const onBarPointerMove = useCallback(
    (e) => {
      if (!draggingRef.current) return;
      const sec = computeSecondsFromEvent(e.clientX);
      if (sec != null) setScrubPos(sec);
    },
    [computeSecondsFromEvent],
  );

  const onBarPointerEnd = useCallback(
    (e) => {
      if (!draggingRef.current) return;
      draggingRef.current = false;
      const sec = computeSecondsFromEvent(e.clientX);
      const finalSec = sec != null ? sec : scrubPos;
      setScrubPos(null);
      commitSeek(finalSec);
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {
        /* noop */
      }
    },
    [computeSecondsFromEvent, scrubPos, commitSeek],
  );

  // Accesibilidad: ←/→ mueven 5s, Shift+←/→ mueven 15s, Home/End saltan a 0/dur.
  const onBarKeyDown = useCallback(
    (e) => {
      if (!currentTrack || !durationSeconds) return;
      const step = e.shiftKey ? 15 : 5;
      let next = positionSeconds;
      if (e.key === 'ArrowRight') next = positionSeconds + step;
      else if (e.key === 'ArrowLeft') next = positionSeconds - step;
      else if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = durationSeconds;
      else return;
      e.preventDefault();
      next = Math.max(0, Math.min(durationSeconds, next));
      commitSeek(next);
    },
    [currentTrack, durationSeconds, positionSeconds, commitSeek],
  );
  const ephemeral = currentTrack ? isEphemeralTrack(currentTrack) : false;
  const inLibrary = !!currentTrack && !ephemeral &&
                    tracks.some((t) => t.id === currentTrack.id);
  const fav = usePlaylistsStore(s => !!currentTrack && !ephemeral && s.isFavorite(currentTrack.id));

  const onHeart = async (e) => {
    e?.stopPropagation();
    if (!currentTrack) return;
    // Haptic confirmacion en Android \u2014 hace que el like se sienta
    // tangible. iOS no-op (Apple no expone haptics a Web).
    hapticTap();
    let id = currentTrack.id;
    if (ephemeral) {
      const persisted = await persistEphemeral(currentTrack);
      id = persisted.id;
    }
    if (favoritesId && !isFavorite(id)) {
      await addTrack(favoritesId, id);
    } else if (favoritesId) {
      await toggleFavorite(id);
    }
  };

  const onPlus = (e) => {
    e?.stopPropagation();
    if (!currentTrack) return;
    setSaveOpen(true);
  };

  const onShare = (e) => {
    e?.stopPropagation();
    if (!currentTrack) return;
    hapticTap();
    setShareOpen(true);
  };

  // Tap en la zona del cover/meta en mobile → abrir NowPlaying.
  const onExpand = () => {
    if (!currentTrack) return;
    openNowPlaying();
  };

  // Letra (desktop): si NowPlaying ya está abierto, alternar el panel de
  // letra in-situ; si está cerrado, abrirlo mostrando la letra.
  const onLyrics = () => {
    if (!currentTrack) return;
    if (nowPlayingOpen) toggleLyrics();
    else openLyrics();
  };

  // Jam con amigos: abre el modal global (App.jsx lo monta).
  const onJam = () => { openJamModal(); };

  return (
    <div className={styles.player} data-empty={!currentTrack}>
      {/* Barra fina superior de progreso, visible solo en mobile (CSS). */}
      <div className={styles.miniProgress} aria-hidden="true">
        <div
          className={styles.miniProgressFill}
          data-loading={showLoading ? loadingBar.phase : undefined}
          style={{ width: `${progress}%` }}
        />
      </div>

      <div className={styles.left}>
        <button
          type="button"
          className={styles.now}
          onClick={onExpand}
          aria-label={currentTrack ? `Ver ${currentTrack.title} a pantalla completa` : 'Reproductor'}
          disabled={!currentTrack}
        >
          <div
            className={styles.cover}
            data-has-cover={!!currentTrack?.coverUrl}
            data-spinning={isPlaying && !!currentTrack?.coverUrl}
            aria-hidden="true"
          >
            {currentTrack?.coverUrl
              ? <TrackImg track={currentTrack} priority />
              : <div className={styles.coverPlaceholder}><Icon name="Music" size={20} /></div>}
          </div>
          <div className={styles.meta}>
            <div className={styles.title}>
              {currentTrack?.title ?? 'Nada en reproducción'}
            </div>
            <div className={styles.artist}>
              {currentTrack?.artist ?? '—'}
            </div>
          </div>
        </button>

        {currentTrack && (
          <div className={styles.trackActions}>
            <button
              className={styles.iconBtn}
              data-active={fav}
              data-heart="true"
              onClick={onHeart}
              aria-label={fav ? 'Quitar de favoritos' : 'Añadir a favoritos'}
              title={fav ? 'En favoritos' : 'Favoritar'}
            >
              <Icon name="Heart" filled={fav} size={18} />
            </button>
            {!IS_TV && <button
              className={styles.iconBtn}
              onClick={onPlus}
              aria-label="Guardar en biblioteca o playlist"
              title={inLibrary ? 'Añadir a playlist…' : 'Guardar…'}
            >
              <Icon name="Plus" size={18} />
            </button>}
            {!IS_TV && <button
              className={styles.iconBtn}
              onClick={onShare}
              aria-label="Compartir con un amigo"
              title="Compartir con un amigo"
            >
              <Icon name="Share2" size={18} />
            </button>}
          </div>
        )}
      </div>

      <div className={styles.controls} data-jam-guest={transportLocked || undefined}>
        {isRemote && (
          <p className={styles.jamGuestHint}>
            <Icon name="Volume2" size={13} /> Controlando el altavoz
          </p>
        )}
        {transportLocked && (
          <p className={styles.jamGuestHint}>
            <Icon name="Radio" size={13} /> El host controla la reproducción
          </p>
        )}
        <div className={styles.buttons}>
          <button
            className={styles.iconBtn}
            data-active={shuffle}
            onClick={toggleShuffle}
            disabled={isJamGuest}
            aria-label="Aleatorio"
          ><Icon name="Shuffle" size={18} /></button>
          <button
            className={styles.iconBtn}
            onClick={prev}
            disabled={transportLocked}
            aria-label="Anterior"
          >
            <Icon name="SkipBack" size={20} filled />
          </button>
          <button
            className={styles.playBtn}
            onClick={togglePlay}
            disabled={transportLocked}
            aria-label={isPlaying ? 'Pausar' : 'Reproducir'}
          >
            <Icon name={isPlaying ? 'Pause' : 'Play'} size={18} filled />
          </button>
          <button
            className={styles.iconBtn}
            onClick={next}
            disabled={transportLocked}
            aria-label="Siguiente"
          >
            <Icon name="SkipForward" size={20} filled />
          </button>
          <button
            className={styles.iconBtn}
            data-active={repeat !== 'off'}
            onClick={cycleRepeat}
            disabled={isJamGuest}
            aria-label="Repetir"
          ><Icon name={repeat === 'one' ? 'Repeat1' : 'Repeat'} size={18} /></button>
        </div>
        <div className={styles.progress}>
          <span
            className={styles.time}
            data-loading={showLoading || undefined}
            aria-live={showLoading ? 'polite' : undefined}
          >
            {loadingBar.phase === 'loading'
              ? formatLoadingSeconds(loadingBar.elapsedMs)
              : loadingBar.phase === 'done'
                ? `Listo en ${formatLoadingSeconds(loadingBar.elapsedMs)}`
                : fmt(effectivePos)}
          </span>
          <div
            ref={barRef}
            className={styles.bar}
            role="slider"
            tabIndex={currentTrack ? 0 : -1}
            aria-label="Posicion de la cancion"
            aria-valuemin={0}
            aria-valuemax={durationSeconds || 0}
            aria-valuenow={Math.floor(effectivePos)}
            aria-valuetext={`${fmt(effectivePos)} de ${fmt(durationSeconds)}`}
            aria-disabled={!currentTrack || !durationSeconds || transportLocked}
            data-scrubbing={scrubPos != null || undefined}
            data-locked={transportLocked || undefined}
            data-loading={showLoading ? loadingBar.phase : undefined}
            onPointerDown={transportLocked ? undefined : onBarPointerDown}
            onPointerMove={transportLocked ? undefined : onBarPointerMove}
            onPointerUp={transportLocked ? undefined : onBarPointerEnd}
            onPointerCancel={transportLocked ? undefined : onBarPointerEnd}
            onKeyDown={transportLocked ? undefined : onBarKeyDown}
          >
            <div className={styles.barFill} style={{ width: `${progress}%` }}>
              <span className={styles.barThumb} aria-hidden="true" />
            </div>
          </div>
          <span className={styles.time}>{fmt(durationSeconds)}</span>
        </div>
      </div>

      <div className={styles.right}>
        <button
          className={styles.iconBtn}
          data-active={lyricsOpen || undefined}
          onClick={onLyrics}
          disabled={!currentTrack}
          aria-label={lyricsOpen ? 'Ocultar letra' : 'Mostrar letra'}
          title="Letra"
        >
          <Icon name="Music2" size={18} />
        </button>
        {!IS_TV && <button
          className={styles.iconBtn}
          data-active={jamMode !== 'idle' || undefined}
          onClick={onJam}
          aria-label="Jam con amigos"
          title="Jam con amigos"
        >
          <Icon name="Users" size={18} />
        </button>}
        <QueueToggle />
        {/* TV: el volumen lo maneja el mando; en su lugar, conexión con QR. */}
        {IS_TV ? <TvConnectBlock /> : (
          <>
            <span className={styles.volIcon} aria-hidden="true">
              <Icon name={volume === 0 ? 'VolumeX' : 'Volume2'} size={16} />
            </span>
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              value={volume}
              onChange={(e) => setVolume(parseFloat(e.target.value))}
              className={styles.volume}
              aria-label="Volumen"
            />
          </>
        )}
      </div>

      {/* En mobile, único botón visible junto al meta: play/pause grande */}
      <button
        className={styles.mobilePlay}
        onClick={togglePlay}
        aria-label={isPlaying ? 'Pausar' : 'Reproducir'}
      >
        <Icon name={isPlaying ? 'Pause' : 'Play'} size={22} filled />
      </button>

      {error && (
        <div className={styles.errorToast} role="alert">
          <Icon name="AlertTriangle" size="sm" />
          <span className={styles.errorMsg}>No se pudo reproducir: {error}</span>
          <button
            type="button"
            className={styles.errorAction}
            onClick={() => {
              usePlayerStore.setState({ error: null });
              // Reintenta forzando re-load del track actual.
              if (currentTrack) usePlayerStore.getState().playNow([currentTrack], 0);
            }}
            aria-label="Reintentar"
          >Reintentar</button>
          <button
            type="button"
            className={styles.errorClose}
            onClick={() => usePlayerStore.setState({ error: null })}
            aria-label="Cerrar"
          ><Icon name="X" size="sm" /></button>
        </div>
      )}

      {saveOpen && currentTrack && (
        <SaveDialog
          track={currentTrack}
          onClose={() => setSaveOpen(false)}
        />
      )}
      {shareOpen && currentTrack && (
        <ShareToFriendModal
          track={currentTrack}
          onClose={() => setShareOpen(false)}
        />
      )}
    </div>
  );
}

function QueueToggle() {
  const queueOpen = useViewStore((s) => s.queueOpen);
  const toggleQueue = useViewStore((s) => s.toggleQueue);
  const queueLength = usePlayerStore((s) => s.queue.length);
  return (
    <button
      className={styles.iconBtn}
      data-active={queueOpen}
      onClick={toggleQueue}
      aria-label={queueOpen ? 'Cerrar cola' : 'Abrir cola'}
      title="Cola de reproducción"
    >
      <Icon name="ListMusic" size={18} />
      {queueLength > 0 && <span className={styles.queueBadge}>{queueLength}</span>}
    </button>
  );
}
