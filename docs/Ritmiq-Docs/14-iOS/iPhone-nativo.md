---
tipo: guia
capa: cliente
plataforma: iOS
estado: en-desarrollo
ultima-revision: 2026-12-22
archivo: apps/ios/project.yml
tags: [ios, swiftui, rust, avplayer]
---

# iPhone nativo

Primera integración: iniciar sesión con correo y contraseña de una cuenta existente, autorizar el dispositivo en el servidor, leer la biblioteca y reproducir. El modo de prueba genera tres pistas WAV independientes de las cuentas. Véase [[Decisiones-Tecnicas-ADR]] (048).

## Compilación

En un Mac con Xcode, simulador de iPhone, Rust instalado mediante rustup, Python 3 y XcodeGen, ejecutar desde `apps/ios`:

```sh
bash prepare.sh
open Ritmiq.xcodeproj
```

El proyecto generado requiere iOS 17 y se dirige al iPhone. El script compila para simulador y dispositivo. Repetir tras editar Rust, `project.yml` o configuración. Elegir el equipo de firma en Xcode o definir `RITMIQ_TEAM` antes de generar el proyecto. El identificador es `org.ritmiq.ios` y requiere su propio perfil de desarrollo.

`resources.py` usa `.env.production` de la raíz, `apps/ios/.env` o variables de entorno, en ese orden de prioridad creciente. Solo empaqueta `VITE_SUPABASE_URL`, `VITE_SUPABASE_ANON_KEY` y `VITE_SERVER_URL`. Usar endpoints HTTPS y únicamente la clave pública. Sin configuración, queda disponible la sesión local. `Generated/` y el proyecto Xcode están excluidos de Git.

## Componentes

- `RitmiqApp.swift`: biblioteca, búsqueda, playlists, minirreproductor y pantalla de reproducción. La sesión de prueba no solicita acceso al servidor.
- `Library.swift`: REST de Supabase bajo la sesión del usuario, `/pair` del servidor, credenciales en Keychain y `/stream` con token de dispositivo. No registrar URL de reproducción. La biblioteca se carga al conectar y es de solo lectura.
- `Player.swift`: una instancia de `AVPlayer`, eventos de audio, controles del sistema y restauración en pausa por cuenta. Guarda los identificadores y la posición cada diez segundos y al salir de primer plano.
- `crates/ritmiq-playback/src/lib.rs` y `Bridge/Playback.h`: `rq_restore`, `rq_next` y `rq_previous`. El índice igual al tamaño indica fin. La lista ordenada de pistas vive en Swift.

## Verificación

`cargo test --locked --manifest-path crates/ritmiq-playback/Cargo.toml` funciona en Linux. Con Swift instalado, `bash apps/ios/check-bridge.sh` comprueba la sintaxis y enlaza el motor Rust con los modelos y la cola en Swift. No ejecuta los servicios de iOS. `.github/workflows/ios.yml` compila sin firma y ejecuta XCTest en macOS.

En iPhone, reproducir «Primer pulso», bloquear, cambiar de pista con auriculares y desconectarlos. Comprobar pausa, reanudación, interrupciones y restauración. Repetir con una cuenta autorizada durante 30 minutos por Wi-Fi y datos. La sesión local no equivale a descargas de la biblioteca.

## Notas / Changelog
- 2026-12-22: primera integración nativa. Pendientes las descargas persistentes, edición, registro, Amigos y Jam.
