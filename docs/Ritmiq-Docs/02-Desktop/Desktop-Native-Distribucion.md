---
tipo: modulo
capa: desktop-main
plataforma: desktop
estado: beta
ultima-revision: 2027-01-01
archivo: apps/desktop-native/scripts/native_release.py
archivos:
  - apps/desktop-native/scripts/test_native_release.py
  - apps/desktop-native/README.md
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
tags: [desktop, rust, linux, actualizaciones]
---

# Distribución de Ritmiq Native en Linux

El canal de GTK usa el destino ritmiq-native-linux-x64. El canal de Electron se mantiene en [[Desktop-Linux]]. Los comandos están en apps/desktop-native/README.md.

## Preparación

package compila con cargo build --release --locked, copia binario e icono a una carpeta nueva y firma el manifiesto con OpenSSL Ed25519. La clave privada es un argumento de ruta en el equipo de publicación, con permisos restringidos. La clave pública se verifica por un canal de confianza independiente. El cliente necesita GTK, GStreamer y los códecs de la distribución; no se incluyen en el paquete.

## Instalación y actualización

publish copia por SSH al directorio privado ritmiq-native-releases/linux-x64 de Cortex. El alias de host debe estar verificado. install crea una instalación por usuario, un lanzador de escritorio y, solo con --automatic, un temporizador systemd cada 12 horas. update comprueba firma, plataforma, versión, ambos SHA-256 y el arranque en modo --licenses antes de cambiar el enlace current. Un bloqueo evita actualizar en paralelo. Se conserva la clave pública inicial.

## Migración y vuelta atrás

La base de [[Desktop-Native-Sincronizacion]] se copia con SQLite backup antes de activar la nueva versión. El cliente sigue reutilizando archivos de Electron por referencia y no copia sesiones. rollback comprueba la firma y recupera el ejecutable anterior. El temporizador no reaplica una versión retirada. La base actual se conserva. La restauración de la copia de SQLite requiere revisión manual y el cierre de la aplicación.

## Notas / Changelog

- 2027-01-01 — Paquete Beta.39 verificado y abierto en Arch y Fedora. En la laptop se conservan el respaldo SQLite, 339 archivos de audio y la reversión a Beta.38.

- 2026-12-31 — Beta.38. Paquete firmado de Beta.38 verificado y abierto en Arch y Fedora 44. En Fedora se conservan el enlace de reversión a Beta.37 y el respaldo de SQLite.

- 2026-12-31 — Paquete firmado de Beta.37 instalado directamente en Fedora 44 y abierto en Hyprland. Se verificaron la base SQLite y el enlace de reversión a Beta.36. Esta instalación no activa el temporizador automático.

- 2026-12-31 — Beta.1: pruebas sin publicación, con claves de prueba, paquetes alterados, copia de base, actualización y reversión. El canal real sigue pendiente de despliegue autorizado.
