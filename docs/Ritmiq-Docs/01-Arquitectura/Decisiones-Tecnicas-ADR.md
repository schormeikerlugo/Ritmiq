---
tipo: adr
capa: meta
plataforma: ambas
estado: estable
ultima-revision: 2027-01-01
tags: [ adr, decisiones ]
---
# ADR — Decisiones Técnicas

Cada decisión sigue el formato:

> **ADR-NNN — Título**
> Contexto · Decisión · Consecuencias.

## ADR-001 — Monorepo pnpm + Turbo

- **Contexto**: dos clientes (Desktop, PWA) comparten ~80% del código de UI y lógica.
- **Decisión**: monorepo con `apps/*` y `packages/*` en pnpm workspaces + Turbo.
- **Consecuencias**: un solo `pnpm install`, scripts cacheados, riesgo de acoplar packages → mitigado con boundaries por dominio (ui/core/db/api/yt).

## ADR-002 — JavaScript + JSDoc en vez de TypeScript

- **Contexto**: Electron + Vite + nativos. TS suma fricción de build en multiplataforma.
- **Decisión**: JS ESM con JSDoc en módulos críticos (`core`, `db`, `yt`).
- **Consecuencias**: menos seguridad de tipos en compile-time, pero IntelliSense suficiente. Reevaluar si el proyecto crece > 50k LOC.

## ADR-003 — yt-dlp embebido solo en Desktop

- **Contexto**: PWA no puede ejecutar binarios. Resolver streams desde el cliente sería bloqueado por CORS.
- **Decisión**: Desktop usa yt-dlp local; PWA usa Edge Function [[resolve-stream]] + LAN del Desktop como fallback rápido.
- **Consecuencias**: dependencia de Edge Function en PWA (cuesta invocaciones), pero permite reproducir sin Desktop encendido.

## ADR-004 — Howler en Desktop, HTML Audio en PWA

- **Contexto**: iOS Safari tiene comportamientos peculiares con Web Audio y MediaSession.
- **Decisión**: Desktop usa [[howler-backend]]; PWA usa [[html-audio-backend]] directo.
- **Consecuencias**: dos backends que mantener pero ambos delgados detrás de la misma interfaz en [[player|core/player]].

## ADR-005 — Cloudflared para tunneling

- **Contexto**: usuario quiere escuchar fuera de casa sin VPN ni router config.
- **Decisión**: ejecutar `cloudflared` como subproceso del main de Desktop.
- **Consecuencias**: dependencia externa, pero gratis y estable. Alternativas evaluadas: tailscale, ngrok, propio relay. Documentado en [[cloudflared]].

## ADR-006 — Supabase como BaaS

- **Contexto**: necesitamos auth + DB + storage + realtime + edge functions sin operar infra.
- **Decisión**: Supabase (Postgres + Auth + Storage + Edge + Realtime).
- **Consecuencias**: vendor lock-in moderado (Postgres es portable, Auth y RLS no). Free tier alcanza para uso personal.

## ADR-007 — Zustand + TanStack Query

- **Contexto**: necesitábamos estado global ligero y cache de red.
- **Decisión**: Zustand para 16 slices (`player`, `library`, `social`, …) + TanStack Query para fetch.
- **Consecuencias**: stores muy granulares (ver [[MOC - UI Compartida]]); evita prop drilling.

## ADR-008 — GSAP como motion engine

- **Contexto**: las transiciones CSS funcionaban pero no había una API uniforme para componer secuencias (stagger, timelines, cleanup en unmount React) ni un único lugar donde gestionar `prefers-reduced-motion`.
- **Decisión**: instalar `gsap@3.15.0` en `@ritmiq/ui` y centralizar todas las animaciones de entrada de vista vía el hook [[use-view-transition]]. Las animaciones de keyframes CSS se mantienen donde ya estaban (modales, BottomSheet) sin migrar.
- **Consecuencias**: +66 KB gzipped al bundle inicial. `gsap.matchMedia()` cubre reduced-motion automáticamente. Se evita añadir `@gsap/react` (otra dep) usando `useEffect + ctx.revert()` manual. Code-splitting de GSAP queda para Fase 7 si el peso molesta.

## ADR-009 — `CoverArt` primitive con gradient hash determinístico

- **Contexto**: tracks sin `coverUrl` mostraban un hueco gris o un icono `<Music>` plano. Las cards de la Home y la mini-player se veían rotas para tracks importados sin thumbnail.
- **Decisión**: nuevo primitive [[CoverArt]] que computa un gradient HSL a partir de un hash FNV-1a del `seed` (título o artista) + iniciales centradas. Mismo seed = mismo gradient siempre.
- **Consecuencias**: visualmente consistente entre sesiones. Migración incremental: el mini-player original quedó revertido a `<img>` directo para conservar el `vinyl-spin` animation (ver commit `270da70`). `CoverArt` se usa en `TrackCard`, `YtPlaylistView`, `HistoryView`, `MonthlyWrapped`.

## ADR-010 — Virtualización propia en `ListView` (sin react-window)

- **Contexto**: la `Library` con > 200 tracks empezaba a notar jank en mobile. Necesitábamos virtualización.
- **Decisión**: implementar la virtualización dentro de [[ListView]] con `ResizeObserver` + slice de items visibles + spacers top/bottom + throttle por `requestAnimationFrame`. **No** se instala `react-window` ni `@tanstack/react-virtual`.
- **Consecuencias**: 0 KB extra al bundle. Limitación V1: `itemHeight` uniforme. Si en el futuro hace falta altura variable, evaluar `@tanstack/react-virtual` (~10 KB gzip). El primitive es opt-in: `virtualize=false` por default para listas pequeñas.

## ADR-011 — `withRetry` con clasificación de errores transitorios

- **Contexto**: las llamadas a Edge Functions que dependen de Last.fm e Innertube tienen ~3% de tasa de error 5xx/429. Cada store manejaba el fallo distinto; el usuario veía `ErrorState` para errores que se resolverían en el siguiente intento.
- **Decisión**: helper genérico [[with-retry]] en `packages/ui/src/lib/`. Backoff exponencial 500ms→1s→2s con jitter 20%. Clasificador `defaultIsRetriable` reconoce 5xx/408/429 + `TypeError` de red. Integrado en `recommendations`, `artist`, `yt-playlist` stores.
- **Consecuencias**: errores transitorios desaparecen del UX sin coste perceptible. Cancellation via `AbortSignal`. Es responsabilidad del caller decidir maxAttempts (default 3). El bundle delta es despreciable (~1 KB).

## ADR-012 — Crossfade simulado con dos fades secuenciales

- **Contexto**: el usuario quería transiciones suaves entre tracks. Crossfade real requiere dos `<audio>` solapados + WebAudio graph + reescritura del flujo en [[use-player|use-player.js]]. El flujo actual es delicado en iOS background.
- **Decisión**: componer dos fades sobre el único `<audio>` existente:
  1. **fade-OUT** cuando `positionSeconds` entra en `dur - crossfadeSeconds`.
  2. **fade-IN** cuando arranca el nuevo `currentTrack`.
  Ambos en [[use-crossfade]] vía `setInterval @ 30Hz` para resistir background throttling de Electron.
- **Consecuencias**: percepción de cruce continuo sin tocar el backend de audio. **No es crossfade real** — está documentado explícitamente en el header del hook. Si en el futuro se justifica el coste de duplicar `<audio>`, hacerlo en un commit propio con su propio ADR.

## ADR-013 — Curva del EQ aproximada con gaussianas y sigmoides

- **Contexto**: el EQ ya existía (6 bandas BiquadFilter). Faltaba visualizar la forma de la curva combinada para que el usuario entienda qué hace cada preset.
- **Decisión**: componente [[EqCurve]] que suma respuestas analíticas:
  - `peaking` → gaussiana en escala log-freq con ancho derivado del Q.
  - `lowshelf` / `highshelf` → sigmoide (logística).
  - 80 samples interpolados, eje X log10(20Hz..20kHz), eje Y dB clamped al rango de sliders.
- **Consecuencias**: SVG estático que reacciona en tiempo real a los sliders sin tocar `AudioContext`. **No reproduce la respuesta exacta de BiquadFilter** — la API correcta sería `BiquadFilterNode.getFrequencyResponse()`, pero requiere un graph activo y muestreo en cada cambio. Aceptable porque el componente es un **indicador visual**, no un analizador profesional.

## ADR-014 — Drag-and-drop con HTML5 native (no dnd-kit cross-context)

- **Contexto**: `@dnd-kit` ya está en uso en `PlaylistView` y `QueuePanel` para sortable interno. Necesitábamos drag desde `Library` hacia los items del `Sidebar` (cross-context entre dos zonas con su propio scroll).
- **Decisión**: usar HTML5 native drag API con MIME custom `application/x-ritmiq-track`. `Library` rows: `draggable=true` + `setData`. `Sidebar` playlist items: `onDragOver`/`onDrop`. Highlight visual con `data-drag-over=true`.
- **Consecuencias**: 0 KB extra. Cero interferencia con el sortable de dnd-kit. Funciona en desktop (mouse) y mobile WebView (touch). Si en el futuro queremos `DragOverlay` consistente con el resto, migrar `PlaylistView` también a HTML5 o aceptar la heterogeneidad.

## ADR-015 — Lazy-init del WebAudio graph + auto-init en gestos de usuario

- **Contexto**: el backend [[html-audio-backend]] crea el `AudioContext + MediaElementSource + Analyser` solo cuando alguien llama a `ensureGraph()`. Una vez creado, el audio del `<audio>` pasa siempre por el graph (no se puede volver atrás). Riesgo de regresión en iOS background → init lazy deliberado.
- **Decisión**: cada feature que requiere el `AnalyserNode` (EQ, Visualizer, BPM Pulse) tiene la responsabilidad de invocar `backend.initGraphFromGesture()` **sincrónicamente dentro de un onClick** del usuario. iOS Safari y Electron requieren ese token de gesto para hacer `resume()` del AudioContext.
- **Consecuencias**: si el toggle no se activa dentro de un gesto, el graph queda `suspended` → silencio. El patrón se replica en `PlaybackSection.handleEqToggle` y `NowPlaying.handleVisualizerToggle`. [[use-bpm-pulse]] usa polling de re-attach hasta 8 veces para enganchar al graph cuando otro feature lo cree después.

## ADR-016 — Code-splitting por ruta con `React.lazy` + `Suspense`

- **Contexto**: el bundle inicial de la PWA llegó a 1.1 MB raw / 323 KB gzipped tras Fase 5. Muchas vistas (Settings, Stats, Friends, Profile, etc.) son baja frecuencia y aumentaban el TTI sin justificación.
- **Decisión**: separar las vistas en chunks vía `lazy(() => import(...).then(m => ({ default: m.X })))` por named exports. Wrapping con `<Suspense fallback={<TrackRowSkeleton/>}>` para vistas con UI; `fallback={null}` para componentes invisibles condicionalmente (Auth, Onboarding, MonthlyWrapped). Vistas eager: Home, Library, PlaylistView, SearchView, Player, TopBar, Sidebar, BottomNav, NowPlaying, QueuePanel, ToastHost, AuthScreen → split en Fase 7.2 incluso esta última.
- **Consecuencias**: bundle inicial 931 KB raw / 287 KB gzipped (-17% / -11%). 13 chunks lazy generados (~144 KB raw fuera del boot). Microparada de 50-200ms al navegar a vista lazy por primera vez (skeleton durante descarga); imperceptible tras 2da visita por SW cache.

## ADR-017 — CSS Container Queries para componentes responsive al contenedor

- **Contexto**: las cards del Home (HomeRow + RowSkeleton) usaban `@media (max-width: 640px)` para encoger. En desktop, abrir el queue panel reducía el main panel ~340px pero las cards mantenían 180px porque el viewport seguía siendo > 640px.
- **Decisión**: migrar `HomeRow.module.css` y `RowSkeleton.module.css` a `container-type: inline-size` + `container-name: home-row` + `@container home-row (max-width: 640px)`. **No** se migran los media queries que sí son por preferencia mobile vs desktop (ej. ocultar quick-play en mobile).
- **Consecuencias**: cards encogen cuando el queue panel se abre, sin nuevo media query. Sin fallback explícito: browsers viejos (~1% del tráfico) ven cards en 180px siempre — degradación gradual aceptable. Soporte: Chrome 105+ (Electron 33 ✅), Safari 16+, Firefox 110+.

