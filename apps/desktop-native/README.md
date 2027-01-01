# Ritmiq Native · 2.0.0-beta.39

### Descargas de álbumes y playlists · Beta.39

- Al elegir varios temas se consulta la caché de Cortex por HTTPS en grupos
  de hasta 100. Se atienden primero los archivos disponibles, con hasta tres
  descargas simultáneas. Si no se conoce la caché se mantiene el orden original.
- El panel muestra cuántas pistas se han procesado, cuántas siguen activas y
  el porcentaje, la ruta y la velocidad de la pista indicada. La publicación
  del archivo y el registro SQLite se realizan por pista y por cuenta.
- Ante HTTP 429 o 503, Native espera 2, 4, 8 y 16 segundos y respeta plazos
  mayores de `Retry-After` hasta 300 segundos. Si se agotan los intentos,
  la pista queda en **Descargas → Revisar**. Para recuperar un lote anterior,
  vuelve a descargar la playlist incompleta: se omiten los archivos existentes.
- `isolated_transfers` comprueba 96 pistas simuladas, tres conexiones
  simultáneas, un 503 temporal, una pista indisponible y su reintento selectivo.

### Reproducir en la TV · Beta.38

1. Abre Ritmiq en la TV. En Native, entra en Jam y conecta tu TV o introduce
   el código de seis caracteres. La barra inferior pasa a **Mando de TV**.
2. Si estabas escuchando una canción de Ritmiq y tu propia TV figura en reposo,
   Native envía esa pista e intenta recuperar la posición cuando la TV comunica
   que está avanzando. Si la TV ya está reproduciendo o pertenece a otra cuenta,
   elige la canción que quieras enviar. Los archivos exclusivamente locales
   permanecen en el equipo.
3. Usa la biblioteca, la búsqueda, los controles de reproducción o las teclas
   multimedia. Siguiente y anterior actúan sobre la cola del televisor. El
   volumen de la TV se gestiona por separado. Si en 12 segundos no se recibe
   progreso, aparece un aviso para comprobar el receptor.
4. **Jam → Salir** devuelve el control a la cola personal en pausa. Perder la
   conexión con la TV tampoco inicia audio en el equipo.

Prueba aislada del mando con GStreamer, un archivo de silencio y un canal
simulado (requiere GTK Broadway y el complemento `wavparse`):

```sh
G_DEBUG=fatal-warnings cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py --host-theme"' isolated_tv_remote -- --ignored
```

### Descargas y conexión · Beta.37

- Junto al avatar se indica la ruta de la transferencia, la reproducción o, en
  reposo, la ruta prevista. El texto de ayuda distingue esos tres estados. Los
  permisos siempre viajan por HTTPS aunque el archivo se reciba por LAN.
- Si falla el transporte LAN se utiliza la firma de la misma pista por HTTPS.
  Cuando no se encuentra Cortex en la red local, la selección automática vuelve
  a comprobarlo tras 8 s en la siguiente decisión de ruta. Se conserva el modo
  Solo HTTPS. No se interrumpe una transferencia que ya está en marcha.
- Los lotes piden hasta tres permisos juntos. El progreso muestra pista, posición
  en el lote, bytes recibidos y totales, velocidad media del archivo y tiempo
  restante estimado. Los errores individuales se anotan por perfil en SQLite y
  dejan continuar el lote. Cancelar, cerrar sesión o un error de almacenamiento
  detienen la operación.
- En **Descargas → Revisar** se puede reintentar una pista, descartar su aviso o
  buscar otra versión por título y artista. La alternativa requiere confirmación
  y se guarda por separado; no modifica la pista original ni sus playlists.
  **Reintentar** omite las pistas disponibles. Los avisos se registran desde
  Beta.37. Las versiones anteriores no mantenían una lista de fallos.

Prueba de integración con un servidor local simulado, sin cuenta ni audio reales:

```sh
G_DEBUG=fatal-warnings RITMIQ_TRANSFER_CAPTURES=captures/transfer37 cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py --host-theme"' isolated_transfers -- --ignored --nocapture
```

### Búsqueda y reproducción · Beta.25 a Beta.36

- Las sugerencias utilizan el índice de Cortex. Si la consulta directa de
  metadatos funciona se omite la búsqueda adicional en Supabase. Se limitan a
  seis por minuto los intentos de respaldo para búsquedas completas de canciones.
- En los últimos 15 segundos, la cola puede solicitar en una sola operación los
  permisos de hasta tres canciones. Las pistas descargadas y las copias disponibles
  en caché se omiten. No se prepara audio de los resultados mientras se escribe.
- La caché temporal se guarda por cuenta en `$XDG_CACHE_HOME/ritmiq-native/replay`.
  GStreamer copia los bytes del flujo autorizado sin una segunda descarga. Solo
  se conserva una pista de biblioteca si llega el archivo completo en orden y
  con cabecera MP4. Límite: 5 GiB y 7 días; hasta 128 MiB por archivo. Un salto
  de reproducción o un disco lento pueden descartar esa copia.
- **Ajustes → Almacenamiento** permite comprobar el espacio y eliminar las copias
  temporales. Las descargas explícitas siguen separadas.
