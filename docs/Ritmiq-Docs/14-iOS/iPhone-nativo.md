---
tipo: guia
capa: cliente
plataforma: iOS
estado: en-desarrollo
ultima-revision: 2026-12-23
archivo: apps/ios/project.yml
tags: [ios, swiftui, rust, avplayer]
---

# iPhone nativo

Versión 1.2: interfaz SwiftUI basada en la PWA móvil. El modo de prueba usa tres pistas WAV y mantiene los cambios de biblioteca en memoria. La cola y el tema se conservan entre sesiones. Véase [[Decisiones-Tecnicas-ADR]] (048 a 050).

## Compilación

En un Mac con Xcode, simulador de iPhone, Rust instalado mediante rustup, Python 3 y XcodeGen, ejecutar desde `apps/ios`:

```sh
bash prepare.sh
open Ritmiq.xcodeproj
```

El proyecto generado requiere iOS 17 y se dirige al iPhone. El script compila para simulador y dispositivo. Repetir tras editar Rust, `project.yml` o configuración. Elegir el equipo de firma en Xcode o definir `RITMIQ_TEAM` antes de generar el proyecto. El identificador es `org.ritmiq.ios` y requiere su propio perfil de desarrollo.

`resources.py` usa `packages/ui/src/assets/logotipo.png` y `lucide.json` para generar los recursos de Xcode y la licencia de Lucide. Para renovar los iconos ejecutar `node export-icons.mjs` desde `apps/ios` con las dependencias de `packages/ui` instaladas, guardar el JSON en Git y repetir la preparación. El binario usa imágenes vectoriales, sin dependencias de JavaScript en ejecución.

`resources.py` usa `.env.production` de la raíz, `apps/ios/.env` o variables de entorno, en ese orden de prioridad creciente. Solo empaqueta `VITE_SUPABASE_URL`, `VITE_SUPABASE_ANON_KEY` y `VITE_SERVER_URL`. Usar endpoints HTTPS y únicamente la clave pública. Sin configuración, queda disponible la sesión local. `Generated/` y el proyecto Xcode están excluidos de Git.

## Componentes

- `RitmiqApp.swift`, `Design.swift` y `MusicTabs.swift`: colores del tema móvil de `tokens.css`, tipografía del sistema, iconos Lucide, tema claro, oscuro o del sistema. Barra fija de Inicio, Buscar, Biblioteca, Amigos y Ajustes. Descargados está en Biblioteca.
- `AccessView.swift`: acceso, registro y solicitud de recuperación usando Supabase. Los enlaces del correo siguen el retorno web configurado. No se modifican las reglas de autorización del servidor.
- `Home.swift`: saludo, accesos, cola actual, historial de hasta 500 eventos, canciones incompletas, clasificación de 30 días, mezclas de la función `recommendations`, artistas presentes en la biblioteca y descargas. La selección aún no combina los resultados con `yt-recs` ni registra el historial desde iOS.
- `SearchScreen.swift`, `CollectionViews.swift` y `SongViews.swift`: 14 categorías, búsqueda de canciones en el servidor al confirmar y filtros de artistas y playlists locales. Portadas, búsqueda dentro de una playlist, descarga y cola. Se mantiene la creación de playlist con el botón +; falta la importación de Spotify en iOS.
- `Community.swift`: consultar amigos con `friend_changes`, presencia, solicitudes entrantes y música compartida al entrar o refrescar. La búsqueda filtra amigos existentes. Jam abre la web externa. El perfil permite editar nombre y visibilidad. Pendientes las acciones de solicitudes, la presencia en tiempo real, las notificaciones y el motor de Jam nativo.
- `NowPlaying.swift` y `Lyrics.swift`: minirreproductor de 64 puntos, controles a pantalla completa, fondo por saturación de la portada, cola y visualizador decorativo. Se consultan `track_lyrics` y la función `lyrics`; las marcas LRC permiten saltar a una línea. No se fuerza la generación de letras en el servidor.
- `Library.swift`: REST de Supabase bajo la sesión del usuario, `/pair` del servidor, credenciales en Keychain y `/stream` con token de dispositivo. No registrar URL de reproducción. `/yt/search` y `/download` reciben la autorización en el encabezado. La búsqueda reutiliza canciones por `yt_id`; un conflicto al insertar se resuelve buscando el registro propio.
- `Catalog.swift`: lista local por cuenta, recarga al iniciar y al deslizar en Inicio o Biblioteca. Las escrituras requieren conexión; para Favoritas se reutiliza `ensure_favorites()` si falta la playlist. El modo de prueba no sincroniza.
- `Artwork.swift`: caché de respuestas HTTP (120 MB en disco) y de miniaturas decodificadas (32 MB en memoria). Comparte la carátula de 1080 px entre reproductor y controles del sistema.
- `Downloads.swift`: `URLSession` de fondo, dos conexiones por host y reintento manual. Comprueba HTTP, longitud cuando está disponible y que AVFoundation abra el audio antes de moverlo a Application Support. La carpeta se excluye de las copias de seguridad y se separa por usuario. Eliminar una descarga conserva la canción en la biblioteca.
- `Player.swift`: una instancia de `AVPlayer`, eventos de audio, controles del sistema y restauración en pausa por cuenta. Guarda los identificadores y la posición cada diez segundos y al salir de primer plano.
- `crates/ritmiq-playback/src/lib.rs` y `Bridge/Playback.h`: `rq_restore`, `rq_next` y `rq_previous`. El índice igual al tamaño indica fin. La lista ordenada de pistas vive en Swift.

## Verificación

`cargo test --locked --manifest-path crates/ritmiq-playback/Cargo.toml` funciona en Linux. Con Swift instalado, `bash apps/ios/check-bridge.sh` comprueba la sintaxis y enlaza el motor Rust con los modelos y la cola en Swift. No ejecuta los servicios de iOS. `.github/workflows/ios.yml` compila sin firma y ejecuta XCTest en macOS.

`NavigationTests.swift` recorre las cinco pestañas en modo de prueba, captura pantallas, cambia el tema, crea una playlist y comprueba la navegación de acceso sin enviar formularios. `PlaybackTests.swift` incluye casos de historial, saludo, recomendaciones, letras, descargas y cola.

En iPhone, reproducir «Primer pulso», bloquear, cambiar de pista con auriculares y desconectarlos. Comprobar pausa, reanudación, interrupciones y restauración. Repetir con una cuenta autorizada durante 30 minutos por Wi-Fi y datos. Descargar una playlist, activar modo avión, volver a iniciar y escuchar desde Biblioteca → Descargados. Las descargas previas de la PWA permanecen en el navegador.

## Notas / Changelog
- 2026-12-23: versión 1.2, estructura móvil de la PWA, temas, reproductor, perfiles, historial, letras y navegación de acceso. Comparación de capturas con datos de prueba en iPhone 13 Pro Max simulado. Pendiente comprobar los servicios con una sesión real.
- 2026-12-22: versión 1.1, navegación nativa, búsqueda remota, gestión de playlists y cola, persistencia y pruebas de interfaz en simulador.
- 2026-12-22: primera integración nativa.
