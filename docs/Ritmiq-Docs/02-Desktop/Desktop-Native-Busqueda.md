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
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/music.rs
  - apps/desktop-native/src/shell/remote.rs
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

`Quick` se superpone a la vista sin interrumpir el reproductor. Las flechas mueven la selección y se confirma con Intro. La preferencia de sugerencias en Ajustes es por cuenta. Tras 300 ms se consultan metadatos de canciones de YouTube Music para textos de 3 a 128 caracteres, excluyendo correos, enlaces y rutas comunes. La búsqueda completa combina esta consulta con [[search-youtube]] en modo music=native. La consulta de vídeos se conserva como respaldo. Una generación descarta las respuestas antiguas. La biblioteca local continúa disponible si falla la red.

`Catalog::matches` crea bajo demanda un índice FTS5 en memoria con título, artista y álbum. Prefijos, términos en cualquier orden, normalización, BM25 y tolerancia de una edición en palabras de cuatro letras o más. El índice se invalida al importar o combinar una biblioteca y se excluye del JSON persistente. SQLite conserva 12 consultas recientes y hasta 32 respuestas completas por perfil con 15 minutos de vigencia. Se pueden borrar desde el desplegable.

## Versiones

`ranking::rank` conserva la publicación y el canal sin limpiar para reconocer las versiones, agrupa alternativas por artista y título y combina coincidencia textual, tipo de publicación, edición y duración. Una petición explícita de versión recibe prioridad. Sin duración fiable, no se inventa una referencia. Si dos ediciones resultan igual de plausibles y difieren más de cinco segundos, no se elige ninguna. A igualdad de puntuación se utilizan la pertenencia a la biblioteca, las favoritas, la disponibilidad local y las escuchas. Las coincidencias de Spotify excluyen variantes incompatibles y diferencias conocidas de más de diez segundos.

El servicio enriquecido entrega candidatos de YouTube Music y metadatos de iTunes y Deezer, con MusicBrainz como respaldo. Si faltan referencias, Cortex puede aportar candidatos para la primera canción. Las propuestas aprobadas en [[audio_versions]] complementan la puntuación. La confirmación de derechos de edición sigue siendo independiente.

## Escucha y análisis

`Shell::listen_result` usa el reproductor habitual si la pista está en la biblioteca. Para otros resultados comprueba disponibilidad en la caché del servidor y abre una ventana temporal sin modificar la biblioteca ni emitir comprobantes. Si la pista no está disponible se informa al usuario. Guardar, marcar como favorita y descargar son acciones explícitas.

`audio_check.rs` analiza un archivo local seleccionado mediante GStreamer, con audio mono a 8 kHz, intervalos de 100 ms y salida nula. El nivel RMS y los cruces por cero permiten estimar silencios, pausas, posibles patrones de voz y ruido final. Son indicios, sin identificación semántica. Límite: una hora de señal y 30 s de procesamiento. Se conserva un resumen por pista y perfil, invalidado por tamaño o fecha de modificación. No se envía audio ni se recortan archivos.

## Pruebas

Arch y Fedora: 63 pruebas ordinarias más búsqueda GTK aislada y análisis de una señal WAV sintética. En Arch: 200/200 consultas exactas de la biblioteca recordada, abierta en modo de solo lectura (1014 entradas). Mediana 0,15 ms y p95 0,44 ms con el índice preparado. Clasificar 100 candidatos contra 16 referencias tomó 6,78 ms de media. La matriz sintética acertó 200/200 escenarios (20 títulos por diez variantes). La precisión en búsquedas reales de YouTube queda pendiente de un conjunto independiente con etiquetas humanas.

## Catálogo musical y discografía

`music::search` procesa las secciones de canciones y su continuación. `exact_artist` compara la consulta normalizada con los intérpretes identificados. `discography` recupera las canciones populares y las secciones de álbumes y sencillos del artista. `View::MusicAlbum` abre el listado ordenado por identificador MPRE. Solo en ese listado se admiten vídeos oficiales etiquetados como OMV por el proveedor. Las respuestas gzip se limitan a 4 MiB tras descompresión. Las llamadas directas no incluyen la sesión, cookies de usuario ni archivos de audio.

`Results::primary` comprueba la identidad del artista y el indicador separate de ranking.rs. Se separan recopilaciones, sesiones largas y fragmentos sin evidencia suficiente. La pestaña Otros los mantiene accesibles. A partir de 15 minutos se exige respaldo adicional; una pista extensa de catálogo puede conservarse. La caché local de búsquedas cambia de versión para evitar que resultados antiguos se confundan con los nuevos.

En Arch pasaron 67 pruebas ordinarias. Se reprodujo el caso de la captura con once filas y se separaron diez. Una consulta real de metadatos de Cigarettes After Sex obtuvo dos páginas, tres álbumes con 10, 9 y 10 pistas y diez sencillos o EP. Se recuperaron tres portadas de una caché reabierta sin consultas de red. Las cifras del proveedor pueden cambiar. Fedora no estaba accesible por SSH en este recorrido.

## Notas / Changelog

- 2026-12-31 — Beta.38. `listen_result` envía la pista directamente a una sala de altavoz incluso si no está guardada. Al entrar en Jam se cierra la escucha temporal.

- 2026-12-31 — Las alternativas de descarga usan `lookup` por título y artista, filtran la versión fallida y requieren confirmación antes de añadir la elegida. No se reescriben playlists ni metadatos.

- 2026-12-31 — Beta.36 indica cuándo una búsqueda es una sugerencia. Si Cortex falla, la consulta directa evita la petición simultánea a la nube. El respaldo de búsqueda completa tiene un límite local de seis por minuto.

- 2026-12-31 — El buscador y la discografía consultan primero Cortex v2. La caché SQLite por perfil conserva 96 consultas durante 24 h y álbumes 30 días. Canales y playlists se consultan al abrir su pestaña. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.9–12: canciones de YouTube Music, separación de contenido extenso y navegación por álbumes. ADR-071.

- 2026-12-31 — Beta.2 a beta.7: búsqueda rápida, FTS5, variantes, duración, reproducción temporal, reportes y análisis de audio. ADR-070.
