---
tipo: migracion
capa: db
plataforma: backend
estado: beta
ultima-revision: 2026-12-31
archivo: supabase/migrations/20261231020000_library_delta_web.sql
archivos:
  - supabase/tests/library_delta.sql
  - packages/ui/src/lib/library-delta.js
  - packages/ui/src/lib/sync.js
tags:
  - dominio/player
  - dominio/sync
  - estado/beta
---
# Sincronización incremental para la web

`public.library_delta_web(p_since bigint default -1)` invoca [[20261231-library-delta]] en una instantánea estable. Añade el origen y la fecha de creación de las pistas, y visibilidad, fechas, referencias de origen y estado sin conexión de las playlists. Respeta las políticas de cada cuenta mediante SECURITY INVOKER. Solo authenticated puede ejecutarla. No expone file_path ni transfiere el estado de archivos de un dispositivo a otro. Mantiene [[library_clock]] y [[library_dirty]].

Los clientes comparten la petición durante lecturas simultáneas. Validan cuenta, revisión, claves y pertenencia antes de reemplazar la réplica en memoria. Si la función no existe se usan las consultas REST anteriores.

## Notas / Changelog

- 2026-12-31 — Validada con dos cuentas y 1.014 pistas sintéticas; desplegada en producción. La segunda lectura de la cuenta de servicio devolvió 149 bytes frente a 1.032 iniciales.
