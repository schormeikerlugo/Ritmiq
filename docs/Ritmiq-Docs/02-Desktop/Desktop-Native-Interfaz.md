---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2027-01-01
archivo: apps/desktop-native/src/shell/access.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/examples/sync.rs
  - apps/desktop-native/scripts/check-motion.py
  - apps/desktop-native/src/activity.css
  - apps/desktop-native/src/activity.rs
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/src/shell/desktop.css
  - apps/desktop-native/src/shell/controls.css
  - apps/desktop-native/src/shell/experience.css
  - apps/desktop-native/src/shell/cortex.rs
  - apps/desktop-native/scripts/headless.py
  - apps/desktop-native/examples/shell.rs
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/art.rs
  - apps/desktop-native/src/shell/art/cache.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/jam.rs
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/remote.rs
  - apps/desktop-native/src/shell/social.rs
  - apps/desktop-native/src/shell/stats.rs
  - apps/desktop-native/src/shell/sync.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/README.md
tags: [desktop, rust, gtk4, estilos, animacion]
---

# Ritmiq Native — revisión de interfaz de escritorio

Revisiones 2.0.0-alpha.9 a alpha.12 posteriores a [[Desktop-Native-Rendimiento]]. Referencia: [[Desktop-Referencia-Visual]]. La UI usa GTK4, las familias y los iconos de [[Desktop-Native-Diseno]]. El cliente Electron y la interfaz compartida se mantienen intactos.

## Alcance del análisis

El inventario de Electron comprende 13 rutas, 111 componentes, 89 módulos CSS, 69 variables de tema y 93 iconos. Se revisaron las 93 hojas de estilo de packages/ui/src, incluidas las globales. En conjunto contienen 139 declaraciones de keyframes; varias se repiten entre módulos y otras corresponden a móvil, TV o celebraciones sin vista nativa. El número de declaraciones no mide la paridad. Se contrastaron escenas en ambos temas, controles, estados de puntero, tiempos, curvas de aceleración y excepciones de movimiento reducido.

## Correspondencia con Electron

| Referencia | Implementación GTK |
| --- | --- |
| AuthScreen, AuthCard, AuthHero | `Shell::login_page` oculta navegación y reproductor en el acceso. El panel de marca ocupa 45 % por debajo de 1024 px y 50 % en pantallas mayores. El formulario mide 420 px y permite desplazamiento vertical. Se mantienen Recordarme y el modo local. |
| SignInView, SignUpView, ForgotPasswordView | Correo, iconos, contraseña visible bajo demanda, foco, validación y mensajes de estado. `Api::register` y `Api::recovery` actúan al enviar el formulario. La verificación y recuperación continúan por correo. El formulario nativo no reproduce enlaces legales vacíos. |
| Sidebar, TopBar y Home | Menú con avatar, saludo según la hora local y el perfil, seis accesos rápidos, actividad y estantes con portadas. Los datos de prueba quedan en los recorridos aislados. Continúa escuchando filtra en el historial disponible los últimos 30 días, desde 30 s hasta menos del 80 % de duración. |
| TrackCard y PlaylistView | Botones de reproducción directa, énfasis al pasar el ratón, indicador animado de la pista activa, color de cabecera según los tonos de la portada y pausa de la lista. |
| Player, QueuePanel y NowPlaying | Giro del disco en 16 s, foco del progreso, aviso de preparación, corazón, entradas de panel y atenuación de canciones anteriores. Imágenes de artista desde Cortex. |
| FriendsView, ShareToFriendModal, JamModal y ShortcutsHelp | Lista de contactos, presencia, pestaña Actividad, invitación a Jam y diálogos superpuestos con cierre mediante botón, fondo o Esc. Se mantiene la lógica de [[Desktop-Native-Social]]. |
| SettingsView y EqCurve | Secciones centradas, tarjeta de cuenta, controles de tema y movimiento, interruptores, curva de seis bandas y gestión de almacenamiento. |
| StatsView y ActivityHeatmap | Resumen del período, reproducciones, minutos, pistas, artistas, días activos y mapa de actividad por fecha en la zona del perfil. El mapa corresponde al intervalo seleccionado. |

## Controles de alpha.11

`theme::install` registra los selectores de Ritmiq con prioridad USER + 1. `controls.css` separa los estados de reposo, selección, foco y puntero. Los botones de reproducción rápida miden 24 px en el lateral y 30 px en los accesos de Inicio. El avatar de 36 px se recorta en círculo, con el indicador de conexión superpuesto. Abrir archivos se encuentra en el menú de la cuenta o en la barra superior del perfil local; Ctrl+O funciona en ambos.

