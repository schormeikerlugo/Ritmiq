---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/shell/social.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/README.md
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/jam.rs
  - apps/desktop-native/src/shell/jam/speaker.rs
  - apps/desktop-native/src/shell/live.rs
  - apps/desktop-native/src/shell/stats.rs
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/mpris.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/remote.rs
  - apps/desktop-native/src/shell/store.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/style.css
tags: [desktop, rust, gtk4, supabase, jam, social]
---

# Ritmiq Native — Amigos, Jam y actividad

Fase 7 de [[Decisiones-Tecnicas-ADR#ADR-061 — Amigos, Jam y control de TV en GTK4 (2026-12-31)|Desktop 2.0]]. Continúa [[Desktop-Native-Sincronizacion]]. La versión de producción sigue en [[Desktop-Linux]]. Los datos sociales se mantienen en la memoria de la ventana y se descartan al cambiar de cuenta.

## Perfil, amistades y envíos

- `Session::community` reúne perfiles de friend_changes, solicitudes, invitaciones, los 50 últimos envíos y presencia vigente de amigos. `Session::find_people` usa search-users y oculta la cuenta propia y bloqueos. `Shell::social_task` ejecuta la llamada fuera de GTK y comprueba la generación de cuenta antes de aplicar el resultado.
- `View::Friends` muestra Amigos, Solicitudes, Buscar y Bandeja. Mientras está visible, `watch_people` agrupa los avisos de Realtime y renueva la presencia. Evita reconstruir la pestaña Buscar durante la escritura. Hay actualización manual tras un corte.
- `View::Profile` permite cambiar nombre, usuario, biografía y show_activity. El cliente consulta la presencia de amigos y publica la suya al reproducir con show_activity habilitado.
- `Catalog::share_body` prepara metadatos de pistas con identificador de vídeo válido. Excluye las rutas y los archivos locales. El envío utiliza send-share. La bandeja reproduce las canciones ya disponibles. Guardar exige confirmación, inserta en tracks las referencias ausentes, actualiza el catálogo y guarda la lista local. La publicación de la playlist sigue el flujo de la fase 6. Estas operaciones usan varias peticiones.

## Jam y TV

En una sala `speaker`, Native actúa como mando aunque el anfitrión tenga el mismo UUID. `enter_tv` detiene el audio local y guarda la selección personal en pausa. Si la TV de la cuenta figura en reposo y había música en el equipo, `tv_connected` envía la canción una sola vez tras entrar al canal. Se solicita recuperar la posición cuando la misma pista empieza a avanzar, durante un máximo de 20 segundos. Reconectar no repite la orden.

`tv_control(Command)` emite `control` con `speaker: true` y la acción play-now, play, pause, next, prev, seek o volume. El receptor controla su cola. `tv_state` aplica los mensajes `speaker-state` a GTK y MPRIS. Si tras play o play-now no llega progreso en 12 segundos, se avisa al usuario. Las salas `sync` mantienen el arranque coordinado.

`Session::join` crea una sala sync o busca un código de seis caracteres. Registra el participante con su rol. Si la TV y el mando usan la misma cuenta, el mando conserva la fila del anfitrión tanto al entrar como al salir. El descubrimiento de televisores filtra por cuenta, kind=speaker y tres minutos de actividad. Véase [[Jam-Mode]].

`live.rs` implementa Phoenix v1 sobre WebSocket TLS con tungstenite. Los mensajes de acceso, los latidos y las renovaciones se gestionan fuera de GTK. Cada conexión tiene canales acotados. La sala escucha los cambios de participantes y sugerencias, y las emisiones del tema realtime:jam:<UUID>. Si se corta el canal se reintenta con esperas de 2 a 30 segundos y se vuelve a comprobar la pertenencia a la sala.

`Shell::jam_track` envía prepare con playId. [[Desktop-Native-Audio]] deja GStreamer en pausa hasta que recibe start. Los clientes envían ready; el anfitrión espera a los participantes o inicia manualmente. El arranque coordinado usa un retardo de 300 ms. La generación de sala y el playId invalidan temporizadores anteriores. El invitado reproduce solo pistas de su biblioteca. El modo de mando procesa speaker-state y emite control para pausa, reanudación, avance, retroceso y reproducción de una pista. El anfitrión puede transferir el control y expulsar invitados con confirmación.

## Actividad y preferencias

`Session::summary` pagina play_history, lee user_streaks y usa la zona horaria del perfil para separar días y meses. Las tarjetas conservan el brillo morado del mes y el naranja de la racha cumplida. La consulta admite el mes calendario y períodos de 7, 30, 90 o 365 días. Las estadísticas se recalculan tras confirmar las escuchas de la cuenta. El contador de apertura de archivos locales permanece en el equipo. La fila desktop de preferences conserva tema, reducción de movimiento, volumen y último volumen audible. Los ajustes de audio de la fase 5 mantienen su archivo propio.

## Pruebas y límites

Arch Linux y Fedora: 33 pruebas ordinarias por equipo. Se probaron por separado la interfaz GTK con un perfil ficticio y el latido público de Supabase Realtime sin autenticar una cuenta. Los servidores locales comprobaron peticiones REST, privacidad de envíos, roles y mensajes WebSocket. Coincidieron los píxeles de los tres pares de capturas de Amigos, perfil y Jam y los seis de acceso. En Arch se comprobó la reproducción de ocho formatos con señales sintéticas y salida nula. Ver comandos en `apps/desktop-native/README.md`.

Quedan por comprobar las operaciones con cuentas reales, la coordinación de audio entre dispositivos y el mando con una TV física. No se modificó el esquema de Supabase.

## Notas / Changelog

- 2026-12-31 — Beta.38. El mando de TV usa `jam/speaker.rs`; la prueba `isolated_tv_remote` cubre el motor GStreamer, los controles de GTK y MPRIS, el cambio de pista y la salida con la cola personal en pausa. Véase ADR-076.

- 2026-12-31 — Guardar y descargar usa `transfer_batch` con eliminación desactivada, también si se selecciona una alternativa que ya se encuentra en disco.

- 2026-12-31 — El registro de canciones nuevas incorpora las filas devueltas por el servidor, sin volver a leer todas las listas después del alta. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.12: Se conserva la referencia al último avatar público de la cuenta para mostrarlo durante el inicio. Véase [[Desktop-Native-Busqueda]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. Guardar, marcar como favorita y descargar conservan la confirmación de importación.

- 2026-12-31 — Alpha.19 a beta.1: Manage_member permite expulsar invitados y transferir el control por jam_transfer_host. La reconexión consulta la sala y la pertenencia sin volver a insertar al usuario. Amigos recupera el canal tras un corte; las listas visibles de cada contacto se obtienen mediante get-profile-playlists. La TV acepta saltos de diez segundos. ADR-069.

- 2026-12-31 — Alpha.14–18: La importación reutiliza la confirmación de los envíos recibidos. El perfil permite cambiar la foto. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.13: La presencia se publica con consentimiento del perfil y se renueva cada 30 s. La pausa, la salida o la revocación del permiso inician una retirada condicionada por started_at. ADR-067.

- 2026-12-31 — Alpha.11: El avatar de la cuenta se prioriza en la cola de imágenes públicas. La prueba de compartición incluye los nuevos campos visuales de Identity. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. Actividad incorpora eventos de playlists y notificaciones leídas por cuenta; los trofeos y el historial proceden del servidor.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. Se agregan avatar, lista de actividad, diálogos de Jam y Compartir, y resumen de estadísticas con mapa por período.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. La verificación del perfil sintético ahora incluye la última pista de una cola grande, el selector de canciones y la lista de artistas.

- 2026-12-31 — 2.0.0-alpha.7. Funciones sociales, Jam, TV, lectura de estadísticas y persistencia de ajustes.
