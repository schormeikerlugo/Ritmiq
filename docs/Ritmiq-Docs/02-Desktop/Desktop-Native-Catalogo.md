---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2027-01-01
archivo: apps/desktop-native/src/shell/search.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/README.md
  - apps/desktop-native/src/audio.rs
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/art.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/cortex.rs
  - apps/desktop-native/src/shell/connection.rs
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/jam.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/metadata.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/pictures.rs
  - apps/desktop-native/src/shell/recommendations.rs
  - apps/desktop-native/src/shell/remote.rs
  - apps/desktop-native/src/shell/reporting.rs
  - apps/desktop-native/src/shell/stats.rs
  - apps/desktop-native/src/shell/sync.rs
  - apps/desktop-native/src/shell/transfers.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/src/shell/controls.css
tags: [desktop, rust, gtk4, catalogo, actividad]
---

# Catálogo y escucha en Ritmiq Native

## Escuchas y presencia

Desde alpha.13 `reporting::Meter` suma avances del motor hasta 30 s o 30 % de la duración, lo que ocurra primero. El usuario y el UUID del evento se conservan en SQLite; se reintenta tras desconexión y se actualiza la duración con el mismo UUID. La presencia requiere show_activity, se renueva cada 30 segundos y caduca a los dos minutos. Véase ADR-067.

## Consultas y reproducción

`Shell::search_online` envía consultas completas a search-youtube. Las sugerencias automáticas se pueden desactivar. El texto sigue filtrando localmente. Solo se extraen identificadores de enlaces reconocidos. La nueva búsqueda y el cambio de perfil invalidan respuestas anteriores. El botón Guardar y reproducir confirma la inserción de metadatos antes de abrir una pista nueva. La aplicación no pasa el enlace del usuario al reproductor.

`Session::stream_url` comprueba la LAN o valida el origen HTTPS y los parámetros de sign-stream. El motor abre la pista con playbin3 y el complemento HTTP de GStreamer. Si falta o el arranque falla se conserva la ruta de copia temporal. El flujo de escucha no solicita comprobantes. Se probó un WAV de calibración por HTTP local, con un servidor que retenía los últimos tres cuartos hasta comprobar que avanzaba la posición.

## Inicio e importación

`Suggestions` agrupa solicitudes por tipo y semilla de la cuenta. Las filas dependen de la actividad mensual y de los resultados de recommendations. Para artistas se usa artist-detail. Se favorecen etiquetas enérgicas por la mañana y suaves por la noche; si faltan se preserva el orden del servidor. La caché se vacía al cambiar de cuenta.

Se reconocen URL públicas de Spotify y YouTube. Se usa yt-playlist-resolve o el endpoint de metadatos de Spotify en Cortex. Se revisan hasta 200 filas, verificando el título, el artista y la duración de candidatos de Spotify. Se seleccionan las coincidencias antes de guardar. La publicación de la playlist se confirma aparte. Véase [[Import-Spotify]].

## Correcciones, fotos y sincronización

`metadata.rs` consulta music_access y respeta la versión y permisos de music_edit. La revisión individual envía a music_apply la propuesta y su versión; solo administración recibe la bandeja de music_decide. Nunca se infiere autorización de una reproducción. Véase [[20261230-music-catalog]].

`pictures.rs` acepta imágenes JPEG, PNG y WebP de hasta 2 MiB. Se aplica EXIF y se genera una copia PNG y una miniatura para el avatar. Se modifica la referencia por propietario tras la subida. La versión anterior puede permanecer en Storage. Para listas publicadas se ofrecen privada, amigos y pública; Favoritas queda excluida. La actualización de fondo consulta la biblioteca cada cinco minutos en vistas compatibles, preserva las ediciones pendientes y no autoriza escrituras automáticas de playlists.

## Notas / Changelog

- 2027-01-01 — Beta.39: `download_cache` consulta grupos de 100 por HTTPS. `download_with_retry` espera 2, 4, 8 y 16 s ante 429/503, respeta Retry-After numérico hasta 300 s y deja los fallos definitivos en Descargas.

- 2026-12-31 — Beta.38. Las pistas para la TV se identifican con `ytId` e `id` en formato `yt:<vídeo>`. Las pistas que solo existen como archivos locales producen un aviso. El indicador muestra TV salvo que haya una transferencia en curso.

- 2026-12-31 — El diálogo de incidencias permite reintentar, descartar el aviso o solicitar otra versión. `find_alternative` excluye el vídeo fallido y propone hasta ocho pistas principales; confirmar el alta conserva el original. `isolated_transfers` comprueba tres transferencias simuladas con fallo intermedio y reintento selectivo.

- 2026-12-31 — Se incorporó `audio_cache.rs`: copias por cuenta, pista y vídeo a partir de la reproducción. Se eliminan tras siete días, al superar el límite o con limpieza explícita.

- 2026-12-31 — Se reutilizan permisos de pista durante 240 s por sesión. La escucha temporal firmada requiere una copia existente. Las sugerencias priorizan el catálogo de Cortex. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.12: El buscador y las importaciones de Spotify priorizan las pistas de YouTube Music. Véase [[Desktop-Native-Busqueda]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. El buscador combina FTS5, metadatos de versión y referencias de duración.

- 2026-12-31 — Alpha.19 a beta.1: connection.rs ofrece selección de ruta para audio y metadatos de importación, diagnóstico, control de túnel y dispositivos. Se almacenan miniaturas adaptadas y se lee la portada incrustada de archivos locales. ADR-069.

- 2026-12-31 — Alpha.13 a alpha.18: actividad, reproducción progresiva, búsqueda, recomendaciones, importación, metadatos e imágenes. Pruebas locales y de cuenta ficticia. Queda validar los recorridos con servicios reales y cuentas de prueba autorizadas.
