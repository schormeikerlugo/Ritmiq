---
tipo: componente
capa: ui
plataforma: ambas
estado: estable
ultima-revision: 2026-12-12
archivo: packages/ui/src/components/FriendsView/FriendsView.jsx
tags: [componente, social, amigos, presencia, solicitudes, inbox]
---

# `FriendsView`

> Pantalla principal del sistema social. 4 tabs: Friends (presencia en vivo), Requests (solicitudes), Search (buscar usuarios), Inbox (items compartidos).

## Ubicación
`packages/ui/src/components/FriendsView/FriendsView.jsx:1` (972 líneas)

## Props
Sin props.

## Tabs

| Tab | Contenido |
|---|---|
| `'friends'` | Lista de amigos mutuos + "Escuchando ahora" via [[social#friendsPresence]] |
| `'requests'` | Entrantes (con botón Aceptar/Rechazar) + Enviadas (con botón Cancelar) |
| `'search'` | Input + lista de resultados de [[social#searchUsers]] |
| `'inbox'` | Items compartidos: tracks y playlists con actions (Reproducir/Guardar/Marcar leído) |

## Stores consumidos

| Store | Uso |
|---|---|
| [[social]] store | Todo: `profile`, `friends`, `friendsPresence`, `incomingRequests`, `outgoingRequests`, `inbox`, `loadFriends`, `loadRequests`, `loadInbox`, `sendFriendRequest`, `respondFriendRequest`, `sendShare`, `markInboxItemRead`, `markInboxItemSaved`, `searchUsers` |
| [[auth]] store | `user` |
| [[view]] store | `goBack`, `goProfile` |
| [[player]] store | `playNow` |

## Presencia en vivo

Cada amigo con presencia activa muestra:
```
"Escuchando ahora · Bohemian Rhapsody · Queen"
```
El hook [[use-social-realtime]] (montado en App) mantiene `friendsPresence` actualizado via Realtime. El badge de "Amigos" en [[BottomNav]] muestra `incomingRequests.length + inbox no leídos`.

## Badge + [[use-badge]]
Cuando el usuario está en esta vista, [[use-badge]] recibe `autoClearOnViewing=true` → badge del icono de la app se pone a 0.

## Qué puede romper este cambio

| Cambio | Síntoma |
|---|---|
| No marcar inbox como leído al abrir | Badge nunca se borra aunque el usuario lea los shares. |
| `loadFriends` sin cargar `profiles` por separado | `mutual_friends` VIEW sin FK → error de join en PostgREST. |

## Notas / Changelog
- 2026-12-12: lista local, miniaturas diferidas y respaldo con foto completa o iniciales.
- 2026-12-11: la navegación abre la lista incluso desde otra pestaña. Si falla la carga se ofrece Reintentar y se mantienen visibles los perfiles ya cargados.
- 2026-12-11: + en la actividad de amigos abre [[SaveDialog]] con la canción seleccionada, aunque el amigo cambie de pista después.
- 2026-12-11: «Guardar playlist» pasa carátula y origen a `pullPlaylistSnapshot`; los envíos antiguos se identifican por su propio ID.
- 2026-05-22: nivel pleno.
- 2026-06-01 (**invitar a jam**, Bloque 3.6):
  - **FriendsTab**: botón "Invitar" (pill accent, icono `Radio`) en cada fila, visible solo si el
    usuario es **host** de una jam activa (`jamMode==='hosting'`). `e.stopPropagation()` para no
    abrir el perfil. Llama `sendJamInvite(friend.userId, session.id)`.
  - **RequestsTab**: nueva sección "Invitaciones a jam" (icono `Radio`) con tarjetas avatar +
    "te invitó a una jam" + botones "Unirse"/X (`respondJamInvite`; en accept hace `joinSession`
    + abre [[JamModal]]). El badge de la pestaña Solicitudes suma `incomingRequests + jamInvites`.
  - Carga `loadJamInvites` al montar. Ver [[jam_invites]], [[social|store social]],
    [[Decisiones-Tecnicas-ADR|ADR-025]].
- 2026-06-03 (**acceso descubrible al Jam**): banner `JamBanner` encima de los tabs (visible en
  móvil y desktop). Sin jam: "Escuchen juntos · Sincronizado o Altavoz" + botón "Iniciar Jam"
  (`openJamModal` → selector de tipo del [[JamModal]]). Con jam activa: "Jam en curso · Modo
  {kind}" + "Abrir". Resuelve que el Jam solo se abría desde un icono sin etiqueta en el
  [[Player]] o el menú ⋯ de [[NowPlaying]]. Ver [[Decisiones-Tecnicas-ADR|ADR-028]].
