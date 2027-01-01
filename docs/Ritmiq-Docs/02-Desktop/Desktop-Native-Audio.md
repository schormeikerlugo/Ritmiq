---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/audio.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/src/lib.rs
  - apps/desktop-native/src/main.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/mpris.rs
  - apps/desktop-native/src/shell/mpris.xml
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/catalog.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/style.css
  - apps/desktop-native/examples/audio.rs
  - apps/desktop-native/scripts/audio-test.py
  - apps/desktop-native/scripts/headless.py
tags: [desktop, linux, rust, gtk4, audio, gstreamer, pipewire, mpris]
---
# Ritmiq Native — audio local

Fase 5 de [[Decisiones-Tecnicas-ADR#ADR-059 — Audio local nativo con GStreamer y PipeWire (2026-12-31)|Desktop 2.0]]. Continúa [[Desktop-Native-Ventana]] y [[Desktop-Native-Biblioteca]]. El ejecutable de prueba está en `apps/desktop-native/target/release/ritmiq-native`. La instalación y el perfil de [[Desktop-Linux]] permanecen separados.

## Flujo y controles

1. `main.rs` elige el modo. Sin opciones abre el perfil de [[Desktop-Native-Sincronizacion]]; recibe rutas por argumento, Ctrl+O o arrastre GTK. `--demo` conserva la biblioteca simulada y `--gallery` abre [[Desktop-Native-Diseno]].
2. `shell/local.rs` lee etiquetas fuera del hilo de GTK con `gio::spawn_blocking` y `audio::FileTrack::read`. Valida rutas locales y extensiones, descarta respuestas de solicitudes antiguas y añade canciones al catálogo de la sesión. La última selección sustituye la cola. Las etiquetas pueden faltar; se usa el nombre del archivo. La primera portada incrustada compatible se lee al mostrar la canción en el cliente nativo.
3. `shell/catalog.rs` conserva el índice al reabrir una ruta canónica. El catálogo local parte vacío, con Favoritas. `shell/views.rs`, `library.rs`, `discovery.rs`, `collection.rs` y `panels.rs` usan metadatos de la sesión y ocultan las acciones de descarga de prueba. Quitar de la biblioteca no borra el archivo.
4. `audio::Engine::open` abre playbin3 con audio y volumen por software, filtro equalizer-nbands si existe y pipewiresink. El bus GLib entrega cambios de duración, fin y errores. Cada sustitución invalida los eventos anteriores y libera la canalización en estado NULL. El avance automático se decide por EOS y `ritmiq-playback`; no depende de la duración estimada por etiquetas.
5. `shell/model.rs` y `player.rs` separan los cambios de pista de las ediciones de cola. El progreso local consulta GStreamer cada 250 ms mientras se reproduce. El salto usa milisegundos. La posición, los modos de repetición y el volumen se reflejan en GTK y en MPRIS. El reloj artificial se limita al modo de muestra.
6. `shell/mpris.rs` registra las interfaces de `mpris.xml` en la sesión D-Bus con nombre `org.mpris.MediaPlayer2.ritmiq_native`. Implementa transporte, posición, volumen, aleatorio, repetición y metadatos. Los identificadores de pista son locales a la sesión. No admite abrir URI remotas.

## Sonido

El ecualizador reproduce los siete preajustes de [[settings]] y permite seis ganancias personalizadas entre −12 y +12 dB. Bandas: 60 Hz (estante bajo), 170 Hz, 400 Hz, 1 kHz, 3,5 kHz y 10 kHz (estante alto). La entrada gradual de 0–8 segundos se calcula con la posición real de la pista y un temporizador GLib independiente del compositor. Como en [[use-crossfade]], se trata de una subida de volumen; no hay mezcla simultánea ni garantía de cambio sin pausa.

Se guardan ganancias, activación y duración de la entrada gradual al cerrar normalmente en `$XDG_CONFIG_HOME/ritmiq-native/audio.ini`. Las listas, los archivos abiertos y el volumen son temporales. No se toca la cuenta ni la base de Electron.

## Dependencias y verificación

Se necesita GStreamer ≥1.24 y sus bibliotecas de desarrollo al compilar. El modo local registra también la carpeta opcional `$XDG_DATA_HOME/ritmiq-native/gstreamer-1.0/<versión exacta>`. En Arch se usaron diez complementos de gst-plugins-good y gst-libav 1.28.10-2 verificados mediante el índice y las firmas de Arch. No se incluyen binarios externos en el repositorio. En Fedora se usó gstreamer1-devel 1.28.10-1.fc44 extraído temporalmente para la compilación.

`examples/audio.rs` y `scripts/audio-test.py` reproducen tonos de calibración con una salida nula en PipeWire privado, WirePlumber sin monitores de hardware y un bus D-Bus independiente. Validan WAV, FLAC, Vorbis, Opus, MP3, AAC en M4A, WebM/Opus y M4A fragmentado, pausa, avance, fin de cola, recuperación de errores y ecualizador. La prueba PCM de `audio.rs` mide picos de 0,12207 al 100 %, 0,06104 al 50 %, 0,24359 con +6 dB a 1 kHz y cero al silenciar. Las instrucciones completas están en `apps/desktop-native/README.md`.

## Medición del proceso

Se usa `scripts/headless.py --wayland` con Cage 0.3.1, wlroots 0.20.3, Pixman, GTK/Cairo y PipeWire con salida nula. Cada medición inicia el binario optimizado, deja tres segundos de arranque y muestrea durante 20 segundos. CPU representa un porcentaje de un núcleo y PSS recoge memoria proporcional al final de cada intervalo. Se excluyen el compositor y los procesos de sonido. No se debe extrapolar a GPU, dispositivos físicos o bibliotecas grandes. La prueba por Broadway se reservó para la interfaz, dado que el backend limita la frecuencia y acumuló memoria al animar.

Se detectó un repintado continuo por la rotación del icono de sustitución en archivos sin portada. Ahora solo se anima una carátula disponible. El avance y la actualización de la interfaz permanecen activos al reproducir.

Resultados de 20 segundos por condición, con señal FLAC mono de 48 kHz:

| Sistema | Reposo | FLAC | FLAC con ecualización |
| --- | --- | --- | --- |
| Arch Linux | 64,94 MiB · 0,00 % | 72,59 MiB · 1,75 % | 72,65 MiB · 1,80 % |
| Fedora | 32,88 MiB · 0,00 % | 40,42 MiB · 2,95 % | 40,37 MiB · 3,20 % |

Antes de corregir la animación del icono, la misma prueba FLAC sin EQ dio 17,75 % en Arch y 36,10 % en Fedora. Las cifras originales y finales están en `apps/desktop-native/samples/audio-benchmark.json`. La carga física de auriculares, altavoces, Bluetooth y dispositivos reales sigue pendiente de comprobación.

## Notas / Changelog

- 2026-12-31 — Beta.38. `enter_tv` detiene GStreamer e invalida las cargas pendientes. El mando usa el estado del receptor en los controles multimedia. Al salir, la cola personal queda en pausa y conserva su volumen.

- 2026-12-31 — La reproducción informa a la barra superior si su fuente es un archivo, una copia temporal, el PC local, Cortex LAN o el túnel. Durante una descarga tiene prioridad la ruta del archivo en curso.

- 2026-12-31 — Medición de captura desde un servidor HTTP sintético y resultados de las pruebas por versión: [[Cortex-Rendimiento-Beta36]].

- 2026-12-31 — `Engine::observe_source` permite copiar el flujo firmado en un canal acotado y guardar únicamente un MP4 completo. Un salto o un disco lento descartan el intento.

- 2026-12-31 — `scripts/audio-test.py --measure 20 --settle 15` separa la carga inicial de la medición. El valor predeterminado sigue siendo 3 s. Cada muestra registra el intervalo de estabilización.

- 2026-12-31 — Engine::first_buffer instala una sonda de un solo uso en la salida. Diagnóstico muestra los milisegundos hasta el primer PCM. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. Vista previa de pistas disponibles en el servidor y análisis de silencios por petición.

- 2026-12-31 — Alpha.19 a beta.1: La conexión HTTP puede prepararse en los últimos 15 s resolviendo solo la URL. Ante corte se intenta recuperar la posición desde una copia temporal. ADR-069.

- 2026-12-31 — Alpha.14–18: Engine::stream abre la URL de Cortex. Se ha probado el inicio progresivo con un servidor HTTP local. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.13: poll_audio informa del progreso al registro de escuchas. Pausar o cambiar de pista guarda la duración efectiva y los saltos reinician la referencia temporal. ADR-067.

- 2026-12-31 — Alpha.11: La apertura de archivos con sesión iniciada se mueve al menú de la cuenta. Se conserva Ctrl+O y el acceso directo en el perfil local. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. La sonda de Engine analiza PCM solo mientras está activo el visualizador. El recorrido de calibración incluye una letra LRC y el estado de pausa.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. La curva de seis bandas responde a los deslizadores y a los preajustes; el reproductor indica preparación y carga de portadas.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. `audio::init()` comparte el resultado de la inicialización con OnceLock. `Engine::open` lo comprueba antes de crear la salida. Los perfiles vacíos difieren el escaneo de complementos.

- 2026-12-31 — Fase 7: [[Desktop-Native-Social]]. La Jam coordina la preparación de GStreamer, el arranque y los controles del anfitrión.

- 2026-12-31 — Fase 6: [[Desktop-Native-Sincronizacion]]. `load_audio` prioriza la ruta en disco y prepara una copia temporal de Cortex cuando falta. El cambio de cuenta invalida las solicitudes de audio.

- 2026-12-31 — 2.0.0-alpha.5. Arranque local, transporte GStreamer, ecualización, integración PipeWire/MPRIS y pruebas aisladas.
