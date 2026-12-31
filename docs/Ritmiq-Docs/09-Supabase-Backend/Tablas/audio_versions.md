---
tipo: tabla
capa: db
plataforma: backend
estado: beta
ultima-revision: 2026-12-31
archivo: supabase/migrations/20261231000000_search_quality.sql
archivos:
  - supabase/tests/search_quality.sql
tags: [tabla, musica, busqueda, rls]
---

# Versiones y reportes de audio

La migración requiere el esquema music_private y la tabla admins de [[20261230-music-catalog]]. Las tablas audio_reports y audio_versions tienen RLS y no conceden acceso directo a los clientes.

- audio_report recibe un identificador de vídeo, motivo y campos permitidos de la grabación. Solo se conserva una propuesta pendiente por cuenta y vídeo. Cada reemplazo genera un identificador nuevo para rechazar aprobaciones desactualizadas.
- audio_inbox muestra a administración hasta 100 reportes pendientes. audio_decide los aprueba o rechaza. Solo una aprobación modifica el registro global por vídeo.
- audio_versions devuelve un objeto por identificador revisado para lotes de hasta 200 vídeos. No incluye cuentas ni datos de archivos. [[Desktop-Native-Busqueda]] usa los indicadores de preferencia y advertencia para ordenar los resultados.

## Notas / Changelog

- 2026-12-31 — Prueba con PostgreSQL 17 aislado: revisión administrativa, rechazo de versiones anteriores y confidencialidad de los campos. Migración pendiente de aplicar al entorno remoto.
