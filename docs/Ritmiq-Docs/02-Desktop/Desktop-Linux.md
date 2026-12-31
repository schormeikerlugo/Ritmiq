---
tipo: modulo
capa: desktop-main
plataforma: desktop
estado: estable
ultima-revision: 2026-12-31
archivo: apps/desktop/scripts/linux-release.py
tags: [desktop, linux, appimage, actualizaciones, cortex]
---

# Ritmiq Desktop en Linux

## Descargas y edición

`apps/desktop/main/cortex.js` selecciona la ruta al descargar: reutiliza primero el audio de SQLite, después intenta el servidor doméstico por LAN si `/health` identifica a Ritmiq, luego `https://ritmiq.org`. La decisión de red se comparte durante 45 segundos. El modo «Mi PC» omite Cortex. Si la transferencia falla, se conserva la alternativa local de `yt-dlp`. La LAN por HTTP solo es apropiada en redes de confianza y no recibe credenciales. Los tokens remotos viajan exclusivamente por HTTPS.

La transferencia escribe un archivo temporal, verifica tipo, cabecera M4A y tamaño anunciado (hasta 512 MiB), corrige la duración DASH y renombra antes de registrar la descarga. El cliente confirma `X-Ritmiq-Delivery` en Supabase tras guardar el archivo. Solo las entregas completas con comprobante de Cortex participan en [[20261230-music-catalog]]. Una copia local, una reproducción o una precarga no generan derechos de edición.

`library:update` guarda título, artista, álbum, `cover_url` y `metadata_edited` sin cambiar la ruta de audio. En el arranque se recupera primero la biblioteca local de la cuenta. Las correcciones del servidor se replican en SQLite sin sobrescribir las descargas. La base instalada se mantiene en `~/.config/@ritmiq/desktop/ritmiq.sqlite`.

## Publicar una versión

1. En la PC de publicación, preparar el entorno de producción y la dependencia nativa para el ABI de Electron. Cambiar la versión de `apps/desktop/package.json`. Compilar con `pnpm --filter @ritmiq/desktop run build:linux`. `scripts/public-env.js` genera una lista cerrada de valores públicos del cliente. Mantener el archivo de entorno raíz fuera del paquete.
2. Comprobar el arranque y las pruebas de `main/cortex.test.js` y `main/devices.test.js` con `ELECTRON_RUN_AS_NODE=1` y el binario de Electron. Ejecutar `python3 -B apps/desktop/scripts/test_linux_release.py`.
3. La primera instalación ya generó una clave Ed25519 en `~/.config/ritmiq-release/key.pem` con permisos privados. No regenerarla ni enviarla al servidor o a la laptop. La clave pública se fija en cada equipo durante el alta. El comando `init-key` se reserva para un canal nuevo.
4. Publicar con `python3 apps/desktop/scripts/linux-release.py publish apps/desktop/release/Ritmiq-<versión>.AppImage`. Se firman versión, plataforma, tamaño y SHA-256. Cortex recibe por SSH el paquete y el manifiesto firmado en `~/ritmiq-desktop-releases/linux-x64/`, fuera del servidor web. Cada cambio requiere un número de versión superior.

## Instalación y comprobación

El alta requiere Linux x86_64, Python 3, OpenSSL compatible con Ed25519, `systemd --user` y un alias SSH `cortex` ya verificado y accesible sin preguntas interactivas. Transferir el instalador, la clave **pública** y el icono por un canal de confianza. Ejecutar `python3 linux-release.py install public.pem icon.png`.

`ritmiq-desktop-update.timer` programa la comprobación al inicio de la sesión de usuario y cada 12 horas, con hasta dos minutos de variación. El servicio rechaza firmas o archivos alterados y versiones anteriores. Solo cambia el enlace `~/Applications/Ritmiq.AppImage` tras la verificación. Si no alcanza Cortex, se conserva la versión activa y se reintenta en la próxima ejecución. Una sesión abierta sigue usando su versión hasta volver a abrir la aplicación.

- Comprobar ahora: `systemctl --user start ritmiq-desktop-update.service`.
- Consultar resultado: `journalctl --user -u ritmiq-desktop-update.service -n 10`.
- Pausar: `systemctl --user disable --now ritmiq-desktop-update.timer`.
- Lanzador del menú: `~/.local/share/applications/ritmiq.desktop`. El script `~/.local/lib/ritmiq-desktop/launch` extrae el AppImage si falta FUSE 2.
- Los respaldos anteriores al alta de 1.13.0 están en `~/.local/state/ritmiq-desktop/before-1.13.0/`. Guardar esta carpeta en privado. La copia de SQLite no contiene los archivos de audio.

## Notas / Changelog

- 2026-12-31 — Electron 1.15.1: resultados de Cortex, caché temporal de AAC fragmentado, permisos en lote y [[20261231-library-delta-web]].

- 2026-12-31 — Versión 1.14.0 firmada en la PC y publicada en Cortex. `createCortex().download({session,...})` solicita el permiso de cinco minutos por HTTPS en paralelo con la comprobación LAN; el JWT permanece fuera de la URL. Se comprobó el arranque en un perfil temporal, la firma y la actualización local. No se pudo comprobar el equipo Fedora.
- 2026-12-30: versión 1.13.0 instalada en Arch Linux y Fedora. Verificados inicio, conservación de archivos, integridad SQLite y revisión de versiones desde el servicio de usuario.
