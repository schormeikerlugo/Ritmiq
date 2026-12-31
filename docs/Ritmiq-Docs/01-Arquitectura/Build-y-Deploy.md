---
tipo: arquitectura
capa: meta
plataforma: ambas
estado: estable
ultima-revision: 2026-12-31
archivo: turbo.json
tags: [arquitectura, build, deploy]
---

# Build y Deploy

## Desktop

- Vite empaqueta `apps/desktop/renderer`.
- `apps/desktop/main` y `apps/desktop/preload` se incluyen en el ASAR.
- Empaquetado final con `electron-builder` (ver `apps/desktop/build-resources/`).
- Salida en `apps/desktop/release/`.
- Publicación e instalación: [[Desktop-Linux]]. La firma de cada paquete nuevo requiere la clave local de la PC.
- Recompilación de nativos: `pnpm rebuild better-sqlite3` y luego `pnpm --filter @ritmiq/desktop run rebuild:native`.

## Notas / Changelog

- 2026-12-31 — El despliegue de Cortex verifica el respaldo y la salud del servicio. `apps/server/scripts/compare-routes.py` mide por versión y guarda resultados agregados. Ver [[Cortex-Rendimiento-Beta36]].

- 2026-12-31 — Electron 1.14.0 y PWA publicados con `VITE_RITMIQ_HISTORY=mirror`. Para Vercel el proyecto ritmiq-desktop tiene la raíz en apps/desktop. En una copia de compilación limpia se incluyen ahí vercel.json, middleware.js y api/ de la raíz, y se usan los valores públicos de producción de Vite. El build filtra @ritmiq/pwa y omite scripts nativos de Electron. Verificar los recursos de la salida precompilada antes de promoverla a ritmiq.app. `.vercelignore` excluye entornos, claves y servicios privados.
- 2026-12-30: Desktop 1.13.0, configuración pública mínima y distribución privada verificada con Cortex.

## PWA

- Vite build → `apps/pwa/dist/`.
- Deploy a Vercel (ver `vercel.json` y `.vercelignore`).
- `scripts/vercel-postbuild.js` corre tras el build.
- Genera splashscreens con `scripts/generate-splash.sh`.

## Supabase

- Migraciones SQL en `supabase/migrations/` (push con `pnpm supabase:push`).
- Edge Functions: deploy con `scripts/deploy-cloud-functions.sh` y `scripts/deploy-sign-stream.sh`.
- Snippets reutilizables: `supabase/snippets/`.

## Middleware Vercel

`middleware.js` en la raíz aplica reglas a la PWA en producción. Pendiente documentar en F3.

## Pendiente (F1+)

- Detallar `apps/desktop/scripts/` y `build-resources/`.
- Documentar cada script de deploy.
