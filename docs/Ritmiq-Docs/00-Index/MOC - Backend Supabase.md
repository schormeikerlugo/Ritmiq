---
tipo: moc
capa: supabase
plataforma: ambas
estado: estable
ultima-revision: 2026-12-31
tags: [moc, supabase, backend]
---

# MOC — Backend Supabase

Ruta en repo: `supabase/`

## Edge Functions

```dataview
TABLE estado, ultima-revision
FROM "09-Supabase-Backend/Edge-Functions"
WHERE tipo = "edge-function"
SORT file.name ASC
```

## Tablas

- [[audio_versions]] — revisión de versiones y reportes de audio.

```dataview
TABLE estado, ultima-revision
FROM "09-Supabase-Backend/Tablas"
WHERE tipo = "tabla"
SORT file.name ASC
```

## Migraciones

- [[20261230-music-catalog]] — revisión de títulos, propuestas y derechos de edición.

```dataview
TABLE estado, ultima-revision
FROM "06-DB/Migraciones"
WHERE tipo = "migracion"
SORT file.name ASC
```

## Cliente desde apps

- [[supabase|cliente packages/api]]
- [[supabase|helper UI]]


## Notas / Changelog

- 2026-12-31 — [[20261231-library-delta-web]] extiende la lectura diferencial de GTK con los campos que necesita la UI web.

- 2026-12-31 — [[20261231-library-delta]]: [[library_clock]] y [[library_dirty]] para sincronización incremental. Ver [[Cortex-v2]].
