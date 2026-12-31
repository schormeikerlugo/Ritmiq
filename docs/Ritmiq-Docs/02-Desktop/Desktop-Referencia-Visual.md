---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: estable
ultima-revision: 2026-12-30
archivo: apps/desktop/visual/capture.cjs
tags: [desktop, linux, electron, gtk4, pruebas]
---
# Referencia visual de Desktop 1.13.0

Fase 1 de [[Decisiones-Tecnicas-ADR#ADR-055 — Referencia visual para Desktop 2.0 (2026-12-30)|Desktop 2.0]]. La versión de [[Desktop-Linux]] permanece instalada. La galería local se abre en `apps/desktop/visual/reference-1.13.0/index.html`. La carpeta generada queda fuera de Git. Para reconstruirla se necesita conservar el AppImage original, las dependencias del monorepo y las fuentes de cada equipo.

## Qué se compara

- 13 vistas de navegación, acceso, tutorial, búsqueda y fallo recuperable, estados vacíos, selección, cursor, acciones de canción y playlist, importación, portada, revisión, Jam, cola, letras, artista, actividad, perfil, ecualizador y ajustes. El inventario incluye también componentes compartidos usados fuera del escritorio.
- 66 escenas por tamaño y tema: 660 PNG en Arch (2560×1440, 1920×1080, 1680×680, 934×1000 y 940×560); 264 en Fedora (1920×1080 y 934×1000). La escena `auto` sigue al sistema en cada paleta. DPR 1, fecha 2026-12-30 12:30 en Caracas, configuración regional es-VE.
- Dos paletas con movimiento reducido y fotogramas adicionales en movimiento normal del Inicio: 0, 600, 1200, 1800 y 2400 ms. El halo morado mensual respira cada 2800 ms, el icono pulsa cada 2400 ms y las notas flotan durante 2700 ms. En la racha cumplida la llama naranja varía su brillo y escala en ciclos de 1400/3600 ms; las chispas suben en 2000 ms.
- Se miden cajas en píxeles CSS como [x, y, ancho, alto], estilos calculados, desplazamiento, geometría de controles visibles y nombres del árbol de accesibilidad. La navegación del recorrido usa en su mayoría activación DOM; las comprobaciones con teclado y puntero son parciales.

## Herramientas

Todas las rutas siguientes parten de `apps/desktop/visual/`. Comandos completos en `README.md`.

| Archivo | Contrato |
| --- | --- |
| `session.cjs` | `openSession()` comprueba el SHA-256 de app.asar y versiones, configura CDP, reloj, sesión temporal y audio simulado. `close()` elimina el perfil. |
| `host.cjs` | Proceso principal de prueba. Ventana oculta, protocolos HTTP(S) locales, WebSocket cancelado, permisos denegados, IPC simulado. |
| `fixtures.cjs` | `data(url,state)` y `artwork(i)` generan respuestas ficticias y portadas SVG. 48 canciones, 16 descargas simuladas, 9 playlists, 96 eventos. |
| `capture.cjs` | `tour(session,theme,record)` valida cada vista antes de capturarla. CLI: carpeta nueva, `--smoke` o `--laptop`. |
| `inventory.cjs` | `inventory()` lee el árbol fuente, recoge rutas, variables CSS, iconos, animaciones, etiquetas y eventos por componente. |
| `measure.cjs` | `measure()` registra cajas y controles; `fonts(cdp)` identifica los tipos de letra que renderiza Chromium. |
| `resources.cjs` | Exporta las marcas, CSS, 93 SVG de Lucide con licencia y fotogramas en ambos temas. |
| `accessibility.cjs` | Exporta roles, nombres, estados y jerarquía con el tema oscuro a 1680×680. Comprueba Espacio, M, Ctrl+K y ?. |
| `audit.py` | `audit(root,candidate,subset,diff_dir)` verifica la matriz, imágenes, recortes y diferencias RGB. Admite PNG de GTK4 con los mismos nombres. |
| `gallery.py` | `gallery(root)` genera índices locales; `collection(root)` enlaza ambos equipos, movimiento y mediciones. |
| `test_audit.py` | Casos mínimos: igualdad, cambio de un píxel, archivo ausente o corrupto, tema faltante, desbordamiento y enlaces. |

## Resultados del 30 de diciembre de 2026

El inventario detectó 111 archivos JSX de componentes, 89 módulos CSS de componentes, 23 stores, 93 iconos distintos y 48 canales invocables. Las dos series de Arch comparten las dimensiones y posiciones de las cajas principales en las 660 comparaciones. Coincidieron 644 PNG píxel por píxel (97,58 %). En 658 casos también coincidió la secuencia de rectángulos de los controles. `loading` en oscuro a 934×1000 varió 4 px de desplazamiento vertical (5,74 % de píxeles distintos) y `playing` en claro a 1680×680 registró un control visible de diferencia. No tratar estas dos muestras como umbral estricto. El tema automático coincidió con el explícito en los 14 pares de Inicio.

Al cruzar los 264 pares de ambos sistemas, la mediana de píxeles distintos fue 3,32 %. Variaron 68 cajas de título y 70 de lista. Comparar primero cada implementación con la misma máquina. El verificador marcó posibles desbordamientos en 18 capturas de Arch y 8 de Fedora. Son advertencias por imagen, concentradas en los paneles laterales.

La carpeta `apps/desktop/visual/samples/` conserva en Git ejemplos de Inicio, el acceso en claro y el recorte de ambos paneles. Las series completas, índices, recursos y mapas de diferencias ocupan unos 214 MiB en la PC.

## Criterios para el diseño nativo

En Arch, el título usa Inter Bold y los botones laterales Inter SemiBold. En Fedora, Chromium eligió Liberation Sans Bold para ambos, aunque Fontconfig sugiere Noto Sans al consultar Inter. Las teclas usan Noto Sans Mono CJK KR en la PC y JetBrains Mono en la laptop. Comprobar licencias y empaquetar las familias acordadas antes de fijar tolerancias de texto en Pango.

La barra lateral ocupa 240 px, la superior 56 px y el reproductor 88 px (60 px en alturas ≤720). La cola reserva 340 px y el artista 380 px. Los paneles tienen 12 px de radio y 8 px de separación. Con ambos abiertos, el centro mide 1560, 920, 680, 106 y 106 px en los cinco tamaños de Arch, respectivamente. A 934×1000 el panel y el reproductor llegan a x=1098: quedan 164 px fuera, incluido el volumen. A 940×560 salen 158 px. Revisar una disposición adaptable que permita recuperar ambos paneles y mantenga los controles accesibles.

En el tema claro el texto oscuro del bloque de bienvenida cae sobre un fondo oscuro fijo. Revisar el contraste. En resultados de búsqueda, `SearchResults` usa `goYtPlaylist` sin recibirlo: la prueba registra el error y abre la vista mediante la acción exportada del store. Esta ruta indirecta queda marcada en el manifiesto.

## Límites

El perfil utiliza el renderer y el preload distribuidos con la versión instalada. La ventana se renderiza fuera de pantalla en software, con tamaños emulados, incluido el de 934 px inferior al mínimo declarado. Quedan fuera el compositor, decoraciones, escalado fraccional, rendimiento real, SQLite, audio, comunicaciones de Jam, reproducción en TV, descargas y cambios en el catálogo. Las pruebas de superposición y la lectura del árbol de accesibilidad requieren revisión humana complementaria.

## Notas / Changelog

- 2026-12-30 — Primera referencia para GTK4. Se registran por separado la repetibilidad en Arch, la variación entre equipos y las incidencias del cliente actual.
