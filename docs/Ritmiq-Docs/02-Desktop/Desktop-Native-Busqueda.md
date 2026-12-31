---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/shell/search.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/README.md
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/audio_check.rs
  - apps/desktop-native/src/shell/catalog.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/connection.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/preview.rs
  - apps/desktop-native/src/shell/quality.rs
  - apps/desktop-native/src/shell/quick_search.rs
  - apps/desktop-native/src/shell/ranking.rs
  - apps/desktop-native/src/shell/search_index.rs
  - apps/desktop-native/src/shell/store.rs
  - apps/desktop-native/src/shell/sync.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/search.css
tags: [desktop, rust, gtk4, busqueda, audio]
---

# Buscador musical nativo

## Entrada y caché

`Quick` se superpone a la vista sin interrumpir el reproductor. Las flechas mueven la selección y se confirma con Intro. La preferencia de sugerencias en Ajustes es por cuenta. Tras 300 ms se consulta [[search-youtube]] con music=quick y type=videos para textos de 3 a 128 caracteres, excluyendo correos, enlaces y rutas comunes. La búsqueda completa usa type=all y music=1. Una generación descarta las respuestas antiguas. La biblioteca local continúa disponible si falla la red.

`Catalog::matches` crea bajo demanda un índice FTS5 en memoria con título, artista y álbum. Prefijos, términos en cualquier orden, normalización, BM25 y tolerancia de una edición en palabras de cuatro letras o más. El índice se invalida al importar o combinar una biblioteca y se excluye del JSON persistente. SQLite conserva 12 consultas recientes y hasta 32 respuestas completas por perfil con 15 minutos de vigencia. Se pueden borrar desde el desplegable.

## Versiones

`ranking::rank` conserva la publicación y el canal sin limpiar para reconocer las versiones, agrupa alternativas por artista y título y combina coincidencia textual, tipo de publicación, edición y duración. Una petición explícita de versión recibe prioridad. Sin duración fiable, no se inventa una referencia. Si dos ediciones resultan igual de plausibles y difieren más de cinco segundos, no se elige ninguna. A igualdad de puntuación se utilizan la pertenencia a la biblioteca, las favoritas, la disponibilidad local y las escuchas. Las coincidencias de Spotify excluyen variantes incompatibles y diferencias conocidas de más de diez segundos.

El servicio enriquecido entrega candidatos de YouTube Music y metadatos de iTunes y Deezer, con MusicBrainz como respaldo. Si faltan referencias, Cortex puede aportar candidatos para la primera canción. Las propuestas aprobadas en [[audio_versions]] complementan la puntuación. La confirmación de derechos de edición sigue siendo independiente.

## Escucha y análisis

`Shell::listen_result` usa el reproductor habitual si la pista está en la biblioteca. Para otros resultados comprueba disponibilidad en la caché del servidor y abre una ventana temporal sin modificar la biblioteca ni emitir comprobantes. Si la pista no está disponible se informa al usuario. Guardar, marcar como favorita y descargar son acciones explícitas.

`audio_check.rs` analiza un archivo local seleccionado mediante GStreamer, con audio mono a 8 kHz, intervalos de 100 ms y salida nula. El nivel RMS y los cruces por cero permiten estimar silencios, pausas, posibles patrones de voz y ruido final. Son indicios, sin identificación semántica. Límite: una hora de señal y 30 s de procesamiento. Se conserva un resumen por pista y perfil, invalidado por tamaño o fecha de modificación. No se envía audio ni se recortan archivos.

## Pruebas

Arch y Fedora: 63 pruebas ordinarias más búsqueda GTK aislada y análisis de una señal WAV sintética. En Arch: 200/200 consultas exactas de la biblioteca recordada, abierta en modo de solo lectura (1014 entradas). Mediana 0,15 ms y p95 0,44 ms con el índice preparado. Clasificar 100 candidatos contra 16 referencias tomó 6,78 ms de media. La matriz sintética acertó 200/200 escenarios (20 títulos por diez variantes). La precisión en búsquedas reales de YouTube queda pendiente de un conjunto independiente con etiquetas humanas.

## Notas / Changelog

- 2026-12-31 — Beta.2 a beta.7: búsqueda rápida, FTS5, variantes, duración, reproducción temporal, reportes y análisis de audio. ADR-070.
