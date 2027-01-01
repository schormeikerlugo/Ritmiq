---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2027-01-01
archivo: apps/desktop-native/scripts/benchmark.py
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/examples/performance.rs
  - apps/desktop-native/scripts/launch-benchmark.py
  - apps/desktop-native/scripts/electron-benchmark.cjs
  - apps/desktop-native/scripts/check-benchmark.py
  - apps/desktop-native/samples/performance.json
  - apps/desktop-native/README.md
  - apps/desktop-native/src/assets.rs
  - apps/desktop-native/src/audio.rs
  - apps/desktop-native/src/main.rs
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/catalog.rs
  - apps/desktop-native/src/shell/collection.rs
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/discovery.rs
  - apps/desktop-native/src/shell/library.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/style.css
tags: [desktop, rust, gtk4, rendimiento, electron]
---

# Ritmiq Native — rendimiento y comparación con Electron

Fase 8 de [[Decisiones-Tecnicas-ADR#ADR-062 — Coste del reproductor y listas grandes en GTK4 (2026-12-31)|Desktop 2.0]]. Continúa [[Desktop-Native-Social]]. La referencia instalada es [[Desktop-Linux|Electron 1.13.0]]. Instrucciones reproducibles en `apps/desktop-native/README.md`. Resultados sin procesar en `samples/performance.json`.

## Cómo se mide

- Plataformas: PC Arch Linux y laptop Fedora. Wayland aislado con Cage 0.3.1, wlroots 0.20.3, Pixman, GTK/Cairo y Chromium por software. Tamaño 1280×720. Cada lanzamiento dispone de un perfil vacío o de una base de prueba. Se excluyen el compositor y los servicios de audio.
- `scripts/launch-benchmark.py` ejecuta la distribución de Electron ya extraída y el binario nativo optimizado en Bubblewrap, con red privada, HOME vacío y D-Bus propio. Cada programa tiene su referencia de pantalla. Se mide desde el lanzamiento hasta que la región del formulario coincide con la referencia, con tolerancia de 8 niveles de luminancia y menos del 0,5 % de píxeles distintos. Se verifica que el compositor esté vacío entre lanzamientos. Se informa la mediana de tres ensayos, sin incluir extracción. El panel animado de Electron está fuera de la región de comparación; su actividad sí cuenta en el consumo.
- `scripts/benchmark.py` y `scripts/electron-benchmark.cjs` reutilizan la playlist de 48 pistas de [[Desktop-Referencia-Visual]]. El proceso principal de prueba aísla IPC y red y sirve la señal generada por FFmpeg al renderer original y su preload. `examples/performance.rs` ejecuta Shell::local con un perfil SQLite sintético. Se reproducen datos FLAC mono de 48 kHz con las pilas de audio de cada cliente. Se verifican el avance y el flujo de salida en PipeWire privado con salida nula. El tiempo de inicio del programa de prueba se guarda por separado del de los ejecutables completos.
- CPU equivale al tiempo de usuario y sistema del árbol de procesos dividido por el intervalo; 100 % equivale a un núcleo. PSS reparte las páginas compartidas proporcionalmente. Se toma una muestra de 20 segundos por condición tras tres segundos de estabilización. El verificador rechaza procesos inaccesibles, tiempos insuficientes o audio sin avance. No se estiman batería, consumo en GPU, pico de memoria ni latencia de altavoces reales.

## Arranque de los ejecutables completos

| Sistema | Electron 1.13.0 | Native alpha.7 | Native alpha.8 |
| --- | ---: | ---: | ---: |
| Arch Linux | 775,6 ms | 473,1 ms | 216,4 ms |
| Fedora | 1.597,0 ms | 1.306,7 ms | 538,8 ms |

En Fedora se repitió la prueba una vez terminada la compilación. Se conserva el primer ensayo en `launch` y la repetición en `launch_repeat` (usada en la tabla). El primer ensayo dio 1.889,7 ms en Electron y 813,9 ms en Native alpha.8. `scripts/check-benchmark.py samples/performance.json --enforce` valida el arranque en menos de 1,5 s y los límites de CPU y PSS de la playlist. El ejecutable de Arch pesa 10,19 MiB; queda por medir el paquete instalable.

## Consumo con la playlist

| Sistema | Cliente | PSS reposo | CPU reposo | PSS FLAC | CPU FLAC |
| --- | --- | ---: | ---: | ---: | ---: |
| Arch | Electron | 326,25 MiB | 0,05 % | 341,07 MiB | 25,15 % |
| Arch | Native alpha.8 | 44,40 MiB | 0,00 % | 51,16 MiB | 2,30 % |
| Fedora | Electron | 328,13 MiB | 0,20 % | 341,44 MiB | 60,82 % |
| Fedora | Native alpha.8 | 46,80 MiB | 0,00 % | 53,27 MiB | 4,80 % |

En la misma prueba, alpha.7 registró 55,29 % y 104,86 % de CPU con portada. En [[Desktop-Native-Audio]] se había medido un archivo local sin portada. La repetición de ese escenario en Arch con el ejecutable completo de alpha.8 dio 69,72 MiB y 1,20 % de CPU con FLAC, 69,88 MiB y 1,20 % con ecualizador.

## Costes corregidos

1. `audio::init` inicializa GStreamer una vez. Se prepara al abrir una biblioteca o una cuenta y en el trabajador que importa archivos locales. El formulario de acceso con perfil vacío no depende de la exploración de complementos. El motor y Ajustes comprueban la inicialización antes de usar GStreamer.
2. `Icon::render` reutiliza los SVG de Lucide por hilo y variante. Las portadas sintéticas se crean bajo demanda. En Cairo la portada del reproductor se rasteriza una vez a escala de pantalla. La vista agrupa las actualizaciones pasivas de posición cada 500 ms, mientras el motor mantiene el muestreo de 250 ms para MPRIS. En aceleración gráfica se mantiene el giro CSS de 16 segundos. Los indicadores de racha y mes no cambian.
3. `virtual_rows` conserva la secuencia completa para la cola, Artistas y Añadir canciones. Sobre 80 entradas, GtkListView crea solo las filas visibles y de reserva. La cola usa índices de posición incluso si una pista está repetida. La búsqueda se aplica a todo el conjunto. `Catalog::artists` acumula las reproducciones por artista en una pasada.
4. Con 1.065 canciones, abrir la cola pasó de 683,6 a 122,2 ms en Arch y de 1.796,4 a 358,4 ms en Fedora. El incremento de PSS sobre la playlist pasó de 72,42 a 8,59 MiB en Arch y de 73,86 a 9,07 MiB en Fedora. Añadir canciones pasó de 409,4 a 72,0 ms y de 1.141,6 a 253,7 ms. Cada transición se observó una vez hasta el pintado siguiente.

## Verificación y límites

34 pruebas normales por plataforma. La prueba GTK con el perfil temporal verifica además el final de la cola, la búsqueda y el alta de la última canción y 1.065 artistas. En Arch pasaron los ocho formatos de audio sintético y los controles MPRIS en la sesión aislada. Respecto a las capturas GTK de la fase 6, 45/46 imágenes del catálogo y 10/40 de la ventana coincidieron exactamente. El resto difiere en hasta 164 píxeles por imagen, en el contorno del disco y el texto de versión de Ajustes. Se mantuvo la geometría de Inicio.

Antes de reemplazar Electron hay que verificar GPU y audio físicos, cuentas reales y funcionamiento entre dispositivos. Faltan la búsqueda externa, Spotify, letras sincronizadas, edición global con autorización y revisión, publicación de escuchas y presencia, administración avanzada de Jam y distribución nativa con actualización firmada y reversión. El acceso de GTK y el de Electron todavía difieren en composición. La matriz de pendientes se mantiene en el README.

## Notas / Changelog

- 2027-01-01 — Con Cortex Beta.39, mediana hasta los primeros 4 KiB de audio con permiso previo: Arch 1,25 ms LAN y 538,72 ms por túnel (5 muestras); Fedora 5,69 y 370,22 ms (3 muestras). Tres solicitudes simultáneas de 64 KiB a `/download` en LAN desde Fedora dieron HTTP 206 en 22,54–28,94 ms. No se descargó una playlist real completa.

- 2027-01-01 — Beta.39: en GTK aislado la primera pasada de 96 pistas sintéticas (1 MiB por archivo válido, un 503 con espera de 3 s y un fallo individual) tardó 5,35 s en Arch y 3,11 s en Fedora. Se recuperó la única pista pendiente por separado. Estas pruebas incluyen una pausa para capturar la interfaz y no miden al proveedor real.

- 2026-12-31 — Beta.38. En Beta.38, con Cortex Beta.36 y tres lecturas autorizadas por ruta, la mediana hasta los primeros 4 KiB fue 1,31 ms LAN / 463,49 ms túnel en Arch y 3,56 / 205,73 ms en Fedora. Se mide el audio de Cortex con permiso emitido, por separado del canal Realtime de Jam. 78 pruebas ordinarias y el mando simulado pasaron en ambos equipos.

- 2026-12-31 — Beta.37 en Fedora 44: tres muestras de 64 KiB autorizados sobre un archivo existente. Mediana hasta 4 KiB: 4,27 ms LAN y 413,54 ms HTTPS. Hasta 64 KiB: 11,87 ms y 614,13 ms. La firma previa por HTTPS se mide aparte. Pasaron 76 pruebas ordinarias en Arch y Fedora, además de la prueba de lote aislada en ambos equipos.

- 2026-12-31 — Beta.36: 200/200 consultas locales en 1.015 pistas, mediana 0,145 ms. Hyprland detenido: 208,43 MiB PSS y 0 % de un núcleo en 20 s. Prueba aislada FLAC: 190,46 MiB y 6,15 %. Ver [[Cortex-Rendimiento-Beta36]].

- 2026-12-31 — Beta.24: tras 15 s de estabilización y 20 s de muestra, Broadway: reposo 103,36 MiB PSS y 0 % de un núcleo; FLAC 186,18 MiB y 6,15 %; FLAC con ecualizador 186,58 MiB y 6,35 %. En Hyprland, sesión real detenida: 188,03 MiB y 0,2 %. La salida de sonido física y el arranque en frío por Internet quedan sin medir.

- 2026-12-31 — Se ensayó la ruta de archivos de Cortex por SSH con 20 inicios de WAV: 8,35 ms de mediana y 9,42 ms p95 al primer PCM. Excluye la firma y la salida física. Ver [[Cortex-v2]].

- 2026-12-31 — Alpha.9: [[Desktop-Native-Interfaz]]. La revisión de interfaz posterior sustituye el acceso anterior, mantiene las pruebas de rendimiento históricas y acota la actividad de las partículas.

- 2026-12-31 — 2.0.0-alpha.8. Comparación aislada, preparación de GStreamer bajo demanda, optimización de redibujado y listas virtualizadas.
