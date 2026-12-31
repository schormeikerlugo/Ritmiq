# Referencia visual de Ritmiq Desktop 1.13.0

La fase 1 registra la interfaz de Electron para comparar cada vista de GTK4. El índice local es `reference-1.13.0/index.html`. La galería completa y sus datos se generan fuera del control de versiones. En Git se conservan tres muestras: [Inicio en Arch](samples/arch-home.png), [ambos paneles en Fedora](samples/fedora-both.png) y [acceso en claro](samples/arch-login.png). El informe está en [Desktop-Referencia-Visual](../../../docs/Ritmiq-Docs/02-Desktop/Desktop-Referencia-Visual.md).

## Requisitos

- Linux con sesión gráfica, Node 22, dependencias instaladas con el lockfile del proyecto, Python 3 con Pillow y NumPy. Se usan Electron 33.4.11 de Desktop y Playwright 1.60.0 de PWA. La extracción de SVG usa las dependencias de `packages/ui`.
- Para reproducir el inventario, usar la UI de `f6dbf3f`. La captura carga `apps/desktop/release/linux-unpacked/resources/app.asar`. Si se reconstruye el directorio de distribución, conservar una copia del AppImage original. SHA-256 del AppImage: `be85f784bfe5cc21bf11807fa38e59ccf0ac2f752a01c8573ffd52d8dc5af500`. El script rechaza un ASAR distinto.
- El perfil de Electron es temporal. El proceso de pruebas abre una ventana invisible, utiliza las fuentes instaladas, responde localmente a HTTP(S), cancela WebSocket y simula audio e IPC. El proceso principal de producción permanece fuera del recorrido. Evitar el uso de perfiles, claves y bases reales.

Todos los comandos parten de la raíz del repositorio. Para utilizar el AppImage instalado en lugar del ASAR del directorio de distribución:

```sh
image="$(readlink -f "$HOME/Applications/Ritmiq.AppImage")"
sha256sum "$image"
# Tras verificar la huella, extraer solo el archivo de la aplicación.
tmp="$(mktemp -d)"
(cd "$tmp" && "$image" --appimage-extract resources/app.asar)
export RQ_AUDIT_ASAR="$tmp/squashfs-root/resources/app.asar"
```

## Reproducir

Elegir una carpeta nueva. `--smoke` recorre las 66 escenas en oscuro a 1280×800. Sin opciones se generan los cinco tamaños en claro y oscuro; la escena `auto` sigue la preferencia del sistema en cada caso. El reloj marca las 12:30 del 30 de diciembre de 2026 en Caracas. Se oculta el cursor de inserción intermitente para la comparación.

```sh
v=apps/desktop/visual
out="$v/reference-$(date +%s)"
python3 -B "$v/test_audit.py"
node "$v/capture.cjs" "$out/smoke" --smoke
node "$v/capture.cjs" "$out/arch"
node "$v/capture.cjs" "$out/repeat"
python3 -B "$v/audit.py" "$out/arch" --against "$out/repeat" --diff-dir "$out/diff"
python3 -B "$v/gallery.py" "$out/arch"
node "$v/resources.cjs" "$out/resources"
node "$v/accessibility.cjs" "$out/accessibility.json"
```

En Fedora, ejecutar `node apps/desktop/visual/capture.cjs ruta-nueva/fedora --laptop` y copiar el directorio `fedora` a `$out/`. Para una instalación aislada se pueden indicar rutas absolutas mediante `RQ_AUDIT_PLAYWRIGHT` (paquete `playwright-core`) y `RQ_AUDIT_ELECTRON` (ejecutable de desarrollo). La captura necesita los archivos fuente de `packages/ui/src` para construir el inventario. Usar cada equipo para medir las familias tipográficas que realmente selecciona Chromium.

```sh
python3 -B "$v/audit.py" "$out/fedora"
python3 -B "$v/audit.py" "$out/fedora" --against "$out/arch" --output "$out/cross.json"
python3 -B "$v/gallery.py" "$out" --collection
```

Abrir `$out/index.html` directamente en el navegador. `manifest.json` identifica versión, canales IPC, fuentes, pantallas y cajas CSS. `inventory.json` recoge rutas, componentes, estilos, variables, iconos, animaciones y señales de interacción del código fuente. `fixture.json` contiene los datos ficticios. El generador de portadas está en `fixtures.cjs`. `accessibility.json` enumera roles, nombres y estados a 1680×680 en oscuro; `parent` apunta al índice de la escena. Los controles de `manifest.json` se seleccionan por el punto central visible y pueden diferir del árbol accesible.

## Comparar GTK4

Colocar cada PNG en `gtk/<tema>/<ancho>x<alto>/<escena>.png`, por ejemplo `gtk/dark/934x1000/both.png`. Mantener el área de contenido sin bordes, escala 1 y los datos de la misma escena. Para comparar un subconjunto durante la migración:

```sh
python3 -B "$v/audit.py" "$out/arch" --against "$out/gtk" --subset \
  --output "$out/gtk.json" --diff-dir "$out/diff-gtk"
```

Sin `--subset` se exige cada imagen de referencia. `--strict` falla ante cualquier diferencia RGB. `pixels` cuenta píxeles distintos, `percent` expresa la proporción sobre toda la imagen, `mae` es el error absoluto medio por canal (0–255) y `over8` cuenta los píxeles con alguna diferencia superior a 8. `bounds` acota los cambios y las imágenes de diferencias multiplican su intensidad por cuatro. Si el candidato aporta un `manifest.json` compatible, `shifted` señala las cajas que cambiaron, `scrolled` los cambios de desplazamiento y `controlsChanged` las diferencias en la secuencia de rectángulos de los controles. Las advertencias de desbordamiento describen la versión original y se revisan aparte.

La ruta `youtube` señala `indirect: true` cuando se reproduce `goYtPlaylist is not defined`. El recorrido registra el fallo antes de abrir la vista mediante la acción de navegación original. Audio, descargas, servicios remotos y sesiones compartidas están simulados. Las cifras de consumo y la equivalencia con GTK4 requieren ensayos posteriores con la aplicación nativa.
