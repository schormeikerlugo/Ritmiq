---
tipo: modulo
capa: api
plataforma: backend
estado: beta
ultima-revision: 2027-01-01
archivo: apps/server/scripts/compare-routes.py
archivos:
  - apps/server/scripts/measure-routes.mjs
  - apps/server/scripts/stage-cortex.py
  - apps/server/benchmarks/beta36.jsonl
  - apps/server/deploy/cortex-compose.yml
  - apps/server/src/cortex.integration.test.js
  - apps/pwa/scripts/test-cortex-admin.mjs
  - apps/pwa/scripts/test-replay.mjs
  - packages/server-core/src/admin-page.js
  - packages/server-core/src/cloud-meter.js
  - packages/server-core/src/concurrency.test.js
  - packages/server-core/src/metrics.js
  - packages/server-core/src/workload.js
  - packages/server-core/src/traffic.js
  - packages/server-core/src/music-search.js
  - packages/server-core/src/metadata-cache.js
  - packages/server-core/src/catalogue.js
  - packages/server-core/src/cortex-api.js
  - packages/server-core/src/lan-server.js
  - apps/desktop-native/src/shell/audio_cache.rs
  - apps/ios/Sources/ReplayCache.swift
  - packages/ui/src/lib/library-delta.js
  - packages/ui/src/lib/replay.js
  - packages/ui/src/lib/search-client.js
tags:
  - dominio/player
  - dominio/sync
  - estado/beta
---
# Cortex · Rendimiento de Beta.25 a Beta.36

## Cómo se midió

Se instrumentaron el servidor local y su túnel HTTPS. Las versiones de servidor en producción que se compararon fueron Beta.24, Beta.29 y Beta.36. Las demás fases se verificaron con pruebas aisladas y controles de disponibilidad sobre la versión entonces activa. La sonda `compare-routes.py` requiere SSH a Cortex y una cuenta de servicio autorizada. Guarda únicamente agregados. El JWT permanece en el contenedor. Un permiso de cinco minutos permite medir desde la PC la lectura de 64 KiB de una copia ya disponible. No se registra una escucha.

## Mediciones

Medianas en milisegundos, cinco muestras por versión desde el servidor. El tiempo de red varió entre tandas.

| Operación | Beta.24 local / túnel | Beta.29 local / túnel | Beta.36 local / túnel |
|---|---:|---:|---:|
| Búsqueda en caché | 1,91 / 277,44 | 1,20 / 219,97 | 2,04 / 399,01 |
| Permiso individual | 1,33 / 261,59 | 1,16 / 228,08 | 0,90 / 416,21 |
| Primer bloque de audio | 0,82 / 287,94 | 1,20 / 220,55 | 0,87 / 403,36 |

En Beta.36, tres permisos individuales consecutivos tardaron 1.144,40 ms por HTTPS; el lote con las mismas tres pistas tardó 335,70 ms. En otra tanda de siete rondas se midieron 661,47 y 234,88 ms. La búsqueda de referencia pasó de 11.097 a 3.328 bytes gracias a gzip. Desde la PC, el primer bloque de 4 KiB tardó 1,08 ms por LAN y 767,98 ms por el túnel. Es una medición de red con permiso previo. La salida física puede añadir latencia.

En la repetición final, con cinco rondas, la búsqueda por túnel tuvo una mediana de 199,62 ms. El lote de tres permisos registró 195,82 ms frente a 591,75 ms en serie. Desde la PC, 1,09 ms por LAN y 733,53 ms por túnel para los primeros 4 KiB. La comparación automática con la referencia no señaló regresiones. El intervalo observado entre tandas aconseja separar las variaciones de Internet del tiempo interno.

En Arch se verificaron la ventana de Native Beta.36, ocho formatos sintéticos de audio, MPRIS y la reapertura local. En navegador se verificaron dos reproducciones de AAC fragmentado con una petición, separación de perfiles, limpieza y el panel a 360 y 1.280 px. La web y Electron 1.15.1 se publicaron. El paquete web de TV se compiló sin probar un televisor físico. La laptop Fedora estaba sin conexión y no había herramientas de Apple para validar el código iOS.

## Carga de búsqueda

En un contenedor separado de Cortex con dos CPU y 768 MiB, se probó HTTP real con SQLite, identidades sintéticas y un proveedor de metadatos de 120 ms simulado. Las pruebas por escala partieron con la reserva llena. Con trabajos de registro y descarga ocupados, las consultas nuevas fueron independientes de la cola de audio.

| Cuentas | P95 caché | P95 búsquedas nuevas distintas | Rechazos |
|---:|---:|---:|---:|
| 10 | 16 ms | 137 ms | 0 |
| 25 | 29 ms | 154 ms | 0 |
| 50 | 47 ms | 188 ms | 0 |
| 100 | 90 ms | 255 ms | 0 |

Al pedir lo mismo a la vez se realizó una consulta al proveedor. Con consultas diferentes el límite ordinario es 24; hay 76 reservas temporales, una por cuenta y minuto. Se repone una por segundo y se suspende la reserva tras un error. No hay garantía de 100 peticiones nuevas sostenidas ni se hizo una ráfaga real contra terceros. Ver [[Cortex-v2]].

## Operación y alertas

`/admin` muestra tiempos internos, cola, presión de trabajo, tráfico de salida y contadores parciales de Supabase sin identificadores. No mide la factura ni el tiempo del altavoz. Las copias de archivos por túnel comparten un máximo de 4 Mbps mientras hay reproducción remota y los dos segundos siguientes, configurable. La comparación de versiones señala incrementos por encima del 25 % con un margen mínimo de 50 ms por túnel y 5 ms en local. La línea de base está en `apps/server/benchmarks/beta36.jsonl`. El procedimiento se documenta en `apps/server/README.md`.

## Notas / Changelog

- 2027-01-01 — Activación de `ritmiq-server:beta39-ec9279c2f5` con copia de seguridad e integridad comprobada. El índice autenticado de 96 vídeos devolvió 67 aciertos en 0,99 ms internos, con 392 ms de ida y vuelta por HTTPS en la primera consulta. Las tres transferencias parciales posteriores quedaron registradas como LAN.

- 2027-01-01 — Beta.39: prueba de integración aislada con proveedor sintético de 60 ms, seis solicitudes diferentes y una repetida por grupo. Se completaron 96 preparaciones únicas y 112 entregas en 2239 ms, espera p95 de 73 ms y cero rechazos por saturación. 57 pruebas aprobadas. `download.wait`, `download.duration`, `download.joined`, `download.{lan,tunnel}.{hit,transfer,estado HTTP}` y `current.workers.download.waiting` permiten separar las fases sin guardar credenciales.

- 2026-12-31 — Medición inicial, activación de Beta.29 y Beta.36, pruebas de carga y sonda para próximos despliegues. ADR-074.
