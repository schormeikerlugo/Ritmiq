/**
 * FriendsView — pantalla principal del sistema social de Ritmiq.
 *
 * Tabs:
 *   'friends'   → lista de amigos mutuos + presencia "Escuchando ahora"
 *   'requests'  → solicitudes entrantes + enviadas
 *   'search'    → buscar usuarios por @handle o email
 *   'inbox'     → items compartidos recibidos (tracks + playlists)
 *
 * @module @ritmiq/ui/components/FriendsView/FriendsView
 */

import { useState, useEffect, useRef } from 'react';
import { avatarThumbnail, useSocialStore } from '../../stores/social.js';
import { smallCover } from '../../lib/track-art.js';
import { useAuthStore } from '../../stores/auth.js';
import { useViewStore } from '../../stores/view.js';
import { usePlayerStore } from '../../stores/player.js';
import { useJamStore } from '../../stores/jam.js';
import { toast } from '../../stores/toast.js';
import { Icon } from '../Icon/Icon.jsx';
import { EmptyState } from '../primitives/index.js';
import { TrackRowSkeleton } from '../Skeleton/index.js';
import { SaveDialog, SavePresenceButton } from '../SaveDialog/SaveDialog.jsx';
import styles from './FriendsView.module.css';

// ── Componente raiz ───────────────────────────────────────────────────

export function FriendsView() {
  const user = useAuthStore((s) => s.user);
  const activeTab = useViewStore((s) => s.friendsTab);
  const setTab = useViewStore((s) => s.setFriendsTab);

  const incomingCount = useSocialStore((s) => s.incomingRequests.length);
  const unreadInbox   = useSocialStore((s) => s.inbox.filter((i) => !i.readAt).length);
  const jamInviteCount = useSocialStore((s) => s.jamInvites.length);
  const unreadNotifs  = useSocialStore((s) => s.notifications.filter((n) => !n.readAt).length);

  // Cargar datos al montar
  useEffect(() => {
    if (!user) return;
    const { loadFriends, loadRequests, loadInbox, loadFriendsPresence, loadJamInvites, loadNotifications } =
      useSocialStore.getState();
    loadFriends(user.id);
    loadRequests(user.id);
    loadInbox(user.id);
    loadNotifications(user.id);
    loadJamInvites(user.id);
    loadFriendsPresence();
  }, [user?.id]);

  const tabs = [
    { id: 'friends',  label: 'Amigos',     icon: 'Users' },
    { id: 'activity', label: 'Actividad',   icon: 'Bell',      badge: unreadNotifs },
    { id: 'requests', label: 'Solicitudes', icon: 'UserPlus',  badge: incomingCount + jamInviteCount },
    { id: 'search',   label: 'Buscar',      icon: 'Search' },
    { id: 'inbox',    label: 'Compartido',  icon: 'Inbox',     badge: unreadInbox },
  ];
  const tab = tabs.some(t => t.id === activeTab) ? activeTab : 'friends';

  return (
    <div className={styles.root}>
      <header className={styles.header}>
        <h1 className={styles.title}>Amigos</h1>
      </header>

      {/* Acceso destacado al Jam (descubrible en movil y desktop) */}
      <JamBanner />

      {/* Tab bar */}
      <div className={styles.tabBar} role="tablist">
        {tabs.map((t) => (
          <button
            key={t.id}
            role="tab"
            aria-selected={tab === t.id}
            className={styles.tabBtn}
            data-active={tab === t.id}
            onClick={() => setTab(t.id)}
          >
            <Icon name={t.icon} size={16} />
            <span>{t.label}</span>
            {t.badge > 0 && <span className={styles.badge}>{t.badge > 9 ? '9+' : t.badge}</span>}
          </button>
        ))}
      </div>

      {/* Contenido del tab activo */}
      <div key={tab} className={styles.content} role="tabpanel" data-scroll-reset="true">
        {tab === 'friends'  && <FriendsTab />}
        {tab === 'activity' && <ActivityTab />}
        {tab === 'requests' && <RequestsTab />}
        {tab === 'search'   && <SearchTab />}
        {tab === 'inbox'    && <InboxTab />}
      </div>
    </div>
  );
}

