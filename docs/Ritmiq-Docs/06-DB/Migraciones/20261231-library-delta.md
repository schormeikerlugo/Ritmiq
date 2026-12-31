---
tipo: migracion
capa: db
plataforma: backend
estado: beta
ultima-revision: 2026-12-31
archivo: supabase/migrations/20261231010000_library_delta.sql
tags:
  - dominio/sync
  - estado/beta
---
# Sincronización incremental de biblioteca

La función estable `library_delta(p_since bigint default -1)` obtiene una vista coherente de las pistas, playlists y sus posiciones, limitada a auth.uid(). Los triggers de tracks, playlists y playlist_tracks actualizan [[library_clock]] y [[library_dirty]]. `reset` solicita reconstrucción cuando falta el cursor, ha retrocedido el servidor o hay más de 8192 revisiones de diferencia. `replace` y `relists` indican las claves que se retiran antes de aplicar las filas devueltas, incluidas eliminaciones. El orden de listas se transfiere al cambiar una playlist.

Prueba: `supabase/tests/library_delta.sql` requiere una base vacía independiente con roles Supabase. Ver [[Cortex-v2]].

## Notas / Changelog

- 2026-12-31 — Aplicada al proyecto de producción junto con `20261231000000_search_quality.sql`. Una actualización sin cambio de clave avanza una sola revisión. La lectura inicial mantiene el orden de creación descendente y no expone created_at. Se validó el segundo resultado vacío con sesión autenticada.

- 2026-12-31 — Migración y prueba transaccional aisladas. Sin despliegue automático.
