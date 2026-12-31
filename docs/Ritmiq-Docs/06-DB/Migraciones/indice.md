---
tipo: migracion
capa: supabase
plataforma: backend
estado: estable
ultima-revision: 2026-12-31
tags: [migraciones, indice, postgres]
---

# Índice de migraciones SQL

> 49 migraciones cronológicas en `supabase/migrations/`. Cada una se documenta junto a la tabla principal que afecta (en `09-Supabase-Backend/Tablas/`).

## Convenciones

- Nombre: `YYYYMMDDHHMMSS_descripcion.sql`.
- `pnpm supabase:reset` re-ejecuta todas en orden.
- `pnpm supabase:push` sube las nuevas a cloud.
- Idempotente cuando posible (`IF NOT EXISTS`, `OR REPLACE`).

## Línea temporal

| Fecha | Archivo | Cambio principal | Nota |
|---|---|---|---|
| 2026-05-07 | `initial_schema.sql` | `tracks`, `playlists`, `playlist_tracks`, `play_history`, bucket `covers`, triggers `updated_at`, RLS owner-only | [[tracks]], [[playlists]], [[play_history]] |
| 2026-05-08 | `playlist_covers.sql` | Bucket `playlist-covers` + columna `playlists.cover_url` | [[playlists]] |
| 2026-05-09 | `realtime.sql` | `ALTER PUBLICATION supabase_realtime ADD TABLE tracks, playlists, playlist_tracks` | habilita Realtime |
| 2026-05-10 | `tunnel_endpoints.sql` | Tabla `tunnel_endpoints` | [[tunnel_endpoints]] |
| 2026-05-11 | `tunnel_token.sql` | Columna `tunnel_endpoints.access_token` | [[tunnel_endpoints]] |
| 2026-05-13 | `play_history_snapshot.sql` | `track_id` nullable + columnas snapshot (title, artist, cover, duration_played) | [[play_history]] |
| 2026-05-14 | `recommendations.sql` | `recommendation_cache` (key: user_id+kind+seed, TTL 12h) | [[recommendation_cache]] |
| 2026-05-15 | `rec_cache_cron.sql` | Cron horario que limpia `recommendation_cache` con TTL excedido | — |
| 2026-05-16 | `artist_detail_cache.sql` | Cache de Last.fm artist-detail, TTL 24h | [[recommendation_cache]] |
| 2026-05-17 | `album_resolve_cache.sql` | Cache de album-resolve, TTL 7 días, key sha256 | [[recommendation_cache]] |
| 2026-05-21 | `profiles.sql` | Tabla `profiles` + trigger `on_auth_user_created` para crear perfil auto | [[profiles]] |
| 2026-05-21 | `friendships.sql` | Tabla `friendships` + VIEW `mutual_friends` | [[friendships]] |
| 2026-05-21 | `shared_items.sql` | Tabla `shared_items` (tracks y playlists compartidos) | [[shared_items]] |
| 2026-05-21 | `presence.sql` | Tabla `presence` con RLS friends-only + show_activity check | [[presence]] |
| 2026-05-21 | `push_subscriptions.sql` | Tabla `push_subscriptions` | [[push_subscriptions]] |
| 2026-05-22 | `avatars_bucket.sql` | Bucket `avatars` con RLS path-based | [[storage-buckets]] |
| 2026-05-22 | `push_delivery_log.sql` | Tabla `push_delivery_log` para errores no-expirados | [[push_subscriptions]] |
| 2026-05-23 | `streak_reminders.sql` | Tabla `streak_reminder_log` + cron horario para [[streak-reminder]] | [[streak_reminder_log]] |
| 2026-05-23 | `profiles_timezone.sql` | Columna `profiles.timezone` (IANA) para streak reminders por hora local | [[profiles]] |
| 2026-05-27 | `lyrics_cache.sql` | Tabla `lyrics_cache` (TTL letras) | [[lyrics_cache]] |
| 2026-05-27 | `daily_mix_cron.sql` | Cron diario de daily mix (prune + refresh via pg_net) | — |
| 2026-05-28 | `spotify_tokens.sql` | Tabla `spotify_tokens` (OAuth PKCE) | [[spotify_tokens]] |
| 2026-05-28 | `jam_mode.sql` | Tablas `jam_sessions` + `jam_participants` + Realtime + RLS + cron 24h | [[jam_sessions]], [[jam_participants]] |
| 2026-05-29 | `jam_roles.sql` | Columna `jam_participants.role` + RPC `jam_transfer_host` (pasar control) | [[jam_participants]] |
| 2026-08-10 | `streak_tz_and_milestones.sql` | `compute_user_streak` con timezone del perfil + trofeos cada 30 días + backfill | [[Racha]] |
| 2026-10-12 | `library_prefetch.sql` | Tabla `prefetch_principals` + RPC `get_prefetch_targets` (servidor pre-descarga todas las bibliotecas) | [[prefetch_principals]] |
| 2026-10-12 | `playback_metrics.sql` | Tabla `playback_metrics` (tiempo hasta que suena, RLS dueño) | [[playback_metrics]] |
| 2026-10-12 | `streak_repairs.sql` | Tabla `streak_repairs` + RPC `get_streak_repair_offer`/`repair_streak` (5 intentos/mes) + tope de racha 3650 días | [[streak_repairs]], [[Racha]] |

