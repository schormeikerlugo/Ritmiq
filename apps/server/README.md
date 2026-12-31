# @ritmiq/server — Servidor headless 24/7

Corre el **LAN server** de Ritmiq (búsqueda, resolución y stream/descarga de
YouTube vía `yt-dlp`) como un servicio Node **sin Electron**, para no depender
de tener la app desktop abierta.

Comparte toda la lógica con la app desktop a través de **`@ritmiq/server-core`**
(mismo código de servidor, mismos endpoints, misma base SQLite). Aquí solo vive
el bootstrap del entorno headless + una CLI de administración.

## Requisitos del servidor

- **Node LTS 20 o 22** (recomendado). Node muy nuevo (26+) puede no compilar
  `better-sqlite3` todavía.
- **yt-dlp** en el `PATH` (o `RITMIQ_YTDLP_PATH`).
- Un **runtime JS** para yt-dlp: `deno` o `node` (imprescindible para resolver
  el signature challenge de YouTube). Ej: `RITMIQ_YTDLP_JS_RUNTIME=deno:/usr/bin/deno`.
- Para vinculación privada en el servidor: clave externa `RITMIQ_COOKIES_KEY`.

## Instalación

```bash
git clone <repo> /opt/ritmiq && cd /opt/ritmiq
pnpm install            # compila better-sqlite3 para el Node del servidor
```

> Nota sobre `better-sqlite3`: es un módulo nativo. En un monorepo donde también
> vive la app desktop, el binario puede quedar compilado para el ABI de Electron.
> En el servidor (solo Node) `pnpm install` lo compila para Node correctamente.
> Si ves `NODE_MODULE_VERSION mismatch`, ejecuta `pnpm rebuild better-sqlite3`.

## Configuración

Copia `apps/server/.env.example` y ajusta:

```bash
sudo mkdir -p /etc/ritmiq /var/lib/ritmiq
sudo cp apps/server/.env.example /etc/ritmiq/server.env
sudoedit /etc/ritmiq/server.env       # define RITMIQ_STREAM_SIGNING_SECRET, etc.
```

`RITMIQ_STREAM_SIGNING_SECRET` **debe coincidir** con el de la Edge Function
`sign-stream` de Supabase para validar firmas de stream.

## Arranque manual (prueba)

```bash
RITMIQ_DATA_DIR=/var/lib/ritmiq \
RITMIQ_STREAM_SIGNING_SECRET=... \
node apps/server/src/index.js
```

Al arrancar muestra el puerto. El token de administración solo se consulta de forma local. Verifica salud:

```bash
curl http://localhost:3939/health     # {"ok":true,"service":"ritmiq",...}
```

## systemd (24/7)

```bash
sudo cp apps/server/deploy/ritmiq-server.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now ritmiq-server
journalctl -u ritmiq-server -f        # logs en vivo
```

## Administración (pareo de dispositivos / cuentas)

Un dispositivo (PWA de otra cuenta) se parea contra el servidor con un PIN.
El servidor registra la solicitud en el log; tú la apruebas con la CLI:

```bash
node apps/server/src/cli.js pending             # ver solicitudes
node apps/server/src/cli.js approve <device_id>  # aprobar (emite token)
node apps/server/src/cli.js devices              # dispositivos pareados
node apps/server/src/cli.js revoke <device_id>   # revocar
node apps/server/src/cli.js token                # access-token del dueño
```

## Acceso fuera de casa (Cloudflare Tunnel — Fase 2)

El servidor puede exponerse por un túnel Cloudflare y **publicar su URL** en
Supabase para que la PWA la descubra sola (endpoint `kind='server'`).

1. **Named Tunnel (URL fija, recomendado):** crea un túnel en
   *Cloudflare Zero Trust → Networks → Tunnels*, apúntalo a
   `http://localhost:3939`, y pon su token en `RITMIQ_TUNNEL_TOKEN`.
   Si usas dominio propio, define `RITMIQ_TUNNEL_CUSTOM_URL`.
2. **Publicación automática del endpoint:** define las credenciales del dueño
   (`RITMIQ_OWNER_EMAIL` + `RITMIQ_OWNER_PASSWORD`) para que el servidor haga
   upsert de su URL en `tunnel_endpoints`.

Sin token, el servidor solo es accesible en la LAN (o define
`RITMIQ_TUNNEL_MODE=quick` para una URL temporal `*.trycloudflare.com`).

## Selección de servidor en los clientes (Fase 2)

En *Ajustes → Servidor de reproducción* el usuario elige el **Modo de conexión**:

- **Automático:** usa tu PC (desktop) en la misma red y cae al servidor 24/7.
- **Servidor 24/7:** prioriza el servidor casero.
- **Más rápido:** compite ambos por ping y usa el primero que responda.

