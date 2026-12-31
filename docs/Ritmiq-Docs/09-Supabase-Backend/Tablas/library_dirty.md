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
# library_dirty

Clave primaria (owner, kind, item) y revisión más reciente. El índice (owner, rev) permite recuperar solo las claves afectadas. Conserva eliminaciones y compacta periódicamente la ventana de sincronización.

RLS: SELECT de la propia cuenta. Solo los triggers escriben estas tablas. RPC y pruebas: [[20261231-library-delta]].

## Notas / Changelog

- 2026-12-31 — El cliente web usa el mismo conjunto de claves modificadas y eliminaciones que Native. Ver [[20261231-library-delta-web]].

- 2026-12-31 — Desplegada en producción. Se verificaron cambios de título de playlist y borrado en cascada en una base aislada.

- 2026-12-31 — Índice de cambios de biblioteca para Native.