Las playlists con la misma prioridad usan la fecha de creación ascendente y el identificador como desempate estable. La combinación de cambios preserva la reorganización manual pendiente.

## Imágenes y movimiento

La caché de imágenes limita las descargas a tres tareas simultáneas. Acepta imágenes de Cortex, las rutas de avatars y playlist-covers en el origen HTTPS configurado y las portadas HTTPS de Apple, Deezer, Spotify y Last.fm. Para pistas se admite también la miniatura de i.ytimg.com generada a partir del identificador validado. No sigue redirecciones ni adjunta la sesión a esas solicitudes. Los datos se limitan a 2 MiB por imagen y se decodifican a un máximo de 640 px en segundo plano. Se conservan hasta 80 texturas por ventana. Las miniaturas de playlist se conservan en la base de comparación de [[Desktop-Native-Sincronizacion]].

`Artwork::resolve` agrupa hasta 100 solicitudes y deduplica identificadores antes de consultar `Session::track_art`. La comprobación de salud de Cortex se conserva un minuto. `Request::sources` prioriza la portada personalizada, luego la LAN, las coincidencias de catálogo y la miniatura del vídeo. En pistas editadas se omite la LAN y se exige que el título y el artista coincidan para usar la portada del índice. Las imágenes se recortan al centro. Se priorizan avatares y se permite reintentar un fallo tras un minuto al volver a mostrar la vista.

El acceso reproduce las 56 barras y sus fases deterministas. El fondo se calcula una vez como textura. El reloj de GTK limita los repintados de la onda a unos 30 por segundo en GPU y 12 en Cairo. La deriva de fondo dura 22 s en GPU. La entrada del logotipo dura 600 ms, la del texto 700 ms y la del formulario 220 ms. Se reutilizan las curvas y duraciones de tokens.css. Los controles cambian de estado en 120–220 ms. El movimiento respeta las preferencias del sistema y la aplicación.

Los brillos naranja y morado de Inicio permanecen visibles. Para evitar repintados permanentes a 144 Hz, las partículas y pulsos se activan al entrar, enfocar o pasar el puntero por las tarjetas y descansan tras 5,6 s. Cairo evita las animaciones continuas más costosas de los botones y el fondo de los diálogos. Las fotografías, los fondos y el texto pueden variar según el contenido y el renderizador.

## Validación de alpha.11

- En Arch y Fedora pasaron 45 pruebas ordinarias y el recorrido de cuenta ficticia con el CSS de cada equipo. En Fedora se probaron además 934×1000 y 1680×680.
- Arch: 40 escenas y 12 cambios de disposición con Wallbash y con la configuración predeterminada. Las zonas de barra lateral, cabecera y reproductor coincidieron en las 40 escenas. En 20 capturas cambió la intensidad del texto de ayuda del filtro de playlists.
- En Wayland aislado se comprobó el movimiento de la llama y las notas, el resplandor de los controles y la ausencia de cambios entre dos capturas con movimiento reducido. Se probaron 32 imágenes públicas con GTK: 28 portadas de playlist, tres de Cortex y una miniatura de vídeo. Las muestras del repositorio son ficticias.
- Muestra de siete segundos tras el arranque en Arch: 0 % de un núcleo y 59,8 MiB PSS en la demostración con Cairo; 0,14 % y 207,1 MiB PSS con la ventana de la cuenta en Hyprland. El coste de la sesión real supera el objetivo de memoria en reposo.

## Validación de alpha.9

- Arch y Fedora: 37 pruebas normales y recorrido GTK de cuenta ficticia. Las pruebas de registro y recuperación usan HTTP local sin enviar correos. Entre sistemas, 12 de 16 capturas de acceso y cuenta coincidieron píxel por píxel. Las restantes difirieron en el cursor de entrada o una pequeña región de texto.
- Arch: 40 escenas de ventana, 12 cambios de disposición, 46 del catálogo y ocho formatos de audio sintético. Se conservan las cinco zonas principales de Inicio en los diez casos de geometría. El recorrido de la fase 8 coincide en 46/46 imágenes del catálogo y 30/40 de ventana; cambiaron búsqueda y ajustes. Las muestras se encuentran en apps/desktop-native/samples/.
- `scripts/check-motion.py` compara dos fotogramas de la onda solo en Wayland aislado. Se observó movimiento normal y cero píxeles distintos con movimiento reducido. La prueba de reproducción con playlist y FLAC en Arch dio 54,38 MiB PSS y 2,45 % de un núcleo en Cairo. No equivale al coste de una sesión interactiva en GPU.
- Quedan diferencias frente a Electron: los efectos de hitos, notificaciones especiales, tutorial, visualizador y flujos todavía no implementados en GTK no están cubiertos. La composición del acceso conserva las opciones del cliente nativo. No se realizaron operaciones de escritura sobre cuentas reales durante los ensayos.