El indicador "Conectado a" muestra el endpoint activo (LAN / PC túnel / Servidor).

## Cortex v2 · Beta.36

### Búsqueda y capacidad

El catálogo usa SQLite FTS5 para resolver sugerencias y dar resultados parciales
si el proveedor falla. El cliente anterior `/yt/search` recibe el formato `items`.
`POST /v2/tickets` firma hasta cinco pistas en orden. Los clientes preparan hasta tres.
Solo las respuestas de metadatos públicos de más de 1 KiB se comprimen en gzip.

El límite ordinario para búsquedas externas es 24 simultáneas, con tres por cuenta.
La primera consulta pendiente de otra cuenta puede usar una de 76 reservas
temporales. Se repone una por segundo; cada cuenta puede utilizar una por minuto.
Un fallo de proveedor suspende la reserva durante un minuto. Las sugerencias,
discografías, metadatos de registro y descargas tienen límites independientes.
Si se agotan, se intenta responder con datos indexados. Sin resultados disponibles
se devuelve 503 con Retry-After. La cola de resolución de audio es independiente.

`RITMIQ_BACKGROUND_MBPS` limita las descargas remotas concurrentes a 4 Mbps
en conjunto por defecto mientras se transmite audio remoto y durante 2 s después.
No se limita el audio interactivo, las descargas LAN ni la red de otros servicios.
El panel `/admin` utiliza métricas del proceso y contadores mensuales de Cortex.
`RITMIQ_SB_FUNCTION_QUOTA` y `RITMIQ_SB_BYTES_QUOTA` permiten ajustar las alertas
del 50 %, 75 % y 90 %. El consumo visible es parcial y no sustituye la facturación.

### Medición por versión

Desde la raíz, `python3 -B apps/server/scripts/stage-cortex.py beta36` crea una
imagen sobre la base local fijada de Cortex. Ejecuta las pruebas de HTTP, SQLite
y carga en un contenedor separado, sin red externa ni el volumen de usuarios.
La activación requiere un manifiesto con la etiqueta verificada y `--activate`.
Antes se valida una copia de SQLite y se descarta el cambio si hay conexiones.
Después se compara con el último registro en `~/.local/state/ritmiq-release/routes.jsonl`
o con [la referencia inicial](benchmarks/beta36.jsonl).

```sh
python3 -B apps/server/scripts/compare-routes.py beta36 --rounds 5 \
  --compare apps/server/benchmarks/beta36.jsonl --output /tmp/opencode/ritmiq-routes.jsonl
```

La comparación usa la cuenta de servicio en Cortex y un permiso efímero para
leer 64 KiB de un archivo ya disponible. No ejecutar el módulo auxiliar
`measure-routes.mjs` directamente. Los informes solo contienen agregados.
`routes` mide dentro del servidor y desde el servidor por HTTPS. `clientAudio`
compara la LAN y el túnel desde la PC. `--health-only` evita la autenticación.
El código de salida 2 señala un aumento de mediana mayor del 25 % y de 5 ms
en local o 50 ms por túnel. Repetir y revisar la red antes de atribuirlo al código.
Las tandas breves no son una garantía del percentil 95 a largo plazo.

`POST /v2/{music,metadata,art,spotify,ticket,account,plays,history,stats,recommendations}`
requiere JWT verificado y cuenta autorizada. El cliente envía el token por HTTPS al
origen configurado de Ritmiq. Las peticiones de audio admiten dispositivos aprobados
o firmas de cinco minutos. La escucha temporal firmada se limita a copias existentes.
`GET /admin/api/metrics` requiere el token de administración y devuelve contadores,
bytes y percentiles de las últimas 256 muestras por categoría.

La caché de metadatos usa RAM y SQLite (objetivo de 64 MiB), agrupa consultas
simultáneas y vuelve a comprobar datos caducados. Los periodos son 24 h para
búsquedas, 7 días para artistas, 30 días para álbumes y 15 min para resultados
vacíos. El catálogo conserva hasta 50.000 pistas públicas además de las revisadas.
Los trabajos de biblioteca y portadas espacian sus consultas hasta seis horas en
reposo. Las correcciones esperan como máximo 30 min entre sondeos.

La vinculación personal para consultar metadatos de enlaces requiere un archivo
Netscape exclusivo de YouTube y consentimiento. La sesión se guarda en el equipo
o se envía por HTTPS a Cortex. El servidor necesita `RITMIQ_COOKIES_KEY` fuera del
repositorio. Los registros antiguos en texto plano requieren volver a vincular
la cuenta. Desvincular elimina la sesión correspondiente. La distribución
compartida de audio no utiliza esas credenciales. Compose omite el socket de
Docker, por lo que la antigua opción noVNC requiere infraestructura aparte.

### Despliegue gradual