- Prueba de captura: `cargo test --locked --lib http_cache_one_request -- --ignored --nocapture`.
  La [guía de Cortex](../server/README.md) explica las comparaciones de latencia.

### Cortex y almacenamiento · Beta.13 a Beta.24

- **Ajustes → Conexión → Diagnóstico** muestra el tiempo desde la carga de la
  última pista hasta el primer búfer PCM en GStreamer. Excluye la latencia física de salida.
- **Cuenta de YouTube** permite registrar enlaces con una sesión propia. Se puede
  conservar en Secret Service o vincularla a Cortex mediante HTTPS. Para la vía
  local se necesitan `secret-tool`, `timeout` y `yt-dlp` en PATH o la ruta absoluta
  de `RITMIQ_YTDLP_PATH`. Las credenciales personales no se usan al llenar la caché compartida.
- El buscador prioriza Cortex v2, mantiene los filtros locales y puede consultar
  directamente metadatos públicos cuando el servidor no ofrece esa API. Los
  resultados se conservan un día, los álbumes 30 días y las carátulas habituales
  90 días. La caché se separa por perfil. Los permisos de audio duran cinco minutos.
- La migración `20261231010000_library_delta.sql` permite descargar los cambios
  desde la revisión anterior durante cada sesión. La primera consulta reconstruye
  la réplica. Si la función no existe se vuelve a la lectura paginada.
- El cliente intenta copiar las escuchas a Cortex y mantiene Supabase para la
  continuidad del historial, rachas y trofeos. Con `RITMIQ_HISTORY=cortex` los
  eventos se guardan exclusivamente en Cortex con reintento local; no se migran
  reproducciones antiguas ni se actualizan las rachas de Supabase en ese modo.
  La presencia sigue la configuración social independiente.
- [Servidor y despliegue gradual](../server/README.md). La compilación no modifica
  los servicios existentes. Las secciones anteriores a Beta.24 describen el desarrollo histórico.

Cliente para Linux en Rust y GTK4, en paralelo a Electron 1.13.0. Reproduce archivos locales y canciones de tu biblioteca con GStreamer y PipeWire. La sesión de Supabase y la base SQLite nativa son independientes de Electron.

[Acceso](samples/login.png) · [Tema claro](samples/login-light.png) · [Amigos](samples/friends.png) · [Perfil](samples/profile.png) · [Jam](samples/jam.png)

[Inicio con cuenta](samples/account-home.png) · [Ajustes](samples/settings.png) · [Actividad](samples/stats.png) · [Compartir](samples/share.png)

[Bienvenida](samples/guide.png) · [Historial](samples/history.png) · [Trofeo de racha](samples/trophy.png) · [Horas](samples/hours.png) · [Visualizador](samples/spectrum.png) · [Letra sincronizada](samples/timed-lyrics.png)

### Canciones y carátulas · Beta.8 a Beta.12

[Búsqueda de artista](samples/search-artist.png) · [Discografía](samples/search-discography.png) · [Pistas del álbum](samples/search-album-tracks.png)

- **Canciones:** la búsqueda rápida, la consulta completa, la paginación y la resolución de títulos de Spotify priorizan los metadatos de canciones de YouTube Music. La consulta se realiza desde el cliente, sin enviar credenciales de Ritmiq a YouTube. Se conserva `search-youtube` para el catálogo de Ritmiq, referencias, canales, playlists y resultados alternativos. Si el catálogo musical tarda demasiado o cambia de formato, siguen disponibles la biblioteca y el servicio de respaldo.
- **Discografía:** cuando la consulta coincide con el nombre de un artista, se consulta su ficha y sus canciones populares. Se pueden abrir los álbumes, sencillos y EP disponibles, ver sus pistas en orden y guardar la selección como playlist previa confirmación. El catálogo puede etiquetar una pista del álbum como vídeo oficial.
- **Otros:** aquí se separan los álbumes en un único vídeo, recopilaciones, sesiones largas, fragmentos sin verificar y resultados que pertenecen a otros artistas en búsquedas de nombre exacto. Los temas largos se conservan cuando tienen respaldo de catálogo o una duración verificada. Un enlace directo sigue abriendo el elemento solicitado.
- **Carátulas:** las imágenes se guardan al mostrarlas. Cada perfil tiene una base SQLite en `$XDG_CACHE_HOME/ritmiq-native/artwork/<perfil>/artwork.sqlite3`. No se necesita una nueva descarga para volver a abrir una imagen vigente. Se usan copias de 96, 320 y 640 px según la vista, con WebP cuando está disponible y PNG como respaldo. Las imágenes idénticas se deduplican por contenido.
- **Ajustes → Almacenamiento:** consulta tamaños, prepara las portadas de tus descargas sin tener que abrir cada canción, optimiza el espacio o vacía la caché del perfil. Optimizar protege las carátulas de descargas. Limpiar requiere confirmación y conserva música y playlists. La caché general tiene un objetivo de 256 MiB, además de las carátulas protegidas. La primera consulta de cada imagen requiere conexión si no está incrustada.

### Buscador musical · Beta.2 a Beta.7

[Sugerencias rápidas](samples/search-quick.png) · [Resultados](samples/search-all.png) · [Comparación de versiones](samples/search-versions.png)

