---
tipo: tabla
capa: supabase
plataforma: backend
estado: estable
ultima-revision: 2026-12-31
archivo: supabase/migrations/20260507000000_initial_schema.sql
tags: [tabla, playlists, rls]
---

# `playlists` + `playlist_tracks`

> Playlists del usuario + tabla de unión con `position` para orden.

## `playlists`

```sql
id          uuid PK,
user_id     uuid NOT NULL → auth.users(id) ON DELETE CASCADE,
name        text NOT NULL,
is_offline  boolean NOT NULL DEFAULT false,  -- Smart Download
cover_url   text,                             -- añadido en 20260508
created_at  timestamptz,
updated_at  timestamptz,
sort_key    bigint NOT NULL DEFAULT 0         -- orden de la lista (20260728); mayor=arriba; drag+uso
```

Índices: `idx_playlists_user` ON `user_id`; `idx_playlists_user_sort` ON `(user_id, sort_key desc)`.

RLS: el dueño escribe; la lectura también permite playlists de amigos o públicas según `visibility`. La consulta de «Mi biblioteca» filtra `user_id`.

`is_favorites` identifica la playlist de sistema. Un índice único parcial permite una por cuenta y `ensure_favorites()` resuelve la creación concurrente. La migración conserva la candidata privada más antigua y añade las canciones de duplicados sin carátula, modo offline ni origen, manteniendo el orden. Las otras playlists se conservan.

`save_playlist_snapshot()` guarda la copia y sus canciones en una transacción. Reutiliza la copia por `source_playlist_id` y `source_owner_id`, o por el ID del envío para snapshots antiguos. Si la copia ya tiene carátula, la conserva.

## `playlist_tracks` (tabla de unión)

```sql
playlist_id uuid NOT NULL → playlists(id) ON DELETE CASCADE,
track_id    uuid NOT NULL → tracks(id) ON DELETE CASCADE,
position    int NOT NULL,
PRIMARY KEY (playlist_id, track_id)
```

RLS: `"playlist_tracks: via playlist"` — acceso permitido si la `playlists.user_id` del playlist correspondiente coincide con `auth.uid()`.

## Cliente

- [[playlists]] store.
- [[PlaylistView]], [[Library]] componentes.

## Notas / Changelog

- 2026-12-31 — Los cambios de playlist y de sus miembros invalidan únicamente la lista afectada. Ver [[20261231-library-delta]]. Ver [[Cortex-v2]].
- 2026-12-11: identidad de Favoritas y guardado transaccional de snapshots.
- 2026-05-22: schema inicial.
- 20260508: añadido `cover_url`.
- 20260728: añadido `sort_key` (orden de la lista de playlists: drag manual + subir al reproducir). Ver [[playlists]] store.
