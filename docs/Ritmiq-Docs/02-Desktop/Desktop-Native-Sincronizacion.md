---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2027-01-01
archivo: apps/desktop-native/src/shell/account.rs
archivos:
  - apps/desktop-native/build.rs
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/examples/sync.rs
  - apps/desktop-native/src/main.rs
  - apps/desktop-native/src/shell/art.rs
  - apps/desktop-native/src/shell/cortex.rs
  - apps/desktop-native/src/shell/remote.rs
  - apps/desktop-native/src/shell/store.rs
  - apps/desktop-native/src/shell/sync.rs
  - apps/desktop-native/src/shell/transfers.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/catalog.rs
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/style.css
  - apps/desktop-native/README.md
tags: [desktop, rust, gtk4, sqlite, supabase, cortex]
---

# Ritmiq Native — cuentas, biblioteca y descargas

Fase 6 de [[Decisiones-Tecnicas-ADR#ADR-060 — Perfiles, descargas y sincronización en Ritmiq Native (2026-12-31)|Desktop 2.0]]. Continúa [[Desktop-Native-Audio]] y [[Desktop-Native-Biblioteca]]. En producción sigue [[Desktop-Linux]]. La compilación requiere las dependencias de audio y GTK de la fase 5. El modo normal se inicia con `cargo run --release --locked --manifest-path apps/desktop-native/Cargo.toml`.

## Inicio y persistencia

- `Shell::start_profile(paths)` carga el perfil local. Si hay una sesión recordada, busca su UUID en el llavero mediante Secret Service y restaura la caché. Sin sesión ni canciones muestra el acceso. `--demo` y `--gallery` no abren SQLite. El perfil se cierra con `Shell::close_profile()`.
- `build.rs` incorpora VITE_SUPABASE_URL y VITE_SUPABASE_ANON_KEY publicable del entorno o del archivo público de Desktop. `Api::login` inicia sesión por correo y contraseña. La renovación está serializada. Recordarme guarda el UUID, correo y token de renovación mediante la entrada estándar de `secret-tool`. Si el llavero falla, se puede seguir en memoria. Cerrar sesión intenta revocar solo la sesión nativa.
- `Store::open` usa `$XDG_DATA_HOME/ritmiq-native/library.sqlite3`, WAL y las tablas locales profiles, preferences y deliveries. `Store::save` comprueba la revisión y guarda catálogo, última versión remota y comprobante pendiente en una transacción. Los metadatos y rutas quedan en texto claro, separados por UUID o por la clave local. La cola de reproducción y la posición siguen en memoria.
- `electron_files` abre la SQLite de Electron en modo de solo lectura y limita los resultados a archivos descargados del mismo usuario dentro de audio. Se reutilizan las rutas. No se leen credenciales de Chromium. Las descargas de Electron sin equivalente remoto permanecen locales.

## Sincronización

1. `Session::fetch` consulta tracks, playlists y playlist_tracks en páginas de 500 filas. Las asociaciones se piden en lotes de 40 playlists. La red y el llavero se ejecutan fuera del hilo GTK.
2. `Catalog::merge` verifica propietario y referencias. Conserva los índices de reproducción y vincula por UUID o yt_id. Compara los datos recibidos con la última versión remota y la edición local. En caso de conflicto mantiene la edición local. La lista gráfica monta 80 filas por página y conserva el conjunto filtrado para la cola y la selección.
3. **Publicar cambios** exige confirmación. `Session::publish` vuelve a leer las versiones antes de enviar cambios de nombre, orden, miembros y eliminaciones. Solo se envían referencias a pistas remotas. Una playlist nueva requiere al menos una pista remota. `Catalog::acknowledge` verifica la lectura posterior y actualiza la base de comparación sin reemplazar ediciones posteriores al envío.
4. Supabase recibe varias peticiones sin transacción global. Si falla una parte, actualizar y revisar los conflictos. **Recuperar playlists de la nube** requiere confirmación. Sin red, el cliente conserva la última copia y puede reproducir los archivos disponibles. No hay suscripción en tiempo real.

## Cortex y archivos

`Session::transfer` verifica la salud de Cortex LAN y recurre a HTTPS con sign-stream. Valida origen, ruta e identidad del enlace, sin redirecciones ni credenciales de Supabase sobre HTTP. Comprueba estado 200, tipo, longitud (máximo 512 MiB) y cabecera ftyp. La corrección de duración DASH requiere un índice de segmentos coherente. Las portadas JPEG de 300 px se cargan desde Cortex con tres tareas como máximo y caché en memoria.

La reproducción intenta primero el flujo progresivo de Cortex y usa una copia temporal si falla, sin pedir comprobante. Una descarga explícita solicita confirmación, muestra el progreso y permite cancelar. El archivo definitivo se guarda sin sobrescribir en `audio/<UUID>/<yt_id>.m4a` bajo el directorio nativo. Cuando hay comprobante, se registra antes de llamar a music_confirm. Si la confirmación falla, se reintenta en la siguiente sincronización. Quitar una descarga exige confirmación y solo afecta a rutas de descarga nativas.

## Verificación

Arch y Fedora: 25 pruebas normales por equipo. Las pruebas adicionales de salud pública, lectura de Electron y GTK con perfil sintético se ejecutaron por separado. El llavero se comprobó en Arch con D-Bus y Secret Service temporales. El servidor HTTP de prueba cubre inicio de sesión, renovación, paginación de 501 canciones, publicación y confirmación. La prueba gráfica usa 1.065 canciones, 39 playlists y 534 descargas simuladas. El lector reconoció 534 archivos reales en la PC y uno en la laptop sin escribir en Electron. Los seis pares de capturas de acceso coincidieron píxel por píxel. Muestras: `samples/login.png` y `samples/login-light.png`.

La validación de audio en Arch usó ocho formatos sintéticos y salida nula. Queda por verificar el recorrido completo con la cuenta del usuario, una descarga real y la salida física. Comandos en `apps/desktop-native/README.md`.

## Notas / Changelog

- 2027-01-01 — Beta.39: `transfer_batch` prioriza aciertos de caché y ejecuta hasta tres transferencias en paralelo. Se comparten la cancelación y la generación de cuenta. Cada archivo se valida y publica secuencialmente en GTK tras revisar pista y vídeo.

- 2026-12-31 — Beta.38. `cancel_stream` retira la carga de reproducción y la precarga al conectar la TV. Las descargas explícitas siguen con su propio control de cancelación.

- 2026-12-31 — `download_issues(owner,track,video,reason)` conserva un fallo por cuenta y pista. La identidad del vídeo se valida al mostrar y quitar avisos. `transfer_batch(ids,allow_remove)` agrupa permisos de tres en tres y continúa ante errores individuales. No intenta una segunda descarga de una versión declarada no disponible. El transporte LAN puede pasar a HTTPS con el mismo permiso firmado. Tras un fallo de ruta, la decisión se vuelve a evaluar a partir de 8 s. Véase ADR-075.

- 2026-12-31 — En los últimos 15 s se pueden firmar juntas hasta tres pistas de cola, omitiendo copias locales. Las solicitudes públicas de metadatos aceptan gzip con límite de 4 MiB.

- 2026-12-31 — Session::fetch aplica library_delta por sesión y conserva la lectura paginada como respaldo. El alta reutiliza la representación devuelta por PostgREST. Véase [[20261231-library-delta]]. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.12: La caché de imágenes se aísla por cuenta y las carátulas de descargas se protegen al optimizar. Véase [[Desktop-Native-Busqueda]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. SQLite guarda respuestas y consultas recientes por perfil. Los reportes globales necesitan moderación.

- 2026-12-31 — Alpha.19 a beta.1: Session::devices utiliza el endpoint HTTPS de Cortex por propietario. El perfil se conserva en las actualizaciones de [[Desktop-Native-Distribucion]]. ADR-069.

- 2026-12-31 — Alpha.14–18: Lectura de fondo opcional cada cinco minutos y escritura explícita de cambios en listas. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.13: Store::queue_play escribe en pending_plays. Session::send_plays envía hasta 50 escuchas por lote. El acuse comprueba la versión completa del evento para conservar incrementos concurrentes. Se reintenta tras 60 s o al iniciar sesión. ADR-067.

- 2026-12-31 — Alpha.11: Session::fetch incorpora cover_url y metadata_edited a Identity, con valores predeterminados para las bases anteriores. En empates de sort_key se usa created_at ascendente. cortex::available comprueba /health antes de usar la LAN. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. Store::preference y set_preference guardan opciones de la instalación y avisos vistos por perfil. La lectura de datos de actividad no publica escuchas.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. List conserva cover_url y el cliente de Supabase ofrece registro y recuperación bajo solicitud del usuario.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. `open_initial` y `enter` preparan GStreamer fuera del hilo GTK cuando se dispone de una biblioteca o de una cuenta.

- 2026-12-31 — Fase 7: [[Desktop-Native-Social]]. Session añade llamadas sociales autenticadas y conexión WebSocket. Store conserva las preferencias de escritorio.

- 2026-12-31 — 2.0.0-alpha.6: biblioteca persistente, sesiones, sincronización explícita de playlists y descargas de Cortex.