## ADR-018 — Playwright para E2E + suite skeleton (sin CI gate todavía)

- **Contexto**: cero E2E al cerrar Fase 6. Las regresiones de boot (chunk error, SW broken, módulos rotos por refactor) se descubrían en mano. Necesitábamos al menos un smoke automatizable.
- **Decisión**: instalar `@playwright/test` en `apps/pwa` (devDependency). Config con `chromium only` V1, auto-arranca `vite preview`. Suite V1: smoke (boot + AuthScreen visible + code-splitting valido). Tests V2 (Auth, Play, Share flows) documentados en `e2e/README.md` como follow-up que requieren seed user en Supabase o mocks MSW.
- **Consecuencias**: la suite **no está integrada a CI** todavía. Se corre manualmente con `pnpm run test:e2e`. Cuando se decida agregarla a GitHub Actions, hacer cache de `~/.cache/ms-playwright` para evitar descargar Chromium en cada run. Si la suite V2 requiere DB live, evaluar mover a un proyecto Supabase de test separado.

## ADR-019 — Sync de Jam mode via Realtime broadcast + drift compensation (no WebRTC)

- **Contexto**: en el [[Jam-Mode]] cada cliente reproduce el mismo `ytId` desde su propia red, pero sin un reloj compartido los clientes acumulan drift de 1-3s. La V1 ([[use-jam-sync]]) corregía con un seek duro al superar 2s, audible y molesto. Sincronización exacta requeriría WebRTC o un servidor de timing.
- **Decisión**: **no** introducir WebRTC. Mantener el broadcast via Supabase Realtime Postgres CDC y mejorar la corrección de drift en el guest con tres niveles:
  - `drift >= 1.5s` → seek duro (inevitable, audible).
  - `0.5s <= drift < 1.5s` → compensación con `playbackRate` (0.98 / 1.02), inaudible.
  - `drift < 0.5s` → reset de rate a 1.0 (alineado).
  Para esto se añadió `setRate(rate)` a [[html-audio-backend]] y [[howler-backend]], más un evento `ritmiq:set-rate` que escucha [[use-player]] (paralelo a `ritmiq:seek`).
- **Consecuencias**: drift pequeño se corrige sin saltos audibles; solo drift grande hace seek. 0 KB extra (sin libs). **No es sync de precisión** (no hay corrección de latencia de red ni reloj NTP); aceptable para uso personal/familiar. Si en el futuro se requiere sync sub-segundo (ej. fiesta con altavoces múltiples), evaluar WebRTC DataChannel con timestamp de host + offset estimado. El `playbackRate` con valores 0.98/1.02 puede ser audible para oídos entrenados → si molesta, estrechar a 0.99/1.01.

## ADR-020 — Glows pulsantes: animar solo `transform`/`opacity` (no `box-shadow`/`filter`)

- **Contexto**: varios elementos tenían un "glow pulsante" animando directamente `box-shadow` o `filter: drop-shadow` en un `@keyframes` infinito (StatsView llama de racha `ritmiq-streak-pulse`, PlaylistView FAB `fabGlow`, Library quick-play `quickPlayGlow`). En **Electron desktop (Linux)** se veían a tirones; en **PWA móvil** fluían bien. Causa: `box-shadow`/`filter` no se componen en GPU → fuerzan **repintado (paint) en cada frame**. El compositor del WebView móvil lo absorbe; Chromium/Electron en Linux no, de ahí el jank.
- **Decisión**: regla general — **nunca animar `box-shadow`/`filter` en bucle**. El glow se pinta **una sola vez** como `box-shadow` estático en un **pseudo-elemento** (`::after`) detrás del elemento, y el `@keyframes` anima solo su **`opacity` + `transform: scale()`** (ambas compuestas por GPU, sin paint). Se añade `will-change: transform, opacity`. Las animaciones tipo equalizer (`fabPulseBars`, `pulseBars`) ya usaban `transform: scaleY()` → no se tocaron.
- **Consecuencias**: el efecto visual es prácticamente idéntico pero suave en todas las plataformas. Coste: un pseudo-elemento extra por botón con glow. El guard de `prefers-reduced-motion` apaga el pseudo (`animation:none; opacity:0`). De paso se corrigieron dos bugs de sintaxis CSS con doble paréntesis (`var(--color-accent-hover))` en PlaylistView y `drop-shadow(...))` en `App.module.css`). **Pendiente (segundo pase opcional)**: los glows de los modales de hito (`sparkGlowBreath`, `fanfareGlowPulse`, `dailyGlowBreath`, `hoursGlowBreath`) tienen el mismo patrón pero aparecen rara vez; se dejaron para después.

## ADR-021 — Actualización de la PWA: `prompt` + auto-check 24h (no `autoUpdate`)

- **Contexto**: con `registerType: 'autoUpdate'` y el `registerSW` default, la PWA instalada no se actualizaba de forma fiable (no comprobaba updates periódicamente ni avisaba). Los usuarios terminaban **reinstalando**, lo que **borra IndexedDB** → perdían las descargas (que viven en `ritmiq-local`, ver [[local-downloads]]).
- **Decisión**: cambiar a **`registerType: 'prompt'`** y registrar el SW manualmente con `virtual:pwa-register` desde `apps/pwa/src/pwa-update.js`. Flujo: `onNeedRefresh` → toast persistente "Actualizar" (el usuario decide, para no cortar la reproducción) → `updateSW(true)` (SKIP_WAITING + reload). Auto-check con `registration.update()` cada **24h** + en `visibilitychange` (throttle 24h en localStorage). Se activa `cleanupOutdatedCaches` (purga precaches viejos, NO IndexedDB). Versión/fecha del build inyectadas con Vite `define` (`__APP_VERSION__`/`__BUILD_DATE__`) y mostradas en [[AboutInfoView]].
- **Consecuencias**: la PWA se actualiza **sin reinstalar y sin perder descargas** (IndexedDB sobrevive a updates/reloads). **Desacople**: el store `pwa-update` vive en `@ritmiq/ui` y NO importa `virtual:pwa-register` (que solo existe con el plugin PWA); `apps/pwa` enlaza las funciones reales con `bindUpdater()`. Así el build de **Electron desktop** —sin el plugin— compila igual y la sección de actualizaciones simplemente no aparece. Requiere `workbox-window` como dep directa de `apps/pwa`. **Límite iOS**: Safari PWA comprueba updates de forma perezosa; el check en `visibilitychange` mitiga pero la activación puede no ser instantánea (aceptable: evita la reinstalación). Ver flujo [[Actualizaciones]].

## ADR-022 — Auth offline-first: no cerrar sesión por error de red

- **Contexto**: bug de pérdida de descargas reportado. En PWA, al reabrir la app **sin internet**, las canciones descargadas "desaparecían" y volvían al recuperar red. Causa raíz: `auth.init()` validaba la sesión cacheada con `supabase.auth.getUser()` (petición de red). Sin red, `getUser()` devuelve **error de red**, pero el código lo trataba igual que "usuario borrado" y hacía **`signOut()`** → `user: null` → `resetLibrary()` → `tracks: []` → el cruce de `useDownloadsStats` con la librería vacía daba **0 canciones**. Los blobs **nunca se borraron** de IndexedDB; era un cierre de sesión espurio. (Existía `getUser()` para detectar un `db reset` legítimo que borra `auth.users`.)
- **Decisión**: hacer la inicialización de auth **offline-first**:
  1. `auth.init()`: si `!navigator.onLine` o `getUser()` lanza/devuelve un **error de red**, **NO** hacer signOut — confiar en la sesión cacheada (`persistSession: true` ya la guarda en localStorage). Helper `isAuthError(error)` distingue auth real (401/403/422, "user not found", "jwt") de red ("Failed to fetch", "Load failed" iOS, AbortError). Solo el primero justifica `signOut`.
  2. `library.load()`: si no hay `userId` accesible, en PWA hidratar desde Dexie (`getCachedTracks` + `listLocalIds`) en vez de `set({ tracks: [] })`. Nunca vaciar la librería por falta de red.
  3. `useDownloadsStats`: si el store `tracks` está vacío pero hay blobs, cruzar contra `getCachedTracks` (Dexie) → las descargas se ven 100% offline.
  4. `requestPersistOnce()` (storage.persist) ahora se exporta y se llama **al login** (no solo al descargar) para reducir el riesgo de eviction del SO sobre IndexedDB.
- **Consecuencias**: reabrir la PWA offline mantiene la sesión y las descargas visibles/reproducibles. El caso legítimo de "usuario borrado" sigue cerrando sesión, pero **solo con red** y error de auth real. `isAuthError` es conservador (default = transitorio) para no volver a expulsar al usuario por un error ambiguo. Verificado con tabla de 8 casos (red vs auth). No se pudo automatizar el flujo completo offline+reabrir (requiere device); validación manual recomendada con DevTools en modo offline.

## ADR-023 — `subscribeWithSelector` en el player store (fix sync del Jam)

- **Contexto**: en un Jam, los guests no reproducían la misma canción que el host. Causa raíz: [[use-jam-sync]] (host) detecta cambios del player con `usePlayerStore.subscribe((s) => s.currentTrack?.id, (id) => hostBroadcast(...))` — la firma `subscribe(selector, listener)`. Esa firma **solo existe con el middleware `subscribeWithSelector`**; el store ([[player|store player]]) usaba `create()` puro. En **zustand 5**, el vanilla `subscribe` acepta únicamente `subscribe(listener)`: el primer argumento (el selector) se registró como listener (recibe `(state, prev)`) y el callback real de broadcast **nunca se ejecutó**. Resultado: el host nunca propagaba `current_track` ni `is_playing` → los guests no recibían nada. ([[use-presence]] tenía el mismo error latente.)
- **Decisión**: envolver el store con `subscribeWithSelector` (`create(subscribeWithSelector((set,get)=>({...})))`) en vez de reescribir los subscribes a la firma vanilla. Es aditivo, no cambia la API para los componentes (que usan el hook con selector, soportado nativamente) y arregla de paso `use-presence`.
- **Consecuencias**: `subscribe(selector, cb)` ahora dispara `cb` **solo** cuando el valor seleccionado cambia (verificado: cambio de posición no dispara, cambio de track sí, con el id correcto). El host del Jam propaga track/play/pausa y los guests sincronizan. Riesgo bajo: el middleware no afecta el resto del store. Verificación funcional con un test del store en Node (no e2e con 2 clientes Realtime).

## ADR-024 — Cola colaborativa del Jam (tabla `jam_queue`, modelo "host aprueba")

- **Contexto**: en un Jam no había forma de que los amigos propusieran qué sonar; tampoco se veía quién sugería qué. La RLS de [[jam_sessions]] UPDATE es solo-host, así que los guests no podían escribir la cola existente (`jam_sessions.queue`).
- **Decisión**:
  1. **Tabla nueva [[jam_queue]]** (no reusar `jam_sessions.queue`): `(id, session_id, suggested_by, track jsonb, position, played_at)`. RLS por-usuario (patrón [[jam_participants]]): participantes INSERT sus filas; host UPDATE (orden/played) y DELETE; el autor DELETE su sugerencia no reproducida. Evita la concurrencia frágil de pisar un array JSONB y permite identificar al sugeridor de forma robusta.
  2. **Modelo "host aprueba"**: las sugerencias son **propuestas**, no reproducción automática FIFO. El host reproduce con `playSuggestion` (marca `played_at` + `playNow` local → se propaga por [[use-jam-sync]]). Mantiene el modelo "host controla" ya establecido (ADR-019).
  3. **UI contextual en [[QueuePanel]]**: el mismo botón/panel de cola se transforma según `jam.mode` (cola local ↔ cola del Jam). Una sola entrada, sin panel nuevo. Cada fila lleva avatar + nombre del sugeridor (resuelto de `profiles`, cacheado en `profilesById`).
  4. **Guest sin controles de transporte**: mientras la jam está activa, el guest no puede play/pausa/seek/next/prev en el [[Player]] (el host manda); conserva volumen/letra/panel.