// ── Banner de acceso al Jam ───────────────────────────────────────────

function JamBanner() {
  const jamMode = useJamStore((s) => s.mode);
  const jamKind = useJamStore((s) => s.kind);
  const openJamModal = useJamStore((s) => s.openJamModal);
  const active = jamMode !== 'idle';
  const kindLabel = jamKind === 'speaker' ? 'Altavoz' : 'Sincronizado';

  return (
    <div className={styles.jamBanner} data-active={active || undefined}>
      <span className={styles.jamBannerIcon} aria-hidden="true">
        <Icon name="Radio" size={20} />
      </span>
      <div className={styles.jamBannerText}>
        <span className={styles.jamBannerTitle}>
          {active ? 'Jam en curso' : 'Escuchen juntos'}
        </span>
        <span className={styles.jamBannerDesc}>
          {active
            ? `Modo ${kindLabel} · toca para abrir`
            : 'Sincronizado o Altavoz, con tus amigos'}
        </span>
      </div>
      <button
        type="button"
        className={styles.jamBannerBtn}
        onClick={() => openJamModal()}
      >
        {active ? 'Abrir' : 'Iniciar Jam'}
      </button>
    </div>
  );
}

// ── Tab: Amigos ───────────────────────────────────────────────────────

function FriendsTab() {
  const userId = useAuthStore(s => s.user?.id);
  const friendsError = useSocialStore(s => s.friendsError);
  const friends        = useSocialStore((s) => s.friends);
  const friendsLoading = useSocialStore((s) => s.friendsLoading);
  const presence       = useSocialStore((s) => s.friendsPresence);
  const goProfile      = useViewStore((s) => s.goProfile);
  // Invitar a jam: solo disponible si el usuario es HOST de una jam activa.
  const jamMode    = useJamStore((s) => s.mode);
  const jamSession = useJamStore((s) => s.session);
  const canInvite  = jamMode === 'hosting' && !!jamSession;
  const [inviting, setInviting] = useState(null);
  const [saving, setSaving] = useState(null);

  const inviteToJam = async (friend) => {
    if (!jamSession) return;
    setInviting(friend.userId);
    try {
      await useSocialStore.getState().sendJamInvite(friend.userId, jamSession.id);
      toast.success(`Invitación enviada a ${friend.displayName ?? '@' + friend.username}`);
    } catch (e) {
      toast.error(String(e?.message ?? e));
    } finally {
      setInviting(null);
    }
  };

  const retry = () => userId && useSocialStore.getState().loadFriends(userId, true);
  if (friends.length === 0 && friendsLoading) return <TrackRowSkeleton count={5} />;
  if (friends.length === 0 && friendsError) {
    return <EmptyState icon="AlertCircle" title="No pudimos cargar tus amigos"
      subtitle="Revisa tu conexión y vuelve a intentarlo."
      action={{ label: 'Reintentar', onClick: retry }} />;
  }
  if (friends.length === 0) {
    return (
      <EmptyState
        icon="Users"
        title="Aún no tienes amigos en Ritmiq"
        subtitle='Usa la pestaña "Buscar" para encontrar personas'
      />
    );
  }

  return (
    <>
      {friendsError && (
        <p role="status" className={styles.refreshError}>
          No se pudo actualizar la lista. <button onClick={retry}>Reintentar</button>
        </p>
      )}
      <ul className={styles.list}>
        {friends.map((f) => {
          const p = presence.get(f.userId);
          return (
            <li key={f.userId} className={styles.friendRow}>
              <button type="button" className={styles.profileLink} onClick={() => goProfile(f.userId)}>
                <Avatar user={f} />
                <span className={styles.friendInfo}>
                  <span className={styles.displayName}>{f.displayName ?? f.username}</span>
                  <span className={styles.username}>@{f.username}</span>
                  {p && (
                    <span className={styles.presenceRow}>
                      {p.coverUrl && (
                        <img src={smallCover(p.coverUrl)} alt="" className={styles.presenceCover} loading="lazy" decoding="async" />
                      )}
                      <span className={styles.presenceLabel}>
                        <Icon name="Headphones" size={12} />
                        {p.title ?? 'Escuchando música'}
                        {p.artist ? ` · ${p.artist}` : ''}
                      </span>
                    </span>
                  )}
                </span>
                {!canInvite && !p?.ytId && <Icon name="ChevronRight" size={16} className={styles.chevron} />}
              </button>
              <SavePresenceButton entry={p} onSave={setSaving} />
              {canInvite && (
                <button
                  className={styles.inviteJamBtn}
                  disabled={inviting === f.userId}
                  onClick={() => inviteToJam(f)}
                  aria-label={`Invitar a ${f.displayName ?? f.username} a la jam`}
                  title="Invitar a la jam"
                >
                  <Icon name="Radio" size={14} />
                  {inviting === f.userId ? '...' : 'Invitar'}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {saving && <SaveDialog track={saving} onClose={() => setSaving(null)} />}
    </>
  );
}

// ── Tab: Solicitudes ──────────────────────────────────────────────────

function RequestsTab() {
  const incoming        = useSocialStore((s) => s.incomingRequests);
  const outgoing        = useSocialStore((s) => s.outgoingRequests);
  const requestsLoading = useSocialStore((s) => s.requestsLoading);
  const jamInvites      = useSocialStore((s) => s.jamInvites);
  const [responding, setResponding] = useState(null);
  const [respondingJam, setRespondingJam] = useState(null);

  async function respond(friendshipId, action) {
    setResponding(friendshipId);
    try {
      await useSocialStore.getState().respondFriendRequest(friendshipId, action);
    } catch (e) {
      console.error('[friends] respond error', e);
    } finally {
      setResponding(null);
    }
  }

  async function respondJam(inviteId, action) {
    setRespondingJam(inviteId);
    try {
      const { code } = await useSocialStore.getState().respondJamInvite(inviteId, action);
      if (action === 'accept' && code) {
        await useJamStore.getState().joinSession(code);
        useJamStore.getState().openJamModal();
        toast.success('Te uniste a la jam');
      }
    } catch (e) {
      toast.error(String(e?.message ?? e));
    } finally {
      setRespondingJam(null);
    }
  }

  if (requestsLoading) return <TrackRowSkeleton count={3} />;

  const isEmpty = incoming.length === 0 && outgoing.length === 0 && jamInvites.length === 0;

  return (
    <div className={styles.requestsSection}>
      {jamInvites.length > 0 && (
        <section>
          <h2 className={styles.sectionTitle}>
            <Icon name="Radio" size={14} /> Invitaciones a jam ({jamInvites.length})
          </h2>
          <ul className={styles.list}>
            {jamInvites.map((inv) => (
              <li key={inv.id} className={styles.requestRow}>
                <Avatar user={inv} />
                <div className={styles.friendInfo}>
                  <span className={styles.displayName}>{inv.displayName ?? inv.username}</span>
                  <span className={styles.username}>te invitó a una jam</span>
                </div>
                <div className={styles.requestActions}>
                  <button
                    className={styles.btnAccept}
                    disabled={respondingJam === inv.id}
                    onClick={() => respondJam(inv.id, 'accept')}
                  >
                    {respondingJam === inv.id ? '...' : 'Unirse'}
                  </button>
                  <button
                    className={styles.btnReject}
                    disabled={respondingJam === inv.id}
                    onClick={() => respondJam(inv.id, 'reject')}
                    aria-label="Rechazar invitación"
                  >
                    <Icon name="X" size={14} />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}

      {incoming.length > 0 && (
        <section>
          <h2 className={styles.sectionTitle}>Recibidas ({incoming.length})</h2>
          <ul className={styles.list}>
            {incoming.map((r) => (
              <li key={r.id} className={styles.requestRow}>
                <Avatar user={r} />
                <div className={styles.friendInfo}>
                  <span className={styles.displayName}>{r.displayName ?? r.username}</span>
                  <span className={styles.username}>@{r.username}</span>
                </div>
                <div className={styles.requestActions}>
                  <button
                    className={styles.btnAccept}
                    disabled={responding === r.id}
                    onClick={() => respond(r.id, 'accept')}
                  >
                    {responding === r.id ? '...' : 'Aceptar'}
                  </button>
                  <button
                    className={styles.btnReject}
                    disabled={responding === r.id}
                    onClick={() => respond(r.id, 'reject')}
                  >
                    <Icon name="X" size={14} />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}

      {outgoing.length > 0 && (
        <section>
          <h2 className={styles.sectionTitle}>Enviadas ({outgoing.length})</h2>
          <ul className={styles.list}>
            {outgoing.map((r) => (
              <li key={r.id} className={styles.requestRow}>
                <Avatar user={r} />
                <div className={styles.friendInfo}>
                  <span className={styles.displayName}>{r.displayName ?? r.username}</span>
                  <span className={styles.username}>@{r.username}</span>
                </div>
                <span className={styles.pendingLabel}>Pendiente</span>
              </li>
            ))}
          </ul>
        </section>
      )}

      {isEmpty && (
        <EmptyState icon="UserPlus" title="No hay solicitudes pendientes" />
      )}
    </div>
  );
}

// ── Tab: Buscar ───────────────────────────────────────────────────────

function SearchTab() {
  const [query, setQuery]     = useState('');
  const [results, setResults] = useState([]);
  const [loading, setLoading] = useState(false);
  const [sent, setSent]       = useState(new Set());
  const debounceRef           = useRef(null);

  function handleChange(e) {
    const q = e.target.value;
    setQuery(q);
    clearTimeout(debounceRef.current);
    if (q.trim().length < 2) { setResults([]); return; }
    debounceRef.current = setTimeout(async () => {
      setLoading(true);
      const res = await useSocialStore.getState().searchUsers(q.trim());
      setResults(res);
      setLoading(false);
    }, 400);
  }

  async function sendRequest(userId) {
    setSent((s) => new Set([...s, userId]));
    try {
      await useSocialStore.getState().sendFriendRequest(userId);
    } catch (e) {
      setSent((s) => { const n = new Set(s); n.delete(userId); return n; });
      console.error('[friends] sendRequest error', e);
    }
  }

  return (
    <div className={styles.searchSection}>
      <div className={styles.searchBox}>
        <Icon name="Search" size={16} className={styles.searchIcon} />
        <input
          className={styles.searchInput}
          type="search"
          placeholder="Buscar por @usuario o email"
          value={query}
          onChange={handleChange}
          autoComplete="off"
          spellCheck={false}
        />
      </div>

      {loading && <div className={styles.loadingRow}><Icon name="Loader" size={16} /></div>}

      {!loading && results.length === 0 && query.length >= 2 && (
        <EmptyState icon="SearchX" title="Sin resultados" subtitle={`No encontramos "${query}" en Ritmiq`} />
      )}

      <ul className={styles.list}>
        {results.map((u) => (
          <li key={u.userId} className={styles.friendRow}>
            <Avatar user={{ username: u.username, displayName: u.displayName, avatarUrl: u.avatarUrl }} />
            <div className={styles.friendInfo}>
              <span className={styles.displayName}>{u.displayName ?? u.username}</span>
              <span className={styles.username}>@{u.username}</span>
            </div>
            <FriendshipButton
              status={sent.has(u.userId) ? 'pending_sent' : u.friendshipStatus}
              onAdd={() => sendRequest(u.userId)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

// ── Tab: Inbox (compartido contigo) ───────────────────────────────────

function InboxTab() {
  const inbox        = useSocialStore((s) => s.inbox);
  const inboxLoading = useSocialStore((s) => s.inboxLoading);
  const playNow      = usePlayerStore((s) => s.playNow);

  if (inboxLoading) return <TrackRowSkeleton count={4} />;
  if (inbox.length === 0) {
    return (
      <EmptyState
        icon="Inbox"
        title="Nadie te ha compartido nada aún"
        subtitle="Cuando un amigo comparta un track o playlist aparecerán aquí"
      />
    );
  }

  function handlePlay(item) {
    useSocialStore.getState().markInboxItemRead(item.id);
    // CRITICO: el id del track debe ser 'yt:<ytId>' (no el ytId raw)
    // para que isEphemeralTrack() lo reconozca como efimero. Sin el
    // prefix, el Player asume que es un track persistido y al pulsar
    // Like / Anadir a playlist falla porque trata el ytId como UUID.
    // Bug reportado: 'no puedo agregar a favoritos una cancion que
    // me han compartido'.
    if (item.kind === 'track' && item.ytId) {
      playNow({
        id:              `yt:${item.ytId}`,
        ytId:            item.ytId,
        yt_id:           item.ytId,
        title:           item.title ?? 'Track compartido',
        artist:          item.artist ?? '',
        coverUrl:        item.coverUrl,
        cover_url:       item.coverUrl,
        durationSeconds: item.durationSeconds,
        source:          'youtube',
        createdAt:       new Date().toISOString(),
      });
    } else if (item.kind === 'playlist' && item.playlistSnapshot?.tracks?.length) {
      const tracks = item.playlistSnapshot.tracks.map((t) => ({
        id:              `yt:${t.ytId}`,
        ytId:            t.ytId,
        yt_id:           t.ytId,
        title:           t.title ?? '',
        artist:          t.artist ?? '',
        coverUrl:        t.coverUrl,
        cover_url:       t.coverUrl,
        durationSeconds: t.durationSeconds,
        source:          'youtube',
        createdAt:       new Date().toISOString(),
      }));
      playNow(tracks);
    }
  }

  return (
    <ul className={styles.list}>
      {inbox.map((item) => (
        <InboxCard
          key={item.id}
          item={item}
          onPlay={() => handlePlay(item)}
          onSave={() => handleSavePlaylist(item)}
        />
      ))}
    </ul>
  );
}

/**
 * Card unificada para un item del inbox.
 *
 * Estructura visual rediseñada 2026-05-26:
 *
 *   ┌──────────────────────────────────────────────┐
 *   │ [avatar mini] @user te envió                  │ ← header social
 *   ├──────────────────────────────────────────────┤
 *   │ [COVER]  Título                         [▶] │ ← contenido principal
 *   │  64px    Artista                              │
 *   │          3 tracks (si playlist)               │
 *   ├──────────────────────────────────────────────┤
 *   │   "dfgdg"                                     │ ← mensaje opcional
 *   └──────────────────────────────────────────────┘
 *
 * Mejoras vs version anterior:
 *  - El header social ('@X te envió') reemplaza el 'De @X' suelto al final.
 *  - El mensaje queda contenido visualmente dentro de la card (no full-width).
 *  - El play button esta cerca del contenido, no flotando al extremo.
 *  - Limpia sufijo '- Topic' del artist (canal auto-gen YT Music).
 *  - Card con borde sutil agrupa todo como una unidad coherente.
 */
function InboxCard({ item, onPlay, onSave }) {
  const isTrack = item.kind === 'track';
  const title = isTrack
    ? (item.title ?? 'Track')
    : (item.playlistName ?? 'Playlist');

  // Limpia sufijo '- Topic' (canal auto-gen YT Music) del artist.
  const cleanArtist = (item.artist ?? '').replace(/\s+-\s*Topic\s*$/i, '');

  const subtitle = isTrack
    ? cleanArtist
    : (item.playlistSnapshot?.tracks?.length
        ? `${item.playlistSnapshot.tracks.length} ${item.playlistSnapshot.tracks.length === 1 ? 'canción' : 'canciones'}`
        : '');

  const cover = item.playlistSnapshot?.coverUrl ?? item.coverUrl ?? item.playlistSnapshot?.tracks?.[0]?.coverUrl ?? null;
  const senderDisplay = item.senderDisplayName ?? item.senderUsername;

  return (
    <li
      className={styles.inboxCard}
      data-unread={!item.readAt}
      onClick={onPlay}
    >
      {/* Header social: avatar mini + acción del sender */}
      <header className={styles.inboxHeader}>
        {item.senderAvatarUrl ? (
          <img
            src={item.senderAvatarUrl}
            alt=""
            className={styles.inboxSenderAvatar}
          />
        ) : (
          <span className={styles.inboxSenderInitial}>
            {senderDisplay.slice(0, 1).toUpperCase()}
          </span>
        )}
        <span className={styles.inboxHeaderText}>
          <strong>@{item.senderUsername}</strong> te envió
          {' '}{isTrack ? 'una canción' : 'una playlist'}
        </span>
        {!item.readAt && <span className={styles.unreadDot} aria-label="Sin leer" />}
      </header>

      {/* Contenido principal: cover + info + play */}
      <div className={styles.inboxBody}>
        <div className={styles.inboxCover}>
          {cover ? (
            <img src={cover} alt="" className={styles.inboxCoverImg} loading="lazy" />
          ) : (
            <Icon name={isTrack ? 'Music' : 'ListMusic'} size={22} />
          )}
        </div>

        <div className={styles.inboxInfo}>
          <span className={styles.inboxTitle}>{title}</span>
          {subtitle && <span className={styles.inboxSub}>{subtitle}</span>}
        </div>

        <div className={styles.inboxActions}>
          <button
            className={styles.btnPlay}
            aria-label="Reproducir"
            onClick={(e) => { e.stopPropagation(); onPlay(); }}
          >
            <Icon name="Play" size={15} filled />
          </button>
          {!item.savedAt && !isTrack && (
            <button
              className={styles.btnSave}
              aria-label="Guardar playlist"
              onClick={(e) => { e.stopPropagation(); onSave(); }}
            >
              <Icon name="FolderPlus" size={15} />
            </button>
          )}
        </div>
      </div>

      {/* Mensaje personal opcional — estilo cita, contenido dentro de la card */}
      {item.message && (
        <div className={styles.messageBubble} role="note">
          <Icon name="MessageCircle" size={12} className={styles.messageIcon} />
          <span className={styles.messageText}>{item.message}</span>
        </div>
      )}
    </li>
  );
}

// ── Tab: Actividad (notificaciones in-app) ────────────────────────────

function timeAgo(iso) {
  if (!iso) return '';
  const diff = Date.now() - new Date(iso).getTime();
  const s = Math.floor(diff / 1000);
  if (s < 60) return 'ahora';
  const m = Math.floor(s / 60);
  if (m < 60) return `hace ${m} min`;
  const h = Math.floor(m / 60);
  if (h < 24) return `hace ${h} h`;
  const d = Math.floor(h / 24);
  if (d < 7) return `hace ${d} d`;
  return new Date(iso).toLocaleDateString();
}

function ActivityTab() {
  const user          = useAuthStore((s) => s.user);
  const notifications = useSocialStore((s) => s.notifications);
  const loading       = useSocialStore((s) => s.notificationsLoading);
  const goProfile     = useViewStore((s) => s.goProfile);
  const goPlaylist    = useViewStore((s) => s.goPlaylist);

  // Al abrir la pestaña, marcar todo como leído (limpia el badge).
  useEffect(() => {
    if (!user) return;
    const hasUnread = useSocialStore.getState().notifications.some((n) => !n.readAt);
    if (hasUnread) {
      const t = setTimeout(() => useSocialStore.getState().markAllNotificationsRead(user.id), 800);
      return () => clearTimeout(t);
    }
  }, [user]);

  if (loading) return <TrackRowSkeleton count={4} />;
  if (notifications.length === 0) {
    return (
      <EmptyState
        icon="Bell"
        title="Sin actividad todavía"
        subtitle="Aquí verás cuando un amigo guarde tus playlists u otras novedades"
      />
    );
  }

  return (
    <ul className={styles.activityList}>
      {notifications.map((n) => {
        const who = n.actorDisplayName || (n.actorUsername ? `@${n.actorUsername}` : 'Alguien');
        const name = n.data?.playlistName ?? 'tu playlist';
        return (
          <li key={n.id} className={styles.activityRow} data-unread={!n.readAt || undefined}>
            <button
              className={styles.activityAvatar}
              onClick={() => n.actorId && goProfile(n.actorId)}
              aria-label={`Ver perfil de ${who}`}
            >
              <Avatar user={{
                username: n.actorUsername,
                displayName: n.actorDisplayName,
                avatarUrl: n.actorAvatarUrl,
              }} />
            </button>
            <div className={styles.activityBody}>
              <p className={styles.activityText}>
                {n.type === 'playlist_pulled' ? (
                  <><strong>{who}</strong> guardó tu playlist <strong>{name}</strong></>
                ) : (
                  <><strong>{who}</strong> · {n.type}</>
                )}
              </p>
              <span className={styles.activityTime}>{timeAgo(n.createdAt)}</span>
            </div>
            {n.type === 'playlist_pulled' && n.data?.playlistId && (
              <button
                className={styles.activityAction}
                onClick={() => goPlaylist(n.data.playlistId)}
                aria-label="Ver playlist"
              >
                <Icon name="ChevronRight" size={16} />
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

// ── Subcomponentes ────────────────────────────────────────────────────

function Avatar({ user }) {
  const [failed, setFailed] = useState(null);
  const src = avatarThumbnail(user?.avatarUrl);
  if (src && failed !== user.avatarUrl) {
    return <img src={failed === src ? user.avatarUrl : src} alt="" className={styles.avatar}
      loading="lazy" decoding="async" onError={() => setFailed(failed === src ? user.avatarUrl : src)} />;
  }
  const initial = (user?.displayName ?? user?.username ?? '?').slice(0, 1).toUpperCase();
  return <span className={styles.avatarInitial}>{initial}</span>;
}

function FriendshipButton({ status, onAdd }) {
  if (status === 'accepted')        return <span className={styles.friendBadge}><Icon name="Check" size={12} /> Amigos</span>;
  if (status === 'pending_sent')    return <span className={styles.pendingLabel}>Enviada</span>;
  if (status === 'pending_received') return <span className={styles.pendingLabel}>Recibida</span>;
  if (status === 'blocked')         return null;
  return (
    <button className={styles.btnAdd} onClick={onAdd}>
      <Icon name="UserPlus" size={14} />
      Agregar
    </button>
  );
}

async function handleSavePlaylist(item) {
  // Materializa el snapshot como una copia propia (crea filas en `tracks`
  // primero para satisfacer la FK, luego crea la playlist y añade los tracks).
  const { pullPlaylistSnapshot } = await import('../../lib/pull-playlist.js');
  try {
    const name = item.playlistName ?? `Playlist de @${item.senderUsername}`;
    const snapshot = item.playlistSnapshot;
    const sourcePlaylistId = snapshot?.playlistId ?? null;
    const res = await pullPlaylistSnapshot({
      name,
      tracks: snapshot?.tracks ?? [],
      coverUrl: snapshot?.coverUrl ?? item.coverUrl ?? null,
      sourcePlaylistId,
      sourceOwnerId: sourcePlaylistId ? item.senderId : null,
      legacyShareId: sourcePlaylistId ? null : item.id,
    });
    if (res) {
      await useSocialStore.getState().markInboxItemSaved(item.id);
      toast.success(`"${name}" guardada en tu biblioteca`, { icon: 'FolderPlus' });
    }
  } catch (e) {
    console.error('[friends] save playlist error', e);
    toast.error('No se pudo guardar la playlist');
  }
}
