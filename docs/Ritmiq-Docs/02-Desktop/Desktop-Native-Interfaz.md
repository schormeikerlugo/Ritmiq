---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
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
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/art.rs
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

Revisión de 2.0.0-alpha.9 posterior a [[Desktop-Native-Rendimiento]]. Referencia: [[Desktop-Referencia-Visual]]. La UI usa GTK4, las familias y los iconos de [[Desktop-Native-Diseno]]. El cliente Electron y la interfaz compartida se mantienen intactos.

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

## Imágenes y movimiento

La caché de imágenes limita las descargas a tres tareas simultáneas. Acepta imágenes públicas desde Cortex y las rutas de avatars y playlist-covers en el origen HTTPS configurado. No sigue redirecciones ni adjunta la sesión a esas solicitudes. Los datos se limitan a 2 MiB por imagen y se decodifican a un máximo de 300 px en segundo plano. La caché contiene hasta 80 texturas por ventana. Las miniaturas de playlist se conservan en la base de comparación de [[Desktop-Native-Sincronizacion]].

El acceso reproduce las 56 barras y sus fases deterministas. El fondo se calcula una vez como textura. El reloj de GTK limita los repintados de la onda a unos 30 por segundo en GPU y 12 en Cairo. La deriva de fondo dura 22 s en GPU. La entrada del logotipo dura 600 ms, la del texto 700 ms y la del formulario 220 ms. Se reutilizan las curvas y duraciones de tokens.css. Los controles cambian de estado en 120–220 ms. El movimiento respeta las preferencias del sistema y la aplicación.

Los brillos naranja y morado de Inicio permanecen visibles. Para evitar repintados permanentes a 144 Hz, las partículas y pulsos se activan al entrar, enfocar o pasar el puntero por las tarjetas y descansan tras 5,6 s. Cairo evita las animaciones continuas más costosas de los botones y el fondo de los diálogos. Las fotografías, los fondos y el texto pueden variar según el contenido y el renderizador.

## Validación

- Arch y Fedora: 37 pruebas normales y recorrido GTK de cuenta ficticia. Las pruebas de registro y recuperación usan HTTP local sin enviar correos. Entre sistemas, 12 de 16 capturas de acceso y cuenta coincidieron píxel por píxel. Las restantes difirieron en el cursor de entrada o una pequeña región de texto.
- Arch: 40 escenas de ventana, 12 cambios de disposición, 46 del catálogo y ocho formatos de audio sintético. Se conservan las cinco zonas principales de Inicio en los diez casos de geometría. El recorrido de la fase 8 coincide en 46/46 imágenes del catálogo y 30/40 de ventana; cambiaron búsqueda y ajustes. Las muestras se encuentran en apps/desktop-native/samples/.
- `scripts/check-motion.py` compara dos fotogramas de la onda solo en Wayland aislado. Se observó movimiento normal y cero píxeles distintos con movimiento reducido. La prueba de reproducción con playlist y FLAC en Arch dio 54,38 MiB PSS y 2,45 % de un núcleo en Cairo. No equivale al coste de una sesión interactiva en GPU.
- Quedan diferencias frente a Electron: los efectos de hitos, notificaciones especiales, tutorial, visualizador y flujos todavía no implementados en GTK no están cubiertos. La composición del acceso conserva las opciones del cliente nativo. No se realizaron operaciones de escritura sobre cuentas reales durante los ensayos.

## Notas / Changelog

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. La guía, los trofeos, los avisos especiales y el visualizador pendientes de alpha.9 se integran en esta revisión.

- 2026-12-31 — 2.0.0-alpha.9: revisión visual de acceso, Inicio, controles de música, diálogos, perfil, actividad y ajustes.