- **Ctrl+K** o **/** lleva al buscador. El desplegable ofrece búsquedas recientes, resultados locales y sugerencias en línea. Usa ↑/↓ e Intro para elegir, Intro sin selección para ver todos los resultados y Esc para cerrar el desplegable. La × limpia el texto.
- El índice FTS5 de la biblioteca permite combinar palabras del título, artista y álbum en cualquier orden, buscar prefijos y tolerar una edición en palabras de cuatro letras o más. Se construye en memoria al buscar y se invalida al importar o sincronizar.
- **Sugerencias en línea al escribir** se puede desactivar en Ajustes. Con sesión y la opción activa, el cliente espera 300 ms tras escribir entre 3 y 128 caracteres. Los enlaces, correos y rutas habituales se excluyen del envío automático. Las búsquedas confirmadas se conservan por perfil: 12 recientes y hasta 32 respuestas completas durante 15 minutos. **Borrar historial** elimina también esa caché.
- En **Todo**, **Canciones**, **Artistas**, **Álbumes** y **Playlists** puedes consultar el catálogo y los resultados externos. Para ver más canciones se requiere que el servicio devuelva continuación. Las pestañas de artistas y álbumes agrupan los datos disponibles. Una ficha externa permite volver a buscar por su nombre.
- La clasificación favorece versiones de estudio. Escribe «en vivo», «remix», «acústico» o la variante deseada para cambiar la prioridad. **Otras versiones** reúne las alternativas del mismo título y artista. La duración de referencia aparece cuando hay una edición compatible. Las diferencias de tiempo son indicios; no prueban que haya diálogo.
- El botón de reproducción abre la pista de la biblioteca o comprueba si existe una copia temporal disponible en el servidor conectado. La escucha temporal no añade una canción, solicita comprobantes ni registra una escucha. Guardar, añadir a Favoritas y descargar tienen acciones independientes y piden confirmación para referencias nuevas.
- **Detalles de la versión** permite proponer una grabación o reportar un problema. **Ajustes → Revisión de audio** muestra las propuestas a administración. Ningún reporte pendiente cambia automáticamente el orden compartido.
- **… → Analizar duración y pausas** procesa a petición un archivo local en segundo plano, sin modificarlo ni enviar muestras. Estima silencios, pausas, posibles patrones de voz al inicio y ruido al final. No identifica con certeza voces o aplausos. Corta el análisis al alcanzar una hora de señal o 30 segundos de procesamiento y reutiliza los resultados si el archivo sigue igual.

**Servicios:** desde Beta.12 la consulta directa de YouTube Music funciona independientemente del despliegue de Supabase. Las señales originales de publicación y las referencias de iTunes, Deezer y MusicBrainz en `music=native` necesitan la versión actualizada de `supabase/functions/search-youtube`. Las peticiones anteriores sin `music` conservan su respuesta. Si no llegan referencias de duración se consulta `/art/candidates` de Cortex para el primer candidato. El catálogo de reportes requiere `20261231000000_search_quality.sql`. La compilación local no despliega servicios.

### Novedades de alpha.19 a beta.1

- **Amigos:** consulta las playlists visibles del perfil y guarda una copia tras confirmar. La conexión de actividad se reintenta al perder la red.
- **Jam y TV:** el anfitrión puede pasar el control o expulsar invitados. Antes de reconectar se comprueba la pertenencia a la sala. El mando permite saltos de diez segundos si se conoce la duración.
- **Ajustes → Conexión:** elige Más rápido, Cortex 24/7, Mi PC o Solo HTTPS. Más rápido compara la respuesta de salud del servicio en el equipo y en la LAN; la resolución se conserva 45 segundos. Mi PC requiere un servidor de Ritmiq ya activo en el puerto 3939. La aplicación GTK no inicia un segundo servidor de música. Diagnóstico muestra la ruta de audio y la disponibilidad de `souphttpsrc`. Dispositivos gestiona las solicitudes y revocaciones de la cuenta en Cortex mediante HTTPS.
- **Acceso remoto:** el túnel administrado es opcional. Requiere `cloudflared` con `--token-file`, un servidor local en 3939 y el archivo privado `$XDG_CONFIG_HOME/ritmiq-native/cloudflared.token` (por defecto `~/.config/ritmiq-native/cloudflared.token`, permisos 600). Verifica las rutas de publicación en Cloudflare antes de confirmar. Solo se detiene el proceso creado por esta ventana. El botón indica si el proceso está activo; la disponibilidad externa depende de Cloudflare.
- **Reproducción:** en los últimos 15 segundos se puede resolver por anticipado la URL de la siguiente pista de la cola, sin descargar el audio ni reclamar derechos. Ante una interrupción del flujo se intenta recuperar la posición usando una copia temporal.

### Novedades de alpha.14 a alpha.18

- **Buscar:** pulsa Intro para abrir los resultados completos o resolver un enlace de YouTube. Para la reproducción progresiva de la biblioteca se utiliza `souphttpsrc` de GStreamer. Si falta o el inicio falla, se intenta la copia temporal.
- **Inicio:** recomendaciones por canción, artista, género y descubrimiento, con orden por franja horaria si hay etiquetas. Desde la ficha del artista se consulta la biografía y el número de oyentes cuando están disponibles.
- **Importar:** pega una URL HTTPS de una playlist pública de Spotify o YouTube en el buscador y pulsa Intro. Spotify requiere el servicio de metadatos de Cortex. Se revisan hasta 200 entradas, se eliminan duplicados y se muestran las coincidencias para elegir cuáles guardar. La lista se crea en el equipo y se publica por separado.
- **Información musical:** el menú de canción permite editar tu copia, sugerir cambios, publicar con los permisos del servidor o restaurar el original. En **Ajustes → Biblioteca** se revisa cada cambio y, para administración, las sugerencias del catálogo.
- **Cuenta:** en Mi perfil puedes cambiar o quitar la foto. En una playlist publicada (excepto Favoritas), el menú permite ajustar la visibilidad y la portada. Las imágenes se recortan en el equipo y se suben al almacenamiento público previa confirmación. Quitar una referencia no elimina las imágenes anteriores del servidor.
- **Actualizar desde la nube** lee el catálogo cada cinco minutos en las vistas de consulta sin filtros ni selección, si está activado. El envío de modificaciones locales de playlists sigue requiriendo confirmación.

### Novedades de alpha.13

- Con una sesión iniciada, las canciones de la cuenta registran una escucha al alcanzar 30 segundos o el 30 % de la pista, lo que ocurra primero. Adelantar, esperar la red o pausar no suma tiempo. El evento se guarda en SQLite antes del envío y se actualiza al pausar o cambiar de canción. Al cerrar, los cambios pendientes se conservan para la siguiente sesión. El servidor calcula rachas y trofeos.
- **Compartir actividad** publica la canción de la cuenta que está sonando. La presencia se renueva cada 30 segundos y caduca a los dos minutos si se pierde la conexión. Los archivos exclusivamente locales y la demostración quedan excluidos.

### Novedades de alpha.12

- **Fondo opaco:** en Hyprland con configuración Lua, Ritmiq usa `hyprctl` para establecer la opacidad al 100 % en su propia ventana, también al perder el foco o pasar a pantalla completa. El ajuste dura lo que dura la ventana y conserva las preferencias globales. Si el compositor no admite la operación, se mantiene su política de opacidad.
- **Foto de perfil:** se aplica la orientación EXIF antes de recortar el avatar y las portadas. Las fotos sin etiqueta conservan su orientación.
- **Navegación:** al abrir una playlist o cambiar de sección, la vista anterior se desvanece en 160 ms. La nueva vista recibe la entrada desde el primer fotograma. La búsqueda y los diálogos quedan fuera de esta transición. **Reducir movimiento** la desactiva.

### Novedades de alpha.11

- **Barra lateral y reproductor:** los controles en reposo son transparentes. Se resalta la sección seleccionada y, al pasar el puntero o navegar con el teclado, aparecen los botones de reproducción con un halo morado. Los estilos se aplican dentro de Ritmiq sin cambiar el tema del escritorio.
- **Cabecera:** el avatar circular de 36 px abre el menú de cuenta. Con sesión iniciada, **Abrir archivos** está en ese menú y sigue disponible con **Ctrl+O**. Si dos playlists tienen la misma prioridad se ordenan por fecha de creación, respetando los cambios locales pendientes.
- **Inicio:** la racha cumplida tiene un halo naranja con chispas y las estadísticas mensuales muestran notas sobre un halo morado. El movimiento vuelve al recuperar el foco de la ventana.
- **Portadas:** se consultan las imágenes de `track_art` por lotes. Se da prioridad a la portada personalizada y se usa Cortex en la red local cuando está disponible. Si falla la imagen de una pista se prueban las alternativas del catálogo y la miniatura del vídeo. Se descargan solo imágenes, sin credenciales ni redirecciones.

[Inicio en reposo](samples/home.png) · [Controles resaltados y efectos](samples/home-hover.png) · [Reproductor en pausa](samples/playlist.png)

### Novedades de alpha.10

- **Ajustes → Guía de Ritmiq** abre el recorrido de seis pasos. Aparece al iniciar sesión manualmente por primera vez en este equipo. Puedes avanzar, volver, elegir un paso o saltar la guía. Restaurar una sesión guardada conserva el acceso directo a Inicio.
- **Tu actividad → Historial** consulta hasta 500 escuchas de la cuenta. Filtra por texto, período y artista. Las canciones que siguen en tu biblioteca se pueden reproducir desde la lista.
- **Tu actividad → Trofeos** reúne las rachas y horas reconocidas por el servidor. Pulsa una tarjeta para repetir su celebración. Al actualizar la actividad, los hitos de hoy tienen prioridad sobre el aviso diario. Las marcas de visualización se guardan por cuenta en este equipo.
- **Inicio** adapta el indicador de racha a la hora del perfil y muestra la cuenta atrás de la última hora. Cuando Supabase ofrece una recuperación, se indican el coste, los intentos restantes y el plazo. Antes de gastar intentos se pide confirmación y se vuelve a consultar la oferta.
- **Amigos → Actividad** muestra las novedades de playlists y la presencia de amigos. Puedes marcar un aviso como leído. **Ajustes → Avisos de canción** habilita avisos silenciosos del escritorio al cambiar de pista en segundo plano. Requiere un servicio de notificaciones compatible con `org.freedesktop.Notifications`.
- Pulsa la **portada del reproductor** y activa el interruptor de **Ahora suena** para mostrar el espectro de audio. También está en Ajustes. Se calculan 48 barras a partir de la señal PCM. Al pausar u ocultar el panel se retiran el temporizador y la captura. El visualizador y los avisos vienen desactivados.
- El **botón de letra** abre el panel sincronizado. Busca primero un archivo `.lrc` junto al audio con el mismo nombre base y luego la letra de la pista en la cuenta. Pulsa una línea para ir a su instante. Si no está disponible puedes volver a buscarla desde el panel.

### Interfaz de escritorio

La revisión alpha.9 usa las referencias de Electron 1.13.0. El acceso ocupa la ventana completa y conserva **Recordarme** y **Usar archivos locales**. **Crear una** y **¿Olvidaste tu contraseña?** envían la solicitud a Supabase al confirmar el formulario. La confirmación de cuenta y el cambio de contraseña se completan mediante los enlaces del correo.

Al entrar, Inicio combina el nombre público, los accesos rápidos, las tarjetas de actividad, el historial y las portadas. **Continúa escuchando** muestra pistas disponibles con al menos 30 segundos escuchados y menos del 80 % de su duración en los últimos 30 días. Las filas sin contenido se omiten. El avatar procede del almacenamiento público del proyecto. Las playlists admiten además portadas de proveedores compatibles. Se usan iniciales o iconos si faltan imágenes.

El botón de reproducción aparece al pasar el ratón o enfocar una tarjeta. Jam, Compartir y Atajos se abren sobre la vista actual y se cierran con Esc. Ajustes reúne apariencia, privacidad, reproducción y una curva del ecualizador. Los brillos naranja y morado permanecen visibles. Las partículas se activan al entrar, enfocar o pasar el puntero durante un máximo de 5,6 segundos. **Reducir movimiento** y las preferencias de GTK desactivan los efectos.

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

- En el primer inicio, **Entrar** usa correo y contraseña. **Usar archivos locales** abre el perfil independiente del equipo. El botón de usuario y **Ajustes → Cuenta y sincronización** permiten volver a la cuenta.
- **Recordarme** usa `secret-tool` y Secret Service de Linux para el token de renovación. Si el llavero no está disponible, la sesión termina al cerrar. El cliente no copia contraseñas ni tokens del navegador o Electron.
- El catálogo se conserva en `$XDG_DATA_HOME/ritmiq-native/library.sqlite3` (por defecto `~/.local/share/ritmiq-native/`). Cada cuenta y el perfil local tienen su propio estado. El directorio debe permanecer privado. Los metadatos y rutas en SQLite no están cifrados.
- Al entrar se recuperan las canciones y playlists de Supabase. Se vinculan por identidad las descargas del mismo usuario presentes en `~/.config/@ritmiq/desktop/audio/`. La base de Electron se abre en modo de solo lectura y los archivos se reproducen en su ubicación original. No se modifica la caché compartida ni se importan sesiones ajenas.
- **Actualizar desde la nube** combina el estado remoto y las ediciones pendientes. **Publicar cambios** exige confirmación y comprueba la última versión de las playlists antes de enviar nombres, orden, miembros y eliminaciones. Solo se publican referencias a pistas de la cuenta. Las pistas locales, las portadas de muestra y los archivos no se suben. Los cambios se envían en varias peticiones, sin transacción global: si se interrumpe una publicación, actualiza y revisa los conflictos. **Recuperar playlists de la nube** descarta los cambios locales de listas vinculadas previa confirmación.
- En la biblioteca se muestran hasta 80 canciones por página. Reproducción y selección se aplican al conjunto filtrado. El menú **… → Descargar**, la acción por lotes y el botón de playlist guardan archivos en `audio/<cuenta>/` dentro del directorio nativo. Puedes cancelar desde el indicador de progreso. Solo se permite quitar los archivos descargados por el cliente nativo.
- Si una canción no está en disco, se intenta abrir el flujo de Cortex. La reproducción nunca solicita derechos de edición. La descarga explícita valida el M4A, lo guarda y registra el comprobante en SQLite antes de confirmar la entrega en Supabase. Se intenta el servidor doméstico sin enviar credenciales por HTTP y luego HTTPS con una URL temporal de `sign-stream`.
- **Cerrar sesión** vuelve al perfil local y conserva la caché de la cuenta para el próximo inicio. La biblioteca se sincroniza al iniciar sesión y a petición del usuario.

### Amigos, Jam y TV

- **Amigos** muestra la actividad que tus contactos comparten. Puedes buscar por usuario o correo, enviar y responder solicitudes, cancelar las pendientes y eliminar una amistad. La vista escucha cambios de Supabase Realtime mientras está abierta. Usa **Actualizar** si se interrumpe la conexión.
- **Compartir** en el menú de una canción o playlist permite elegir destinatario y escribir un mensaje. Se excluyen los archivos locales. **Compartido** (Bandeja en ventanas pequeñas) permite marcar envíos como leídos y reproducir las pistas disponibles en tu biblioteca. Al confirmar **Guardar**, las referencias que faltan se añaden a tu cuenta. La playlist recibida se crea en el equipo, pendiente de publicación.
- Desde **Amigos → Jam** puedes crear una sala, copiar su enlace, invitar a amigos o entrar con un código de seis caracteres. El anfitrión controla la escucha sincronizada. Cada cliente prepara el audio desde su biblioteca y avisa cuando está listo. Si falta una canción, el invitado recibe un aviso. El menú **Proponer en la Jam** añade sugerencias. El anfitrión puede iniciar sin esperar, reproducir propuestas disponibles o quitarlas.
- **Ajustes → Jam y TV → Buscar mis televisores** muestra las salas de altavoz de la cuenta activas en los últimos tres minutos. También puedes usar el código de la TV. El mando permite pausar, reanudar, cambiar de pista y enviar la canción actual. Para salir usa **Salir** o, si eres anfitrión, **Finalizar**.
- **Mi perfil** permite actualizar nombre, usuario, biografía y visibilidad de la actividad. El tema, el movimiento reducido y el volumen se conservan en SQLite en el equipo. La sección de almacenamiento muestra el tamaño de las descargas disponibles.
- **Inicio → Tu actividad** consulta el historial y la racha de Supabase con la zona horaria del perfil. Permite consultar el mes actual y los últimos 7, 30, 90 o 365 días. Tras confirmar las escuchas se actualiza la actividad.

### Audio local

- Usa **Ctrl+O**, el botón de carpeta o arrastra archivos a la ventana. Una nueva selección sustituye la cola y añade las pistas a la biblioteca del perfil. Desde **Biblioteca → Canciones** puedes crear playlists, buscar, encolar, seleccionar varias canciones y marcar favoritas. Al quitar canciones se conserva el archivo original.
- Se leen título, artista, álbum y duración en segundo plano. Si faltan etiquetas se muestra el nombre de archivo. La duración del motor prevalece una vez iniciada la reproducción. Se admiten letras LRC externas y la primera portada incrustada compatible de hasta 2 MiB.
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
G_DEBUG=fatal-warnings cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py --host-theme"' offline_restart -- --ignored --nocapture
# Opcionales: metadatos y carátulas públicos, sin sesión ni reproducción de audio.
cargo test --locked --lib live_catalogue -- --ignored --nocapture
cargo test --locked --lib live_artist_ranking -- --ignored --nocapture
cargo test --locked --lib live_album_cache -- --ignored --nocapture
cargo test --locked --lib edition_regression_matrix -- --nocapture
cargo test --locked --lib measure_local_wave -- --ignored
G_DEBUG=fatal-warnings RITMIQ_SEARCH_CAPTURES=captures/music-search cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py --host-theme"' isolated_search -- --ignored
cargo test --locked --lib progressive_http -- --ignored
cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py --host-theme"' isolated_reporting -- --ignored
python3 -B scripts/test_native_release.py
cargo build --locked --example shell
G_DEBUG=fatal-warnings python3 -B scripts/headless.py --host-theme target/debug/examples/shell captures/host
G_DEBUG=fatal-warnings python3 -B scripts/headless.py --host-theme --wayland target/debug/examples/shell captures/interaction --interaction
cargo build --locked --example sync
G_DEBUG=fatal-warnings python3 -B scripts/headless.py target/debug/examples/sync captures/sync
RITMIQ_SOCIAL_CAPTURES=captures/social10 cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py"' isolated_account -- --ignored
RITMIQ_TEST_NOTICES=isolated cargo test --locked --lib --config 'target.x86_64-unknown-linux-gnu.runner="python3 -B scripts/headless.py dbus-run-session --"' isolated_notices -- --ignored
cargo build --locked --release
python3 -B scripts/headless.py --wayland dbus-run-session -- python3 -B scripts/check-motion.py target/release/ritmiq-native captures/motion9
```

`cargo test --release --locked --lib measure_search -- --ignored --nocapture` requiere una biblioteca recordada y la abre en modo de solo lectura. Mide búsquedas exactas y clasificación, sin mostrar canciones ni identificadores. La matriz de versiones usa 20 canciones ficticias y diez escenarios por canción; no mide precisión sobre YouTube en producción. Desde la raíz del repositorio, `deno test --no-lock supabase/functions/search-youtube/music-metadata.test.ts` verifica los formatos de metadatos. `supabase/tests/search_quality.sql` se ejecuta en PostgreSQL aislado tras la migración.

`--host-theme` reproduce el CSS de `gtk-4.0` en el perfil temporal. El recorrido `--interaction` requiere Cage y guarda muestras del movimiento, los controles resaltados, el modo reducido y la transición de Inicio a una playlist. Comprueba también los cambios rápidos de sección y la cancelación del efecto. La prueba opcional `isolated_images` requiere GTK aislado y `RITMIQ_CHECK_COVERS` con una lista JSON de URL públicas admitidas.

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

`--settle 15` espera 15 segundos antes de medir cada modo. La opción predeterminada
es 3 segundos; comparar intervalos de estabilización iguales. En la pantalla de
acceso con renderizado por software la onda queda en reposo a los 2,4 segundos.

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

## Comparación de rendimiento en Linux

Las mediciones separan el arranque de la reproducción. Se necesitan Cage, wlroots, `grim`, Bubblewrap, Pillow, PipeWire, pipewire-pulse, WirePlumber, FFmpeg y una sesión D-Bus privada. Para Electron usa la distribución extraída de 1.13.0 y el ejecutable de desarrollo de Electron 33.4.11. Desde `apps/desktop-native/`:

```sh
cargo build --locked --release --example performance --bin ritmiq-native
# RQ_UNPACKED debe apuntar al directorio extraído que contiene ritmiq y resources/app.asar.
export RQ_ASAR="$RQ_UNPACKED/resources/app.asar"
python3 -B scripts/headless.py --wayland python3 -B scripts/launch-benchmark.py \
  captures/launch.json --unpacked "$RQ_UNPACKED"
python3 -B scripts/headless.py --wayland dbus-run-session -- \
  python3 -B scripts/benchmark.py captures/playback.json
```

`launch-benchmark.py` ejecuta cada cliente completo sin red en un perfil temporal vacío. Para evitar confundir una ventana negra con la pantalla de acceso, compara la región del formulario con una captura de referencia del mismo cliente y equipo. El cronómetro incluye el lanzador y el muestreo de pantalla. Se excluye la extracción del AppImage. La forma de onda animada de Electron queda fuera de la región de comparación, pero sigue consumiendo recursos.

`benchmark.py` usa la playlist «Ruta nocturna» de la referencia visual, 48 canciones ficticias y la misma señal FLAC mono de 48 kHz. Electron carga su renderer y preload originales con un proceso principal de prueba que sustituye IPC, red y datos. Rust usa la ventana GTK, un perfil SQLite temporal y el motor de audio real. Se comprueba el avance de ambos reproductores y la salida de PipeWire antes y después de cada muestra. El tiempo `login_ms` de este segundo ensayo corresponde a los programas de prueba. Para comparar ejecutables completos usa los tiempos del primero.

Se suman CPU y PSS del proceso y sus descendientes, sin el compositor ni los servicios de audio. Un 100 % de CPU equivale a un núcleo. RSS suma páginas compartidas varias veces. Las ventanas usan Wayland a 1280×720 y renderizado por software; no representan una sesión acelerada de Hyprland. Los tiempos de apertura de paneles con 1.065 canciones miden una transición hasta el siguiente pintado e incluyen la comunicación con el programa de prueba.

Los datos originales están en [performance.json](samples/performance.json). Ejecuta `python3 -B scripts/check-benchmark.py samples/performance.json --enforce` para comprobar los intervalos, la memoria, el avance del audio y los objetivos. Para reproducir la comparación anterior a la optimización, usa el código `8867abc` con el programa de medición de esta fase y su llamada inicial a `audio::init()` antes de mostrar la ventana, tal como hacía `main.rs` en esa versión. Guarda el binario de prueba aparte y pásalo a `benchmark.py --native RUTA`.

Para reunir nuevas mediciones, guarda por equipo (`arch` o `fedora`) los archivos `launch-<equipo>.json` de arranque y `<equipo>-before.json` y `<equipo>-final.json` de reproducción. Ejecuta `python3 -B scripts/check-benchmark.py captures/nuevo.json --collect captures --enforce`. El archivo opcional `launch-<equipo>-repeat.json` tiene prioridad para el arranque. `launch-benchmark.py --native-only RUTA` permite medir la versión anterior por separado.

### Cambios de rendimiento

- Al abrir una biblioteca o una cuenta se prepara GStreamer en segundo plano. Al elegir archivos por primera vez se inicializa en el trabajador que lee sus etiquetas. El acceso con perfil vacío ya no espera la exploración de complementos.
- Los iconos de Lucide reutilizan su SVG y cada imagen de muestra se carga cuando se solicita por primera vez. Las colas, los artistas y el selector de canciones para una playlist usan `GtkListView` cuando superan 80 entradas. La cola conserva índices y duplicados aunque sus filas estén fuera de pantalla.
- En Cairo se dibuja el disco de muestra desde una superficie del tamaño de la portada y se agrupan los cambios automáticos del progreso en intervalos de 500 ms cuando el cursor está fuera de la barra. La posición del motor sigue consultándose cada 250 ms. Los saltos y las pausas actualizan la vista directamente. Con aceleración gráfica se mantiene el giro CSS de 16 segundos. Los indicadores de racha y actividad mensual conservan sus efectos.

### Resultados de la fase 8

Mediana desde el lanzamiento de cada ejecutable completo hasta ver su formulario de acceso:

| Sistema | Electron 1.13.0 | Native alpha.7 | Native alpha.8 |
| --- | ---: | ---: | ---: |
| Arch | 775,6 ms | 473,1 ms | 216,4 ms |
| Fedora | 1.597,0 ms | 1.306,7 ms | 538,8 ms |

En Fedora se repitió la medición después de terminar la compilación de pruebas. Los primeros valores (1.889,7 ms en Electron y 813,9 ms en alpha.8) también se conservan en el JSON. Las pantallas de acceso tienen composiciones y animaciones distintas.

Cada condición duró 20 segundos tras tres segundos de estabilización. La memoria es el PSS al final de la muestra. «Reposo» corresponde a la playlist abierta. No se usaron cuentas reales.

| Sistema | Cliente | Reposo, MiB | FLAC, MiB | CPU en reposo | CPU con FLAC |
| --- | --- | ---: | ---: | ---: | ---: |
| Arch | Electron 1.13.0 | 326,25 | 341,07 | 0,05 % | 25,15 % |
| Arch | Native alpha.8 | 44,40 | 51,16 | 0,00 % | 2,30 % |
| Fedora | Electron 1.13.0 | 328,13 | 341,44 | 0,20 % | 60,82 % |
| Fedora | Native alpha.8 | 46,80 | 53,27 | 0,00 % | 4,80 % |

Con el mismo ensayo de portadas y reproducción, Native alpha.7 había consumido 55,29 % de un núcleo en Arch y 104,86 % en Fedora. Las cifras de la fase 5 correspondían a un archivo sin portada. La prueba adicional del ejecutable completo en Arch con un solo FLAC sin portada dio 69,72 MiB y 1,20 % de CPU. No equivale al ensayo de playlist.

Para 1.065 canciones, la apertura de la cola pasó de 683,6 a 122,2 ms en Arch y de 1.796,4 a 358,4 ms en Fedora. El selector de canciones pasó de 409,4 a 72,0 ms y de 1.141,6 a 253,7 ms, respectivamente. Son observaciones individuales, sensibles a la carga del equipo.

La prueba gráfica recorrió el final de la cola, buscó y añadió la última canción y verificó los 1.065 artistas de prueba. En Arch coincidieron píxel por píxel 45 de las 46 capturas del catálogo y 10 de las 40 de la ventana respecto a la referencia GTK de la fase 6. En las demás variaron hasta 164 píxeles por imagen, concentrados en el borde circular del disco y el texto de versión de Ajustes.

## Paquete de Linux y canal de actualización independiente

`scripts/native_release.py` requiere Linux x86_64, Python ≥3.11 y OpenSSL con Ed25519. Se distribuye el ejecutable dinámico con el icono y un manifiesto firmado. Se necesitan las bibliotecas GTK y GStreamer del sistema. El actualizador se distribuye con el instalador por un canal de confianza. El perfil nativo y las descargas se conservan; el instalador no transforma ni elimina archivos de Electron.

```sh
# En el equipo de publicación, con la clave privada autorizada:
python3 -B scripts/native_release.py package target/candidate /ruta/privada/key.pem
# Publicación opcional mediante el alias SSH cortex:
python3 -B scripts/native_release.py publish target/candidate /ruta/confiable/public.pem
# En cada equipo, con la clave pública verificada por separado:
python3 -B scripts/native_release.py install target/candidate /ruta/confiable/public.pem --automatic
python3 -B ~/.local/lib/ritmiq-native/native_release.py update
python3 -B ~/.local/lib/ritmiq-native/native_release.py rollback
```

`--automatic` es opcional y habilita `ritmiq-native-update.timer` para el usuario. Requiere el alias SSH `cortex` configurado con su identidad de host verificada. Se comprueba cada 12 horas. La instalación crea `org.ritmiq.Native.desktop`, guarda la versión anterior y hace una copia coherente de SQLite antes de cambiar el enlace `current`. `rollback` recupera el ejecutable anterior verificado y conserva la base actual. La copia de seguridad queda en `~/.local/lib/ritmiq-native/before-update.sqlite3`. No restaura datos automáticamente. La versión retirada no vuelve a instalarse por el temporizador hasta que se publique otra superior.

### Qué queda para sustituir Electron

| Área | Estado y verificación pendiente |
| --- | --- |
| Interfaz | Comprobar escalado fraccional y avisos en el servicio de escritorio de cada equipo. Las celebraciones y la guía están adaptadas a GTK; quedan diferencias en las animaciones y el contenido de algunas vistas. |
| Reproducción | Validar salida física, Bluetooth, consumo con GPU, letras de la cuenta y audio remoto con Cortex. |
| Catálogo | Verificar importación, edición, descargas y conflictos entre dos equipos autorizados. |
| Actividad y social | Validar el registro de escuchas entre cuentas de prueba, dos participantes en Jam y un televisor físico. |
| Distribución | Validar la publicación firmada y el temporizador en el canal real. Mantener Electron en paralelo hasta finalizar la migración. |

## Recursos y licencias

- Inter variable de la PC y JetBrains Mono Regular y SemiBold de la laptop: [OFL de Inter](assets/fonts/Inter-OFL.txt) y [OFL de JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt). Se cargan con `memfd` en el proceso y Pango mediante `/proc/self/fd`. Se fija el eje óptico de Inter para mantener la misma geometría entre versiones de Pango.
- Los 93 SVG proceden de `lucide-react` 1.14.0, exportados por `apps/desktop/visual/resources.cjs` con su [licencia](assets/icons/LICENSE). `node scripts/export-demo.cjs` regenera el catálogo y las 32 portadas sintéticas de fase 1. La compilación normal solo necesita los recursos ya versionados.
- El ejecutable muestra los avisos completos con `target/release/ritmiq-native --licenses`.
