---
tipo: guia
capa: cliente
plataforma: iOS
estado: en-desarrollo
ultima-revision: 2027-01-01
archivo: apps/ios/project.yml
archivos:
  - apps/ios/Sources/Downloads.swift
  - apps/ios/Sources/DownloadViews.swift
  - apps/ios/Sources/DownloadQueue.swift
  - apps/ios/Sources/Library.swift
  - apps/ios/Tests/DownloadQueueTests.swift
tags: [ios, swiftui, rust, avplayer]
---

# iPhone nativo

Versión 1.13: interfaz SwiftUI basada en la PWA móvil, con selección de ruta por red y cola de descargas por cuenta. Incluye orden manual de playlists, karaoke por línea, pulso musical, historial, rachas, música compartida, mando de TV, gestión de Jam, importación de Spotify, perfiles de artistas y revisión musical. El modo de prueba usa tres pistas WAV y mantiene los cambios de biblioteca y actividad en memoria. La cola y el tema se conservan entre sesiones. Véase [[Decisiones-Tecnicas-ADR]] (048 a 053).

## Información musical y artistas

`PlayingArtist.swift` presenta el retrato panorámico, la biografía ampliable con fuente, los oyentes de Last.fm y las canciones guardadas del artista, incluida la actual. Hay un carrusel adicional cuando el perfil ofrece artistas similares. `NowPlaying` usa `MusicTabs` para cerrar el reproductor y navegar al artista. `ArtistName` agrupa diferencias de mayúsculas y sufijos de canal. Sin conexión se conserva el carrusel local. `Discovery.swift` solicita [[artist-detail]] y `Catalog` incorpora a la caché por cuenta los retratos y portadas de `music_art`. La portada manual tiene prioridad.

`SongEditor.swift` ofrece **⋯ → Editar canción** para pistas guardadas. Se puede consultar `/art/candidates`, elegir una portada, corregir título, artista y álbum y restaurar el original personal. **Ajustes → Revisar información musical** muestra los cambios antes de aceptarlos. Los seguros se aplican por lote y los demás de forma individual. Los permisos, el envío de propuestas y la revisión por el administrador se detallan en [[20261230-music-catalog]].

`MusicMetadata.swift` usa las RPC de Supabase con la identidad de la cuenta activa. `LiveSocial` agrupa las actualizaciones de `tracks` y `PlaybackQueue.reconcile` sustituye los metadatos conservando posición, orden, repetición y audio. También se refrescan la imagen de bloqueo y la clave de letra. `Downloads` confirma el comprobante solo tras validar y guardar el archivo. La confirmación admite reintentos breves y nunca envía la sesión de Supabase a la URL doméstica.

## Compilación

En un Mac con Xcode, simulador de iPhone, Rust instalado mediante rustup, Python 3 y XcodeGen, ejecutar desde `apps/ios`:

```sh
bash prepare.sh
open Ritmiq.xcodeproj
```

El proyecto generado requiere iOS 17 y se dirige al iPhone. El script compila para simulador y dispositivo. Repetir tras editar Rust, `project.yml` o configuración. Elegir el equipo de firma en Xcode o definir `RITMIQ_TEAM` antes de generar el proyecto. La aplicación `org.ritmiq.ios` y la extensión WidgetKit `org.ritmiq.ios.jam` requieren perfiles de desarrollo independientes del mismo equipo.

### Renovación de la instalación personal

`apps/ios/renew.py` se ejecuta en la sesión gráfica de la Mac mediante el LaunchAgent `org.ritmiq.ios.renovar`. Comprueba la vigencia al iniciar sesión y cada seis horas. El plazo se calcula a partir del primero de los dos perfiles que caduque. Al quedar cuatro días o menos, comprueba el dispositivo, la instalación y la huella del proyecto antes de compilar en Release. Solo instala si los dos perfiles tienen más de cuatro días de vigencia y se amplía la fecha límite. Para evitar interrumpir la reproducción, aplaza la instalación si Ritmiq tiene un proceso activo o el iPhone necesita desbloquearse. Los intentos pendientes generan un aviso en la Mac.

La carpeta privada `~/Library/Application Support/RitmiqFirma/` contiene la copia de `ios/` con el proyecto generado, los recursos y las bibliotecas, `estado.json` y `renew.py`. El agente comparte el bloqueo de firma con Kepler y recupera el estado original del llavero. Si debe solicitar perfiles nuevos, aparta temporalmente los que Xcode acaba de utilizar para Ritmiq y Jam. Pueden diferir de los instalados si una actualización quedó pendiente. La fecha registrada solo cambia tras confirmar la instalación. Las cuentas se gestionan desde Xcode; el registro del agente no contiene contraseñas. Diagnóstico en `~/Library/Logs/RitmiqFirma.log`.

En cada despliegue manual, actualizar la copia de `ios/` y ejecutar `renew.py --register <ruta-a-Ritmiq.app> --udid <UDID> --team <equipo> --keychain <ruta-llavero> --unlock-file <ruta-privada>` con el binario instalado y el teléfono conectado. El registro escribe el plist. En el primer alta cargarlo con `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/org.ritmiq.ios.renovar.plist`. Un cambio de versión o ruta instalada exige volver a registrar para evitar sobrescribir un despliegue reciente. `--connection` comprueba el transporte y `--test` compila y valida la firma disponible sin instalar. Esta última comprobación puede reutilizar perfiles locales. Las pruebas aisladas se ejecutan con `python3 -B apps/ios/Checks/test_renew.py`.

El 30 de diciembre de 2026, Matrix 1 respondió a Tailscale con datos móviles, pero CoreDevice indicó `unavailable` y no reconoció la IP ni el nombre DNS de la VPN. Al volver al Wi-Fi de casa, CoreDevice recuperó `localNetwork`. La instalación requiere que Xcode detecte el teléfono por red local o USB.

