# Ritmiq Native · Fase 7

Cliente para Linux en Rust y GTK4, en paralelo a Electron 1.13.0. Reproduce archivos locales y canciones de tu biblioteca con GStreamer y PipeWire. La sesión de Supabase y la base SQLite nativa son independientes de Electron.

[Acceso](samples/login.png) · [Tema claro](samples/login-light.png) · [Amigos](samples/friends.png) · [Perfil](samples/profile.png) · [Jam](samples/jam.png)

[Abrir audio](samples/audio-local.png) · [Archivos locales](samples/audio-files.png) · [Ecualizador](samples/audio-eq.png)

Las siguientes capturas pertenecen al modo de muestra `--demo`:

[Inicio](samples/home.png) · [Cola y artista](samples/panels.png) · [Ventana estrecha](samples/narrow.png) · [Letras de prueba](samples/lyrics.png)

[Biblioteca](samples/library.png) · [Playlist](samples/playlist.png) · [Selección](samples/selection.png) · [Selección con panel](samples/selection-narrow.png) · [Artista](samples/artist.png) · [Álbum](samples/album.png)

## Ejecutar

Desde `apps/desktop-native/`, dentro del monorepo, con Rust ≥1.92, `pkg-config`, GTK ≥4.22, Pango ≥1.56 y GStreamer ≥1.24, incluidas las bibliotecas de desarrollo:

```sh
cargo run --release --locked
# O pasa varias rutas para reproducirlas en orden:
target/release/ritmiq-native "/ruta/una pista.flac" "/ruta/otra pista.m4a"
```

El ejecutable `target/release/ritmiq-native` incorpora fuentes, iconos, marcas y CSS. Necesita las bibliotecas nativas de la distribución. El CSS de origen y los PNG de `packages/ui/src` solo se leen al compilar. `crates/ritmiq-playback` aporta las transiciones de cola compartidas con iOS.

### Cuenta y sincronización

Para compilar con acceso a la nube, define `VITE_SUPABASE_URL` y `VITE_SUPABASE_ANON_KEY` (clave publicable `sb_publishable_…`) o genera el archivo público con `(cd ../desktop && node scripts/public-env.js)` antes de compilar. El script de Cargo solo incorpora esos dos valores de `apps/desktop/build/desktop-public.env`. Sin configuración se pueden usar archivos locales.

- En el primer inicio, **Iniciar sesión** usa correo y contraseña. **Usar archivos locales** abre el perfil independiente del equipo. El botón de usuario y **Ajustes → Cuenta y sincronización** permiten volver a la cuenta.
- **Recordarme** usa `secret-tool` y Secret Service de Linux para el token de renovación. Si el llavero no está disponible, la sesión termina al cerrar. El cliente no copia contraseñas ni tokens del navegador o Electron.
- El catálogo se conserva en `$XDG_DATA_HOME/ritmiq-native/library.sqlite3` (por defecto `~/.local/share/ritmiq-native/`). Cada cuenta y el perfil local tienen su propio estado. El directorio debe permanecer privado. Los metadatos y rutas en SQLite no están cifrados.
- Al entrar se recuperan las canciones y playlists de Supabase. Se vinculan por identidad las descargas del mismo usuario presentes en `~/.config/@ritmiq/desktop/audio/`. La base de Electron se abre en modo de solo lectura y los archivos se reproducen en su ubicación original. No se modifica la caché compartida ni se importan sesiones ajenas.
- **Actualizar desde la nube** combina el estado remoto y las ediciones pendientes. **Publicar cambios** exige confirmación y comprueba la última versión de las playlists antes de enviar nombres, orden, miembros y eliminaciones. Solo se publican referencias a pistas de la cuenta. Las pistas locales, las portadas de muestra y los archivos no se suben. Los cambios se envían en varias peticiones, sin transacción global: si se interrumpe una publicación, actualiza y revisa los conflictos. **Recuperar playlists de la nube** descarta los cambios locales de listas vinculadas previa confirmación.
- En la biblioteca se muestran hasta 80 canciones por página. Reproducción y selección se aplican al conjunto filtrado. El menú **… → Descargar**, la acción por lotes y el botón de playlist guardan archivos en `audio/<cuenta>/` dentro del directorio nativo. Puedes cancelar desde el indicador de progreso. Solo se permite quitar los archivos descargados por el cliente nativo.
- Si una canción no está en disco, se prepara una copia temporal completa desde Cortex. El arranque depende del tiempo de transferencia. La vista previa nunca solicita derechos de edición. La descarga explícita valida el M4A, lo guarda y registra el comprobante en SQLite antes de confirmar la entrega en Supabase. Se intenta el servidor doméstico sin enviar credenciales por HTTP y luego HTTPS con una URL temporal de `sign-stream`.
- **Cerrar sesión** vuelve al perfil local y conserva la caché de la cuenta para el próximo inicio. La biblioteca se sincroniza al iniciar sesión y a petición del usuario.