- **Consecuencias**: experiencia colaborativa sin romper el control del host ni el sync. El SELECT abierto de `jam_queue` (como las otras tablas jam) permite leer la cola conociendo el código — aceptable para uso familiar. Verificado: builds verdes + Playwright del panel jam (380px). Falta validación funcional con 2 cuentas reales (host+guest, Realtime).

### Refinamientos (Bloque 3.5)

- **Guest read-only central**: deshabilitar los botones del [[Player]]/[[NowPlaying]] no bastaba — MediaSession (lockscreen/auriculares), atajos de teclado y clics en listas seguían pudiendo cambiar `isPlaying`/`currentTrack`, y entre broadcasts del host (5s) un pause local quedaba sin revertir. Solución: un **guard central** en [[use-jam-sync]] que, en `mode==='guest'`, suscribe al player store y revierte al instante cualquier estado que no coincida con el del host. Enforcement en un solo punto, robusto ante cualquier vía de entrada.
- **Sync tolerante (anti-cortes)**: el guest sin la canción descargada va por detrás por buffering; el umbral de seek de 1.5s provocaba seeks duros en cadena (cortes). Recalibrado a "sync tolerante": seek duro solo con drift ≥ 4s y fuera de un periodo de gracia de 6s tras cambiar de track; el resto se corrige con `playbackRate` ±4%. Acepta 2-4s de desfase a cambio de reproducción fluida. Es lo realista sin streaming de audio real (cada cliente reproduce desde su propia red).
- **Sugerir auto-encola**: "Sugerir a la jam" inserta en `jam_queue` con `played_at=null` (pendiente) — es una propuesta para que el host la apruebe/reproduzca, nunca reproducción automática. Disponible en [[PlaylistView]] y [[NowPlaying]] (canción actual). Otras vistas de track no tienen menú propio todavía.

## ADR-025 — Invitaciones de Jam via Amigos (tabla `jam_invites` + edge functions + push)

- **Contexto**: para hacer el Jam más social se quiso invitar a un amigo desde la sección Amigos, con notificación de unirse; si acepta se une, si rechaza el host es avisado. No había tabla de invitaciones ni functions de jam (el jam era 100% client-side).
- **Decisión**:
  1. **Modelo "al invitar"**: el host ya creó la jam (es host); la invitación lleva el `code`. Reutiliza `createSession`/`joinSession` sin lógica server-side de creación atómica. Si nadie acepta, la jam vacía se limpia con el cron de 24h.
  2. **Tabla [[jam_invites]]** (calcada de `shared_items`): `sender/receiver/session_id/code/status`. RLS por-usuario (insert exige amistad `accepted`); Realtime.
  3. **Edge functions** [[send-jam-invite]] (valida amistad + host + dedupe + push) y [[respond-jam-invite]] (accept devuelve `code`; **reject** push al host — antes ningún flujo notificaba el rechazo). Consistente con `send-share`/`respond-friend-request`.
  4. **Recepción multi-canal**: toast accionable "Unirse" (app abierta, [[use-social-realtime]] 4º canal) + push (app cerrada) + tarjeta en la pestaña Solicitudes de [[FriendsView]]. El badge social suma las invitaciones pendientes.
  5. **UI**: botón "Invitar" en cada fila de amigo solo si el usuario es host de una jam activa.
- **Consecuencias**: flujo social completo reutilizando toda la infraestructura existente (friendships, push, realtime, badges). El SELECT de `jam_invites` está restringido a participantes (a diferencia de las otras tablas jam con SELECT abierto). El consumidor del `?openTab=`/`push-click` del SW sigue sin estar cableado en el cliente (deep-routing desde el click del push), pendiente como mejora. Verificado: builds verdes + Playwright (pestaña Solicitudes con invitaciones + botón Invitar en Amigos). Falta validación funcional con 2 cuentas reales (invitar → push/toast → aceptar/rechazar).

## ADR-026 — Jam: arranque coordinado por broadcast + avance FIFO automático

- **Contexto**: el sync del Jam (ADR-019/024) hacía que el guest **persiguiera** la posición del host con `seek` + `playbackRate`. Resultados malos reportados: (a) cortes constantes cuando el guest no tenía la canción descargada (buffering → drift → seeks en cadena); (b) la canción se **ralentizaba audiblemente** (rate ±4% baja el tono); (c) la cola del jam **no avanzaba sola** (el host tenía que tocar cada canción manualmente — `store.queue` del player no contenía las sugerencias de `jam_queue`).
- **Decisión**:
  1. **Transporte por Realtime Broadcast** (no CDC de `jam_sessions`): mensajes efímeros de baja latencia en el canal `jam:<id>` — `prepare`/`ready`/`start`/`control`. La tabla `jam_sessions` queda solo como snapshot persistente para quien entra a mitad.
  2. **Arranque coordinado**: el host pide `prepare {track}`; cada cliente carga sin sonar (`backend.prepareForSync`, espera `canplay`, posición 0) y responde `ready`; el host **espera a TODOS** (UI "Esperando a N…" + botón "Reproducir igualmente"; deja de esperar a quien sale de presencia) y emite `start {startInMs}` relativo (~300ms, robusto ante relojes desfasados). Todos arrancan desde 0 a la vez con `backend.playAfter`.
  3. **Sin corrección audible**: se **elimina `playbackRate`**. Como todos parten de 0 coordinados, la deriva es de décimas; no se hace seek salvo emergencia. Esto elimina la ralentización.
  4. **Avance automático FIFO**: al terminar la canción en modo jam, el **host** (solo él) toma la 1ª sugerencia pendiente de `jam_queue` (`played_at=null`, orden `position`) y la reproduce coordinada (`jamAdvance` → `coordinatedPlay`), **sin aprobación**. El tap manual (`playSuggestion`) queda como "saltar a esta". Si no hay pendientes, se detiene limpiamente.
  5. **Guest read-only**: se conserva el guard central (revertir pause/cambios locales por cualquier vía).
  6. **Indicador por participante**: `readyByUser` (loading/ready) → spinner/check junto a cada avatar; el host ve por quién espera.
- **Consecuencias**: reproducción fluida sin saltos ni cambio de tono; la fiesta fluye sola (FIFO). Coste: un breve momento de "preparando" al cambiar de canción mientras todos cargan (mitigado por la auto-descarga del guest, ADR-027, y el pre-prepare). Si un guest tiene mala red, el host puede forzar el arranque. Verificado: builds verdes + tests (espera-a-todos, force, FIFO, cola vacía) + Playwright (barra de espera + indicadores). Falta validación funcional con 2 cuentas reales (Realtime).

## ADR-027 — Auto-descarga efímera del audio en el guest del Jam (`jamCache`)

- **Contexto**: en una jam, el guest que no tiene la canción descargada la stremea desde su red → buffering → arranque lento. Aun con arranque coordinado (ADR-026), el `prepare` tarda más para ese guest.
- **Decisión**: el guest **cachea el audio localmente** en una tabla Dexie nueva **`jamCache`** (v4, indexada por `ytId`), separada de `audioBlobs` (descargas reales). Al preparar un track, si no vino ya de un blob local, se descarga en background por la URL ya resuelta (cache global/cloud) y se guarda. La próxima reproducción (re-entrar, saltar atrás) es **local sin buffering** — el cascade de resolución prefiere `getJamBlobUrl(ytId)`.
  - **TTL 1 hora** + **LRU ~10 pistas** (lo que se cumpla primero); barrido al arrancar la app. **No** se borra al salir de la jam: si el usuario vuelve dentro de la hora, ya está local.
  - **Promoción**: si el usuario pulsa "Descargar" una canción que está en `jamCache`, se **mueve el blob a `audioBlobs`** sin re-descargar (`promoteJamCacheToDownload`, instantáneo).
  - **Activado siempre** (blob ~3-5MB); no aparece en la vista Descargas ni en stats.
- **Consecuencias**: cambio de canción casi instantáneo tras la primera reproducción; el handshake "esperar a todos" es más rápido. Coste: uso de IndexedDB acotado por TTL+LRU. El blob baja por la misma fuente que ya usaba para reproducir (sin tráfico extra significativo). Verificado: builds verdes + test de la lógica TTL/LRU. Falta validación funcional en device.

## ADR-028 — Dos modos de Jam: Sincronizado y Altavoz

- **Contexto**: el Jam solo permitía que todos reprodujeran en sync (cada dispositivo suena). Se pidió un segundo modo "altavoz" donde **un solo dispositivo** reproduce (una bocina) y los demás son control remoto — caso de reunión con una sola bocina.
- **Decisión**: columna `jam_sessions.kind` (`'sync'` | `'speaker'`, default `'sync'`), elegida al crear (selector en [[JamModal]]).
  - **sync** (actual, ADR-026): arranque coordinado, todos reproducen.
  - **speaker**: el **host es el altavoz** (único que reproduce audio). Los invitados NO preparan ni reproducen (su player se mantiene en pausa). Ven qué suena vía broadcast `speaker-state` (track + posición + play, solo visual) y controlan con un **control remoto compartido**: `requestControl(action)` emite un broadcast `control{speaker:true}` que **solo el host (altavoz) ejecuta** sobre su player (cualquier participante puede play/pausa/next/prev). `coordinatedPlay` ramifica: en speaker reproduce directo en el host sin handshake de "ready".
  - El effect de carga del player permite reproducir al `host && kind==='speaker'`; bloquea a guests y a host en sync (lo controla el handshake).
- **Consecuencias**: una jam tipo bocina con control remoto colaborativo, reutilizando el canal broadcast existente. Las jams previas siguen en sync (default). El control compartido no escribe la tabla (va por broadcast), así que no se tocó RLS. El guest en speaker no oye nada en su dispositivo (esperado). Verificado: builds verdes + test de routing de control (host ejecuta, guest no reproduce) + Playwright (selector + control remoto). Falta validación con 2 cuentas reales.

## ADR-029 — Espejo offline reconciliado por usuario (fix "otra base de datos" en iOS PWA)

- **Contexto**: tras el fix offline-first (ADR-022), la PWA hidrataba la UI desde un espejo de la biblioteca en Dexie. Reporte iOS: "me muestra otra base de datos". Causas: (1) `cacheTracks` hacía `bulkPut` **sin reconciliar** — los tracks borrados en remoto vivían en el espejo para siempre (y con lista vacía hacía early-return conservando lo viejo); (2) `getCachedTracks` devolvía **todo** el espejo sin filtrar por usuario (mezcla de cuentas en el mismo dispositivo); (3) el logout no limpiaba Dexie. iOS suspende la PWA y arranca con red inestable → se veía el espejo stale y el pull no llegaba a corregirlo (ni podía: nunca borraba).
- **Decisión**:
  1. **`cacheTracks(tracks, userId)` = REPLACE por usuario**: transacción que borra las filas stale de ese `userId` y upsertea las actuales. Biblioteca vacía ⇒ espejo vacío.
  2. **`getCachedTracks(userId)`** filtra por el índice `userId`; la hidratación offline sin sesión usa **`meta.lastUserId`** (persistido en cada load con sesión).
  3. **Cambio de cuenta** (`userId !== lastUserId`): `clearMirrorForAccountSwitch` limpia el espejo (tracks/playlists/playlistTracks) y **borra las descargas huérfanas** de la cuenta anterior (inaccesibles desde la nueva). [[use-downloads-stats]] también filtra por owner.
- **Consecuencias**: el espejo converge con el remoto en cada pull — la "base vieja" desaparece sola al abrir con red una vez, sin que el usuario borre datos (borrar datos/cache manual habría eliminado también las descargas). Multi-cuenta en un dispositivo ya no mezcla bibliotecas; el costo es re-descargar si se alternan cuentas (decisión: huérfanas se borran). Verificado: 5 tests de lógica (reconcilia, vacía, aislamiento por user, filtro, switch) + builds verdes.

