---
tipo: tabla
capa: supabase
plataforma: backend
estado: beta
ultima-revision: 2026-12-31
archivo: supabase/migrations/20261231010000_library_delta.sql
tags:
  - dominio/sync
  - estado/beta
---
# library_clock

Una fila por propietario con contador bigint. La actualización bajo bloqueo de fila permite serializar las revisiones de una misma cuenta y evita saltarse escrituras concurrentes.

RLS: SELECT de la propia cuenta. Solo los triggers escriben estas tablas. RPC y pruebas: [[20261231-library-delta]].

## Notas / Changelog

- 2026-12-31 — [[20261231-library-delta-web]] reutiliza la revisión existente con una vista estable para PWA y Electron.

- 2026-12-31 — Desplegada en producción. Una edición con la misma identidad incrementa una revisión. Se comprobó el aislamiento de dos cuentas en PostgreSQL temporal.

- 2026-12-31 — Índice de cambios de biblioteca para Native.