El agente compila desde cero porque la compilación incremental podía conservar la firma anterior de la extensión al cambiar `embedded.mobileprovision`. Si aparece `No Accounts`, volver a iniciar sesión en **Xcode → Settings → Apple Accounts** y comprobar que la cuenta sigue visible al reiniciar Xcode. Si Apple indica que el equipo no tiene dispositivos, comprobar que el iPhone aparece como destino de Xcode. La tarea utiliza `platform=iOS,id=<UDID>` y permite a Xcode registrar ese dispositivo para la firma. El 30 de diciembre de 2026 se verificó la emisión de dos perfiles nuevos y la firma de la app y Jam en la sesión gráfica de la Mac, sin reinstalar en el teléfono. Esta prueba no adelanta el plazo de la instalación vigente.

`resources.py` usa `packages/ui/src/assets/logotipo.png`, `Spotify.svg` y `lucide.json` para generar los recursos de Xcode y la licencia de Lucide. Para renovar los iconos ejecutar `node export-icons.mjs` desde `apps/ios` con las dependencias de `packages/ui` instaladas, guardar el JSON y el SVG en Git y repetir la preparación. El SVG de Spotify conserva el trazado y color originales de `SpotifyIcon.jsx`. El binario usa imágenes vectoriales, sin dependencias de JavaScript en ejecución.

`resources.py` usa `.env.production` de la raíz, `apps/ios/.env` o variables de entorno, en ese orden de prioridad creciente. Solo empaqueta `VITE_SUPABASE_URL`, `VITE_SUPABASE_ANON_KEY` y `VITE_SERVER_URL`. Usar endpoints HTTPS y únicamente la clave pública. Sin configuración, queda disponible la sesión local. `Generated/` y el proyecto Xcode están excluidos de Git.

## Componentes

- `RitmiqApp.swift`, `Design.swift` y `MusicTabs.swift`: colores del tema móvil de `tokens.css`, tipografía del sistema, iconos Lucide, tema claro, oscuro o del sistema. Barra fija de Inicio, Buscar, Biblioteca, Amigos y Ajustes. Descargados está en Biblioteca.
- `AccessView.swift`: acceso, registro y solicitud de recuperación usando Supabase. Los enlaces del correo siguen el retorno web configurado. No se modifican las reglas de autorización del servidor.
- `Home.swift` y `Discovery.swift`: historial de hasta 500 eventos, clasificación de 30 días, artistas y mezclas. «Porque escuchaste» consulta en paralelo `recommendations` (mix-by-track) y `yt-recs`. Usa los pesos de la PWA (1 y 0,85), suma 0,5 por coincidencia entre fuentes, excluye la pista inicial y ofrece hasta 20 vídeos únicos. Si falla una fuente, conserva la otra.
- `SearchScreen.swift`, `CollectionViews.swift` y `SongViews.swift`: 14 categorías, búsqueda de canciones al confirmar y filtros de artistas y playlists. Los canales «- Topic» también permiten acceder al perfil de un artista.
- `ArtistScreen.swift`: información de `artist-detail` con oyentes, etiquetas, biografía, populares y álbumes. `album-resolve` busca las pistas al abrir un álbum o al guardar la discografía. Se conserva el acceso a las canciones locales si falla la red. Cada cuenta mantiene en memoria hasta 48 respuestas (3 MB).
- `Community.swift`, `Social.swift` y `Sharing.swift`: amigos, actividad de escucha, búsqueda de personas, solicitudes, envíos y bandeja. El perfil permite editar nombre y visibilidad.
- `NowPlaying.swift`, `PlayerArt.swift` y `Lyrics.swift`: minirreproductor de 64 puntos, carátula deslizable, fondo ambiental, karaoke y visualizador de 16 bandas. Se consultan `track_lyrics` y la función `lyrics`; las marcas LRC permiten saltar a una línea. No se fuerza la generación de letras en el servidor.
- `Library.swift`: REST de Supabase bajo la sesión del usuario, `/pair` del servidor, credenciales en Keychain y `/stream` con token de dispositivo. No registrar URL de reproducción. `/yt/search` y `/download` reciben la autorización en el encabezado. La búsqueda reutiliza canciones por `yt_id`; un conflicto al insertar se resuelve buscando el registro propio.
- `Catalog.swift`: lista local por cuenta, recarga al iniciar y al deslizar en Inicio o Biblioteca. Las escrituras requieren conexión; para Favoritas se reutiliza `ensure_favorites()` si falta la playlist. El modo de prueba no sincroniza.
- `Artwork.swift`: caché de respuestas HTTP (120 MB en disco) y de miniaturas decodificadas (32 MB en memoria). Comparte la carátula de 1080 px entre reproductor y controles del sistema.
- `Downloads.swift` y `DownloadQueue.swift`: sesiones de primer y segundo plano, prioridad por disponibilidad y control de concurrencia. Comprueba HTTP, longitud cuando está disponible y que AVFoundation abra el audio antes de moverlo a Application Support. La carpeta se excluye de las copias de seguridad y se separa por usuario. Eliminar una descarga conserva la canción en la biblioteca.
- `Player.swift`: `AVQueuePlayer`, eventos de audio, controles del sistema y restauración en pausa por cuenta. Guarda los identificadores y la posición cada diez segundos y al salir de primer plano.
- `crates/ritmiq-playback/src/lib.rs` y `Bridge/Playback.h`: `rq_restore`, `rq_next` y `rq_previous`. El índice igual al tamaño indica fin. La lista ordenada de pistas vive en Swift.

## Ajustes, cuenta y conexión

`Preferences.swift` organiza los destinos de `MusicTabs`. `AccountPreferences.swift` permite cambiar nombre, usuario, biografía y foto. PhotosPicker entrega la imagen seleccionada; ImageIO recorta el centro, elimina metadatos y prepara PNG de hasta 512 y 96 px. Las fotos del bucket `avatars` son públicas. La contraseña se cambia después de verificar la actual en Supabase. Privacidad mantiene `show_activity` y muestra las capacidades de notificación de la compilación.