1. Comprobar copias de seguridad y restauración de SQLite, archivos de audio y
   secretos por separado. Verificar JWT, `RITMIQ_STREAM_SIGNING_SECRET` y permisos.
2. Actualizar clientes y comprobar el pareo por cuenta antes del cambio. Los
   clientes antiguos que usan LAN sin firma requieren actualización. Configurar
   `RITMIQ_PUBLISH_URL_CACHE=false`; `RITMIQ_ACCEPT_UNSIGNED_STREAMS` se ignora en
   el servidor 24/7. Revisar la disponibilidad de contenidos sin sesión compartida.
3. Probar con una cuenta de ensayo. Activar `library_delta` mediante la migración
   `20261231010000` una vez validada en staging. Mantener el respaldo REST.
4. Conservar Supabase para autenticación, permisos, rachas y compatibilidad.
   `RITMIQ_HISTORY=cortex` (Native) y `VITE_RITMIQ_HISTORY=cortex` (web)
   seleccionan historial propio. Habilitarlo tras reconciliar los datos históricos:
   las rachas y los trofeos de la nube dependen de sus registros de escucha.
5. Si hay regresiones, volver a la imagen anterior conservando los volúmenes,
   mantener la clave de cifrado y restaurar el modo de historial anterior.

Prueba física: `python3 -B apps/server/scripts/measure-cortex.py` utiliza SSH y
un contenedor desechable con WAV de silencio, sin perfil ni volumen de producción.

### Instalación activa en Cortex · 2026-12-31

El manifiesto [deploy/cortex-compose.yml](deploy/cortex-compose.yml) corresponde al
host actual. Se instaló como `docker-compose.yml` en su directorio de servicio.
Usa la imagen local `ritmiq-server:beta36-716bcdaf45`, el volumen externo
`server_ritmiq-data`, `.env`, `cortex.env` privado y `cortex-yt-dlp` de solo
lectura. La ejecución directa de Node evita cambiar el binario durante el arranque.
Este manifiesto requiere esos recursos; para construir otra imagen se utiliza el
Dockerfile del repositorio. La precarga masiva de bibliotecas está desactivada.

Para volver a Beta.29 usar `~/ritmiq-deploy/beta36-716bcdaf45/before.yml` y
el volumen actual. La copia de SQLite se conserva como `backup.sqlite`.
El respaldo inicial de `~/ritmiq-deploy/beta24-22b47ea783/before` contiene el manifiesto
anterior, configuración y copia del volumen con SQLite consistente. Se comprobó
su integridad en un contenedor desechable. Para revertir, comprobar que el
servicio está inactivo, restaurar la configuración anterior y usar la imagen
local `ritmiq-server:before-beta24-22b47ea783` con el mismo volumen. Conservar
`cortex.env` para recuperar las vinculaciones cifradas. Restaurar los archivos de
la copia solo ante daño de datos, después de preservar los cambios posteriores.
No usar una versión sin control de acceso en un túnel público.

### Conciliar el historial de cuentas autorizadas

Desde la raíz, `node --env-file=.env.local apps/server/scripts/sync-history.mjs`
compara las escuchas de Supabase con las de Cortex. Requiere el proyecto
enlazado, acceso a su API de administración y el alias SSH de Cortex verificado.
La salida contiene solo totales. No se exportan sesiones, direcciones de correo
ni imágenes. Los datos se envían por SSH al contenedor sin archivo intermedio.

Con `--apply` se verifica una copia de SQLite antes de añadir los eventos que
faltan. La clave es (cuenta, UUID), se conserva la duración escuchada más larga
y se rechaza una coincidencia que cambie de vídeo o fecha. Se vuelve a leer el
resultado. No se autoriza ninguna cuenta ni se elimina el original. Las
cuentas sin acceso a Cortex permanecen en Supabase.

Durante la transición usar `VITE_RITMIQ_HISTORY=mirror` en las compilaciones de
Electron y PWA. La cola de reintentos diferencia cuenta, UUID y destino. Native
mantiene la copia por defecto. Los clientes anteriores pueden seguir escribiendo
solo en Supabase; repetir la conciliación después de actualizarlos. Mantener el
historial de Supabase hasta sustituir sus disparadores de rachas y trofeos.

## Control de acceso y administración (Fase 3c)

**Allowlist (`RITMIQ_ALLOWED_USERS`):** lista de cuentas Supabase de confianza,
separadas por coma. Un dispositivo cuya cuenta esté en la lista se **auto-aprueba
sin PIN** al parear. Fuera de la lista → aprobación manual.

**Panel web de administración:** disponible en `https://<servidor>/admin`.
- Pega el **access-token del dueño** desde una sesión local privada (`ritmiq-admin token`).
- Muestra solicitudes pendientes (con su PIN) y dispositivos pareados; permite
  aprobar / rechazar / revocar desde el móvil sin SSH. Marca qué dispositivos
  tienen su propia cuenta de YouTube vinculada.

