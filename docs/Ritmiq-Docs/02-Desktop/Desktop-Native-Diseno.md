---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/lib.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/build.rs
  - apps/desktop-native/src/main.rs
  - apps/desktop-native/src/assets.rs
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/src/design.css
  - apps/desktop-native/src/activity.rs
  - apps/desktop-native/src/activity.css
  - apps/desktop-native/src/components.rs
  - apps/desktop-native/src/gallery.rs
  - apps/desktop-native/examples/verify.rs
  - apps/desktop-native/scripts/headless.py
  - apps/desktop-native/scripts/compare.py
tags: [desktop, linux, rust, gtk4, pruebas]
---
# Ritmiq Native — sistema de diseño

Fase 2 de [[Decisiones-Tecnicas-ADR#ADR-056 — Sistema de diseño nativo en Linux (2026-12-30)|Desktop 2.0]]. Se ejecuta en paralelo a [[Desktop-Linux]]. El identificador de demostración es `org.ritmiq.Native.Design`. La galería usa datos de ejemplo en memoria. El audio, el perfil y las descargas reales quedan fuera de esta fase.

## Compilación y módulos

Desde el repositorio: `cargo run --locked --release --manifest-path apps/desktop-native/Cargo.toml -- --gallery`. Sin la opción de galería se abre [[Desktop-Native-Ventana]]. Linux con Rust ≥1.92, GTK ≥4.22, Pango ≥1.56, pkg-config y bibliotecas de desarrollo. Instrucciones y capturas en `apps/desktop-native/README.md`.

- `build.rs` extrae colores, fuentes, medidas, tiempos y curvas de `packages/ui/src/styles/tokens.css`. Convierte rem a px con base 16 y separa los cambios de tema claro. Genera las constantes de disposición y el enum de 93 iconos. `lib.rs` expone módulos y `layout::player_height(height)` conserva el corte en 720 px.
- `main.rs` inicializa GTK y mantiene `assets::Fonts` vivo durante toda la sesión. `assets.rs` registra las fuentes con Pango mediante descriptores anónimos de Linux y comprueba la familia resuelta. `Icon::image(size)` y `Icon::filled(size)` adaptan los trazos Lucide a colores simbólicos de GtkSvg. `logo(width)` y `window_icon()` reutilizan las marcas de la UI compartida. Las licencias se consultan con `--licenses`.
- `theme.rs` instala el proveedor CSS y aplica `Theme::{Dark, Light, System}` mediante `attach` y `set`. Sin señal del sistema se usa oscuro. `reduce_motion` permite desactivar el movimiento; también se respetan los ajustes de animación de GTK. Las preferencias de la galería duran lo que dura el proceso.
- `design.css` contiene estados de foco, pulsación, selección, cursor y desactivación. Inter usa el eje óptico 14 y el título principal 32. `components.rs` publica botones, segmentos, búsqueda, volumen, interruptor, favorito, fila, títulos y confirmación modal con foco inicial en Cancelar.
- `activity.rs` construye `Metric::Month { minutes }`, `Metric::Streak { days, fulfilled }` y `pair`. `activity.css` implementa el halo morado y las notas, la llama naranja, el pulso y las chispas. El estado pendiente muestra una llama neutra. Los estados de urgencia, reparación y calendario requieren la lógica real de actividad.
- `gallery::build()` devuelve la raíz GTK y controles de verificación. El catálogo incluye tres pestañas, filtros, acciones simuladas, paleta y escala tipográfica.

## Validación

`examples/verify.rs` prueba el sistema en Wayland sin abrir una ventana mediante `--probe`. Con una carpeta de salida verifica los controles y genera capturas en GTK. `scripts/headless.py` aísla Broadway en sockets Unix privados y usa Cairo. `scripts/compare.py` recupera los recortes de [[Desktop-Referencia-Visual]] por geometría y reutiliza el comparador RGB de fase 1.

Se validó en Arch con GTK 4.24.2 y en Fedora con GTK 4.22.5. Las 17 imágenes estáticas de ambas series nativas coincidieron píxel por píxel (10 pares de tarjetas en ambos temas y cinco anchos, más 7 muestras de la galería). Los dos fotogramas animados adicionales se comparan solo dentro de cada serie. Es una medición a escala 1 en software. El compositor, el escalado y las GPU requieren pruebas aparte.

Contra Electron se comparó el par de tarjetas de Inicio. El error medio absoluto por canal en escala 0–255 fue 0,763–2,063 en Arch y 1,436–3,340 en Fedora. Las diferencias se concentran en las fuentes, los bordes, los brillos y los degradados. Electron en Fedora empleaba Liberation Sans. En Wayland Fedora también informó dos referencias ausentes del tema de usuario, `libadwaita.css` y `libadwaita-tweaks.css`; se conservó la configuración local.

## Notas / Changelog

- 2026-12-31 — Alpha.11: theme::install aplica los estilos propios por encima del CSS de usuario. controls.css normaliza botones, interruptores, deslizadores y cabecera. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — Alpha.10: [[Desktop-Native-Experiencia]]. experience.css incorpora estados horarios de la racha, variantes de trofeo, tutorial y estilos de letra y espectro.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. desktop.css amplía las transiciones y estados de interacción; las tarjetas mantienen el halo y limitan las partículas en reposo.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. Los iconos reutilizan el SVG por hilo y variante. Las portadas de muestra se cargan bajo demanda y el giro en Cairo utiliza una superficie a escala de pantalla.

- 2026-12-31 — Fase 7: [[Desktop-Native-Social]]. Formularios, filas de amigos y controles de Jam reutilizan los dos temas y los iconos integrados.

- 2026-12-31 — Fase 6: [[Desktop-Native-Sincronizacion]]. `build.rs` incorpora solo los dos valores públicos para el cliente de Supabase. Se añaden estilos del formulario de cuenta y del progreso de descarga.

- 2026-12-30 — Fase 3: `main.rs` selecciona la ventana normal o `--gallery`, `lib.rs` expone `shell` y las constantes adaptables, `theme.rs` carga los estilos de la ventana y `examples/verify.rs` comparte los auxiliares de captura con `examples/shell.rs`. Se mantiene el recorrido de la fase 2.

- 2026-12-30 — Versión 2.0.0-alpha.2. Se incorpora el catálogo GTK4, pruebas de componentes y comparación visual. Pendiente la ventana de aplicación, navegación y barra de reproducción de la fase 3.