**Mi actividad** consulta `play_history` por páginas de 500 para los últimos 7, 30, 90 o 365 días. Inicio conserva la carga inicial limitada. **Diagnóstico** prueba servidor, perfil, búsqueda y caché global bajo demanda. El informe usa una lista cerrada de estados, queda en el portapapeles local cinco minutos y excluye direcciones, títulos, credenciales e identificadores.

`MusicRoutes.swift` admite un ordenador por cuenta activa, con descubrimiento Bonjour `_ritmiq._tcp` o dirección manual. HTTP se limita a IPv4 privada y nombres `.local` en redes de confianza; carece de cifrado. Para un túnel se requiere HTTPS. El primer acceso a la aplicación mantiene la autorización habitual en el servidor principal. El segundo destino debe permitir `/pair` por PIN sin JWT de Supabase. Tras comparar el PIN en el ordenador, pulsar **Comprobar autorización**. El identificador y el token del servidor principal se mantienen separados del pareo local. Olvidar el ordenador elimina su credencial de Keychain; el administrador puede revocarla en el ordenador.

Para `ritmiq.org`, **Automático** comprueba la ruta directa `http://192.168.50.10:3939` por Wi-Fi y utiliza HTTPS fuera de casa. `NWPathMonitor` invalida la decisión al cambiar de red. La comprobación de `/health` confirma que el servicio responde, sin autenticar la identidad del servidor. La dirección doméstica usa las rutas públicas de compatibilidad que ya ofrece esta instalación. No recibe credenciales permanentes del servidor ni la sesión de Supabase. El audio, los identificadores y las búsquedas por HTTP viajan en claro. En redes de terceros conviene elegir **Solo remoto**. El permiso de red local de Ritmiq es independiente de Safari. **Solo local** fija la ruta de música; las funciones de cuenta siguen usando HTTPS. La vinculación por PIN se reserva para otro ordenador.

También se puede priorizar el ordenador o comparar tiempos de `/health`. Las canciones descargadas tienen prioridad. La búsqueda y el inicio de reproducción personal admiten un reintento por la otra ruta en los modos automáticos. **YouTube** consulta `has_cookies` del dispositivo en `/devices/mine` del servidor 24/7; la PWA tiene otra identidad. La resolución y las sesiones permanecen en el servidor.

### Alcance del motor de YouTube

`lan-server.js` coordina `yt-dlp`, el entorno JavaScript, las credenciales del dispositivo y la caché. `progressive-audio.js` entrega rangos de audio al reproductor. Las descargas locales, el manejo de la cola y el procesamiento PCM pueden funcionar sin ese servidor. Resolver una pista nueva requiere uno de los dos equipos. Ejecutar sin cambios el proceso externo del servidor no es viable en una aplicación normal de iOS. Integrar un intérprete o reescribir el extractor implicaría mantenerlo y distribuir sus cambios con la app.

