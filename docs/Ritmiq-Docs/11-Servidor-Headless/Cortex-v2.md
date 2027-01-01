---
tipo: modulo
capa: api
plataforma: backend
estado: beta
ultima-revision: 2027-01-01
archivo: packages/server-core/src/cortex-api.js
tags:
  - dominio/sync
  - estado/beta
archivos:
  - packages/server-core/src/catalogue.js
  - packages/server-core/src/cortex-api.js
  - packages/server-core/src/listening.js
  - packages/server-core/src/music-account.js
  - packages/server-core/src/music-index.js
  - packages/server-core/src/metadata-cache.js
  - packages/server-core/src/metrics.js
  - packages/server-core/src/maintenance.js
  - packages/server-core/src/media-file.test.js
  - packages/server-core/src/progressive-audio.js
  - packages/server-core/src/music-catalog.js
  - packages/server-core/src/lan-server.js
  - packages/server-core/src/devices.js
  - packages/server-core/src/device-cookies.js
  - apps/server/src/cortex.integration.test.js
  - apps/server/src/endpoint-registry.js
  - apps/server/scripts/measure-cortex.py
  - apps/server/docker-compose.yml
  - packages/ui/src/lib/remote-admin.js
  - apps/desktop-native/src/shell/music_account.rs
---
# Cortex v2 · Beta.24

## Solicitudes y permisos

`POST /v2/{music,metadata,art,spotify,ticket,account,plays,history,stats,recommendations}` comprueba el JWT, el rol authenticated, el vencimiento y el acceso de la cuenta. Cada operación admite 120 solicitudes por cuenta y minuto y un cuerpo JSON de hasta 64 KiB. La identidad proviene del token. Los clientes usan el origen HTTPS de Ritmiq para la sesión y una firma de cinco minutos por pista para el audio. Los dispositivos aprobados conservan su propia autorización. Las escuchas temporales firmadas solo leen copias presentes.

## Catálogo

`music-index.js` normaliza consultas de metadatos de YouTube Music y procesa canciones, artistas, continuaciones y álbumes. Las consultas idénticas comparten trabajo. `metadata-cache.js` guarda hasta 128 entradas en RAM y 64 MiB de datos JSON en SQLite; revalida resultados anteriores durante un día adicional. Búsqueda: 24 h; artista: 7 días; álbum: 30 días; vacíos: 15 minutos. El catálogo de `catalogue.js` conserva hasta 50.000 pistas públicas más las revisadas. Las correcciones aprobadas tienen prioridad. Los archivos personales y las sesiones quedan fuera del índice.

## Privacidad y operaciones

`music-account.js` admite estado, vinculación explícita, metadatos y desvinculación. En el servidor la clave externa es obligatoria; Electron usa safeStorage y Native usa Secret Service. Los trabajos compartidos no usan la cuenta del propietario. En Compose no se monta el socket de Docker. El anterior noVNC depende de una instalación separada.

`listening.js` registra escuchas por (cuenta, UUID), conserva la mayor duración y calcula estadísticas y mezclas del catálogo. La selección de historial propio requiere reconciliar antes el histórico y validar rachas entre clientes. La biblioteca permanece bajo autorización de Supabase con [[20261231-library-delta]]. Ver [[Desktop-Native-Sincronizacion]].

`maintenance.js` espacia los sondeos sin trabajo hasta 6 h (biblioteca y portadas) o 30 min (correcciones). `GET /admin/api/metrics` requiere autorización de administración y mide bytes escritos, primera escritura HTTP y final, con percentiles sobre 256 muestras. Las mediciones de decodificación se hacen en el cliente.

## Validación y despliegue

El ensayo de Cortex se ejecutó en un contenedor separado, con cuentas sintéticas, sin volumen real y con red externa deshabilitada. La prueba `apps/server/scripts/measure-cortex.py` usa el servicio de archivos de la compilación, SSH y un WAV sintético. No incluye firma, túnel público, hardware ni resolución externa. Para desplegar, verificar acceso de todos los clientes, restauración de copias y configuración de secretos según `apps/server/README.md`. El 31 de diciembre se activó la imagen ritmiq-server:beta24-22b47ea783 con `apps/server/deploy/cortex-compose.yml`. La prueba previa en Cortex pasó 47 casos; 128 lecturas HTTP simultáneas de intervalos de 64 KiB dieron p95 de 161,16 ms al primer byte en el contenedor. Tras el cambio, LAN y HTTPS respondieron con API 2, el acceso sin credenciales devolvió 401 y SQLite superó integrity_check con 13 dispositivos y 2.105 archivos de audio presentes. La precarga masiva se desactivó. Las migraciones de calidad musical y sincronización se desplegaron en una segunda fase. El manifiesto de recuperación y el procedimiento figuran en apps/server/README.md.

## Notas / Changelog

- 2027-01-01 — Beta.39 añade `POST /v2/cache` con `{ids: string[]}` (1–100 identificadores válidos) y respuesta `{cached: string[]}`. Requiere el mismo JWT y autorización que `/v2/tickets`. El índice es orientativo y `/download` vuelve a comprobar el archivo. Véase ADR-077.

- 2026-12-31 — Beta.36 activa. `POST /v2/tickets` firma de una a cinco pistas. Búsqueda pública comprimida, índice FTS5, límites independientes y presupuesto compartido para descargas durante la reproducción remota. Ver [[Cortex-Rendimiento-Beta36]].

- 2026-12-31 — `apps/server/scripts/sync-history.mjs` compara por cuenta y UUID las escuchas de usuarios aprobados. `--apply` crea una copia de SQLite, verifica su integridad, escribe en una transacción y comprueba el resultado de forma independiente. Se copiaron 4.858 registros de ocho cuentas con 304.438 s, conservando las 5.075 filas originales en la nube. Las 217 restantes pertenecían a cuentas sin autorización local. Con la cuenta de servicio se comprobó la consulta diferencial vacía, el acceso firmado de solo lectura y la decodificación de audio local por rangos. Se mantuvo la escritura de compatibilidad para [[Racha]].

- 2026-12-31 — Beta.13–24: API, caché persistente, credenciales, mediciones y servicios por cuenta. ADR-072.
