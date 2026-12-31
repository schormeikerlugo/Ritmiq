---
tipo: moc
capa: desktop-main
plataforma: desktop
estado: estable
ultima-revision: 2026-12-31
tags: [moc, desktop]
---

# MOC — Desktop

- Producción: `apps/desktop/` (Electron 1.15.1).
- [[Desktop-Native-Busqueda]] — Beta.24: búsqueda en [[Cortex-v2]], discografías, pistas individuales y caché de carátulas.
- [[Desktop-Native-Distribucion]] — Beta.1: instalación paralela, firmas, actualizaciones y reversión del cliente GTK.
- [[Desktop-Native-Catalogo]] — escucha, búsqueda, importación, recomendaciones y edición del catálogo en GTK.
- [[Desktop-Native-Experiencia]] — 2.0.0-alpha.10: guía, racha, trofeos, historial, letras y espectro de audio.
- [[Desktop-Native-Interfaz]] — 2.0.0-alpha.12: opacidad en Hyprland, orientación de fotos, transiciones y estilos GTK4.
- [[Desktop-Native-Rendimiento]] — fase 8: arranque, CPU, memoria y comparación de las dos implementaciones.
- [[Desktop-Native-Social]] — fase 7: Amigos, perfil, compartir, Jam, TV, actividad y ajustes.
- [[Desktop-Native-Sincronizacion]] — fase 6: perfiles SQLite, autenticación, sincronización de playlists y descargas desde Cortex.
- [[Desktop-Native-Audio]] — fase 5: reproducción de archivos locales con GStreamer, PipeWire, ecualizador y MPRIS.
- [[Desktop-Native-Biblioteca]] — fase 4: canciones, selección, playlists, artistas y álbumes en el perfil de muestra.
- [[Desktop-Native-Ventana]] — `apps/desktop-native/` (Rust + GTK4, fase 3: navegación y transporte simulado).
- [[Desktop-Native-Diseno]] — sistema de diseño y galería `--gallery` de la fase 2.

## Procesos

- **Main**: `apps/desktop/main/` (Node + Electron)
- **Preload**: `apps/desktop/preload/index.cjs` (puente seguro)
- **Renderer**: `apps/desktop/renderer/` (React + Vite, monta `@ritmiq/ui`)
- [[Desktop-Linux]] — descargas con Cortex, firma, instalación y actualizaciones privadas.
- [[Desktop-Referencia-Visual]] — auditoría de 1.13.0 y comparación con el futuro cliente Rust/GTK4.

## Notas (auto-generado)

```dataview
TABLE file.folder AS "Carpeta", tipo, estado, ultima-revision
FROM "02-Desktop"
WHERE tipo != "moc"
SORT file.folder, file.name ASC
```

## Funcionalidades clave

- IPC entre main y renderer → [[ipc]]
- Servidor LAN para streaming a PWA → [[lan-server]]
- DB local SQLite → [[db]]
- Tunnel Cloudflared → [[cloudflared]]
- Detección de cookies del navegador → [[cookies-detect]]
- Binarios yt-dlp/ffmpeg → [[ytdlp-path]]
- Emparejamiento de dispositivos → [[devices]]


## Notas / Changelog

- 2026-12-31 — Beta.37 de Native: [[Desktop-Native-Sincronizacion]] y [[Desktop-Native-Catalogo]] documentan la recuperación de descargas, rutas y pruebas en Fedora.

- 2026-12-31 — Native Beta.36 y Electron 1.15.1: caché temporal, permisos en lote y búsqueda unificada. Ver [[Cortex-Rendimiento-Beta36]].

- 2026-12-31 — Electron 1.14.0 publicado por el canal firmado de [[Desktop-Linux]]. La instalación en Arch quedó verificada. La laptop Fedora estaba sin conexión.

- 2026-12-31 — Beta.24: ver [[Cortex-v2]], [[Desktop-Native-Busqueda]] y [[Desktop-Native-Sincronizacion]].
