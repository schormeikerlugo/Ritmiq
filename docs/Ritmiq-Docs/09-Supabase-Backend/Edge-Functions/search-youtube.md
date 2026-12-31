---
tipo: edge-function
capa: supabase
plataforma: backend
estado: estable
ultima-revision: 2026-12-31
archivo: supabase/functions/search-youtube/index.ts
archivos:
  - supabase/functions/search-youtube/music-metadata.ts
  - supabase/functions/search-youtube/music-metadata.test.ts
tags: [edge, youtube, innertube, busqueda, multi-tipo, p2p, paginacion]
---

# `search-youtube`

> Búsqueda en YouTube vía la API interna Innertube. Soporta búsqueda por tipo (videos / channels / playlists) o multi-tipo. **Desde 2026-05-24** también consulta [[tracks_global]] en paralelo y devuelve `known[]`. **Desde 2026-07-17**: `type=all` devuelve **12 de cada tipo** (antes 5) + **paginación real** vía continuation tokens de Innertube ("Ver más").

## Ubicación
`supabase/functions/search-youtube/index.ts`

## Endpoints

```
GET /search-youtube?q=<query>&max=12                       → solo videos (compat)
GET /search-youtube?q=<query>&type=videos&max=30           → solo videos + known
GET /search-youtube?q=<query>&type=channels                → solo canales/artistas
GET /search-youtube?q=<query>&type=playlists               → solo playlists
GET /search-youtube?q=<query>&type=all                     → 12 de cada tipo + known + videosContinuation
GET /search-youtube?q=<query>&type=videos&continuation=<t> → siguiente página ("Ver más")
GET /search-youtube?q=<query>&known=0                      → deshabilitar known lookup (debug)
```

- `max` acotado a **40** (antes 30).
- Paginación: si viene `continuation`, InnerTube ignora query/params y devuelve
  la siguiente página. La respuesta incluye `continuation` (o `null` si no hay más).

## Códigos `params` de Innertube

```js
TYPE_PARAMS = {
  videos:    'EgIQAQ%3D%3D',
  channels:  'EgIQAg%3D%3D',
  playlists: 'EgIQAw%3D%3D',
};
```

Códigos URL-encoded del web client de YouTube. Estables hace varios años.

## Respuesta

- Tipo único: `{ items: [...], continuation: string|null, known: [...] }`
- `type=all`: `{ videos: [...], channels: [...], playlists: [...], known: [...], videosContinuation: string|null }`

## Paginación (continuation tokens) — 2026-07-17

`extractItems` maneja dos formatos de respuesta de InnerTube:
- **Primera página**: `contents.twoColumnSearchResultsRenderer...sectionListRenderer.contents`.
- **Continuación**: `onResponseReceivedCommands[0].appendContinuationItemsAction.continuationItems`.

Extrae el token de `continuationItemRenderer.continuationEndpoint.continuationCommand.token`
y lo devuelve. El cliente lo reenvía en `?continuation=` para "Ver más".
Verificado: 3 páginas → ~57 videos únicos, 0 duplicados.

### Tipos de item

```ts
VideoItem    = { id, title, uploader, duration, thumbnail }
ChannelItem  = { id (channelId), title, subscribers, thumbnail }
PlaylistItem = { id (playlistId), title, videoCount, thumbnail, author }
KnownItem    = { ytId, title, artist, album, coverUrl, durationSeconds, contributionCount }
```

## Paso 0: known lookup en tracks_global

Antes de pegarle a Innertube, lanza en PARALELO una query a [[tracks_global]]:

```sql
SELECT yt_id, title, artist, album, cover_url, duration_seconds, contribution_count
FROM tracks_global
WHERE title ILIKE '%palabra1%palabra2%...'
   OR artist ILIKE '%palabra1%palabra2%...'
ORDER BY contribution_count DESC
LIMIT 10;
```

Latencia: <50ms warm (Postgres con índices FTS). Como corre en paralelo con Innertube via `Promise.all`, no añade latencia al endpoint en el caso típico.

Tolerante a errores: si la tabla no existe o falla, retorna `known: []` y el flujo de Innertube sigue como antes.

## Cleaning aplicado (2026-05-24)

Tras `extractItems`, antes de devolver, cada video pasa por [[clean-track-meta]] `cleanYoutubeTitle({ rawTitle, rawUploader })`. Resultado:
- title sin `(Official Music Video)`, `[4K]`, `(Audio)`, etc.
- uploader con sufijos VEVO/TV/Topic strippeados.
- En caso de uploader genérico (VEVO, Records, sellos), split de `"Artist - Title"`.

## Invocado desde
- [[api|ui/lib/api]] → `ytSearch`, `ytSearchAll`, `ytSearchByType`.
- [[search]] store → `fetch`, `fetchMore`.
- `SearchView.jsx` consume `known[]` y renderiza franja "✨ Conocidas en Ritmiq" sobre los resultados de YouTube.

## Por qué Innertube y no la YouTube Data API v3

- Innertube es la API interna que usan los clientes oficiales. **No requiere API key del usuario** (la app trae una pública embebida).
- La Data API v3 cuesta cuota ($) por request y tiene límite diario.

## Qué puede romper este cambio

| Cambio | Síntoma |
|---|---|
| Cambiar `clientVersion` a uno muy viejo | YouTube responde con datos incompletos o errores. |
| Quitar `User-Agent` realista | YouTube devuelve 400 o resultados raros. |

## Metadatos de versiones para Desktop

Con music=quick se conservan rawTitle, rawUploader y la insignia verified de vídeo para clasificar la publicación antes de limpiar los nombres. Con music=1 y type=all se añaden music y references. El módulo music-metadata.ts consulta metadatos de YouTube Music, iTunes y Deezer, con MusicBrainz como respaldo. El límite es de 160 caracteres para el enriquecimiento y se reutilizan las respuestas durante 15 minutos. El cliente recibe datos de catálogo y duraciones en segundos. La consulta habitual sin el parámetro conserva su estructura. Véase [[Desktop-Native-Busqueda]].

Con music=native y type=all se conservan las señales de versión y las referencias de duración. El cliente GTK ya consulta YouTube Music, así que este modo omite esa segunda solicitud en el servidor y utiliza una clave de caché distinta. Las consultas de los demás clientes conservan sus modos anteriores.

## Notas / Changelog

- 2026-12-31 — Beta.12: modo opcional native para consultas completas de Desktop.

- 2026-12-31 — Enriquecimiento opcional y pruebas sin red de formato de canciones y fuentes de referencia.
- 2026-07-17: `type=all` 5→12 por tipo; paginación real vía continuation tokens (`continuation`/`videosContinuation`); `max` tope 40. Ver [[Cache-y-Rendimiento]] y [[SearchView]].
- 2026-05-24: añadido paso 0 (lookup en [[tracks_global]] retornando `known[]`) + cleaning canónico via [[clean-track-meta]] aplicado a videoRenderer.
- 2026-05-22: nivel medio.