## ADR-030 — Selección múltiple de canciones + fix del scroll bajo headers sticky

### Parte A — Acciones de lote con un solo `set` + un toast agregado

- **Contexto**: se añadió selección múltiple de canciones en [[PlaylistView]] y en el filtro "Descargados" de [[Library]] (seleccionar varias o todas y operar en lote: reproducir, cola, favoritos, añadir a playlist, descargar/quitar descarga, quitar de playlist, eliminar de biblioteca). Las acciones del store eran **single-track**; iterar `addTrack`/`removeTrack`/`undownload` en un loop produciría **N toasts y N renders** (y, en `undownload`, **N recargas** de la biblioteca).
- **Decisión**:
  1. **Acciones plurales en los stores**: [[playlists]] gana `addTracks`/`removeTracks`/`toggleFavoriteMany`; [[library]] gana `removeMany`/`undownloadMany`. Cada una persiste en paralelo (absorbiendo 409 en add) pero hace **un único `set` de estado y emite un único toast agregado** (`N añadidas a X`). `undownloadMany` hace **un solo `load()`** al final.
  2. **Estado de selección con `Set` de IDs** + toggle inmutable (`new Set(prev)`), patrón ya usado en [[ShareToFriendModal]]. "Seleccionar todo" alterna `new Set(filtered)` ↔ `new Set()`.
  3. **dnd-kit desactivado en modo selección**: en [[PlaylistView]] se omiten `DndContext`/`SortableContext` (render plano) para no chocar con la gesticulación de tap; **toda la fila `<li>` es el área de toque** (hijos con `pointer-events: none`) — robusto en desktop y PWA móvil. Se quitó un `React.memo` inútil (las `actions` se recrean cada render).
  4. **[[SaveDialog]] multi-track**: acepta `tracks[]` (back-compat con `track`); checkbox **tri-estado** por playlist (todas/algunas/ninguna → `Check`/`Minus`/vacío).
- **Consecuencias**: feedback limpio (un toast por operación), menos renders y una sola recarga al quitar descargas; sin conflicto con el reordenamiento por drag. El indicador de descarga se pinta en **verde** durante la selección (mismo ícono `CheckCircle2`) para distinguir lo descargado. Verificado: builds PWA + desktop verdes.

### Parte B — Quitar `padding-top` del `.main` para que `position: sticky` funcione

- **Contexto**: en **desktop** (Electron), al scrollear la biblioteca, las canciones **asomaban por encima y por debajo** del header sticky de [[Library]] (avatar + título + chips + sortRow). Bug solo desktop.
- **Causa raíz** (tras descartar `will-change`): el contenedor de scroll `.main` (`App.module.css`) tenía `padding: var(--space-5)` (24px en los 4 lados). Con `position: sticky; top: 0`, el header se pega al **borde de padding** del scroll-port, no al físico → quedaban 24px arriba descubiertos por donde el contenido asomaba. Las "soluciones" previas (`margin-top` negativo, `::after`) no funcionaban porque el sticky se pegaba al sitio equivocado. (Contribuyente secundario: el `transform` transitorio de GSAP en `.viewSlot` durante la animación de entrada crea un containing block que rompe el sticky ~320ms; no se abordó aún.)
- **Decisión**: **eliminar el `padding-top` del `.main`** (`padding: 0 var(--space-5) var(--space-5)`). Así el borde del scroll-port coincide con el físico y `top: 0` pega el header arriba del todo, cubriendo con su fondo opaco. Compensaciones:
  1. **8 vistas** que dependían de ese padding reponen `padding-top: var(--space-5)` **solo en desktop** (`@media min-width:769px`): [[Home]], [[Downloads]], [[StatsView]], [[YtPlaylistView]], [[SearchView]], [[ArtistView]], [[AlbumView]], [[HistoryView]].
  2. **[[Library]]**: se eliminó la compensación negativa desktop, el `.stickyHeader` **duplicado** y el `::after`; el `sortRow` se movió **dentro** del `.stickyHeader` (también queda fijo). Conserva `padding-top: var(--safe-top)` para la safe-area en PWA.
  3. **[[PlaylistView]]**: el hero desktop pasa de `margin-top: -24px` a `0` (ya no hay padding que escapar); conserva el margen lateral negativo para el full-bleed.
  4. Sin cambios: [[SettingsView]] (ya tenía 12px propios), [[FriendsView]]/[[ProfileView]] (scroll interno con header propio). **Móvil intacto** (las ediciones van en media query desktop; el `.main` móvil mantiene su `padding-top` de safe-area).
- **Consecuencias**: el header sticky se comporta correctamente sin parches; el patrón queda como regla de arquitectura: **el scroll-port (`.main`) no lleva `padding-top`; cada vista repone su espaciado superior**. Verificado: builds verdes + validación visual desktop (biblioteca sin bleed, playlist hero pegado, vistas conservan su espaciado) + PWA sin regresión.

## ADR-031 — Servidor headless 24/7 + identidad JWT + caché primario

- **Contexto**: el "algoritmo" de búsqueda/descarga vivía solo en el desktop (Electron levantaba el LAN server). Queríamos un servidor casero 24/7 que no dependa de tener la app abierta, con cuentas propias de YouTube por usuario y control de acceso.
- **Decisión**:
  1. **Extraer la lógica a `@ritmiq/server-core`** host-aware (`setHost`), consumida por desktop y por `apps/server` (Node puro, Docker/systemd). Ver [[server-core]], [[apps-server]].
  2. **Identidad verificada con JWT de Supabase** (`auth-jwt.js`, ES256 vía JWKS sin secreto; HS256 legacy fallback). El `supabase_user_id` sale del `sub` del token, no del body → anti-suplantación. `/pair` exige login. Ver [[Autenticacion-y-JWT]].
  3. **Administración de dos niveles**: dueño (access-token) gestiona todo; sub-admin (JWT) solo sus dispositivos. Panel web `/admin` + CLI + desktop remoto. Cookies aportables desde el desktop. Ver [[Administracion-Dispositivos]].
  4. **Cookies propias por usuario**: cifradas (AES-256-GCM, `RITMIQ_COOKIES_KEY`); vía subida `cookies.txt`, login noVNC ([[Login-noVNC]]) o aporte del desktop.
  5. **Servidor como host primario** (modo `auto`): el cliente prioriza el servidor 24/7 (donde vive el caché) sobre el desktop. Modo `prefer-desktop` para lo contrario. Ver [[Multi-Endpoint-y-Seleccion-Host]].
- **Consecuencias**: uso 24/7 sin desktop; multi-cuenta seguro; caché centralizado en el servidor. Coste: nueva superficie de despliegue (Docker) y el túnel `ritmiq.org` movido al servidor. Verificado: tests JWT/devices + E2E Docker + smoke en prod.

## ADR-032 — Sacar yt-dlp del camino crítico (caché + prewarm)

- **Contexto**: buscar→sonar tardaba ~8s. Medido: search ~2.2s + resolve cold ~3.2s + túnel. El coste es **lanzar un proceso yt-dlp nuevo** por búsqueda/play (round-trips a YouTube). No es el runtime Deno ni el signature solving (medidos iguales). InnerTube directo por HTTP es 8x más rápido pero ya no da URLs usables (PO tokens).
- **Decisión** (Fases A-D): como no se puede reemplazar yt-dlp, se le saca del camino crítico:
  1. **Caché de búsqueda por query** en `/yt/search` (TTL 10min) → repetida ~0.001s.
  2. **Prewarm** de los primeros resultados; el top-1 con `&download=1` (descarga el m4a completo, play instantáneo permanente).
  3. **Concurrencia adaptativa** (`RITMIQ_YTDLP_CONCURRENCY`, cores/2 acotado 3-8) para prewarms en paralelo.
  4. **Fix** `resolveCached(dlOpts)`: el streaming usa las cookies del solicitante en cache-miss.
  5. **Warm-up del túnel** del servidor en `visibilitychange`.
  6. **Migración** del caché de archivos del desktop al servidor (`import-shared-cache.js`).
- **Consecuencias** (vía túnel): search cache HIT ~0.8s, play tras prewarm ~0.9s, archivo cacheado ~0.8s (dominado por el túnel, ya no por yt-dlp). Ver [[Cache-y-Rendimiento]].

## ADR-033 — Búsqueda persistente + paginación real ("Ver más")

- **Contexto**: al navegar fuera de la búsqueda y volver, se perdía el estado (tab/scroll); SearchView se remontaba (el `key` incluía la query). La sección "Canciones" mostraba solo 5 videos (límite Edge) y dedupe agresivo dejaba 2-3 visibles.
- **Decisión**:
  1. **`key` estable** `'search'` en `App.jsx` → no remonta entre queries ni al volver. Tab y scroll suben al store `search.js` (persisten). Botón X = limpiar búsqueda completa (única forma de borrarla). Ver [[SearchView]].
  2. **Más variedad**: Edge `type=all` 5→12 por tipo; tab dedicado carga max=30.
  3. **Paginación real** con continuation tokens de InnerTube (`search-youtube` extrae y reenvía el token); botón "Ver más" hace append con dedupe. Ver [[search-youtube]].
  4. Tab "Canciones" **no oculta duplicados**: los marca con badge ("En biblioteca"/"Conocida en Ritmiq").
- **Consecuencias**: buscar deja de ser estresante (persiste, más resultados, "Ver más"). Verificado: 3 páginas → 57 videos únicos, 0 duplicados; builds verdes.

---

## ADR-034 — Fix del sistema de racha (timezone) + trofeos granulares

- **Contexto**: 4 bugs reportados. (1) Se perdía la racha pese a escuchar a diario. (2) El aviso "puedes perder tu racha" aparecía aunque ya se hubiera escuchado hoy. (3) La card de racha desbordaba y provocaba scroll horizontal al iniciar. (4) Solo había 4 trofeos (7/30/100/365), poco granulares.
- **Causa raíz #1/#2**: `compute_user_streak()` contaba los días con `current_date` (zona del proyecto = **UTC**), pero `refresh_user_streak()` grababa `last_played_date` en la **timezone del perfil**. Dos calendarios → para un usuario en UTC-4 una escucha nocturna caía en días distintos y la racha se rompía. Agravado porque el cliente no marcaba "escuché hoy" de forma optimista (dependía del trigger DB + Realtime).
- **Decisión**:
  1. **BUG #1/#2 (raíz)**: migración `20260810000000` reescribe `compute_user_streak(uuid)` para derivar la tz del perfil y comparar `played_at at time zone v_tz`. Backfill de `user_streaks` con tz correcta → **el owner recuperó su racha real (55→90 días)**. El sync de `profiles.timezone` con `Intl` al login ya existía (`social.js`).
  2. **BUG #2 (cliente, robusto)**: `record()` actualiza `streakSnapshot.lastPlayedDate` de forma **optimista** al escuchar; `selectStreakState()` acepta `playedTodayLocal` (¿algún play HOY en events locales?) y fuerza `fulfilled`. El falso aviso nunca aparece si escuchaste hoy en este device. Ver [[streak-state]], [[history]].
  3. **BUG #3 (CSS)**: `.value`/`.subValue` con `min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis`; `.grid > * { min-width:0 }`; `.wrap` del Home con `overflow-x:hidden`; sublabel `urgent` acortado.
  4. **BUG #4 (trofeos)**: estrategia híbrida en módulo compartido `lib/streak-milestones.js` (fuente única): 3/7/14 + **cada 30 días** (30…365) + legendarios 500/730/1000 = 18 trofeos, con tiers bronze/silver/gold/diamond/legendary. `StatsView` y `MilestoneToast` consumen el módulo. Migración amplía CHECK + trigger; backfill retroactivo. Umbrales legacy (50/100/200) se conservan y solo se muestran si están desbloqueados.
- **Consecuencias**: la racha refleja el día local del usuario en todo el stack; el aviso de peligro solo sale si realmente falta escuchar hoy; sin scroll horizontal; galería con un trofeo mensual todo el año. Migración aplicada a prod (owner 90/90, milestones backfilled 3/7/14/30/50/60/90); builds PWA+desktop verdes.