### Amigos, Jam y TV

- **Amigos** muestra la actividad que tus contactos comparten. Puedes buscar por usuario o correo, enviar y responder solicitudes, cancelar las pendientes y eliminar una amistad. La vista escucha cambios de Supabase Realtime mientras está abierta. Usa **Actualizar** si se interrumpe la conexión.
- **Compartir** en el menú de una canción o playlist permite elegir destinatario y escribir un mensaje. Se excluyen los archivos locales. **Bandeja** permite marcar envíos como leídos y reproducir las pistas disponibles en tu biblioteca. Al confirmar **Guardar**, las referencias que faltan se añaden a tu cuenta. La playlist recibida se crea en el equipo, pendiente de publicación.
- Desde **Amigos → Jam** puedes crear una sala, copiar su enlace, invitar a amigos o entrar con un código de seis caracteres. El anfitrión controla la escucha sincronizada. Cada cliente prepara el audio desde su biblioteca y avisa cuando está listo. Si falta una canción, el invitado recibe un aviso. El menú **Proponer en la Jam** añade sugerencias. El anfitrión puede iniciar sin esperar, reproducir propuestas disponibles o quitarlas.
- **Ajustes → Jam y TV → Buscar mis televisores** muestra las salas de altavoz de la cuenta activas en los últimos tres minutos. También puedes usar el código de la TV. El mando permite pausar, reanudar, cambiar de pista y enviar la canción actual. Para salir usa **Salir** o, si eres anfitrión, **Finalizar**. Tras una desconexión hay que volver a entrar.
- **Mi perfil y privacidad** permite actualizar nombre, usuario, biografía y visibilidad de la actividad. El tema, el movimiento reducido y el volumen se conservan en SQLite en el equipo. La sección de almacenamiento muestra el tamaño de las descargas disponibles.
- **Inicio → Tu actividad** consulta el historial y la racha de Supabase con la zona horaria del perfil. Permite consultar el mes actual y los últimos 7, 30, 90 o 365 días. Esta versión lee la actividad de la cuenta; todavía no publica las escuchas ni la presencia propias del cliente nativo. Tampoco incluye cambio de avatar, moderación avanzada o traspaso de anfitrión.

### Audio local

- Usa **Ctrl+O**, el botón de carpeta o arrastra archivos a la ventana. Una nueva selección sustituye la cola y añade las pistas a la biblioteca del perfil. Desde **Biblioteca → Canciones** puedes crear playlists, buscar, encolar, seleccionar varias canciones y marcar favoritas. Al quitar canciones se conserva el archivo original.
- Se leen título, artista, álbum y duración en segundo plano. Si faltan etiquetas se muestra el nombre de archivo. La duración del motor prevalece una vez iniciada la reproducción. Las portadas incrustadas y las letras locales no se importan en esta versión.
- En **Ajustes → Reproducción** puedes activar el ecualizador de seis bandas (60, 170, 400, 1000, 3500 y 10000 Hz), usar siete perfiles o ajustar ganancias de −12 a +12 dB. La entrada gradual de 0 a 8 segundos aumenta el volumen al comenzar una pista. El cambio automático al finalizar abre una nueva pista; puede haber una pausa corta entre archivos. No se mezclan dos pistas.
- El ecualizador y la entrada gradual se guardan al cerrar normalmente, en `$XDG_CONFIG_HOME/ritmiq-native/audio.ini` (por defecto `~/.config/ritmiq-native/audio.ini`). Los archivos se referencian por ruta; si los mueves, tendrás que volver a abrirlos.
- En el bus D-Bus de la sesión se anuncia `org.mpris.MediaPlayer2.ritmiq_native`. Prueba `playerctl -p ritmiq_native play-pause`, `next`, `previous`, `position 30`, `volume 0.6`, `shuffle On`, `loop Playlist` o `stop`. Se publican etiquetas, posición y duración. La interfaz no admite abrir archivos ni URL por D-Bus.