Alternativa por consola (SSH): `ritmiq-admin pending|approve|reject|devices|revoke|token`.

## Identidad verificada y administración por cuenta (Fase 4)

**Identidad Supabase (JWT).** El servidor verifica el token de sesión de Supabase
para confiar en la identidad del cliente. El `supabase_user_id` sale del `sub`
del JWT firmado — **nunca** del body — así que un cliente no puede suplantar a
otra cuenta. Con `VITE_SUPABASE_URL` definido, la firma se verifica contra el
**JWKS** del proyecto (ES256, sin secreto). Con proyectos HS256 legacy, define
`RITMIQ_SUPABASE_JWT_SECRET`.

- **Login requerido para parear:** por defecto, `/pair` exige un JWT válido
  (`RITMIQ_REQUIRE_AUTH_FOR_PAIR`, ON cuando hay verificación). Sin sesión → 401.

**Administración de dos niveles:**

- **Dueño (owner):** con el access-token del servidor, gestiona **todos** los
  dispositivos (panel web `/admin`, CLI `ritmiq-admin`, o desde la app desktop).
  Controla qué **cuentas** acceden al servidor (allowlist / aprobación).
- **Sub-admin por cuenta:** un usuario autenticado (JWT) gestiona **solo sus
  propios dispositivos** (mismo `supabase_user_id`) desde la app desktop
  (*Ajustes → Conexión → Dispositivos pareados*, con el servidor 24/7
  configurado). No ve ni puede tocar los dispositivos de otras cuentas (403).

Endpoints (auth por cuenta): `GET /devices/mine`, `POST /devices/{approve,
reject,revoke,rename}`. El owner usa el access-token; el sub-admin, su
JWT de Supabase.

> **Nota de arquitectura:** exigir la app desktop para parear NO es un control
> de seguridad (un atacante usaría `curl`). La seguridad real es **JWT
> verificado + aprobación del dueño**. La aprobación es independiente de la
> vinculación musical.

## Rendimiento: caché y prewarm

El servidor minimiza el tiempo de respuesta sacando yt-dlp del camino crítico:

- **Caché de búsqueda** por query (TTL 10min): una búsqueda repetida responde
  en ~1ms en vez de ~2s.
- **Prewarm**: al mostrar resultados, el servidor pre-resuelve los primeros
  streams. `/yt/prewarm?q=<ytId>` resuelve la URL; `&download=1` descarga el
  m4a completo a `shared-audio/` (permanente, se sirve en ~1ms y no expira).
- **Caché de URLs** en memoria (TTL 30min) + caché de **archivos** (`shared_audio`).
- **Concurrencia adaptativa** (`RITMIQ_YTDLP_CONCURRENCY`): prewarms en paralelo.

Los clientes usan el **servidor 24/7 como host primario** por defecto (modo de
conexión "Servidor 24/7"); "Mi PC" prioriza el desktop en la misma red.

Medido (vía túnel): search cache HIT ~0.8s, play tras prewarm ~0.9s, archivo
cacheado ~0.8s (dominado por el round-trip del túnel, ya no por yt-dlp).

## Migrar el caché de archivos del desktop al servidor

El caché de audio (`shared-audio/`) es **local a cada host**: lo que descarga el
desktop no lo ve el servidor y viceversa. Para llevar tu caché acumulado del
desktop al servidor 24/7 (y servirlo al instante, sin re-descargar):

1. En el desktop, empaqueta solo los `.m4a` (servibles en iOS) del caché
   compartido (`~/.config/@ritmiq/desktop/shared-audio/`) y transfiérelos al
   servidor (tar sobre SSH).
2. Extráelos en el `shared-audio/` del servidor (dentro del volumen de datos,
   p.ej. `/data/shared-audio`).
3. Re-indexa por nombre de archivo con el script incluido:

   ```bash
   # dentro del contenedor / entorno del servidor
   node apps/server/src/import-shared-cache.js
   ```

   Registra cada `<ytId>.m4a` en la tabla `shared_audio`. Es **idempotente**
   (re-ejecutarlo solo actualiza tamaños/rutas) y omite formatos no servibles
   (`.opus`, etc.) para no romper reproducción en móviles.

> Solo se migran `.m4a`/`.mp4`. Los `.opus` (descargas del owner en desktop) no
> se migran porque iOS/Safari no los reproduce; se re-descargarán como m4a en el
> servidor la primera vez que se pidan.

## Nota de seguridad (noVNC)

La pantalla de login (noVNC) hoy no lleva contraseña y es **efímera** (se apaga
tras ~5 min o al vincular) y de **un solo dispositivo**. Exponla solo en tu LAN
o a través del túnel. Endurecerla con autenticación es una mejora futura.
