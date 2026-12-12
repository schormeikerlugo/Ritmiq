/**
 * Vista fullscreen "Now Playing" estilo Spotify para mobile.
 *
 * - Slide-up animado al abrir, slide-down al cerrar.
 * - Swipe-down en el header cierra la vista.
 * - Background con gradiente del color dominante del cover → bg-0.
 * - Scrubber draggable que llama backend.seek() al soltar.
 * - Controles grandes: shuffle, prev, play/pause (64px), next, repeat.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import { usePlayerStore } from '../../stores/player.js';
import { useJamStore } from '../../stores/jam.js';
import { toast } from '../../stores/toast.js';
import { useViewStore } from '../../stores/view.js';
import { useLibraryStore } from '../../stores/library.js';
import { usePlaylistsStore } from '../../stores/playlists.js';
import { isEphemeralTrack } from '../../lib/track-helpers.js';
import { getDominantColor } from '../../lib/dominant-color.js';
import { Icon } from '../Icon/Icon.jsx';
import { SaveDialog } from '../SaveDialog/SaveDialog.jsx';
import { EditTrackDialog } from '../EditTrackDialog/EditTrackDialog.jsx';
import { JamModal } from '../Jam/JamModal.jsx';
import { ArtistInfoPanel } from './ArtistInfoPanel.jsx';
import { buildShareLink, copyToClipboard } from '../../lib/share.js';
import { getSharedBackend } from '../../lib/use-player.js';
import { useBpmPulse } from '../../lib/use-bpm-pulse.js';
import { useWakeLock } from '../../lib/use-wake-lock.js';
import { hapticTap } from '../../lib/haptics.js';
import { useSocialStore } from '../../stores/social.js';
import { ShareToFriendModal } from '../ShareToFriendModal/ShareToFriendModal.jsx';
import { LyricsPanel } from './LyricsPanel.jsx';
import { Visualizer } from './Visualizer.jsx';
import { useSettingsStore } from '../../stores/settings.js';
import { DropdownMenu } from '../DropdownMenu/DropdownMenu.jsx';
import { useMobileViewport } from '../../lib/use-mobile-viewport.js';
import { useLoadingBar, formatLoadingSeconds } from '../../lib/use-loading-bar.js';
import styles from './NowPlaying.module.css';
import { isLowPerf } from '../../lib/perf-mode.js';
import { TrackImg } from '../primitives/TrackImg.jsx';
import { useTrackCover } from '../../lib/track-art.js';

function fmt(sec) {
  if (!Number.isFinite(sec)) return '0:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60).toString().padStart(2, '0');
  return `${m}:${s}`;
}

export function NowPlaying() {
  const open = useViewStore((s) => s.nowPlayingOpen);
  const close = useViewStore((s) => s.closeNowPlaying);
  const toggleQueue = useViewStore((s) => s.toggleQueue);
  // Letras: estado compartido (lo controlan tanto NowPlaying como el botón
  // del Player en desktop).
  const lyricsOpen = useViewStore((s) => s.lyricsOpen);
  const setLyricsOpen = useViewStore((s) => s.setLyricsOpen);
  // En desktop NowPlaying es un panel lateral que se cierra hacia la derecha
  // (animación fade-in-right); en móvil es fullscreen que baja. La flecha de
  // cerrar refleja la dirección: derecha en desktop, abajo en móvil.
  const isMobile = useMobileViewport(768);

  const currentTrack = usePlayerStore((s) => s.currentTrack);
  const isPlaying = usePlayerStore((s) => s.isPlaying);
  const positionSeconds = usePlayerStore((s) => s.positionSeconds);
  const durationSeconds = usePlayerStore((s) => s.durationSeconds);
  const shuffle = usePlayerStore((s) => s.shuffle);
  const repeat = usePlayerStore((s) => s.repeat);
  const togglePlay = usePlayerStore((s) => s.togglePlay);
  const toggleShuffle = usePlayerStore((s) => s.toggleShuffle);
  const cycleRepeat = usePlayerStore((s) => s.cycleRepeat);
  const next = usePlayerStore((s) => s.next);
  const prev = usePlayerStore((s) => s.prev);
  const patch = usePlayerStore((s) => s.patch);

  const isFavorite = usePlaylistsStore((s) => s.isFavorite);
  const favoritesId = usePlaylistsStore((s) => s.favoritesId);
  const addTrack = usePlaylistsStore((s) => s.addTrack);
  const toggleFavorite = usePlaylistsStore((s) => s.toggleFavorite);
  const persistEphemeral = useLibraryStore((s) => s.persistEphemeral);

  const radioMode = usePlayerStore((s) => s.radioMode);
  const startRadio = usePlayerStore((s) => s.startRadio);
  // En una jam como GUEST el host controla la reproduccion: deshabilitamos
  // los controles de transporte (el guard central de use-jam-sync ademas
  // revierte cualquier cambio que se cuele por otra via).
  const jamMode = useJamStore((s) => s.mode);
  const suggestTrackToJam = useJamStore((s) => s.suggestTrack);
  const isJamGuest = jamMode === 'guest';

  // Mantener la pantalla encendida solo cuando NowPlaying esta abierto
  // Y hay reproduccion activa. El cover gigante + el scrubber + los
  // controles son la "vista cinema" \u2014 el usuario espera que no se
  // apague la pantalla. Cuando se pausa o se cierra el panel, se
  // libera el lock para no drenar bateria innecesariamente.
  //
  // iOS PWA 16.4+ soporta Screen Wake Lock. Sin instalar (browser tab)
  // no, pero el hook silenciosamente no hace nada \u2014 sin crash.
  useWakeLock(open && isPlaying);
  const stopRadio = usePlayerStore((s) => s.stopRadio);

  // BPM-reactive pulse del cover. Solo activo cuando NowPlaying esta
  // visible (open === true) para no consumir CPU en idle. El primer
  // acceso a getAnalyser inicializa el WebAudio graph.
  const bpmScale = useBpmPulse(getSharedBackend(), open);

  const [bgColor, setBgColor] = useState('var(--color-bg-1)');
  const [closing, setClosing] = useState(false);
  const [saveOpen, setSaveOpen] = useState(false);
  const [editOpen, setEditOpen] = useState(false);
  const [jamOpen, setJamOpen] = useState(false);
  const [shareToFriendOpen, setShareToFriendOpen] = useState(false);
  const visualizerEnabled = useSettingsStore((s) => s.visualizerEnabled);
  const setVisualizerEnabled = useSettingsStore((s) => s.setVisualizerEnabled);
  const friends = useSocialStore((s) => s.friends);

  /**
   * Toggle del visualizer. CRITICO iOS PWA + Electron: inicializar el
   * WebAudio graph SINCRONICAMENTE dentro del gesto del click. Sin esto
   * el AudioContext queda 'suspended' y getAnalyser() devuelve null,
   * con el resultado que el canvas no dibuja nada (causa que reporto
   * el usuario: "no veo que haga alguna funcion").
   *
   * Mismo patron que PlaybackSection.handleEqToggle. Si initGraphFromGesture
   * falla (AudioContext API no disponible o sin track sonando), aborta
   * sin tocar el setting \u2014 puerta trasera: el state queda igual y
   * el usuario puede reintentar tras dar play.
   */
  const handleVisualizerToggle = () => {
    const next = !visualizerEnabled;
    if (!next) {
      // Apagar es seguro siempre, no requiere gesto.
      setVisualizerEnabled(false);
      return;
    }
    const backend = getSharedBackend();
    if (!backend?.initGraphFromGesture) {
      // Backend no disponible \u2014 silenciar y avisar via toast.
      toast.error('Motor de audio no disponible. Reproduce algo primero.');
      return;
    }
    // PASO 1 (sincrono): captura el gesto.
    const initPromise = backend.initGraphFromGesture();
    if (!initPromise) {
      toast.error('AudioContext no disponible en este entorno.');
      return;
    }
    // PASO 2 (async): si el resume tuvo exito, activar el toggle.
    initPromise.then((ok) => {
      if (!ok) {
        toast.error('No se pudo inicializar el visualizador. Reproduce algo primero.');
        return;
      }
      setVisualizerEnabled(true);
    }).catch(() => {
      toast.error('Error inicializando el visualizador.');
    });
  };
  /** Posición que muestra el scrubber mientras el usuario arrastra. null = no drag. */
  const [scrubPos, setScrubPos] = useState(null);

  const rootRef = useRef(null);
  const dragStateRef = useRef({ startY: 0, currentY: 0, dragging: false });

  // Extraer color dominante cuando cambia la cover (la oficial si la hay).
  const bestCover = useTrackCover(currentTrack, 300, { priority: true });
  useEffect(() => {
    let cancelled = false;
    if (!bestCover) {
      setBgColor('var(--color-bg-1)');
      return;
    }
    getDominantColor(bestCover).then((c) => {
      if (cancelled) return;
      setBgColor(c || 'var(--color-bg-1)');
    });
    return () => { cancelled = true; };
  }, [bestCover]);

  // Cerrar con ESC para desktop / teclado físico.
  useEffect(() => {
    if (!open) return;
    const onKey = (e) => { if (e.key === 'Escape') handleClose(); };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open]);

  // Bloquear scroll del body mientras está abierto.
  useEffect(() => {
    if (!open) return;
    const prev = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => { document.body.style.overflow = prev; };
  }, [open]);

  const ephemeral = currentTrack ? isEphemeralTrack(currentTrack) : false;
  const fav = usePlaylistsStore(s => !!currentTrack && !ephemeral && s.isFavorite(currentTrack.id));

  const handleClose = () => {
    if (closing) return;
    setClosing(true);
    setTimeout(() => {
      setClosing(false);
      close();
    }, 240);
  };

  const onHeart = async () => {
    if (!currentTrack) return;
    hapticTap();
    let id = currentTrack.id;
    if (ephemeral) {
      const persisted = await persistEphemeral(currentTrack);
      id = persisted.id;
    }
    if (favoritesId && !isFavorite(id)) await addTrack(favoritesId, id);
    else if (favoritesId) await toggleFavorite(id);
  };

  // Swipe-down: usar el header como handle.
  const onTouchStart = (e) => {
    const t = e.touches[0];
    if (!t) return;
    dragStateRef.current = { startY: t.clientY, currentY: t.clientY, dragging: true };
  };
  const onTouchMove = (e) => {
    const t = e.touches[0];
    if (!t || !dragStateRef.current.dragging) return;
    dragStateRef.current.currentY = t.clientY;
    const dy = Math.max(0, t.clientY - dragStateRef.current.startY);
    if (rootRef.current) {
      rootRef.current.style.transform = `translateY(${dy}px)`;
      rootRef.current.style.opacity = String(Math.max(0.5, 1 - dy / 600));
    }
  };
  const onTouchEnd = () => {
    if (!dragStateRef.current.dragging) return;
    const dy = dragStateRef.current.currentY - dragStateRef.current.startY;
    dragStateRef.current.dragging = false;
    if (rootRef.current) {
      rootRef.current.style.transform = '';
      rootRef.current.style.opacity = '';
    }
    if (dy > 100) handleClose();
  };

  // Scrubber: durante el drag, mostrar la posición local; al soltar, llamar seek
  // a través del store con patch (que sincroniza con el backend via use-player).
  const onScrubInput = (e) => {
    setScrubPos(Number(e.target.value));
  };
  const onScrubCommit = (e) => {
    const v = Number(e.target.value);
    setScrubPos(null);
    // Buscar el backend via window event — usamos un evento custom para no
    // crear dep cíclica con use-player. La store mantiene positionSeconds
    // como source of truth visual; el backend.seek lo aplica via el hook.
    patch({ positionSeconds: v });
    window.dispatchEvent(new CustomEvent('ritmiq:seek', { detail: { seconds: v } }));
  };

  const displayPos = scrubPos !== null ? scrubPos : positionSeconds;
  const dur = Number.isFinite(durationSeconds) && durationSeconds > 0 ? durationSeconds : 0;
  // Mientras carga la canción, el scrubber hace de barra de carga.
  const loadingBar = useLoadingBar();
  const showLoading = loadingBar.phase !== 'idle';
  const scrubPct = showLoading ? loadingBar.pct : dur ? (displayPos / dur) * 100 : 0;

  const background = useMemo(() => {
    const c = bgColor || 'var(--color-bg-1)';
    return `linear-gradient(180deg, ${c} 0%, var(--color-bg-0) 75%)`;
  }, [bgColor]);

  /** Comparte el track actual: genera link publico, copia al clipboard,
   *  y si la Share API esta disponible (mobile) abre el sheet nativo. */
  const shareCurrent = async () => {
    if (!currentTrack?.ytId) return;
    const link = buildShareLink(currentTrack);
    if (!link) return;
    // Web Share API (mobile principalmente) — bottom sheet nativo del SO.
    if (navigator?.share) {
      try {
        await navigator.share({
          title: currentTrack.title || 'Ritmiq',
          text: `${currentTrack.title}${currentTrack.artist ? ' — ' + currentTrack.artist : ''}`,
          url: link,
        });
        return;
      } catch {
        // user cancelo o no soportado → fallback a copiar
      }
    }
    const ok = await copyToClipboard(link);
    if (ok) {
      toast.success('Link copiado al portapapeles', { icon: 'Check' });
    } else {
      toast.error('No se pudo copiar el link');
    }
  };

  /** Menu desplegable del boton `⋯`. Abre un bottom sheet con acciones
   *  rapidas — guardar, modo radio, compartir. Sleep timer se anadira
   *  aqui en F2.3. */
  // Abrir EditTrackDialog desde el "⋯". Si el track es efimero, lo
  // persistimos primero — updateMeta requiere que la cancion exista
  // en la biblioteca para tener algo que actualizar.
  const openEditDialog = async () => {
    if (!currentTrack) return;
    if (ephemeral) {
      try { await persistEphemeral(currentTrack); } catch { return; }
    }
    setEditOpen(true);
  };

  // Items del menú "⋯". DropdownMenu se encarga del cierre y de elegir el
  // patrón por plataforma: dropdown anclado en desktop, bottom-sheet en PWA
  // móvil. El `icon` es un nodo React (no string) para el render del dropdown.
  const moreItems = [
    {
      id: 'save',
      label: 'Guardar en biblioteca o playlist…',
      icon: <Icon name="Plus" size={16} />,
      onClick: () => setSaveOpen(true),
    },
    {
      id: 'edit',
      label: 'Editar título, artista o portada',
      icon: <Icon name="Pencil" size={16} />,
      disabled: !currentTrack?.ytId && !currentTrack?.id,
      onClick: () => openEditDialog(),
    },
    { separator: true },
    {
      id: 'share',
      label: 'Compartir enlace…',
      icon: <Icon name="Share2" size={16} />,
      disabled: !currentTrack?.ytId,
      onClick: () => shareCurrent(),
    },
    {
      id: 'share-friend',
      label: 'Compartir con un amigo',
      icon: <Icon name="UserPlus" size={16} />,
      disabled: !currentTrack?.ytId || friends.length === 0,
      onClick: () => setShareToFriendOpen(true),
    },
    { separator: true },
    radioMode
      ? {
          id: 'radio-stop',
          label: 'Detener modo Radio',
          icon: <Icon name="X" size={16} />,
          onClick: () => stopRadio(),
        }
      : {
          id: 'radio-start',
          label: 'Iniciar modo Radio',
          icon: <Icon name="Disc3" size={16} />,
          onClick: () => startRadio(),
          disabled: !currentTrack?.artist,
        },
    ...(jamMode !== 'idle' && currentTrack ? [{
      id: 'jam-suggest',
      label: 'Sugerir a la jam',
      icon: <Icon name="Radio" size={16} />,
      onClick: () => {
        suggestTrackToJam(currentTrack)
          .then(() => toast.success('Sugerida a la jam'))
          .catch((e) => toast.error(String(e?.message ?? e)));
      },
    }] : []),
    {
      id: 'jam-mode',
      label: 'Jam con amigos',
      icon: <Icon name="Users" size={16} />,
      onClick: () => setJamOpen(true),
    },
  ];

  if (!open && !closing) return null;

  // Cuando hay artista, envolvemos los controles principales en un wrapper
  // que ocupa casi todo el viewport (calc(100vh - 12vh)). Esto empuja el
  // ArtistInfoPanel justo despues del fold, dejando que asome solo ~10%
  // del titulo "Acerca del artista" como hint de scroll. Sin artista,
  // los controles fluyen naturalmente sin necesidad de min-height.
  // hasArtistPanel: si hay artista, en el fold inicial mostramos solo
  // los controles y se asoma ~10% del titulo "Acerca del artista" tras
  // el fold. Cuando lyricsOpen=true ocupamos ese mismo espacio con la
  // letra. data-with-panel sigue activo en ambos casos para que el
  // .mainArea conserve su min-height ~100vh y empuje el panel debajo.
  const hasLowerPanel = lyricsOpen
    ? !!currentTrack
    : !!currentTrack?.artist;
  const hasArtistPanel = hasLowerPanel;

  return (
    <div
      ref={rootRef}
      className={styles.root}
      data-closing={closing}
      style={{ background }}
      role="dialog"
      aria-label="Reproductor"
    >
      <div
        className={styles.mainArea}
        data-with-panel={hasArtistPanel}
      >
      <header
        className={styles.header}
        onTouchStart={onTouchStart}
        onTouchMove={onTouchMove}
        onTouchEnd={onTouchEnd}
      >
        <button className={styles.headerBtn} onClick={handleClose} aria-label="Cerrar">
          <Icon name={isMobile ? 'ChevronDown' : 'ChevronRight'} size={24} />
        </button>
        <div className={styles.headerTitle}>
          <span className={styles.eyebrow}>
            {radioMode ? (
              <>
                <Icon name="Disc3" size={11} /> Modo Radio
              </>
            ) : 'Reproduciendo'}
          </span>
          <span className={styles.context}>{currentTrack?.album || currentTrack?.artist || 'Ritmiq'}</span>
        </div>
        <DropdownMenu
          align="right"
          label="Más opciones"
          items={moreItems}
          trigger={<Icon name="MoreHorizontal" size={22} />}
          triggerClassName={styles.headerBtn}
          wrapClassName={styles.headerMenuWrap}
        />
      </header>

      <div className={styles.coverWrap}>
        <div
          className={styles.cover}
          data-playing={isPlaying && !!currentTrack ? 'true' : undefined}
          style={{ transform: `scale(${bpmScale.toFixed(3)})` }}
        >
          {currentTrack?.coverUrl
            ? <TrackImg track={currentTrack} size={1000} priority />
            : <div className={styles.coverPlaceholder}><Icon name="Music" size={64} /></div>}
        </div>
      </div>

      <div className={styles.info}>
        <div className={styles.infoText}>
          <h1 className={styles.title}>{currentTrack?.title ?? '—'}</h1>
          <p className={styles.artist}>{currentTrack?.artist ?? '—'}</p>
        </div>
        <button
          className={styles.heartBtn}
          data-active={fav}
          onClick={onHeart}
          aria-label={fav ? 'Quitar de favoritos' : 'Añadir a favoritos'}
        >
          <Icon name="Heart" filled={fav} size={26} />
        </button>
      </div>

      <Visualizer enabled={visualizerEnabled && !!currentTrack && !isLowPerf()} />

      <div className={styles.scrubber}>
        <input
          type="range"
          min={0}
          max={dur || 1}
          step={1}
          value={displayPos}
          onChange={onScrubInput}
          onMouseUp={onScrubCommit}
          onTouchEnd={onScrubCommit}
          onKeyUp={onScrubCommit}
          disabled={!dur || isJamGuest || showLoading}
          aria-label={showLoading ? 'Cargando canción' : 'Posición de la canción'}
          className={styles.scrubInput}
          data-loading={showLoading ? loadingBar.phase : undefined}
          style={{ '--pct': `${scrubPct}%` }}
        />
        <div className={styles.times}>
          <span data-loading={showLoading || undefined} aria-live={showLoading ? 'polite' : undefined}>
            {loadingBar.phase === 'loading'
              ? `Cargando ${formatLoadingSeconds(loadingBar.elapsedMs)}`
              : loadingBar.phase === 'done'
                ? `Listo en ${formatLoadingSeconds(loadingBar.elapsedMs)}`
                : fmt(displayPos)}
          </span>
          <span>{fmt(dur)}</span>
        </div>
      </div>

      {isJamGuest && (
        <p className={styles.jamGuestHint}>
          <Icon name="Radio" size={14} /> El host controla la reproducción
        </p>
      )}

      <div className={styles.controls} data-jam-guest={isJamGuest || undefined}>
        <button
          className={styles.ctrlBtn}
          data-active={shuffle}
          onClick={toggleShuffle}
          disabled={isJamGuest}
          aria-label="Aleatorio"
        >
          <Icon name="Shuffle" size={22} />
        </button>
        <button
          className={styles.ctrlBtn}
          onClick={prev}
          disabled={isJamGuest}
          aria-label="Anterior"
        >
          <Icon name="SkipBack" size={32} filled />
        </button>
        <button
          className={styles.playBtn}
          data-primary
          onClick={togglePlay}
          disabled={isJamGuest}
          aria-label={isPlaying ? 'Pausar' : 'Reproducir'}
        >
          <Icon name={isPlaying ? 'Pause' : 'Play'} size={28} filled />
        </button>
        <button
          className={styles.ctrlBtn}
          onClick={next}
          disabled={isJamGuest}
          aria-label="Siguiente"
        >
          <Icon name="SkipForward" size={32} filled />
        </button>
        <button
          className={styles.ctrlBtn}
          data-active={repeat !== 'off'}
          onClick={cycleRepeat}
          disabled={isJamGuest}
          aria-label="Repetir"
        >
          <Icon name={repeat === 'one' ? 'Repeat1' : 'Repeat'} size={22} />
        </button>
      </div>

      <div className={styles.footer}>
        <button
          className={styles.footerBtn}
          data-active={lyricsOpen || undefined}
          aria-label={lyricsOpen ? 'Ocultar letra' : 'Mostrar letra'}
          onClick={() => setLyricsOpen(!lyricsOpen)}
          title="Letra"
        >
          <Icon name="Music2" size={20} />
        </button>
        <button
          className={styles.footerBtn}
          data-active={visualizerEnabled || undefined}
          aria-label={visualizerEnabled ? 'Ocultar visualizador' : 'Mostrar visualizador'}
          onClick={handleVisualizerToggle}
          title="Visualizador"
        >
          <Icon name="Sparkles" size={20} />
        </button>
        <button
          className={styles.footerBtn}
          onClick={() => { toggleQueue(); handleClose(); }}
          aria-label="Cola"
        >
          <Icon name="ListMusic" size={20} />
        </button>
      </div>

      </div>{/* /.mainArea */}

      {/* Panel inferior (despues del fold).
       *
       * Cuando lyricsOpen=true Y hay track con artista/titulo: mostrar
       * LyricsPanel ocupando ese espacio. Sustituye al ArtistInfoPanel
       * para no duplicar contenido y aprovechar la altura disponible
       * tras los controles principales.
       *
       * Cuando lyricsOpen=false: ArtistInfoPanel normal (asoma ~10% en
       * el fold para invitar al scroll, como antes).
       *
       * Cuando no hay artista (track sin metadata): nada (mainArea no
       * tiene min-height 100vh y los controles fluyen normales).
       */}
      {lyricsOpen && currentTrack ? (
        <LyricsPanel track={currentTrack} />
      ) : hasArtistPanel ? (
        <ArtistInfoPanel artistName={currentTrack.artist} />
      ) : null}

      {saveOpen && currentTrack && (
        <SaveDialog track={currentTrack} onClose={() => setSaveOpen(false)} />
      )}

      {editOpen && currentTrack && (
        <EditTrackDialog track={currentTrack} onClose={() => setEditOpen(false)} />
      )}

      {jamOpen && (
        <JamModal onClose={() => setJamOpen(false)} />
      )}

      {shareToFriendOpen && currentTrack && (
        <ShareToFriendModal
          track={currentTrack}
          onClose={() => setShareToFriendOpen(false)}
        />
      )}
    </div>
  );
}

