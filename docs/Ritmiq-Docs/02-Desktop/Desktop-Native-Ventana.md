---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/shell/mod.rs
archivos:
  - apps/desktop-native/src/main.rs
  - apps/desktop-native/src/lib.rs
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/style.css
  - apps/desktop-native/assets/demo.rs
  - apps/desktop-native/scripts/export-demo.cjs
  - apps/desktop-native/scripts/compare-shell.py
  - apps/desktop-native/examples/common/mod.rs
  - apps/desktop-native/examples/shell.rs
  - apps/desktop-native/examples/verify.rs
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
tags: [desktop, linux, rust, gtk4, navegacion, cola]
---
# Ritmiq Native — ventana principal

Fase 3 de [[Decisiones-Tecnicas-ADR#ADR-057 — Ventana y paneles adaptables en GTK4 (2026-12-30)|Desktop 2.0]]. Proyecto en `apps/desktop-native/`. En producción sigue [[Desktop-Linux]]. La vista de muestra se abre con `cargo run --release --locked --manifest-path apps/desktop-native/Cargo.toml -- --demo`. El arranque normal abre [[Desktop-Native-Sincronizacion]] con [[Desktop-Native-Audio]]. El argumento `--gallery` conserva la [[Desktop-Native-Diseno|galería de componentes]]. El ejecutable identifica el modo normal con `org.ritmiq.Native`.

## Alcance del modo de muestra

La sesión, el catálogo y las portadas son ficticios. El perfil Alex Ríos procede de [[Desktop-Referencia-Visual]]. La vista previa no usa la base de descargas ni el perfil de Electron y no requiere credenciales. Las ediciones, el volumen y el tema viven en memoria hasta cerrar. El reloj de reproducción cambia la interfaz sin emitir audio. Los destinos de Amigos, Jam y compartir son demostraciones sin conexión. La fase 5 reproduce archivos elegidos en una sesión local independiente.

## Implementación

- `src/main.rs` elige la aplicación y conserva el controlador mientras la ventana existe. `src/lib.rs` expone las medidas y `shell`. `src/theme.rs` agrega `shell/style.css` al proveedor nativo.
- `shell/mod.rs` — `Shell::build() -> Rc<Shell>` conecta barra lateral, buscador, menú de cuenta, vista central, dos ranuras de panel y reproductor. Los callbacks conservan referencias débiles. `navigate` registra hasta 64 vistas; `back` vuelve atrás. La búsqueda local se actualiza al escribir. Los atajos respetan campos de texto y controles de rango.
- `shell/model.rs` — `Panels::layout(width,height)` reserva 240 px para la navegación, 340 para la cola y 380 para artista o letra. El modo estrecho usa un lateral de 64 px y prioriza el último panel solicitado. Si el usuario ensancha la ventana se restauran los dos. La altura del reproductor cambia de 88 a 60 px al llegar a 720 px.
- `shell/views.rs` — Inicio, listas y destinos de demostración. Las búsquedas consultan título, artista y álbum. Las filas permiten reproducir y añadir a cola o playlist. Favoritas es la primera playlist del catálogo. La cuenta y los ajustes exponen las preferencias y los atajos.
- `shell/player.rs` — transporte, volumen, avance, repetición, aleatorio y sincronización de la línea activa. El reloj GLib usa el tiempo monotónico transcurrido, actualiza el texto al cambiar de segundo y se retira al pausar, terminar la cola o destruir la ventana. `Cargo.toml` y `Cargo.lock` incorporan la dependencia local `crates/ritmiq-playback` para avanzar o retroceder según el mismo contrato que iOS.
- `shell/panels.rs` — cola local con pista actual, siguientes y anteriores. Se admite arrastrar, quitar y vaciar solo las siguientes. El segundo panel alterna artista y letra de prueba. Cada línea representa tres segundos. Pulsarla cambia la posición. Las acciones de cola mantienen la selección al reordenar.
- `scripts/export-demo.cjs` convierte los datos de las pruebas de Electron en `assets/demo.rs` y 32 portadas SVG. Solo se usa al regenerar la muestra. Estas portadas y el catálogo se compilan en el binario.

## Validación reproducible

`examples/common/mod.rs` comparte entre los ejemplos la espera de un fotograma GTK y la captura GSK/Cairo. `examples/shell.rs` ejecuta el recorrido aislado de la ventana, comprueba los límites de los controles y exporta un manifiesto de geometría en píxeles. `examples/verify.rs` mantiene las pruebas del catálogo de la fase 2.

`scripts/compare-shell.py` coteja las cinco zonas principales de Inicio con la referencia de Electron y calcula diferencias RGB. Con `--other-gtk` también verifica que las dos series nativas tengan las mismas cajas y compara cada par de PNG. La prueba usa Broadway aislado y escala 1. No mide la velocidad del compositor, el consumo del reproductor terminado ni el escalado real de Hyprland. Comandos en `apps/desktop-native/README.md`.

En Arch, la posición y el tamaño de barra lateral, barra superior, buscador, área central y reproductor coincidieron con Electron en los diez casos de Inicio. El error medio absoluto RGB quedó entre 1,986 y 4,069 sobre 255. Se conserva el selector de tema en Ajustes y se adaptó la ayuda del buscador a los datos disponibles. La comparación con Electron se limita a Inicio, donde las dos implementaciones comparten el mismo contenido de referencia.

La prueba adicional de tamaños intermedios comprueba la reserva de espacio del reproductor a 1079, 1080, 1152, 1310, 1439 y 1440 px, tanto a 720 como a 721 px de altura. En la ventana de 934×1000 con ambos paneles solicitados queda un área central de 450 px al priorizar artista, frente a los 106 px de Electron.

En Fedora también coincidieron las cinco zonas en los cuatro casos de Inicio disponibles de Electron. Entre los dos sistemas GTK coincidieron todas las cajas de los 40 pares de capturas nativas. De los 40 pares, 38 fueron idénticos píxel por píxel. En los dos restantes (letras a 1920×1080 y 2560×1440) variaron 350 píxeles por imagen en el texto japonés de la línea 35. Para estas capturas se desactiva el parpadeo del cursor en el proceso de prueba. `scripts/headless.py` reserva hasta 180 segundos para las 40 escenas y 12 comprobaciones intermedias por la limitación de frecuencia de Broadway.

## Opacidad y navegación de alpha.12

Al mapear la ventana, `opaque_window` comprueba la presencia de Hyprland y llama al despachador Lua de hyprctl para el PID propio. El cambio se limita a la ventana actual. `scripts/headless.py` retira HYPRLAND_INSTANCE_SIGNATURE de la sesión de pruebas.

`Shell::transition_page` obtiene la última imagen de la zona central mediante GtkWidgetPaintable. La coloca en un GtkPicture superpuesto que no recibe eventos ni aparece en el árbol de accesibilidad como contenido interactivo. El reloj de fotogramas reduce su opacidad durante 160 ms. `finish_transition` elimina la capa en cambios rápidos, al reorganizar la ventana o al reducir el movimiento. La búsqueda, el acceso y los diálogos siguen sus rutas independientes.

## Notas / Changelog

- 2026-12-31 — La barra superior identifica la ruta de audio y el panel de transferencia se superpone sin sustituir el reproductor. Verificado en GTK aislado a 940 × 680.

- 2026-12-31 — Beta.12: View::MusicAlbum permite abrir canciones en orden y volver a la pestaña anterior. Véase [[Desktop-Native-Busqueda]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. Se puede seleccionar una sugerencia con flechas e Intro. Al volver se recupera la pestaña de búsqueda.

- 2026-12-31 — Alpha.19 a beta.1: Shell incluye el estado de conexión y un túnel opcional. Se retira el proceso del túnel al cerrar o cambiar la cuenta. ADR-069.

- 2026-12-31 — Alpha.14–18: Nuevas vistas de búsqueda, edición y revisión de música. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.13: Shell incorpora reporting::Reporting para la actividad de la cuenta. Pruebas de tiempo, SQLite y HTTP local. ADR-067.

- 2026-12-31 — Alpha.12: ventana opaca con Hyprland Lua y transición interrumpible. ADR-066.

- 2026-12-31 — Alpha.11: El menú del avatar incluye Abrir archivos con sesión iniciada. El recorrido --interaction comprueba avatar y botones circulares. scripts/headless.py --host-theme copia los estilos de GTK4 al entorno de prueba. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. View::Welcome y View::Award son diálogos; View::History muestra eventos filtrados. El panel de letras permite saltos por marca temporal.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. El acceso ocupa toda la ventana. Inicio, diálogos y barra superior se adaptan al perfil real.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. `virtual_rows` conserva la relación entre posición y pista con GtkListView. La cola larga conserva el orden de las canciones ya reproducidas y los controles por entrada.

- 2026-12-31 — Fase 7: [[Desktop-Native-Social]]. Se conectan Amigos, perfil, compartir, Jam, estadísticas y ajustes en el modo con cuenta.

- 2026-12-31 — Fase 6: [[Desktop-Native-Sincronizacion]]. `View::Account` permite entrar, actualizar, publicar y salir. El cambio de cuenta vacía el historial, los paneles y la cola.

- 2026-12-31 — Fase 5: `Shell::local()` usa la posición de GStreamer, controla PipeWire y publica MPRIS. `Shell::build()` mantiene las pruebas visuales simuladas. El argumento `--demo` separa los dos modos.

- 2026-12-30 — Fase 4: [[Desktop-Native-Biblioteca]] añade el catálogo en memoria, rutas de álbum, creación y edición de listas, selección y filtros. `navigate` y `back` conservan la vista y el estado de navegación de la biblioteca. `View::Save` admite varias pistas. El transporte usa las canciones visibles y el menú permite insertar la siguiente canción. `export-demo.cjs` incluye recuentos de reproducción.

- 2026-12-30 — Versión 2.0.0-alpha.3. Ventana principal, navegación, cola y transporte simulado. Se conservan las muestras en `apps/desktop-native/samples/`.