---

## ADR-035 — Reproducción instantánea: servido progresivo + prewarm predictivo + InnerTube

- **Contexto**: en cache-miss el servidor descargaba el m4a COMPLETO antes del primer byte (~6-12s). Inspirado en apps como Demus (reproducción "instantánea" desde YouTube), se atacó la latencia de "toco play → suena" en 4 fases, manteniendo la infraestructura robusta (caché compartida, offline, multi-dispositivo).
- **Decisión**:
  1. **Fase 1 — servido progresivo**: `proxyAudioWithCache` reenvía bytes de googlevideo al cliente al instante **+ tee a disco** (queda cacheado). Anti-502: fetch con Range + timeout de primer byte (4s); el servidor alimenta el túnel de inmediato. Fallback a `downloadSharedAudio` (opus/webm o proxy sin primer byte). Nuevo `isNativeM4aUrl` (detecta m4a por mime/itag). TTFB ~6-12s → ~1-3s.
  2. **Fase 2 — leer cache global**: `readGlobalCachedUrl` consulta `stream_url_cache` antes de yt-dlp (clicks reales); requiere sesión de owner en el servidor → **cuenta de servicio dedicada** (`servidor@ritmiq.org`, separada de la personal) para no crear sesiones ni asociar datos a un usuario real.
  3. **Fase 3 — prewarm predictivo**: pre-descarga del siguiente de la cola; `download=1` a top-3 de búsqueda; prefetch en hover de filas.
  4. **Fase 4 — acelerador InnerTube** (estilo Demus): `@ritmiq/yt/innertube` resuelve la URL vía API móvil sin yt-dlp (~200-600ms). **DESACTIVADO por defecto** (`RITMIQ_INNERTUBE_ACCEL=false`): YouTube devuelve 400/403 sin PO tokens (2026-08); código listo para reactivar en caliente.
  5. **Fix iOS**: iOS Safari abortaba canciones nuevas por TTFB alto (~4s por túnel+celular; Chrome tolera). El cliente móvil hace `await prewarmStream(ytId,{wait:true})` (`/yt/prewarm?wait=1` resuelve la URL antes de responder) antes de `<audio>.src`. TTFB al pedir bytes ~0.2-1s → no aborta.
- **Consecuencias**: cache-miss ~1-3s (y sin 502 por túnel); cambio de canción instantáneo por el prewarm-download; móvil reproduce nuevas de forma fiable. Verificado en prod (servidor casero + túnel `ritmiq.org`): `GLOBAL-CACHE HIT 611ms`, `PROXY+CACHE`, `wait` TTFB 0.18s. Builds PWA+desktop verdes. Ver [[Cache-y-Rendimiento]], [[Reproduccion-Servidor-24-7]].
- **Adenda (robustez, 2026-08)**: el player se "congelaba" al reproducir una canción nueva (más tras volver de segundo plano); workaround del usuario: pisar otra canción y volver. Causa: `backend.load()` sin timeout → en un stall de iOS (endpoint stale del cache de reachability 30s, cold-start del túnel) la promesa nunca resolvía → `await` colgado; y las refs `loadedTrackId/Fingerprint` se marcaban antes de `play()` OK y no se limpiaban en error → los atajos bloqueaban re-tocar la misma canción. Fix: (1) `load()` con timeout 13s + recuperación de `stalled`/`waiting`; (2) refs marcadas solo tras `play()` exitoso y limpiadas en el catch; (3) invalidar el cache de reachability en `visibilitychange` (foreground); (4) **auto-reintento** una vez ante fallo. Ver `html-audio-backend.js` `load()`, `use-player.js` `loadAndPlayCurrent`.

## ADR-036 — Compartido dinámico de playlists: visibilidad, jalado y notificaciones

- **Actividad de amigos (2026-12-11)**: Amigos y Perfil ofrecen guardar una canción visible mediante la misma lógica de biblioteca y playlists. Se conserva la privacidad de presencia: solo se consume la actividad que Supabase comparte con amigos mutuos. El identificador de YouTube nunca se usa como UUID de la biblioteca.

- **Contexto**: compartir playlists solo existía como snapshot JSON al inbox, y el botón "Guardar" del inbox estaba **roto** (llamaba `createPlaylist`/`addTracksToPlaylist` inexistentes y pasaba objetos donde se esperaban trackIds). No había forma de que otros descubrieran/"jalaran" tus playlists desde tu perfil, ni control de visibilidad, ni notificaciones.
- **Decisión**:
  1. **Visibilidad por playlist** (`playlists.visibility` = `private`|`friends`|`public`, default `private`). Índice parcial para las expuestas. Selector en el menú de PlaylistView + badge en el header. Favoritas siempre privada.
  2. **RLS de lectura cruzada** (sin tocar la política owner): política "visible read" en `playlists` y `playlist_tracks` — `public` para cualquier autenticado, `friends` si `are_mutual_friends(auth.uid(), owner)` (función `security definer` sobre la vista `mutual_friends`). La metadata de `tracks` **NO** se abre por RLS: se resuelve vía Edge con service-role para no exponer la biblioteca completa del dueño.
  3. **Edge `get-profile-playlists`**: valida amistad, devuelve solo las playlists visibles del `ownerId` con sus tracks como snapshot (`{ytId,title,artist,coverUrl,durationSeconds}`). Una sola llamada.
  4. **Jalado = copia independiente** (`pull-playlist.js` `pullPlaylistSnapshot`): respeta la FK `playlist_tracks.track_id→tracks.id` — primero materializa cada track en la biblioteca (`library.addFromMeta`, idempotente por `(user_id,yt_id)`), recolecta UUIDs, `create(name, {source*})`, `addTracks`. Guarda `source_playlist_id`/`source_owner_id`. Se reutiliza para **arreglar el inbox** y para el jalado desde el perfil.
  5. **Re-sync** (botón "Actualizar desde el original"): sólo en copias con `source_*`. Re-obtiene el snapshot vía `get-profile-playlists` y hace **MERGE aditivo** (`addTracks` dedup) sobre la misma playlist — no borra tus cambios.
  6. **Notificaciones in-app** (tabla `notifications` con realtime): Edge `notify-playlist-pulled` inserta con service-role (anti-falsificación) tras revalidar visibilidad/amistad + dedup 1h. Store social (`loadNotifications`, `markNotificationRead`, `markAllNotificationsRead`, `deleteNotification`), canal realtime nuevo, carga al login, y **pestaña "Actividad"** en FriendsView (campana + badge, auto-marca leído al abrir). Push best-effort al dueño reusando `send-push-notification`.
- **Consecuencias**: los amigos descubren y copian playlists desde el perfil respetando la visibilidad; el dueño se entera con una bandeja de actividad; el inbox roto queda arreglado. Modelo de copia (no suscripción en vivo) → cero realtime cruzado, RLS simple; el re-sync cubre la actualización manual. Migración `20260901000000_playlist_sharing.sql` aplicada a prod; Edges `get-profile-playlists` + `notify-playlist-pulled` desplegadas; SQLite desktop con columnas idempotentes. Verificado E2E (playlist pública devuelta con tracks, notificación creada). Builds PWA+desktop verdes. Ver [[social]].
- **Adenda (fixes post-lanzamiento)**: (1) **playlist fantasma** al ver un perfil ajeno — la RLS de lectura cruzada en `playlist_tracks` hacía que el canal realtime SIN filtro recibiera eventos de playlists ajenas; se quitó esa RLS (la Edge resuelve con service-role) + guard `isMine` en `applyRemotePlaylistTrack`. (2) **Pantalla negra al eliminar** — `performRemovePlaylist` navegaba después de borrar; ahora navega antes y `remove()` es optimista (best-effort remoto). (3) **Borrado que reaparecía** — la cola offline conservaba un `playlist.upsert`/`add` que resucitaba lo borrado al drenarse; `purgeQueueForPlaylist(Track)` lo purga antes del delete. (4) **Carátula no se copiaba** al jalar — `create(name, {coverUrl})` + el helper propaga `coverUrl`.
- **Adenda (2026-12-11)**: «Mi biblioteca» consulta por dueño aunque haya más playlists visibles por RLS. Bandeja y perfil guardan una copia con carátula y canciones en la misma operación `save_playlist_snapshot`, que reutiliza la copia del mismo origen. Favoritas usa un marcador e índice único por cuenta en lugar del nombre como identidad. Ver [[Compartir-con-Amigos]] y [[playlists]].

## ADR-037 — Capacidades iOS (Fases A/B/C) + gesto de "volver"

- **Contexto**: acercar la PWA a una app nativa aprovechando capacidades de iOS Safari (18.4 / 26) y Android que no usábamos. Investigación basada en notas de WebKit (Safari 18.4, 26.0, 26.6) y la doc de Declarative Web Push. Realidad confirmada: **Background Fetch/Sync NO existe en iOS ni en 26** → la descarga con la app cerrada sigue sin ser posible; no se prometió.
- **Decisión**:
  - **Fase A — manifest enrichment** (`vite.config.js`): `shortcuts` (Buscar/Favoritas/Amigos/Descargas vía `?go=`), `share_target` GET (recibir enlaces/texto → búsqueda), `launch_handler: navigate-existing`, `display_override`, `categories`, `screenshots` 1080×1920. `App.jsx` `detectLaunchIntent()` enruta `?go=`/`?shared_url|text` al haber usuario.
  - **Fase B — onboarding iOS 26 + splash**: `share.js` `getIOSMajorVersion()`/`isIOS26OrNewer()` (lee `Version/NN` porque iOS 26 congela el OS en la UA); `IOSInstallHint` menciona "Abrir como web app" en iOS 26+; splash de iPhone 16 Pro/Pro Max añadidos. `black-translucent` se mantiene (correcto para dark edge-to-edge).
  - **Fase C — Declarative Web Push**: la Edge `send-push-notification` emite el formato declarativo estándar (`web_push:8030` + `notification` con `navigate` absoluta + `app_badge`) y CONSERVA los campos planos para el SW imperativo (retrocompat). `sw-push.js` lee ambos y respeta `navigate`. Se arreglaron los deep-links de notificación (`?openTab=` no lo procesaba nadie): `view store` `friendsTab` + `goFriends(tab)`, `App.jsx` enruta al arrancar y escucha `push-click` con la app abierta.
  - **Gesto edge-swipe-back** (`use-edge-swipe-back.js`): swipe desde 24px del borde izquierdo → "atrás" jerárquico (cierra NowPlaying/jam/cola/sidebar y luego `goBack()`). Sólo táctil, sólo horizontal-derecha, con feedback `translateX` en `<main>`. No colisiona con carruseles ni dnd-kit.