## Orientación y transiciones de alpha.12

`art::square_pixels` aplica la orientación EXIF del Pixbuf antes del recorte cuadrado y la creación de la textura. La textura de píxeles por sí sola pierde esta información. Se comprueban las ocho orientaciones y el caso sin etiqueta. El cambio no altera los archivos originales.

`Shell::transition_page` sustituye la animación CSS sobre el viewport de la página nueva por un fundido de la vista anterior. El ejemplo shell con --interaction comprueba que la playlist ya está montada, que la capa no intercepta el puntero y que su opacidad disminuye hasta retirarla. Se ensayan también navegación consecutiva y movimiento reducido. Véase [[Desktop-Native-Ventana]].

En Arch se verificaron las tres propiedades de opacidad tras reabrir el ejecutable y se comprobaron las superficies uniformes de la barra y el fondo. El recorrido con movimiento reducido completó 40 escenas y 12 cambios de disposición. Solo cambiaron cuatro capturas de Ajustes, en el número de versión.

## Imágenes persistentes en Beta.12

`art/cache.rs` guarda una base artwork.sqlite3 por perfil bajo XDG_CACHE_HOME/ritmiq-native/artwork. Se consulta antes de pedir la identificación de una pista, la disponibilidad de Cortex o una nueva imagen. Las referencias enlazan con los datos codificados por contenido. El formato preferido es WebP, con PNG de respaldo. Se generan tamaños de 96, 320 y 640 px según la vista. Las claves de canciones incluyen la portada personalizada y la corrección de título y artista. Las imágenes incrustadas se invalidan por tamaño y modificación del archivo.

Las portadas habituales se revalidan tras 90 días y las miniaturas de vídeo tras un día. Al renovar se puede seguir mostrando la versión anterior. La optimización conserva las referencias fijadas de descargas y descarta las imágenes de menor uso cuando se supera el objetivo de espacio. En Ajustes se puede preparar la biblioteca descargada en lotes de 20 y borrar la caché de forma explícita. Los archivos de audio se mantienen fuera de esta base.

## Notas / Changelog

- 2027-01-01 — Beta.39: el indicador muestra pistas procesadas y activas, y la ruta, velocidad y progreso de una pista en curso. Distingue espera de permisos, caché, preparación y reintento.

- 2026-12-31 — Beta.38. La barra muestra Mando de TV, el título y el progreso recibidos. Reproducción, pausa, salto, posición y volumen controlan el televisor desde la barra, Jam y el teclado.

- 2026-12-31 — Nuevo indicador de ruta junto al avatar y panel de transferencia con progreso, tamaño, velocidad media y estimación por pista. La acción Cancelar permanece separada.

- 2026-12-31 — Almacenamiento muestra y elimina audio temporal separado de descargas personales, con un máximo de 5 GiB y 7 días por perfil.

- 2026-12-31 — El dibujo de la onda de acceso en Cairo descansa tras 2,4 s; en GPU conserva su animación. Las carátulas habituales se renuevan tras 90 días. Cuenta de YouTube permite elegir el llavero local o Cortex por HTTPS. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.8–12: almacenamiento en disco, preparación sin conexión, tamaños adaptados y controles de caché. ADR-071.

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. Desplegable con historial, cinco pestañas y alternativas agrupadas por grabación.

- 2026-12-31 — Alpha.19 a beta.1: Ajustes incorpora servidor, diagnóstico, caché y dispositivos. Las imágenes de tamaño pequeño se reducen a un máximo de 112 px. ADR-069.

- 2026-12-31 — Alpha.14–18: Inicio incluye recomendaciones y artistas. Se amplían el buscador y los menús de publicación y portada. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.12: orientación EXIF de avatares y portadas, fondo opaco de Hyprland y fundido de 160 ms en la navegación.

- 2026-12-31 — 2.0.0-alpha.11: aislamiento de estilos GTK, ajustes de navegación y reproducción, portadas con respaldo y efectos de actividad. ADR-065.

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. La guía, los trofeos, los avisos especiales y el visualizador pendientes de alpha.9 se integran en esta revisión.

- 2026-12-31 — 2.0.0-alpha.9: revisión visual de acceso, Inicio, controles de música, diálogos, perfil, actividad y ajustes.
