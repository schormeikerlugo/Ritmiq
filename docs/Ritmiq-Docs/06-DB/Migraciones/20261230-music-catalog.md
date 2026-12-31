---
tipo: migracion
capa: db
plataforma: backend
estado: estable
ultima-revision: 2026-12-30
archivo: supabase/migrations/20261230000000_music_catalog.sql
tags: [catalogo, descargas, supabase, permisos]
---

# Revisión musical y primera descarga confirmada

La migración añade `tracks.metadata_edited` y crea el esquema no expuesto `music_private`. No reescribe los títulos antiguos. Se cargan como históricos los identificadores de bibliotecas, historial y diccionario. En producción se añadieron además las entradas de la caché anterior de Cortex y se registró la cuenta administradora ya configurada en el servidor. En otras instalaciones, el operador debe insertar los UUID de administradores verificados en `music_private.admins` mediante una conexión administrativa. Los usuarios de servicio se autorizan con `is_art_writer()`.

1. `GET /download/<trackId>?yt=<ytId>&confirm=1` en Cortex devuelve `X-Ritmiq-Delivery`. Solo tras terminar el envío completo (200, sin Range) el servidor registra el comprobante con `music_delivered`. Caduca en 24 horas. Las descargas de precarga, reproducciones y promoción de caché de Jam no conceden derechos.
2. Tras guardar el archivo, la sesión autenticada llama a `music_confirm`. El comprobante, la pista y el dueño deben coincidir. La clave primaria de `rights` decide entre confirmaciones concurrentes. Si la entrega o confirmación no llega, el audio sigue disponible y esa operación no concede derechos.
3. `music_access` devuelve permisos y versión únicamente de la pista propia. `music_edit` admite `personal`, `catalog`, `suggest` y `restore`. Solo `catalog` y `music_decide` aprobado cambian el diccionario común. La portada manual sigue siendo individual. `music_private.edits` guarda el original anterior a la primera edición registrada. En las filas anteriores a esta migración no había una marca fiable de edición.
4. `music_review` analiza el catálogo propio y devuelve sugerencias, totales y, para administradores, la bandeja de propuestas. `music_apply` compara identificadores, versiones y valores propuestos y rechaza el lote completo si una fila cambió. Solo admite varias correcciones seguras o una dudosa. `music_art` devuelve imágenes para la biblioteca de la cuenta.
5. Cortex consulta `music_jobs` cada minuto. El servidor vuelve a evaluar el arte y la sincronización de letras y confirma por revisión para conservar los cambios concurrentes.

## Notas / Changelog
- 2026-12-30: aplicada a producción con los títulos personales intactos. Contratos y permisos probados con datos ficticios en `supabase/tests/music_catalog.sql`.