Requiere `playbin3`, `pipewiresink`, el decodificador adecuado y, para ecualizar, `equalizer-nbands`. Arch: `gstreamer`, `gst-plugins-base`, `gst-plugins-good`, `gst-plugin-pipewire`, `gst-libav`. Fedora: `gstreamer1-devel` al compilar, `gstreamer1-plugins-base`, `gstreamer1-plugins-good`, `pipewire-gstreamer` y los decodificadores disponibles según la distribución. El soporte AAC requiere un decodificador como `avdec_aac`. Comprueba los elementos con `gst-inspect-1.0`.

Si hay complementos privados de la distribución en `$XDG_DATA_HOME/ritmiq-native/gstreamer-1.0/<versión exacta>/`, el modo local también los registra. `XDG_DATA_HOME` usa `~/.local/share` por defecto. Hay que renovar ese directorio al actualizar GStreamer si se depende de él. No se descargan códecs desde la aplicación.

### Modo de muestra

`cargo run --release --locked -- --demo` conserva el perfil ficticio de la auditoría: Alex Ríos, 48 canciones y nueve playlists. Este modo mantiene el reloj simulado, sin salida de audio ni publicación MPRIS.

### Biblioteca, playlists y descubrimiento en la muestra

- En **Biblioteca**, elige **Playlists**, **Artistas**, **Descargados** o **Canciones**. La lupa filtra la sección actual. El selector de orden ofrece recientes, A–Z y más reproducidos. Los recuentos proceden de los 96 eventos del perfil ficticio.
- El botón de carpeta crea una playlist. Puedes elegir una de las 32 portadas o dejarla vacía. En una playlist, pulsa la portada o abre **…** para editar el nombre y la imagen. El menú también permite añadir canciones y eliminar la lista con confirmación. **Favoritas** permanece fija y protegida.
- Para reordenar playlists, arrástralas en el lateral o en la vista sin filtro con orden Recientes. En una playlist sin filtro, arrastra canciones o usa **Subir/Bajar una posición** en el menú de cada fila.
- **Seleccionar** habilita acciones por lotes en las pestañas de canciones y descargas, y en playlists. **Ctrl+A** alterna la selección visible, salvo dentro de un campo de texto. **Esc** sale del modo. Filtrar excluye de la selección las pistas ocultas. La reproducción y el envío a la cola conservan el orden de las filas visibles.
- Desde **…** puedes reproducir a continuación, encolar, cambiar favoritas, guardar en playlist, gestionar descargas simuladas y abrir el artista o álbum. Quitar de una playlist conserva la canción en la biblioteca. Eliminar de la biblioteca también la retira de las playlists y descargas de la muestra. La cola actual se conserva.
- En **Artistas**, abre un perfil y su discografía. Los álbumes se agrupan por artista y título con los datos del catálogo local. En esta muestra hay ocho artistas y un álbum por artista. Guardar un álbum repetidamente abre la playlist asociada sin duplicarla.

Todos los cambios se descartan al cerrar. Las descargas solo cambian una marca local de prueba y su estimación de 4 MB por canción. La importación de Spotify, la edición de metadatos globales y la sincronización con cuentas reales quedan fuera de este recorrido.

### Ventana principal

