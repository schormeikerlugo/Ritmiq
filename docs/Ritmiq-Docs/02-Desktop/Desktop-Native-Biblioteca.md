---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/shell/catalog.rs
archivos:
  - apps/desktop-native/src/shell/catalog.css
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/scripts/export-demo.cjs
  - apps/desktop-native/assets/demo.rs
  - apps/desktop-native/examples/catalog.rs
  - apps/desktop-native/scripts/compare-catalog.py
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
tags: [desktop, linux, rust, gtk4, biblioteca, playlists]
---
# Ritmiq Native — biblioteca, playlists y artistas

Fase 4 de [[Decisiones-Tecnicas-ADR#ADR-058 — Catálogo y biblioteca de prueba en GTK4 (2026-12-30)|Desktop 2.0]]. Continúa [[Desktop-Native-Ventana]] sobre [[Desktop-Native-Diseno]]. Abrir el catálogo de muestra con `cargo run --release --locked --manifest-path apps/desktop-native/Cargo.toml -- --demo`. Las muestras visuales se encuentran en `apps/desktop-native/samples/`.

## Límites de la vista previa con `--demo`

El catálogo contiene 48 pistas ficticias, ocho artistas, un álbum por artista, nueve playlists iniciales y 16 marcas de descarga. Los cambios se descartan al cerrar. Las descargas de prueba modifican un conjunto de identificadores y estiman 4 MB por canción. No se toca el perfil, SQLite, los archivos, las credenciales ni las correcciones globales de Electron. [[Desktop-Native-Audio]] usa el mismo controlador con un catálogo de archivos locales independiente.

## Contratos

- `src/shell/catalog.rs` — `Catalog` mantiene las playlists por identificador estable, su orden, las pistas en biblioteca y los identificadores descargados. `edit` valida nombres, normaliza espacios exteriores y evita duplicados. `move_list` mantiene Favoritas fija. `add`, `remove`, `toggle` y `reorder` operan por identidad, con orden estable y sin repetir pistas. `remove_library` quita las pistas de listas, biblioteca y marcas de descarga; la cola conserva sus referencias al catálogo. `Browser` almacena pestaña, búsqueda, orden y selección.
- `src/shell/library.rs` — cuatro vistas: Playlists, Artistas, Descargados y Canciones. Búsqueda sin distinción de mayúsculas o acentos, orden por recientes, nombre o reproducciones. Selección de canciones en biblioteca, descargas y playlists. Ctrl+A alterna todas las filas visibles fuera de campos editables. Esc sale de la selección. Los lotes respetan el orden visible al reproducir o encolar.
- `src/shell/collection.rs` — menús por canción, confirmaciones, creación y edición de playlists con 32 portadas, cambios de pertenencia, selección de canciones y arrastre. El menú de cada canción ofrece también subir o bajar cuando se muestra el orden de la playlist sin filtro. Las acciones destructivas por papelera solicitan confirmación. La opción de guardar permite alternar una pista o añadir un lote sin duplicados.
- `src/shell/discovery.rs` — perfil de artista, pistas principales, discografía, artistas relacionados y álbumes. `save_album` asocia el álbum a su playlist y abre la lista existente en llamadas posteriores. La muestra reúne seis canciones de Atlas Sur en Meridiano. Se excluyen pistas que pertenecen a otros artistas en los datos de referencia.
- `src/shell/mod.rs` y `views.rs` — la barra lateral, el perfil e Inicio consumen las playlists del catálogo; el historial conserva filtros y selección. `model.rs` añade rutas y `Player::play_next`; `player.rs` resuelve favoritas y listas desde el estado de sesión. `theme.rs` carga `catalog.css`. El generador `scripts/export-demo.cjs` agrega a `assets/demo.rs` los recuentos de 96 eventos del perfil de prueba.

## Validación

`examples/catalog.rs` recorre las cinco resoluciones de [[Desktop-Referencia-Visual]]. Prueba filtros, alta, cambio de nombre, detección de duplicados, orden de pistas, confirmaciones, selección visible, acciones por lotes y guardado de álbumes. Comprueba el ancho del contenido y la conservación de la selección con el panel de artista abierto. `scripts/compare-catalog.py` verifica los PNG y compara las series; instrucciones en `apps/desktop-native/README.md`.

Bajo Broadway y Cairo a escala 1, con movimiento reducido, coincidieron los 46 pares de capturas nativas entre Arch y Fedora. Frente a Electron hubo 45 comparaciones en Arch y 18 en Fedora. Error absoluto medio por canal RGB: 0,566–7,227 sobre 255 en Arch y 1,325–7,169 en Fedora. Las diferencias incluyen la pestaña Canciones, el acceso a crear playlists, los menús de pista y los datos agrupados por artista. La escena adicional de selección estrecha no tiene equivalente en Electron. La validación no cubre arrastre físico con ratón ni rendimiento de una biblioteca de producción.

## Notas / Changelog

- 2026-12-31 — Beta.38. Al controlar la TV, `play` envía solo la canción elegida. El botón de playlist y el resaltado reflejan la pista de la TV. El modo aleatorio personal se conserva.

- 2026-12-31 — Descargas muestra Fallidas, Revisar y Reintentar si existen incidencias vigentes de la cuenta. Las pistas con archivos disponibles se excluyen y el reintento nunca activa el flujo de eliminación.

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. Acciones rápidas en playlists, control de reproducción y pausa, portada de artista y cabecera de playlist con paleta adaptada.

- 2026-12-31 — Fase 8: [[Desktop-Native-Rendimiento]]. `Catalog::artists` agrupa recuentos en una pasada. Se virtualizan las listas largas de artistas y del selector de pistas; la búsqueda se aplica a todo el catálogo.

- 2026-12-31 — Fase 7: [[Desktop-Native-Social]]. El menú de pista y playlist permite compartir referencias de la cuenta. Las pistas se pueden proponer en una Jam.

- 2026-12-31 — Fase 6: [[Desktop-Native-Sincronizacion]]. El modo normal persiste los cambios por perfil, usa tamaños reales y muestra 80 filas por página. Se conservan el orden y la selección del conjunto filtrado.

- 2026-12-31 — Fase 5: `Catalog::local()` crea una sesión vacía con Favoritas. `Catalog::import` incorpora metadatos de archivos elegidos, con identidad por ruta canónica durante la sesión. Las vistas de búsqueda, artistas, álbumes, cola y playlists consultan `Catalog.media`.

- 2026-12-30 — 2.0.0-alpha.4: gestión local de muestra, selección múltiple y navegación musical en GTK4.