> Nota: este índice se actualizó parcialmente en F12 (entradas de F4-F8). Las migraciones de
> streaks/stream_url_cache/tracks_global anteriores a 2026-05-27 aún no están listadas aquí.

## 2026-11
| Archivo | Qué hace |
|---|---|
| `20261108000000_track_lyrics.sql` | [[track_lyrics]]: letra sincronizada por vídeo (subtítulos/Whisper). Aplicada 2026-11-08. |
| `20261105000000_track_art.sql` | [[track_art]]: portadas oficiales/foto de artista por yt_id (servidor), `is_art_writer()`, `get_art_targets()`. Aplicada 2026-11-05. |
| `20261104000000_jam_kick.sql` | [[jam_bans]]: expulsar participantes de una jam, vetos que se limpian al cambiar el código. Aplicada 2026-11-04. |

## 2026-12
| Archivo | Qué hace |
|---|---|
| `20261211000000_playlist_identity.sql` | [[playlists]]: Favoritas única por cuenta, consolidación de duplicados antiguos y guardado transaccional de copias compartidas. |
| `20261212000000_friend_cache.sql` | [[profiles]]: publicación Realtime y RPC diferencial `friend_changes`. |
| `20261230000000_music_catalog.sql` | [[20261230-music-catalog]]: permisos de edición de [[tracks_global]], vista previa, propuestas y originales personales de [[tracks]]. |
| `20261231000000_search_quality.sql` | [[audio_versions]]: reportes de audio, moderación y catálogo de versiones revisadas. |
| `20261231010000_library_delta.sql` | [[20261231-library-delta]]: revisiones y cambios por cuenta. |
| `20261231020000_library_delta_web.sql` | [[20261231-library-delta-web]]: sincronización de PWA y Electron. |

## Cómo añadir una migración

1. `supabase migration new <descripcion>` genera el archivo.
2. Escribir SQL idempotente.
3. `pnpm supabase:reset` para probar localmente.
4. `pnpm supabase:push` para aplicar a cloud.
5. Documentar en este índice + actualizar la nota de la tabla afectada.

## Notas / Changelog

- 2026-12-31 — Se publicó `library_delta_web` con permisos de lectura por cuenta.

- 2026-12-31 — Aplicadas las migraciones 20261231000000 y 20261231010000 en producción. Se comprobó el registro en schema_migrations, los tres disparadores y los permisos de lectura.

- 2026-12-31 — Registrada la migración [[20261231-library-delta]]. Ver [[Cortex-v2]].
- 2026-12-31: versiones y reportes del buscador nativo.
- 2026-12-30: catálogo y primera descarga confirmada.
- 2026-12-12: sincronización de amigos por versiones.
- 2026-05-22: nivel simple. Consolidado en una sola nota índice.
- 2026-10-12: añadidas las migraciones de racha (tz/trofeos y recuperación).
- 2026-11-04: `jam_kick`.