- **Inicio** da acceso a playlists, actividad y filas de canciones. La barra lateral permite cambiar de sección sin interrumpir la simulación. La cuenta de muestra incluye el menú de atajos. **Ajustes** permite probar temas y movimiento reducido.
- **Ctrl+K** o **/** enfoca la búsqueda local por título, artista y álbum. **Alt+←** o el botón lateral de retroceso del ratón vuelve a la vista anterior. **Esc** limpia la búsqueda, retira el foco del campo, cierra un panel o vuelve atrás. **?** muestra los atajos.
- **Espacio** reproduce o pausa. **←** vuelve al inicio después de tres segundos o a la pista anterior; **→** avanza. **↑/↓** cambia el volumen en pasos de 5 y **M** silencia o restaura el valor previo. Los campos editables y deslizadores conservan sus teclas.
- En una fila, usa **Añadir a la cola** o **Guardar en playlist**. En la cola se pueden reproducir, arrastrar, quitar o vaciar las pistas siguientes. La portada inferior abre la ficha de artista. Las líneas de letra de prueba permiten saltar al instante correspondiente.
- Con los dos paneles solicitados y menos de 1440 px, se muestra el último solicitado. Al ensanchar se recuperan ambos. El lateral se reduce a iconos cuando el área central bajaría de 440 px.
- En `--demo` los perfiles y las estadísticas usan datos de muestra. Amigos, Jam y compartir están desconectados. No hay búsqueda en YouTube, descargas reales ni sincronización en este modo.

### Galería de la fase 2

Usa `cargo run --release --locked -- --gallery` para abrirla por separado.

[Oscuro](samples/components-dark.png) · [Claro](samples/components-light.png) · [Iconos](samples/icons.png) · [Tipografía y color](samples/tokens.png) · [Electron y GTK4](samples/activity-comparison.png)

- Cambia entre **Oscuro**, **Claro** y **Sistema**. Si GTK no indica una preferencia, se usa oscuro. El ajuste **Reducir movimiento** detiene las animaciones del catálogo y respeta también la preferencia del escritorio.
- En **Componentes**, pulsa las tarjetas de actividad, alterna reproducción y pausa, mueve el volumen, silencia y restaura, prueba la confirmación y marca favoritas. El botón aleatorio muestra el estado desactivado.
- En **Iconos**, filtra por nombre de Lucide y pulsa un icono para copiar su nombre. **Ctrl+K** enfoca el filtro en las dos primeras pestañas. **Esc** limpia el texto o cierra la confirmación.
- En **Tipografía y color**, verifica el tamaño de Inter, los números en JetBrains Mono y los cambios de paleta. La galería no persiste preferencias entre sesiones.

## Verificar

Las pruebas normales usan SQLite temporal, cuentas ficticias y servidores HTTP y WebSocket locales. La prueba gráfica requiere un perfil vacío:

```sh
cargo test --locked
cargo build --locked --example sync
G_DEBUG=fatal-warnings python3 -B scripts/headless.py target/debug/examples/sync captures/sync
RITMIQ_SOCIAL_CAPTURES=captures/social7 cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py"' isolated_account -- --ignored
```

`cargo test --locked --lib public_realtime -- --ignored` negocia TLS y comprueba la respuesta de Supabase al mensaje de conexión sin entrar en una sala ni iniciar sesión. La prueba de una Jam con dos cuentas y una TV física requiere dispositivos autorizados.

`cargo test --locked --lib public_health -- --ignored` comprueba la salud de Supabase y Cortex sin iniciar sesión. `cargo test --locked --lib audit_electron -- --ignored --nocapture` cuenta archivos accesibles en la base de Electron del equipo, sin imprimir identidades ni títulos. La prueba `isolated_keyring` requiere un llavero temporal vacío y D-Bus privado, y no forma parte del recorrido habitual.

Prueba de audio con un servidor PipeWire privado, una salida nula, WirePlumber en el perfil `policy`, una sesión D-Bus aislada y GTK Broadway. Se necesitan `ffmpeg`, `playerctl`, `pw-dump`, `dbus-run-session`, `pipewire`, `wireplumber` y `gtk4-broadwayd`. El programa genera tonos de calibración temporales. No usa dispositivos físicos ni canciones del usuario.

```sh
cargo build --locked --release
cargo build --locked --example audio
# Solo en equipos que dependen de la carpeta privada, antes de aislar HOME:
export GST_PLUGIN_PATH_1_0="${XDG_DATA_HOME:-$HOME/.local/share}/ritmiq-native/gstreamer-1.0/$(pkg-config --modversion gstreamer-1.0)"
python3 -B scripts/headless.py dbus-run-session -- python3 -B scripts/audio-test.py captures/audio --measure 20
```

La prueba verifica WAV, FLAC, Vorbis, Opus, MP3, AAC en M4A, WebM/Opus y M4A fragmentado, además de recuperación de un archivo inválido. `--measure` añade pruebas MPRIS y tres mediciones del proceso de la compilación optimizada: reposo, reproducción FLAC y FLAC con ecualizador. `resources.json` recoge PSS de `/proc` y CPU como porcentaje de un núcleo. Se excluyen el servidor PipeWire, el compositor y el gestor de sesión. El coste gráfico de Broadway difiere del de una ventana Wayland.

Para repetir las mediciones en Wayland sin ocupar la pantalla del usuario, instala Cage con wlroots y usa el mismo entorno de códecs:

```sh
GDK_DEBUG=no-portals GIO_USE_VFS=local python3 -B scripts/headless.py --wayland \
  dbus-run-session -- python3 -B scripts/audio-test.py captures/wayland --measure 20
```

La prueba usa el backend sin pantalla de wlroots, Pixman y Cairo. Esta configuración permite detectar repintados innecesarios. No representa la aceleración por GPU de la sesión habitual de Hyprland.

Pruebas de catálogo y controles:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path ../../crates/ritmiq-playback/Cargo.toml
cargo build --locked --example catalog
G_DEBUG=fatal-warnings python3 -B scripts/headless.py target/debug/examples/catalog captures/catalog
python3 -B scripts/compare-catalog.py captures/catalog --reference ../desktop/visual/reference-1.13.0/arch
```

El recorrido de fase 4 genera 46 capturas: nueve escenas en cada tamaño y una vista adicional con selección y artista en 934×1000. Comprueba los controles GTK, la ausencia de desplazamiento horizontal de la vista principal y las operaciones de gestión. Para comparar equipos, añade `--other-gtk captures/catalog-fedora`. Sin `--reference` se pueden verificar los PNG sin el archivo de fase 1. Los resultados se guardan en `comparison.json` y `diff/`.

Pruebas de la ventana:

```sh
cargo build --locked --example shell
python3 -B scripts/headless.py target/debug/examples/shell captures/window
python3 -B scripts/compare-shell.py captures/window
```

El recorrido de fase 3 comprueba las cinco resoluciones, la navegación y los controles, y genera 40 imágenes. `--quick` reduce el recorrido a dos ventanas y cuatro escenas. El comparador completo requiere el manifiesto y PNG de [fase 1](../desktop/visual/README.md). Coteja la geometría de cinco zonas y los píxeles de Inicio en claro y oscuro. Para contrastar dos ejecuciones nativas completas, añade `--other-gtk captures/fedora` al comparador. Para usar la referencia de Electron de la laptop, añade `--reference ../desktop/visual/reference-1.13.0/fedora`.

Pruebas de la galería:

```sh
GDK_BACKEND=wayland cargo run --locked --example verify -- --probe
cargo build --locked --example verify
python3 -B scripts/headless.py target/debug/examples/verify captures/local
python3 -B scripts/compare.py captures/local
```

La sonda comprueba la inicialización de GTK, las familias tipográficas y las preferencias del sistema en la sesión gráfica. Para las capturas, `headless.py` necesita `gtk4-broadwayd`, crea una pantalla temporal con sockets Unix y usa el renderizador Cairo. `compare.py` requiere Pillow y NumPy. Sin otras opciones usa el recorte de Inicio a 1680 × 680 guardado en Git.

Para comparar todas las tarjetas, se necesita la [referencia de fase 1](../desktop/visual/README.md). Para comparar equipos, copia la carpeta de capturas nativas del segundo equipo en `captures/fedora`.

```sh
python3 -B scripts/compare.py captures/local \
  --reference ../desktop/visual/reference-1.13.0/arch --other-gtk captures/fedora
python3 -B scripts/compare.py captures/fedora \
  --reference ../desktop/visual/reference-1.13.0/fedora
```

`comparison.json` registra el error absoluto medio de los canales RGB, el porcentaje de píxeles distintos y la proporción con diferencia superior a 8 en algún canal. `diff/` muestra las diferencias amplificadas. La comparación con Electron se limita a las tarjetas de actividad de Inicio, recortadas a partir del manifiesto. El resto de las capturas muestra la galería nativa. Los cambios de fotograma se comprueban con y sin movimiento. La frecuencia de Broadway sin navegador impide medir la fluidez real.

## Recursos y licencias

- Inter variable de la PC y JetBrains Mono Regular y SemiBold de la laptop: [OFL de Inter](assets/fonts/Inter-OFL.txt) y [OFL de JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt). Se cargan con `memfd` en el proceso y Pango mediante `/proc/self/fd`. Se fija el eje óptico de Inter para mantener la misma geometría entre versiones de Pango.
- Los 93 SVG proceden de `lucide-react` 1.14.0, exportados por `apps/desktop/visual/resources.cjs` con su [licencia](assets/icons/LICENSE). `node scripts/export-demo.cjs` regenera el catálogo y las 32 portadas sintéticas de fase 1. La compilación normal solo necesita los recursos ya versionados.
- El ejecutable muestra los avisos completos con `target/release/ritmiq-native --licenses`.