- **Consecuencias**: instalación y puntos de entrada más nativos; notificaciones más fiables en iOS 18.4+ (sin depender del SW) y que llevan a la pestaña correcta; navegación con gesto natural. Edge desplegada; builds PWA+desktop verdes; gesto no-op en desktop. Ver [[Capacidades-iOS-Fases-ABC]].
- **Adenda — Web Share Target NO funciona en iOS (`039576b`)**: el `share_target` del manifest es "Limited availability" ([MDN](https://developer.mozilla.org/en-US/docs/Web/Progressive_web_apps/Manifest/Reference/share_target)); **Safari/iOS no lo soporta**, sólo Android. Fallback universal implementado sin depender del share target: (1) `stores/search.js` busca por el **ytId** cuando la query es un enlace/id de YouTube (`extractYtId` exportado + `music.youtube.com`), devolviendo el video exacto; (2) chip **"Pegar link de YouTube copiado"** en `SearchView` que lee `navigator.clipboard.readText()` con la búsqueda vacía. Es el camino real para compartir a Ritmiq en iPhone.

## ADR-038 — Recuperación de racha con intentos mensuales

- **Contexto**: un solo día local sin escuchar rompía la racha sin remedio. Las restauraciones se hacían a mano insertando filas `source='restore'` en `play_history` (contaminan historial y horas). Editar `user_streaks` no sirve: el trigger recalcula desde `play_history` en cada play.
- **Decisión**:
  1. **Tabla `streak_repairs`** (`user_id`, `repaired_date`, `used_at`): cada fila es un día local cubierto. `compute_user_streak` cuenta como activo un día con play **o** recuperado (`_streak_day_active`). `played_today` sigue mirando solo plays (lo usa `streak-reminder`).
  2. **Reglas** (confirmadas por el usuario): **manual**, **5 intentos por mes calendario** (tz del perfil, no se acumulan), **1 intento por día faltante**, **plazo de 48 h** tras terminar el último día faltante. Hueco > 5 días → no recuperable.
  3. **RPC** `get_streak_repair_offer()` (cálculo puro: `cost`, `missed_days`, `restored_streak`, `remaining`, `deadline`, `reason` `ok|none|not_enough|gap_too_long`) y `repair_streak()` (advisory lock por usuario, revalida la oferta, inserta los días y recalcula `user_streaks`; el trigger de milestones otorga los trofeos cruzados). Solo `authenticated`; helpers internos revocados.
  4. **UI**: `StreakRepairBanner` bajo las cards de `HomeStats` ("Recupera tu racha de N días · cuesta X · te quedan R de 5"); variante informativa si no alcanzan los intentos. La oferta se recarga al login, al cambiar `user_streaks` por Realtime y al volver a la app.
  5. Tope de seguridad de `compute_user_streak` subido de 365 a 3650 días.
- **Consecuencias**: perder un día deja de ser definitivo sin falsear el historial. Migración `20261012000000_streak_repairs.sql` aplicada a prod; probado en transacción revertida (hueco de 1 y 2 días, sin intentos suficientes, plazo vencido, anon sin permiso) y vía PostgREST. Builds PWA+desktop verdes (`5c2dc4a`). Ver [[Racha]], [[streak_repairs]].
- **Adenda — estado "Racha en pausa" (`b935f11`)**: con la oferta disponible, la tarjeta decía "0 días · Empieza de nuevo" mientras el banner ofrecía recuperarla. `selectStreakState()` recibe `repairOffer` y, si la racha está rota pero `reason === 'ok'`, devuelve el estado **`paused`**: "Racha en pausa · Recupérala abajo", muestra `previous_streak` y una llama atenuada que respira lento. Verificado E2E con Playwright (viewport iPhone) sobre la cuenta de servicio: banner → Recuperar → "Mantén tu racha · 11 días" + toast + trofeos 3/7; datos de prueba eliminados después.
- **Adenda — restauración del owner (2026-10-11)**: la racha del owner cayó de 139 a 4 por tres días sin plays registrados (29-sep, 5-oct, 7-oct, hora de Caracas). Se restauró a **152** con filas marcadoras `source='restore'` en `play_history` (mismo método que en julio, antes de existir `streak_repairs`). Desde este ADR, las restauraciones de soporte deben usar `streak_repairs`.

## ADR-039 — Reproducción: caché que de verdad cachea + prefetch de bibliotecas

- **Contexto**: medición en producción (2026-10-12): canción nueva 4-7 s hasta sonar (picos de 20-25 s); repetida 0.5 s. El **87%** de las reproducciones (30 días, 4 usuarios, 155 canciones distintas) eran repeticiones, pero solo el **23%** de los streams salía de disco. Causas: (1) el tee de `proxyAudioWithCache` y la descarga yt-dlp compartían `<id>.m4a.part`; al cerrar Safari un rango, el tee borraba el archivo de yt-dlp (`Unable to rename file`) y la canción nunca quedaba guardada; (2) cada Range de Safari (20+ por canción) abría un proxy nuevo a googlevideo (1-5 s); (3) el JWT de la cuenta de servicio caducaba (renovación con margen de 2 min y sync cada 30 min) → 45 × `401` en 48 h, caché global rota; (4) `/yt/prewarm?wait=1` respondía al instante si había una resolución en vuelo; (5) la cascada de yt-dlp incluía `android_vr` (403 desde 2026.08.17) y `tv_embedded` (eliminado).
- **Decisión** (Fases 1 y 2 del plan acordado; Fase 3 InnerTube+PO token y resto de Fase 4 pospuestas hasta tener métricas):
  1. **Descarga progresiva compartida** (`progressive-audio.js`): una descarga por ytId a un `.part` propio; todos los Range se sirven del archivo que crece; seek lejano → proxy del rango; al terminar se registra en `shared_audio`. `serveYouTube()` unifica todos los caminos de `/stream`. Tests con un googlevideo falso.
  2. **Prefetch de todas las bibliotecas** (decisión del usuario: todas las cuentas): RPC `get_prefetch_targets()` restringida a `prefetch_principals`; el servidor encola 60 faltantes cada 10 min (escuchadas recientes primero), cola de baja prioridad, espera de 24 h para fallidos/largos.
  3. **JWT del servidor**: renovación con 15 min de margen, sync cada 10 min, re-login si el refresh falla.
  4. Fix `wait=1`; cascada yt-dlp sin `android_vr`/`tv_embedded`.
  5. **Telemetría** `playback_metrics` (tiempo hasta que suena, por plataforma y origen) desde `use-player`.
- **Consecuencias**: cualquier canción escuchada una vez queda en disco; repetición = `SHARED HIT` (~0.55 s vía túnel). Primer play: Ranges posteriores 0.5-0.8 s (antes 1-5 s c/u); la resolución inicial (yt-dlp, 2-5 s) sigue siendo el coste de una canción nueva → candidata a Fase 3. Prefetch: 1096 objetivos, 49 guardadas sin fallos en los primeros 6 min; 0 × 401 tras el fix. Verificado en producción y con tests (4/4 en el contenedor). Ver [[Cache-y-Rendimiento]], [[prefetch_principals]], [[playback_metrics]].
- **Adenda — barra de carga + `play()` en paralelo**: (1) la barra de tiempo muestra la carga ([[use-loading-bar]]) con contador real, para que el usuario vea cuánto tarda. (2) Las primeras métricas reales de iPhone dieron **13,7 s y 29,7 s** con el servidor sirviendo el audio en ~3 s (logs: decenas de `SHARED HIT 0ms` mientras el iPhone no arrancaba). Causa: `use-player` esperaba `loadeddata` (timeout 15 s) antes de `play()`, y Safari iOS no bufferiza sin un `play()` pendiente. Ahora `play()` se pide en paralelo con `load()`.

## ADR-040 — App de Google TV con Capacitor y red local

- **Contexto**: el usuario quiere escuchar Ritmiq en el televisor sin Bluetooth desde el teléfono. Se evaluaron iOS nativo (descartado: App Store 5.2.3, 99 USD/año, sin Mac), LG webOS (Modo Desarrollador caduca cada 1000 h, un solo `<audio>`, sin EQ) y Google TV (onn. del usuario).
- **Decisión**: `apps/tv` = `@ritmiq/ui` empaquetada con Capacitor 8 como APK Android (leanback, banner, sin touchscreen obligatorio), origen `http://localhost` (`androidScheme: http`) para hablar con la LAN sin contenido mixto y con el CORS existente. `lan-client` prefiere el servidor por LAN (`VITE_SERVER_LAN_URL`, sondeo `/health`) y cae al túnel. Regla `ufw` 3939 solo desde 192.168.68.0/24. Instalación por ADB (no caduca).
- **Consecuencias**: primer byte ~10 ms por LAN (vs ~600 ms por túnel). La PWA no cambia (variable no definida). Pendiente: reproductor nativo en segundo plano, UI para mando, registro de distribución limitada antes de 2027. Ver [[Google-TV]].

## ADR-041 — Modo ligero ("Reducir efectos") para aparatos modestos

- **Contexto**: en el onn. Google TV (4× Cortex-A35, 1,4 GB, 72 MB libres) la app quedaba en ~190 % de CPU con la pantalla quieta, 12 fps con ventanas abiertas y se sentía congelada. Causas medidas: 87 animaciones CSS infinitas, 12 desenfoques, sombras/filtros, GSAP y efectos por fotograma, y el espejo IndexedDB reescribiendo toda la biblioteca en cada arranque (~1,5 s).
- **Decisión**: `lib/perf-mode.js` marca `html[data-perf=low]` (forzado en la build de TV con `VITE_PERF_LOW=1`; 'auto' en ≤ 2 GB/≤ 2 núcleos; interruptor en Ajustes → Apariencia). CSS global que lleva animaciones al estado final y quita desenfoques/sombras/filtros; JS sin GSAP, BPM, visualizador, crossfade ni resumen mensual automático; `content-visibility` en filas de Inicio; espejo offline diferencial y en reposo; Android `largeHeap` y sin overscroll.
- **Consecuencias**: CPU en reposo 0–6 %, fotogramas 18 ms de mediana, sin congelamientos. Aspecto igual pero sin animaciones. Pendiente: interfaz de TV (foco con mando), y si hace falta, renderizar a 720p. Ver [[perf-mode]], [[Google-TV]].

## ADR-042 — Mando de TV: navegación espacial propia y 1280×720

- **Contexto**: en el onn. las flechas cambiaban volumen/canción (atajos de escritorio que cancelaban la tecla) y no había forma de navegar; Atrás cerraba la app; la UI se maquetaba a 960×540 (densidad 2×) y se veía enorme. El mando no tiene botones de música.
- **Decisión**: `lib/tv-nav.js` (navegación espacial geométrica sobre la UI existente, sin reescribir componentes ni añadir librerías), atajos de flechas desactivados en TV, Atrás jerárquico y Canal ^/v = siguiente/anterior resueltos en `MainActivity` y delegados a JS, viewport 1280×720, estilos `html[data-tv]` (foco visible, menú y portadas compactas).
- **Consecuencias**: la app se maneja entera con el mando; ~78 % más contenido en pantalla. Pendiente: interfaz específica de TV e inicio de sesión con código desde el teléfono. Ver [[tv-nav]], [[Google-TV]].

## ADR-043 — La TV como altavoz controlable (QR/código)

- **Contexto**: el usuario quiere que la TV sea un altavoz al que cualquiera conecta su teléfono o PC (estilo Jam de Spotify), sin aprobar canciones, y manejar el ecualizador con el mando.
- **Decisión**: reutilizar la jam de tipo `speaker` (ADR-028). La TV crea/retoma sola una sesión como host ([[tv-speaker]]) y muestra QR + código en la barra inferior (el QR abre `ritmiq.app/jam/<CODE>`; en PC se escribe el código). **El host es el aparato** que creó la sesión (`localStorage ritmiq:jam:hostedSessionId`), no la cuenta: con la misma cuenta en el móvil, el móvil entra como mando. En el mando, el reproductor normal muestra el estado de la TV y sus botones envían `requestControl`; tocar una canción = `play-now` (se inserta sin borrar la cola de la TV) y "Añadir a la cola" = sugerencia que suena en orden sin aprobación; la TV pide al servidor descargar las 5 próximas. Volumen remoto (con límite de 150 ms). Expulsar = borrar participante + `jam_bans`; cambiar código limpia vetos.
- **Consecuencias**: verificado de punta a punta (otro dispositivo: reproducir, pausar, volumen, añadir a la cola; la TV retoma el mismo código al reiniciar). Migración `jam_kick` aplicada y verificada (expulsar, veto, cambio de código). Ver [[jam_bans]], [[jam]], [[Google-TV]].
- **Adenda — sin QR**: en iPhone los enlaces siempre abren Safari, nunca la app de la pantalla de inicio (sin solución en iOS), y Safari no comparte la sesión. Se quita el QR; la TV muestra solo el código, y la app ofrece **«Conectar a mi TV»** en Jam cuando la cuenta tiene un altavoz con latido en los últimos 3 min en otro aparato (`findMySpeakers`). Los demás escriben el código. Tampoco se muestra el aviso «Sonando en el altavoz» (la barra ya lo indica).

## ADR-044 — Portadas oficiales identificadas por el servidor

- **Contexto**: las portadas eran miniaturas de YouTube (fotogramas, "vídeo no disponible") y los títulos venían sucios. El usuario quiere la portada adecuada de cada canción y que se guarde en el servidor para que cargue rápido.
- **Decisión**: `server-core/art-resolver.js` limpia el título, busca en iTunes y Deezer (sin claves), puntúa por título/artista/duración/variantes y acepta ≥ 0,62; guarda imágenes en disco + SQLite y publica en Supabase `track_art` (escritura solo cuentas de servidor). Cola: apps primero (1,5 s), pasada automática de bibliotecas (3,5 s). Clientes con `useTrackCover`/`TrackImg`; las portadas manuales (`tracks.cover_url` no-YouTube) ganan siempre; "Buscar portada" para corregir. TV: foto del artista de fondo.
- **Consecuencias**: ≈ 93 % de la biblioteca identificada (631/675 en la primera pasada); LAN 14–88 ms por imagen; búsquedas ya resueltas aparecen al instante. Ver [[Portadas]], [[track_art]], [[track-art]].

## ADR-045 — TV: navegación por zonas con capa de selección

- **Contexto**: con el mando había que recorrer muchas opciones para ir del contenido al menú o al reproductor (p. ej. bajar por toda una playlist hasta la barra inferior).
- **Decisión**: zonas estrictas (menú, contenido, cola, reproductor) en `tv-nav.js`; una capa de zonas que se abre con Atrás en páginas principales (en sub‑páginas Atrás sigue volviendo atrás, como Netflix); memoria del último elemento por zona; arranque en Contenido; menú compacto de iconos que se despliega por encima del contenido. Propuesta del usuario + memoria por zona y arranque directo.
- **Consecuencias**: contenido → reproductor → mismo elemento en 4 pulsaciones (Atrás, ↓, OK… Atrás, ↑, OK) en vez de recorrer la página; 128 px más de contenido. Verificado en navegador a 1280×720 y en el onn. con el mando (CPU con música 20–35 % de un núcleo). Ver [[tv-nav]].

## ADR-046 — Letras siempre sincronizadas: LRCLIB amplio, subtítulos de YouTube y Whisper en la GPU

- **Contexto**: "Veneno" y otras se veían quietas: LRCLIB `/api/get` devolvía una versión solo texto aunque existía otra sincronizada; y los tiempos de LRCLIB pueden no cuadrar con el vídeo (intros de videoclip).
- **Decisión**: (1) la función `lyrics` busca la mejor versión sincronizada con `/api/search`; (2) letra por vídeo en `track_lyrics`, generada por el servidor con subtítulos manuales del propio vídeo (yt-dlp) o con Whisper (whisper.cpp + Vulkan en la RX 570) para calcular el desfase o alinear texto sin tiempos; (3) en la TV, mientras tanto, la letra baja según el avance.
- **Consecuencias**: Veneno/La Terraza/Wasted Years/Nublado recuperadas al instante; "As It Was" con subtítulos del vídeo; "Dinero y Poder" alineada por Whisper en 47 s. Imagen del servidor +1 etapa de build; modelo 540 MB en `/data/models`. Ver [[Letras-Sincronizadas]], [[track_lyrics]], [[lyrics]].

---

## ADR-047 — Lista local y caché de imágenes (2026-12-12)

La lista de amigos se guarda por cuenta y se sincroniza por versiones en Supabase. Realtime entrega actualizaciones de perfil y `friend_changes` corrige avisos perdidos. Las fotos nuevas tienen rutas únicas y dos tamaños. La PWA usa cachés acotadas y caducidad para proveedores externos que no emiten avisos. Ver [[social]] y [[use-social-realtime]].

## ADR-048 — iPhone nativo (2026-12-22)

[[iPhone-nativo]] comparte los contratos de Supabase y del servidor con la PWA. SwiftUI presenta la biblioteca; Swift controla AVPlayer y el ciclo de vida de iOS. Rust calcula las transiciones de la cola. El puente C pasa valores de tamaño fijo sin compartir memoria ni requerir un generador de enlaces.

## ADR-049 — Acceso sin conexión en iPhone (2026-12-22)

[[iPhone-nativo]] conserva el catálogo en Application Support por cuenta y prefiere las descargas verificadas a la reproducción remota. Las transferencias usan URLSession en segundo plano y el permiso del dispositivo. Guardar canciones o modificar playlists requiere comunicación con Supabase. La cola Rust se mantiene independiente del transporte.

## ADR-050 — Referencia visual de la PWA móvil en SwiftUI (2026-12-23)

[[iPhone-nativo]] toma como referencia los colores de `tokens.css`, las cinco pestañas de `BottomNav` y la composición del reproductor móvil. SwiftUI dibuja la barra, los filtros y los controles, con recursos Lucide del mismo paquete de la PWA. `Design.swift` mantiene los colores de ambos temas y respeta el modo del sistema. La validación combina XCTest y capturas en simulador. Los cambios de estilo de la PWA requieren revisar los equivalentes nativos.

## ADR-051 — Rutas y sonido en iPhone (2026-12-23)

[[iPhone-nativo]] mantiene la resolución de medios en Ritmiq Desktop o el servidor 24/7. El proceso actual depende de `yt-dlp`, un entorno JavaScript y herramientas externas. Un traslado a Swift o Rust implicaría mantener otro extractor y revisar las condiciones de reproducción y distribución. El iPhone consulta el estado de la sesión del servidor y evita importar cookies. Cada destino utiliza su propia autorización. El usuario decide si confía en un ordenador de su red antes de iniciar el pareo.

La cola Rust decide la pista siguiente. AVQueuePlayer prepara las transiciones locales y un segundo reproductor solo interviene durante el fundido. El procesamiento de muestras y el análisis de la carátula comparten un tap, con controles independientes. Los ajustes de sonido son locales; el perfil y la privacidad pertenecen a la cuenta.

## ADR-052 — Acceso doméstico y descargas en iPhone (2026-12-23)

En [[iPhone-nativo]], el servidor 24/7 tiene una ruta privada y una pública. El acceso doméstico no necesita un segundo emparejamiento. La app conserva el token del servidor para el destino HTTPS y limita el uso de la ruta HTTP a los servicios de música compatibles. La selección responde a cambios de red. Para descargar, la app resuelve la ruta antes de crear tareas, usa el índice de caché para ordenar el trabajo y conserva una cola local por cuenta. Esta separación permite cambiar de conexión y retomar el lote sin volver a transferir archivos ya verificados.

## ADR-053 — Correcciones personales y catálogo de música (2026-12-30)

La cuenta controla su copia de [[tracks]]. Una corrección global requiere autorización del administrador o de la primera cuenta con descarga confirmada por Cortex y por el cliente. La identidad de edición permanece privada. Las pistas históricas sin comprobante quedan reservadas para el administrador. Una publicación se aplica a nuevas incorporaciones y se propone en la revisión de las ya guardadas. El usuario decide antes de modificar su biblioteca; las ediciones posteriores conservan el primer original para restaurarlo. Identificadores, archivos de audio, playlists y escuchas se mantienen. Véase [[20261230-music-catalog]].

## ADR-054 — Actualizaciones privadas de Desktop para Linux (2026-12-30)

La PC firma el manifiesto de cada AppImage. Cada equipo consulta Cortex por SSH con verificación de host y valida el manifiesto mediante una clave pública ya instalada. El cambio de versión es atómico y entra en vigor al volver a abrir el reproductor. Este método conserva los datos del usuario y permite distinguir la publicación de Desktop del despliegue web. Véase [[Desktop-Linux]].

## ADR-055 — Referencia visual para Desktop 2.0 (2026-12-30)

El futuro cliente de Linux se desarrollará en paralelo en Rust con GTK4. Electron 1.13.0 sigue en producción. La primera fase fija como referencia el renderer y el preload del AppImage instalado. Un proceso de pruebas aislado ofrece los datos ficticios y conserva las medidas de ambas máquinas, las familias tipográficas que utiliza Chromium y las diferencias entre repeticiones. El perfil y las descargas reales quedan fuera del ensayo.

Cada vista nativa se contrastará con el mismo estado, tamaño, escala y tema. Se revisarán por separado texto, controles, interacción y movimiento. Los problemas de navegación y recorte observados en Electron quedan identificados para evitar reproducirlos en GTK4. El consumo se medirá en una fase posterior con las dos aplicaciones completas. Véase [[Desktop-Referencia-Visual]].

## ADR-056 — Sistema de diseño nativo en Linux (2026-12-30)

Ritmiq Native mantiene su propio proyecto Cargo y un ejecutable de demostración en `apps/desktop-native/`. Se fija GTK ≥4.22 por GtkSvg, los colores simbólicos y la preferencia de movimiento reducido. Pango ≥1.56 permite registrar Inter y JetBrains Mono en el proceso. Se fija el eje óptico de Inter para evitar cambios de ancho entre las distribuciones. El binario integra las fuentes, las licencias y el arte de la marca. Las variables de estilo se obtienen durante la compilación a partir del CSS de referencia, sin un entorno web en ejecución.

El catálogo aislado permite comprobar tema, foco, movimiento y geometría antes de integrar la ventana principal. La fase 3 reutilizará los controles con el catálogo como banco de pruebas. Véanse [[Desktop-Native-Diseno]] y [[Desktop-Referencia-Visual]].

## ADR-057 — Ventana y paneles adaptables en GTK4 (2026-12-30)

El ejecutable nativo abre la ventana principal de prueba. El controlador de la ventana conserva la navegación y la cola al cambiar de vista. Reutiliza `ritmiq-playback` para avanzar, retroceder y repetir. El tiempo de reproducción procede de un reloj monotónico simulado en memoria, separado del futuro motor de audio.

Con ambos paneles solicitados la disposición de Electron deja solo 106 px de centro a 934×1000. En GTK4 el ancho mínimo reservado al centro es 440 px. Desde 1440 px caben juntos el lateral de 240 px, la cola de 340 px y el artista o la letra de 380 px. Por debajo de ese umbral se prioriza el último panel solicitado y se recupera el otro al cerrar o ampliar. Si hace falta, la navegación pasa a 64 px de iconos. Véanse [[Desktop-Native-Ventana]] y [[Desktop-Referencia-Visual]].

## ADR-058 — Catálogo y biblioteca de prueba en GTK4 (2026-12-30)

El catálogo de pistas de la fase 4 permanece inmutable; la pertenencia a la biblioteca, las playlists y las marcas de descarga cambian por separado en memoria. Cada lista tiene un identificador estable y un orden independiente de su nombre. Favoritas conserva la primera posición. Un cambio en una lista no invalida la cola en curso. La selección por lotes se aplica en el orden de los resultados visibles y descarta las pistas ocultas por un filtro.

La navegación musical agrupa los álbumes por artista y título porque las respuestas simuladas de Electron mezclan artistas en una misma ficha. La asociación con una playlist guardada utiliza esa clave incluso después de renombrarla. Para integrar datos sincronizados habrá que sustituir las claves de prueba por los identificadores del catálogo real. Véase [[Desktop-Native-Biblioteca]].

## ADR-059 — Audio local nativo con GStreamer y PipeWire (2026-12-31)

El modo predeterminado del cliente de prueba abre archivos locales elegidos por el usuario. El modo `--demo` conserva el catálogo ficticio y el reloj de las comparaciones. Se usa una instancia de playbin3 por pista, con salida pipewiresink, control de volumen por software y equalizer-nbands cuando está disponible. La transición de cola depende del mensaje EOS del motor. Cada carga invalida las notificaciones de la anterior para impedir saltos tardíos. El fundido de entrada sigue la semántica de [[use-crossfade]] y funciona sin depender del refresco de ventana.

La lectura de etiquetas se realiza fuera de GTK. La biblioteca y las rutas son temporales. Las preferencias de audio se guardan en la configuración propia de Ritmiq Native. MPRIS permite controlar la cola desde el bus de sesión sin exponer rutas ni aceptar URL. Se valida en una instancia privada de PipeWire con salida nula. Véase [[Desktop-Native-Audio]].

## ADR-060 — Perfiles, descargas y sincronización en Ritmiq Native (2026-12-31)

El cliente GTK4 usa una base SQLite propia, con una revisión por perfil y un catálogo local separado. El inicio de sesión en Supabase es independiente. Recordarme delega el token de renovación a Secret Service. El acceso a Electron se limita a consultar en modo de solo lectura las descargas del mismo UUID. Se mantienen los archivos en su ubicación original.

La lectura al iniciar sesión y la actualización manual combinan las playlists con la última versión conocida. La publicación exige confirmación y comprueba el estado antes y después de escribir. Las peticiones remotas no son atómicas entre sí. El cliente distingue la copia temporal de reproducción de una descarga explícita: solo esta última solicita comprobante de entrega y registra el reintento en SQLite. Detalles y límites en [[Desktop-Native-Sincronizacion]].

## ADR-061 — Amigos, Jam y control de TV en GTK4 (2026-12-31)

El cliente nativo reutiliza la sesión de Supabase para el perfil, las amistades y los envíos. Abre canales de Realtime solo mientras se consulta Amigos o se participa en una Jam. El protocolo Phoenix v1 comparte los mensajes de preparación, arranque y control con los demás clientes. La reproducción sincronizada se limita a las pistas disponibles en la biblioteca de cada participante. El mando de TV preserva la fila del anfitrión si ambos usan la misma cuenta.

La actividad remota se consulta en la zona horaria del perfil. Las preferencias de apariencia y volumen pertenecen al equipo. Detalles de implementación y límites en [[Desktop-Native-Social]].

## ADR-062 — Coste del reproductor y listas grandes en GTK4 (2026-12-31)

Se separan dos pruebas: arranque de los ejecutables completos con perfiles vacíos y reproducción con una playlist sintética de 48 canciones. Esta última usa el renderer de Electron con su preload original en un proceso principal de prueba y la ventana GTK con el motor GStreamer. El PSS y el tiempo de CPU abarcan los descendientes de cada cliente. No se extrapolan las mediciones de Cairo y Pixman a la GPU.

La ventana de acceso puede abrirse sin inicializar GStreamer. El escaneo se comparte por proceso y se adelanta en segundo plano al abrir una biblioteca o una cuenta. Las listas de más de 80 entradas en la cola, Artistas y Añadir canciones usan GtkListView con creación de filas bajo demanda. En Cairo se actualizan el progreso pasivo y el giro de la portada con el reloj de reproducción. El renderizado acelerado conserva la animación CSS. Detalles, límites y resultados en [[Desktop-Native-Rendimiento]].

## ADR-063 — Interfaz de cuenta y movimiento en GTK4 (2026-12-31)

El cliente nativo comparte la composición de Inicio entre los datos de muestra y la biblioteca de la cuenta. Las imágenes se decodifican con límites de tamaño y se restringen a Cortex y al almacenamiento público del proyecto. El acceso ocupa la ventana completa y mantiene el perfil local y el llavero opcional. Jam, Compartir y Atajos usan una capa modal en la ventana.

La onda del acceso usa un reloj de fotogramas y una textura de fondo precalculada. Los brillos de actividad permanecen visibles y los pulsos se limitan en el tiempo para evitar un redibujado continuo en monitores de alta frecuencia. Correspondencias y límites en [[Desktop-Native-Interfaz]].

## ADR-064 — Actividad y análisis de audio en la interfaz nativa (2026-12-31)

El cliente consulta los hitos ya reconocidos por Supabase. Los avisos vistos se registran en las preferencias locales del perfil. La recuperación de racha requiere confirmación y una oferta vigente. La guía y la preferencia del visualizador se guardan por instalación.

El visualizador analiza el PCM del sink de GStreamer mientras se reproduce y el panel está visible. La FFT se procesa fuera del hilo de sonido. Las letras se leen desde un documento LRC local o la tabla autenticada del catálogo. Véase [[Desktop-Native-Experiencia]].

## ADR-065 — Estilos e imágenes de Ritmiq Native en Linux (2026-12-31)

El CSS de usuario de GTK4 puede cambiar colores, márgenes y tamaños incluso con el tema propio de la aplicación. En alpha.11 el proveedor de los controles de Ritmiq usa prioridad USER + 1 y selectores del cliente. El tema claro, el oscuro y la reducción de movimiento siguen las preferencias de la aplicación y del sistema. El recorrido aislado admite los estilos de cada equipo.

Las imágenes de pistas se resuelven al mostrarlas, con consultas agrupadas a track_art y una comprobación temporal de Cortex local. Solo la consulta del índice usa la sesión de Supabase. Se acotan dominios, tipos de imagen y bytes descargados. Las correcciones de metadatos excluyen portadas incompatibles. Véase [[Desktop-Native-Interfaz]].

## ADR-066 — Opacidad por ventana y transiciones del cliente GTK4 (2026-12-31)

La opacidad global de Hyprland se multiplica por la de la superficie GTK. En escritorios con Hyprland Lua, Ritmiq Native solicita opacidad 1 con anulación del multiplicador para los estados activo, inactivo y pantalla completa. El cliente ejecuta hyprctl en segundo plano, con el PID propio y nombres de propiedades fijos. No escribe archivos de configuración. Fuera de Hyprland se conserva el comportamiento del compositor.

Para mantener la respuesta a clics y teclado, la navegación instala el destino inmediatamente. GTK conserva solo la imagen del área central anterior y la desvanece durante 160 ms. El efecto se interrumpe al activar movimiento reducido, reorganizar los paneles o abrir otra vista. Véanse [[Desktop-Native-Ventana]] y [[Desktop-Native-Interfaz]].

## ADR-067 — Registro de escuchas en GTK (2026-12-31)

El cliente solo publica eventos de pistas vinculadas a la cuenta. Usa el avance real del motor, excluye saltos y esperas y deduplica por vídeo durante un minuto. La cola SQLite conserva UUID, momento y duración por propietario. Supabase recibe el mismo UUID al reintentar o ampliar la duración y calcula la racha. La presencia requiere show_activity, vence en dos minutos y se elimina por usuario y marca de inicio para respetar otros dispositivos.

## ADR-068 — Flujo de catálogo y reproducción progresiva en GTK (2026-12-31)

Las consultas externas son explícitas, los resultados nuevos requieren confirmación para añadir referencias y la reproducción utiliza la biblioteca de la cuenta. El motor intenta el flujo de Cortex antes de la copia temporal. Las referencias a imágenes y las correcciones se actualizan con los permisos de Supabase. Se habilita la lectura periódica del catálogo sin publicar playlists automáticamente. Véase [[Desktop-Native-Catalogo]].

## ADR-069 — Sesiones, conectividad y canal beta de GTK (2026-12-31)

Jam revalida el rol y la pertenencia al reconectar. Las operaciones de dispositivos usan la cuenta por HTTPS. Las rutas locales se comprueban sin token y se conserva la alternativa HTTPS. Los túneles requieren configuración previa y confirmación.

El canal nativo utiliza manifiestos firmados con destino propio, directorios de versión e instalación independiente de Electron. La actualización conserva una copia SQLite y un enlace de reversión. Véanse [[Desktop-Native-Social]], [[Desktop-Native-Catalogo]] y [[Desktop-Native-Distribucion]].

## ADR-070 — Identificación de versiones musicales en Desktop (2026-12-31)

El cliente GTK usa FTS5 por perfil, distingue sugerencias de consultas completas y clasifica en Rust las señales de versión antes de agrupar grabaciones. El servicio de búsqueda añade metadatos opcionales con music=quick o music=1. La duración de una publicación y la referencia de la grabación se conservan por separado. Los reportes requieren aprobación para modificar el orden compartido. El análisis se limita a archivos locales elegidos y no publica muestras. Véanse [[Desktop-Native-Busqueda]], [[audio_versions]] y [[search-youtube]].

## ADR-071 — Catálogo de canciones y caché de imágenes en GTK (2026-12-31)

Desktop consulta metadatos de YouTube Music directamente, sin credenciales de Ritmiq. Conserva los resultados de la biblioteca y utiliza el servicio compartido para otros tipos, referencias y respaldo. La separación de sesiones y recopilaciones se aplica después de clasificar y también en la paginación. Los álbumes se abren por su identificador de catálogo. Véase [[Desktop-Native-Busqueda]].

El cliente consulta primero las texturas en memoria y después una base SQLite de imágenes por perfil. La identidad de la canción y el contenido de la imagen se almacenan por separado. Se deduplican portadas, se protegen las descargas durante la optimización y la limpieza explícita solo afecta a la caché. Véase [[Desktop-Native-Interfaz]].

## ADR-072 — Catálogo y escucha bajo control de Cortex (2026-12-31)

Se introduce [[Cortex-v2]] con permisos breves de reproducción y metadatos públicos reutilizables. La sesión de YouTube es opcional, por cuenta y solo para consultar metadatos de enlaces. La sincronización de biblioteca conserva autorización de Supabase y usa [[20261231-library-delta]]. El historial propio se activa por separado tras reconciliar las escuchas y verificar los clientes. La publicación del servidor queda condicionada al pareo porque se retira el acceso sin firma.

## ADR-073 — Compatibilidad del historial durante la migración (2026-12-31)

El historial de cuentas aprobadas se copia a [[Cortex-v2]] por UUID, preservando la mayor duración registrada. Se conserva [[play_history]] para que los clientes antiguos y los disparadores de [[Racha]] y trofeos sigan recibiendo los eventos. Las compilaciones de PWA y Electron usan el modo mirror, con reintentos independientes por destino. Native conserva el modo de compatibilidad. Verificar la conciliación y la cobertura de dispositivos antes de activar la lectura exclusiva desde Cortex.

## ADR-074 — Búsquedas concurrentes y protección de la reproducción (2026-12-31)

Cortex separa las solicitudes de metadatos de la cola de audio. Los aciertos y duplicados comparten resultados; cada cuenta puede utilizar capacidad temporal cuando se satura la búsqueda interactiva. Las descargas por túnel comparten un límite mientras se reproduce. Los clientes preparan permisos en lote y solo guardan copias de reproducción completas. Supabase mantiene la sincronización de cambios y las funciones sociales. Cada publicación del servidor se compara con una medición anterior. Ver [[Cortex-Rendimiento-Beta36]] y [[20261231-library-delta-web]].

## ADR-075 — Recuperación por pista y selección de ruta en descargas (2026-12-31)

Una pista no disponible deja un aviso en SQLite y el resto de la selección continúa. El reintento comprueba cuenta, identificador y vídeo, sin tocar las copias disponibles. La sustitución musical se ofrece como un alta explícita independiente. Los permisos se piden por HTTPS, mientras que los bytes de audio usan preferentemente la red local. Ante un fallo de transporte se reevalúa la red entre pistas y se muestra la ruta utilizada. Véase [[Desktop-Native-Sincronizacion]].

## ADR-076 — Salida de audio exclusiva en la TV (2026-12-31)

En salas de altavoz, Native mantiene la cola personal en pausa y dirige la selección y los controles al anfitrión mediante el canal de Jam. Solo la TV reproduce y registra su escucha. La transferencia automática de la pista actual exige que la TV sea de la misma cuenta y figure en reposo. Desconectar o perder el canal nunca reanuda el audio local. Las salas sincronizadas conservan la reproducción por participante. Véase [[Desktop-Native-Social]].

## ADR-077 — Descargas de varias pistas en Cortex, Native e iOS (2027-01-01)

Los clientes consultan el índice de archivos por HTTPS y descargan por la ruta seleccionada. LAN usa permisos temporales por pista. Cortex comparte cada preparación por vídeo y limita los trabajos de descarga a cuatro globales y tres por cuenta. Hasta 24 esperan, con un máximo de ocho por cuenta y 22 segundos por trabajo. Al agotarse el margen se devuelve 503 con Retry-After. La reproducción tiene un cupo independiente para preparar audio y la búsqueda conserva sus propios límites. Las mediciones de ruta son agregadas. Véase [[Cortex-v2]] y [[Desktop-Native-Sincronizacion]].

> Agregá nuevos ADRs aquí cuando tomes decisiones que afecten la arquitectura.