La API oficial permite evaluar catálogo y metadatos. Sus [políticas para desarrolladores](https://developers.google.com/youtube/terms/developer-policies) limitan, entre otras funciones, la separación de audio y la reproducción en segundo plano. Antes de distribuir hay que revisar la autorización de cada fuente y las [reglas de Apple](https://developer.apple.com/app-store/review/guidelines/) 2.5.2 y 5.2.3. El uso de un servidor externo no concede permisos de distribución.

### Almacenamiento

`StoragePreferences.swift` distingue la caché de carátulas de las canciones locales. El borrado masivo solo afecta a `.m4a` de la cuenta activa, con confirmación y sin descargas en curso. El permiso de datos móviles se fija al crear cada solicitud. `PrivacyInfo.xcprivacy` declara los motivos de consulta del espacio libre, el reloj del sistema y las preferencias locales.

## Animación y accesibilidad

`Motion.swift` comparte las curvas de `tokens.css`: 80 ms al pulsar y 120 ms al soltar, 200 ms para cambios de pestaña y hasta 320 ms para entradas. Favoritas responde al toque con un pulso y un impacto ligero. El corazón cambia de color cuando se actualiza la biblioteca. Desde iOS 18, el reproductor se expande desde el mini con la transición de zoom de iOS. En iOS 17 o con «Reducir movimiento» se usa la presentación estándar.

Cuando hay imagen, Core Animation gira la carátula del mini una vez cada 16 segundos y conserva el ángulo al pausar. El halo completa un ciclo ambiental cada 4 segundos. Las barras de las listas indican reproducción. El botón de la portada de Biblioteca pausa o reanuda si la cola local coincide en orden y contenido con la playlist.

«Reducir movimiento», el modo de bajo consumo y la salida de primer plano detienen los efectos decorativos continuos. La barra interpola los avances normales durante un máximo de 200 ms y muestra directamente los saltos grandes. El motor de audio mantiene su frecuencia de actualización.

## Reproductor, karaoke y pulso

Deslizar sobre la carátula hacia la izquierda avanza; hacia la derecha solicita la pista anterior aunque hayan pasado tres segundos. El botón Anterior mantiene el reinicio de pista. En modo mando, la TV recibe las órdenes y decide el resultado. Los invitados de una Jam sincronizada tienen bloqueado el cambio por gesto y el salto desde la letra. Para cerrar el reproductor se usa la flecha o se desliza hacia abajo desde la cabecera.

**Mostrar letra** sustituye la carátula por el karaoke y conserva los controles. La línea activa sigue el reloj local de AVPlayer o la posición que comunica la TV. Desplazar la letra detiene el centrado automático hasta pulsar **Volver a la letra actual** o elegir un verso. Con VoiceOver se mantiene el desplazamiento manual. Si no hay marcas fiables, se muestra el texto disponible.

**Ajustes → Apariencia → Intensidad visual** permite elegir Sutil, Equilibrada (predeterminada) o Expresiva. El fondo combina el color dominante con una región de la imagen de distinto color. Al leer la letra se estabiliza el fondo y se refuerza el contraste.

`AudioPulse.swift` conecta `MTAudioProcessingTap` a la pista de AVPlayer. `Spectrum.c` usa Accelerate para calcular transformadas de 1024 muestras, detectar ataques de graves hasta 200 Hz y publicar 16 niveles con marcas de tiempo. Solo se leen muestras decodificadas de la reproducción actual, sin micrófono ni segunda descarga. Las vistas consultan los niveles correspondientes al tiempo de reproducción para compensar la decodificación anticipada. El análisis se desactiva al ocultar la carátula, pausar, abrir la cola o entrar en bajo consumo. En el mando de TV y en fuentes incompatibles con `AVAudioMix` (por ejemplo, HLS) queda el efecto ambiental.

`SoundSettings.swift` guarda los seis niveles de la PWA, presets, normalización adaptativa, fundido y transición sin pausa en el dispositivo. `Spectrum.c` aplica filtros biquad y un ajuste gradual basado en energía RMS a PCM flotante mono o estéreo. El procesamiento de sonido continúa al apagar la visualización. No se mide sonoridad integrada en LUFS. Las fuentes HLS quedan fuera de `audioMix`.

Entre archivos locales, el fundido de 0,5 a 8 segundos usa dos reproductores y se limita por el tiempo restante. Con fundido desactivado se puede precargar la pista siguiente con `AVQueuePlayer`. El formato y los silencios propios del archivo influyen en la continuidad. El streaming y Jam mantienen el cambio convencional. El temporizador solo pausa la reproducción personal y se cancela al entrar en una sala.

## Descargas

Desde 1.12.1, `DashDuration.swift` corrige el doble cómputo de tiempo de ciertos archivos M4A fragmentados. Al abrir la biblioteca, revisa las descargas por cuenta en una tarea de baja prioridad. Verifica la estructura, el índice de segmentos y la longitud de audio de la copia antes de intercambiarla de forma atómica. El comprobante `dash-duration-v1.json` guarda solo los recuentos y evita repetir un recorrido completado. Las descargas nuevas se comprueban antes de guardarlas.

Si una fuente antigua todavía declara casi el doble de lo que figura en la biblioteca, el reproductor ajusta la duración y `forwardPlaybackEndTime` para que el progreso, el bloqueo y las transiciones respeten el final de la pista. La tolerancia al comparar la mitad del tiempo con el catálogo es el menor valor entre 1,5 segundos y el 5 %. Véase [[Cache-y-Rendimiento]] para la corrección en el servidor.

Al pedir una playlist se descartan archivos locales y tareas duplicadas por vídeo. En LAN se consulta la caché mediante `POST /v2/cache` por HTTPS en grupos de hasta 100 y se piden permisos temporales mediante `/v2/tickets` en grupos de hasta cinco. La descarga directa lleva únicamente el permiso de la pista. Los permisos no se guardan en la cola. En remoto se mantiene la autorización de dispositivo. Se priorizan las selecciones manuales y después los archivos en caché. Se limitan a tres las preparaciones simultáneas, incluidos los estados desconocidos. El total de transferencias tiene límites de seis por LAN, cuatro por HTTPS, dos por datos y una o dos en bajo consumo. Los códigos 429 y 503 aplazan el lote con espera progresiva y hasta cuatro reintentos por pista. Un 401 o 403 local permite renovar el permiso una vez.

**Biblioteca → Descargados** muestra el progreso por canción, la velocidad medida y una estimación a partir de tamaños conocidos que puede cambiar mientras se prepara el audio. La pausa suspende las transferencias. La cola pendiente se guarda en `downloads.json` junto al catálogo de la cuenta, sin autorizaciones ni URLs de descarga. Se usa una sesión efímera con la app abierta y una de fondo al salir. Si se agota el tiempo concedido por iOS o cambia la ruta, una pista parcial puede reiniciarse. Los archivos terminados se conservan.

Las filas distinguen espera, progreso conocido, progreso sin tamaño anunciado, verificación, éxito y error. **Biblioteca → Descargados** muestra los porcentajes, permite cancelar antes de la verificación y reintentar errores. El indicador de Biblioteca señala transferencias pendientes. La playlist muestra el total disponible sin conexión y permite reintentar solo los fallos. El primer paquete y los umbrales del 5 al 95 % actualizan cada transferencia por separado; la marca verde requiere que el archivo validado esté guardado.

## Biblioteca y listas de canciones

En Biblioteca, la lupa y el icono verde de Spotify permanecen en la cabecera. El botón **+** de la fila de ordenación crea una playlist. En cada canción, el corazón permite cambiar Favoritas y **…** abre el resto de acciones. Tocar la pista activa pausa o reanuda sin reconstruir la cola; en una Jam sincronizada el invitado conserva el acceso a la sala.

En una playlist, el icono de lista con marcas permite seleccionar varias canciones. La barra inferior ofrece reproducción y cola locales, y descarga de pistas pendientes. El orden de reproducción sigue el de la playlist filtrada. Al desplazarse, la cabecera compacta mantiene el título y el acceso a selección. `MusicTabs` reserva la altura efectiva de las pestañas y el minirreproductor, con 12 puntos de separación adicionales y margen al final de las listas.

Para cambiar el orden de una playlist, incluida **Favoritas**, mantén pulsada una canción y arrástrala o toca **Ordenar canciones** (↑↓) para mostrar los tiradores de iOS. En **… → Mover en la playlist** puedes llevarla directamente al principio o al final. VoiceOver ofrece acciones para subir o bajar una posición. Termina la selección múltiple y borra el filtro de búsqueda para poder ordenar.

El orden nuevo se aplica al volver a reproducir la playlist. La cola que ya está sonando se conserva. Cada movimiento requiere conexión: `Catalog` actualiza la vista de inmediato y `Client` compara las posiciones con las de la cuenta antes de enviar una escritura por lote a `playlist_tracks`, con la misma clave `playlist_id,track_id` que la PWA. Si falla, se restaura la vista anterior. La comprobación y la escritura son peticiones separadas; un cambio simultáneo entre ambas puede requerir actualizar Biblioteca.

Desliza desde el borde izquierdo hacia la derecha para volver desde una playlist, un artista, un álbum o la actividad. En registro y recuperación el gesto vuelve al inicio de sesión y borra la contraseña. Las hojas de cola, importación y envío muestran un tirador para cerrarlas hacia abajo. El guardado y el envío conservan su protección contra cierres involuntarios.

`testLongPlaylistAndBottomClearance` y `testSelectionKeepsOriginalOrderAndLastRowAccessible` comprueban con 24 pistas locales la posición y el acceso a la última fila sin reproductor, cuando aparece y durante la selección múltiple en tema claro.

## Spotify y álbumes

En **Biblioteca → icono de Spotify**, pegar un enlace público de `open.spotify.com/playlist/…` o una URI `spotify:playlist:…`. El iPhone envía al servidor el enlace sin parámetros de seguimiento. El servicio `/spotify/playlist` lee la vista pública (hasta 100 canciones). Las playlists privadas requieren una futura integración OAuth.

La vista previa busca hasta dos canciones simultáneamente mediante `/yt/search`. Se priorizan canales Topic y se conservan los nombres de Spotify para pistas nuevas. Las coincidencias son aproximadas. Se puede cancelar la búsqueda, reintentar las pendientes y desmarcar canciones antes de guardar. La barra fija cuenta las pistas elegidas sin repetir vídeos. Solo **Guardar playlist** inicia las escrituras. Si se interrumpen, pueden quedar canciones guardadas; al reintentar en ese iPhone se reutiliza el identificador de la copia pendiente.

En **Artistas**, abrir un álbum para escucharlo o guardarlo como playlist. **Guardar discografía** pide confirmación y procesa en serie los álbumes disponibles. Se omiten playlists con el mismo nombre «Artista – Álbum». Salir del perfil cancela la operación pendiente y conserva los álbumes guardados.

## Racha y celebraciones

`ListeningMeter` registra una escucha al alcanzar 30 segundos o el 30 % de la pista, lo que ocurra primero. Excluye los saltos manuales. `StreakStore` evita repetir la misma pista durante 60 segundos y guarda los eventos pendientes en `activity.json` por cuenta. Cada reintento conserva el UUID y la hora original. Las estadísticas de «Este mes» suman los segundos registrados de los últimos 30 días entre los 500 eventos más recientes. En iOS cada evento guarda el tiempo alcanzado al cruzar el umbral; la cifra no incluye el resto de esa reproducción.

Supabase calcula la [[Racha]] al insertar en `play_history`. El iPhone consulta `user_streaks`, la zona del perfil, los trofeos y `get_streak_repair_offer` al activarse, al actualizar y después de sincronizar. Comprueba si hay escuchas del día local para distinguir una subida tardía de una escucha de hoy. Sin conexión muestra una estimación con la cola pendiente. El botón Recuperar requiere confirmar el coste y vuelve a comprobar la oferta antes de llamar a `repair_streak`.

Inicio → **Tu actividad** permite ver el récord y repetir las animaciones de los trofeos obtenidos. Los logros nuevos tienen prioridad. Al iniciar, si ya hay trofeos, puede aparecer uno de bienvenida cada 24 horas por cuenta en ese iPhone. El aviso diario requiere una escucha del día y dura siete segundos. Se respeta `last_daily_celebrated_date` del servidor; como `user_streaks` solo permite lectura al cliente, el acuse del iPhone queda en el dispositivo y el aviso podría repetirse en otro. No hay suscripción en tiempo real.

## Amigos y música compartida

En **Amigos → Buscar**, confirmar un prefijo de usuario o un correo exacto para consultar `search-users`. El servicio de correo busca en la página de usuarios que devuelve `listUsers()`; una cuenta fuera de esa página puede no aparecer. Se puede usar su `@usuario`. Las solicitudes se envían y responden mediante `send-friend-request` y `respond-friend-request`. Rechazar, retirar una solicitud enviada o eliminar una amistad requiere confirmación. La retirada solo afecta a una fila propia pendiente y la eliminación solo a una amistad aceptada.

El contador se consulta al volver a primer plano. Al abrir o refrescar Amigos, se consultan `friend_changes`, `friendships`, `presence`, los últimos 50 elementos de `shared_items` y los perfiles correspondientes. En **Compartido** se puede reproducir, marcar como leído o guardar. Las canciones recibidas conservan el identificador temporal `yt:` hasta guardarlas. Al copiar una playlist se reutilizan canciones ya guardadas, se omiten repeticiones del mismo vídeo y se conserva el orden. Si se corta la transferencia pueden quedar canciones guardadas. Se conserva un identificador de importación por cuenta y envío para reanudar la misma copia en ese iPhone.

Desde **… → Compartir con amigos**, elegir uno o varios destinatarios y, si se desea, escribir un mensaje de hasta 280 unidades UTF-16. `send-share` valida cada amistad. Las playlists incluyen una copia de las pistas con identificador de YouTube. Se informa cuántas se pueden enviar. Los destinatarios confirmados quedan deshabilitados durante ese envío. Las operaciones sociales requieren conexión.

## Actividad en vivo y Jam

`LiveChannel.swift` usa `URLSessionWebSocketTask` con el protocolo JSON de Phoenix v1, renovación del token, latidos y reconexión. `LiveSocial.swift` escucha cambios de presencia, perfil propio, amistades, envíos, invitaciones y notificaciones. Al volver al primer plano actualiza los datos por REST. **Amigos → Actividad** muestra las últimas 50 notificaciones y permite marcar las visibles como leídas. Las invitaciones a Jam aparecen en **Solicitudes**.

### Notificaciones de Apple

El perfil personal usado para la compilación 11 carece de `aps-environment`. `project.yml` genera la app con avisos internos y mando de TV. La integración remota está desactivada y requiere estos pasos antes de una prueba real:

1. Habilitar Push Notifications para `org.ritmiq.ios` con un equipo compatible. Generar un perfil con `aps-environment` y una clave de proveedor APNs. La extensión del mando conserva su propio perfil.
2. Aplicar `20261223000000_ios_push.sql`. Desplegar `send-push-notification` con `apns.ts` y `streak-reminder`. Configurar `APNS_TEAM_ID`, `APNS_KEY_ID` y `APNS_PRIVATE_KEY` solo en los secretos del servidor. Activar `APNS_ENABLED=true` tras verificar la configuración. Mantener el acceso a la función de envío restringido al servicio.
3. Generar con `xcodegen generate --spec project-apns.yml`. La variante usa `development` para el entorno de pruebas; para distribución definir `RITMIQ_APNS_ENVIRONMENT=production`. Verificar que la firma y `RitmiqPushEnvironment` coincidan.
4. Activar los avisos en **Ajustes**. `PushRegistration.swift` solicita permiso y registra el token con `set_ios_push`. La baja se intenta al desactivar los avisos o cerrar la sesión. Las alertas omiten mensajes, nombres y códigos de Jam. Probar alta, cambio de cuenta, recepción con la aplicación cerrada y baja con dispositivos autorizados.

La presencia solo se publica con el perfil cargado, `show_activity` activo y una pista en reproducción en primer plano. Se actualiza cada 30 segundos y caduca a los dos minutos si se pierde la conexión. La eliminación filtra por cuenta y vencimiento para conservar actualizaciones más recientes de otros dispositivos.

En **Amigos → Jam** se puede crear una sesión sincronizada o de altavoz, o unirse con seis caracteres o con un enlace de `ritmiq.app/jam/`. El anfitrión comparte el enlace, invita amigos y puede reproducir o retirar sugerencias. El menú de las canciones permite sugerir una pista. El canal `jam:<id>` intercambia `prepare`, `ready`, `start`, `control` y `speaker-state` con la PWA. El invitado en modo sincronizado conserva su cola personal en pausa hasta salir. En modo altavoz solo reproduce el anfitrión. Si el mando y la TV usan la misma cuenta, el mando conserva la fila de anfitrión de la TV.

Las sesiones usan el canal público de la PWA. El código facilita la entrada y no garantiza privacidad. Los mensajes de control por broadcast no autentican individualmente al emisor. En modo altavoz, otros clientes del canal pueden controlar el audio. Usar con participantes de confianza y finalizar la sala al terminar. La visibilidad de la actividad entre amigos es independiente de la música compartida en una Jam.

### Gestión de la sala

Las herramientas de administración aparecen en el dispositivo anfitrión. Si la TV creó la sala, el iPhone conserva el papel de mando aunque utilice la misma cuenta.

- **Personas → … → Transferir control**: el servidor cambia el anfitrión y ambos roles mediante `jam_transfer_host`. En modo sincronizado el iPhone mantiene la pista actual. Si un mando de iPhone se convierte en altavoz, queda en pausa hasta que se pulse reproducir.
- **Personas → … → Expulsar de la Jam**: registra el veto en `jam_bans` y retira al usuario de `jam_participants`. Si falla la segunda petición, se indica que hay que comprobar de nuevo la lista. El veto bloquea la reincorporación con el código actual. El canal público sigue teniendo las limitaciones descritas arriba.
- **Cambiar código** (flechas junto al código): invalida el enlace anterior, conserva a los participantes y limpia los vetos mediante el trigger de Supabase. Se cancelan las invitaciones pendientes enviadas por el anfitrión actual con el código anterior.
- **Cola → …** permite subir, bajar, mover al principio, mover al final o retirar una sugerencia. `JamManagement.swift` calcula posiciones intermedias, comprueba la posición anterior al guardar y actualiza la lista ante cambios simultáneos. Si hay posiciones empatadas, la operación puede requerir varias escrituras.

### Mando de TV desde iPhone

Con Ritmiq abierto en la TV, ir a **Amigos → Jam → Conectar a mi TV**. Igual que `findMySpeakers()` en la PWA, la app busca sesiones de altavoz de la misma cuenta con actividad en los últimos tres minutos. Descarta las creadas en este iPhone y vuelve a comprobar la sesión al conectar. La lista se actualiza cada 15 segundos mientras el panel está abierto. La detección requiere conexión a internet y funciona incluso en redes distintas. Para otra cuenta, usar **Unirme** con el código de la TV.

El minirreproductor, el reproductor ampliado y `MPNowPlayingInfoCenter` reflejan la música de la TV. El icono de TV abre la sala. El iPhone envía las órdenes a `jam:<id>` y toma como referencia los mensajes `speaker-state` del altavoz. Mientras actúa como mando, conserva la cola personal en pausa y evita registrar escuchas o publicar actividad duplicada. Al salir restaura la cola y la posición local.

Al conectar la TV con la app abierta, Ritmiq inicia una **Actividad en vivo**. En la pantalla bloqueada aparece «Ritmiq · TV» con título, artista y botones de anterior, pausa o reproducción y siguiente. La primera vez, pulsar **Permitir** cuando iOS pregunte si se permiten actividades de Ritmiq. Si están desactivadas, entrar en **Ajustes → Apps → Ritmiq → Actividades en vivo**. Tras descartar la tarjeta, se puede recuperar desde la sala con **Mostrar mando en la pantalla bloqueada**. Como alternativa, se puede activar un aviso local y mantenerlo pulsado para ver los botones.

`TVLiveControls.swift` gestiona el ciclo de vida de ActivityKit y actualiza la tarjeta cuando cambia la canción o el estado de reproducción. La extensión `RitmiqJam` comparte los tipos de `JamActivity/` con la app. Cada `LiveActivityIntent` se procesa en la app, comprueba el identificador aleatorio de la conexión y envía la orden por HTTPS aunque el WebSocket esté suspendido. La extensión no recibe credenciales ni el código de la sala. La tarjeta se retira al salir de la Jam. Si iOS suspende la app, los cambios iniciados en la TV pueden tardar en reflejarse hasta que la app reciba el siguiente `speaker-state`. Si el proceso termina, hay que reconectar. Los botones locales no requieren APNs.

## Verificación

`DownloadQueueTests.swift` cubre prioridad, límites, pausa, velocidad, cambio de Wi-Fi a datos y separación de credenciales mediante transporte aislado. `testDownloadBatchOverLoopback` usa un servidor HTTP en el simulador con M4A generado, caché mixta y pistas duplicadas. Para medir el rendimiento real, comparar el mismo conjunto de archivos ya disponibles en el servidor por red local y remota. Registrar por separado latencia, espera hasta el primer byte y velocidad sostenida. La latencia de `/health` no equivale a la velocidad de transferencia.

La prueba opcional `testHomeNetworkWhenRequested` requiere `RITMIQ_TEST_HOME=1` en el simulador dentro de la red doméstica. Comprueba la selección de rutas mediante `/health`. `testDirectRouteSkipsCredentialsAndReactsToNetworkChanges` usa un transporte simulado para verificar la consulta de caché, los permisos por HTTPS y la URL LAN.

`PreferenceTests.swift` simula el pareo y el cambio de servidor, comprueba cabeceras y restricciones de red, edición del perfil, paginación de actividad y borrado por cuenta. `testNativePreferences` recorre los ajustes de la sesión local. Para validar con un ordenador real, buscarlo desde **Servidor de reproducción** en una red de confianza, cotejar el PIN, probar los tres modos y consultar el origen en **Diagnóstico**. La verificación física requiere autorización del dueño del ordenador.

`testEqualizerChangesDecodedAudioWithoutVisibleArtwork` conecta el procesador antes de mostrar el visualizador y compara la señal de 2,4 kHz con la de referencia, deshaciendo la compresión logarítmica de las barras. `testQueueTransitionsAndSleep` comprueba el avance de la cola y la pausa por temporizador. La medición de continuidad a nivel de muestra y las pruebas de audio durante el bloqueo siguen pendientes en el dispositivo.

`PlayerExperienceTests.swift` genera un M4A estéreo con graves, agudos y silencio. Prueba AVPlayer en el simulador con el archivo y con un servidor HTTP de bucle local que admite rangos. Las pruebas de interfaz usan carátulas, versos y estados de transferencia simulados para comprobar gestos, centrado en ambos temas, lectura manual, saltos, accesibilidad y cancelación. Queda por comprobar el consumo sostenido y el comportamiento con el servidor de producción en el iPhone.

`cargo test --locked --manifest-path crates/ritmiq-playback/Cargo.toml` funciona en Linux. Con Swift instalado, `bash apps/ios/check-bridge.sh` comprueba la sintaxis y enlaza el motor Rust con los modelos y la cola en Swift. No ejecuta los servicios de iOS. `.github/workflows/ios.yml` compila sin firma y ejecuta XCTest en macOS.

`NavigationTests.swift` recorre las cinco pestañas en modo de prueba, captura pantallas, cambia el tema, crea una playlist y comprueba la navegación de acceso sin enviar formularios. `PlaybackTests.swift` incluye casos de historial, saludo, recomendaciones, letras, descargas y cola.

`MotionTests.swift` comprueba la política de movimiento, las pausas del vinilo y la interpolación del progreso. En simulador, `-ritmiq-reduce-motion-test` permite probar los controles con el movimiento reducido sin cambiar los ajustes del sistema. `testRepeatedPlayerPresentation` mide CPU y memoria al abrir el reproductor, avanzar una pista y cerrarlo. Para evaluar batería, respuesta háptica y fluidez con ProMotion hace falta el dispositivo físico.

`StreakTests.swift` cubre umbrales, pausas, saltos, duplicados, cambios de hora y de día, subida tardía, recuperación y prioridad de avisos. En simulador, `NavigationTests.swift` comprueba la primera escucha local y, con `-ritmiq-streak-test`, una racha ficticia de ocho días con trofeos. Para validar con una cuenta autorizada, comparar el día y el récord con la PWA, escuchar una descarga en modo avión y comprobar el historial al recuperar conexión. Evitar gastar intentos de recuperación en pruebas.

`SocialTests.swift` comprueba las peticiones mediante un transporte local de `URLSession`, sin credenciales de producción. En simulador `-ritmiq-demo-test -ritmiq-social-test` habilita amigos ficticios en la sesión de prueba. `testSocialDemoOnly` recorre solicitudes, búsqueda, copia de playlist y selección de destinatarios. Falta validar el intercambio entre dos cuentas autorizadas.

`LiveTests.swift` usa un WebSocket de bucle local para verificar la apertura del canal, un cambio de datos y el intercambio de mensajes de coordinación. También prueba privacidad, códigos, mensajes atrasados, REST simulado y el mando con la cuenta del anfitrión. `testJamAndNotificationsDemoOnly` recorre los avisos y la sala local. Sigue pendiente medir desfase y reconexión con audio real entre iPhone y PWA o TV, y comprobar el comportamiento al bloquear la pantalla.

`testTVRemoteDemoOnly` usa un altavoz simulado y prueba detección, minirreproductor, pausa, vista ampliada y salida. Las pruebas unitarias verifican el filtro de cuenta y caducidad, los metadatos de iOS, el envío HTTP con transporte aislado y la restauración de la cola. En una TV real, comprobar la pausa desde el minirreproductor y desde el bloqueo tras un minuto en segundo plano, la reanudación, los cambios de pista desde la TV y el regreso a la cola personal.

En iPhone, reproducir «Primer pulso», bloquear, cambiar de pista con auriculares y desconectarlos. Comprobar pausa, reanudación, interrupciones y restauración. Repetir con una cuenta autorizada durante 30 minutos por Wi-Fi y datos. Descargar una playlist, activar modo avión, volver a iniciar y escuchar desde Biblioteca → Descargados. Las descargas previas de la PWA permanecen en el navegador.

`testTVLiveActivity` despliega el centro de notificaciones del simulador, interactúa con la tarjeta de WidgetKit y comprueba la pausa, reanudación, siguiente, anterior y retirada de la tarjeta al salir. El altavoz es simulado; la comprobación física requiere una TV encendida y el iPhone bloqueado.

`JamManagementTests.swift` comprueba permisos, cambios de rol, orden con empates, escrituras REST aisladas y conservación de la cola personal. `testJamHostDemoOnly` utiliza `-ritmiq-host-test` con dos invitados ficticios. Falta verificar el traspaso entre dispositivos con cuentas reales autorizadas.

`DiscoveryTests.swift` cubre enlaces de Spotify, selección de vídeos, pérdida de una fuente de recomendaciones, llamadas HTTP aisladas y progreso de descarga. Con 10 000 paquetes de prueba se generan 20 actualizaciones de progreso. Se reutilizan hasta 128 colores de portada y se suspende el contador del mando en pausa o fuera de primer plano. Sigue pendiente medir batería y memoria en uso prolongado en el iPhone. `testMusicImportAndArtistDemoOnly` recorre la importación y el guardado de un álbum con datos locales. `apns_test.ts` usa un transporte simulado.

## Notas / Changelog

- 2027-01-01 — 1.13.1 (20). La cola obtiene permisos por HTTPS para las descargas LAN y reintenta 429 y 503 sin cambiar de ruta. Compilada en la Mac mini con Xcode 26.6 y firmada junto a la extensión Jam. En el simulador iOS 26.5 pasaron 63 pruebas de RitmiqTests; se omitió la prueba opcional de red doméstica. Se verificaron instalación por Wi-Fi, conservación del inventario de audio, arranque en el iPhone y registro en el agente de renovación. Queda por medir un lote real desde el teléfono.

- 2026-12-31 — En código: el cliente consulta /v2/music por HTTPS y ReplayCache puede conservar 2 GiB de archivos temporales autorizados durante 7 días. La compilación con Xcode y la validación en iPhone quedan pendientes.
- 2026-12-30: 1.13.0 (19). Ficha de artista, carrusel, editor, revisión previa y permisos de catálogo. Pruebas en `MusicMetadataTests` y `testArtistPanelAndSongEditor`.
- 2026-12-30: validada la emisión de ambos perfiles con el iPhone registrado como destino explícito de `xcodebuild`.
- 2026-12-30: renovación de firma para la app y Jam, comprobación del transporte y prueba remota con Tailscale.
- 2026-12-23: versión 1.12.1, corrección del tiempo duplicado de M4A DASH en el servidor y en descargas locales.
- 2026-12-23: versión 1.12.0, conexión doméstica directa y descargas con prioridad por caché, pausa y estimación de tiempo.
- 2026-12-23: versión 1.11.0, Ajustes nativos, perfil, servidores, almacenamiento, diagnóstico, períodos de actividad, ecualización, normalización y transiciones locales.
- 2026-12-23: versión 1.10.0, orden manual sincronizado, cabeceras translúcidas y navegación desde el borde.
- 2026-12-23: versión 1.9.0, gestos de carátula, karaoke sincronizado, fondo ambiental, pulso reactivo al audio y estados de descarga.
- 2026-12-23: versión 1.8.0, transiciones nativas, vinilo, halo y barras de reproducción. Se incorporó el icono de flecha que faltaba en «Conectar a mi TV».
- 2026-12-23: versión 1.7.1, icono de Spotify de la PWA, selección de canciones, Favoritas en cada fila y espacio reservado para los controles inferiores.
- 2026-12-23: versión 1.7.0, importación pública de Spotify, artistas y discografía, recomendaciones híbridas, mejoras de rendimiento y preparación de APNs.
- 2026-12-23: versión 1.6.0, transferencia de control, expulsión, cambio de código y orden de la cola compartida.
- 2026-12-23: versión 1.5.2, mando interactivo de Jam en la pantalla bloqueada mediante ActivityKit, WidgetKit y App Intents.
- 2026-12-23: versión 1.5.1, detección de TV de la cuenta, reproductor remoto y controles de bloqueo.
- 2026-12-23: versión 1.5, actividad en vivo, avisos internos, Jam sincronizada y modo altavoz.
- 2026-12-23: versión 1.4, búsqueda de personas, solicitudes de amistad, envío y recepción de canciones y playlists.
- 2026-12-23: versión 1.3.1, bordes y resplandor de las tarjetas de escucha y día cumplido.
- 2026-12-23: versión 1.3, registro de escuchas, cola de sincronización, racha, recuperación manual y avisos animados de bienvenida, días y horas.
- 2026-12-23: versión 1.2, estructura móvil de la PWA, temas, reproductor, perfiles, historial, letras y navegación de acceso. Comparación de capturas con datos de prueba en iPhone 13 Pro Max simulado. Pendiente comprobar los servicios con una sesión real.
- 2026-12-22: versión 1.1, navegación nativa, búsqueda remota, gestión de playlists y cola, persistencia y pruebas de interfaz en simulador.
- 2026-12-22: primera integración nativa.
