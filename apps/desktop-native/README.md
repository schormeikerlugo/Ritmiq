# Ritmiq Native · Fase 4

Ventana de escritorio para Linux en Rust y GTK4, en paralelo a Electron 1.13.0. La vista previa arranca con el perfil ficticio de la auditoría: Alex Ríos, 48 canciones y nueve playlists. El reloj avanza y los controles modifican la cola en memoria. **No se emite audio ni se accede a cuentas, archivos de música, SQLite o servicios externos.** El estado se descarta al cerrar.

[Inicio](samples/home.png) · [Cola y artista](samples/panels.png) · [Ventana estrecha](samples/narrow.png) · [Letras de prueba](samples/lyrics.png)

[Biblioteca](samples/library.png) · [Playlist](samples/playlist.png) · [Selección](samples/selection.png) · [Selección con panel](samples/selection-narrow.png) · [Artista](samples/artist.png) · [Álbum](samples/album.png)

## Ejecutar

Desde `apps/desktop-native/`, dentro del monorepo, con Rust ≥1.92, `pkg-config`, GTK ≥4.22 y Pango ≥1.56, incluidas las bibliotecas de desarrollo:

```sh
cargo run --release --locked
```

El ejecutable `target/release/ritmiq-native` incorpora fuentes, iconos, marcas y CSS. Necesita las bibliotecas nativas de la distribución. El CSS de origen y los PNG de `packages/ui/src` solo se leen al compilar. `crates/ritmiq-playback` aporta las transiciones de cola compartidas con iOS.

### Biblioteca, playlists y descubrimiento

- En **Biblioteca**, elige **Playlists**, **Artistas**, **Descargados** o **Canciones**. La lupa filtra la sección actual. El selector de orden ofrece recientes, A–Z y más reproducidos. Los recuentos proceden de los 96 eventos del perfil ficticio.
- El botón de carpeta crea una playlist. Puedes elegir una de las 32 portadas o dejarla vacía. En una playlist, pulsa la portada o abre **…** para editar el nombre y la imagen. El menú también permite añadir canciones y eliminar la lista con confirmación. **Favoritas** permanece fija y protegida.
- Para reordenar playlists, arrástralas en el lateral o en la vista sin filtro con orden Recientes. En una playlist sin filtro, arrastra canciones o usa **Subir/Bajar una posición** en el menú de cada fila.
- **Seleccionar** habilita acciones por lotes en las pestañas de canciones y descargas, y en playlists. **Ctrl+A** alterna la selección visible, salvo dentro de un campo de texto. **Esc** sale del modo. Filtrar excluye de la selección las pistas ocultas. La reproducción y el envío a la cola conservan el orden de las filas visibles.
- Desde **…** puedes reproducir a continuación, encolar, cambiar favoritas, guardar en playlist, gestionar descargas simuladas y abrir el artista o álbum. Quitar de una playlist conserva la canción en la biblioteca. Eliminar de la biblioteca también la retira de las playlists y descargas de la muestra. La cola actual se conserva.
- En **Artistas**, abre un perfil y su discografía. Los álbumes se agrupan por artista y título con los datos del catálogo local. En esta muestra hay ocho artistas y un álbum por artista. Guardar un álbum repetidamente abre la playlist asociada sin duplicarla.

Todos los cambios se descartan al cerrar. Las descargas solo cambian una marca local de prueba y su estimación de 4 MB por canción. La importación de Spotify, la edición de metadatos globales y la sincronización con cuentas reales quedan fuera de este recorrido.

### Ventana principal

- **Inicio** da acceso a playlists, actividad y filas de canciones. La barra lateral permite cambiar de sección sin interrumpir la simulación. La cuenta de muestra incluye el menú de atajos. **Ajustes** permite probar temas y movimiento reducido.
- **Ctrl+K** o **/** enfoca la búsqueda local por título, artista y álbum. **Alt+←** o el botón lateral de retroceso del ratón vuelve a la vista anterior. **Esc** limpia la búsqueda, retira el foco del campo, cierra un panel o vuelve atrás. **?** muestra los atajos.
- **Espacio** reproduce o pausa. **←** vuelve al inicio después de tres segundos o a la pista anterior; **→** avanza. **↑/↓** cambia el volumen en pasos de 5 y **M** silencia o restaura el valor previo. Los campos editables y deslizadores conservan sus teclas.
- En una fila, usa **Añadir a la cola** o **Guardar en playlist**. En la cola se pueden reproducir, arrastrar, quitar o vaciar las pistas siguientes. La portada inferior abre la ficha de artista. Las líneas de letra de prueba permiten saltar al instante correspondiente.
- Con los dos paneles solicitados y menos de 1440 px, se muestra el último solicitado. Al ensanchar se recuperan ambos. El lateral se reduce a iconos cuando el área central bajaría de 440 px.
- Los perfiles y las estadísticas usan datos de muestra. Amigos, Jam y compartir todavía no tienen conexión. No hay búsqueda en YouTube, descargas reales ni sincronización.

### Galería de la fase 2

Usa `cargo run --release --locked -- --gallery` para abrirla por separado.

[Oscuro](samples/components-dark.png) · [Claro](samples/components-light.png) · [Iconos](samples/icons.png) · [Tipografía y color](samples/tokens.png) · [Electron y GTK4](samples/activity-comparison.png)

- Cambia entre **Oscuro**, **Claro** y **Sistema**. Si GTK no indica una preferencia, se usa oscuro. El ajuste **Reducir movimiento** detiene las animaciones del catálogo y respeta también la preferencia del escritorio.
- En **Componentes**, pulsa las tarjetas de actividad, alterna reproducción y pausa, mueve el volumen, silencia y restaura, prueba la confirmación y marca favoritas. El botón aleatorio muestra el estado desactivado.
- En **Iconos**, filtra por nombre de Lucide y pulsa un icono para copiar su nombre. **Ctrl+K** enfoca el filtro en las dos primeras pestañas. **Esc** limpia el texto o cierra la confirmación.
- En **Tipografía y color**, verifica el tamaño de Inter, los números en JetBrains Mono y los cambios de paleta. La galería no persiste preferencias entre sesiones.

## Verificar

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path ../../crates/ritmiq-playback/Cargo.toml
cargo build --locked --example catalog
G_DEBUG=fatal-warnings python3 -B scripts/headless.py target/debug/examples/catalog captures/catalog
python3 -B scripts/compare-catalog.py captures/catalog --reference ../desktop/visual/reference-1.13.0/arch
```

El recorrido de fase 4 genera 46 capturas: nueve escenas en cada tamaño y una vista adicional con selección y artista en 934×1000. Comprueba los controles GTK, la ausencia de desplazamiento horizontal de la vista principal y las operaciones de gestión. Para comparar equipos, añade `--other-gtk captures/catalog-fedora`. Sin `--reference` se pueden verificar los PNG sin el archivo de fase 1. Los resultados se guardan en `comparison.json` y `diff/`.

Pruebas de la ventana:

```sh
cargo build --locked --example shell
python3 -B scripts/headless.py target/debug/examples/shell captures/window
python3 -B scripts/compare-shell.py captures/window
```

El recorrido de fase 3 comprueba las cinco resoluciones, la navegación y los controles, y genera 40 imágenes. `--quick` reduce el recorrido a dos ventanas y cuatro escenas. El comparador completo requiere el manifiesto y PNG de [fase 1](../desktop/visual/README.md). Coteja la geometría de cinco zonas y los píxeles de Inicio en claro y oscuro. Para contrastar dos ejecuciones nativas completas, añade `--other-gtk captures/fedora` al comparador. Para usar la referencia de Electron de la laptop, añade `--reference ../desktop/visual/reference-1.13.0/fedora`.

Pruebas de la galería:

```sh
GDK_BACKEND=wayland cargo run --locked --example verify -- --probe
cargo build --locked --example verify
python3 -B scripts/headless.py target/debug/examples/verify captures/local
python3 -B scripts/compare.py captures/local
```

La sonda comprueba la inicialización de GTK, las familias tipográficas y las preferencias del sistema en la sesión gráfica. Para las capturas, `headless.py` necesita `gtk4-broadwayd`, crea una pantalla temporal con sockets Unix y usa el renderizador Cairo. `compare.py` requiere Pillow y NumPy. Sin otras opciones usa el recorte de Inicio a 1680 × 680 guardado en Git.

Para comparar todas las tarjetas, se necesita la [referencia de fase 1](../desktop/visual/README.md). Para comparar equipos, copia la carpeta de capturas nativas del segundo equipo en `captures/fedora`.

```sh
python3 -B scripts/compare.py captures/local \
  --reference ../desktop/visual/reference-1.13.0/arch --other-gtk captures/fedora
python3 -B scripts/compare.py captures/fedora \
  --reference ../desktop/visual/reference-1.13.0/fedora
```

`comparison.json` registra el error absoluto medio de los canales RGB, el porcentaje de píxeles distintos y la proporción con diferencia superior a 8 en algún canal. `diff/` muestra las diferencias amplificadas. La comparación con Electron se limita a las tarjetas de actividad de Inicio, recortadas a partir del manifiesto. El resto de las capturas muestra la galería nativa. Los cambios de fotograma se comprueban con y sin movimiento. La frecuencia de Broadway sin navegador impide medir la fluidez real.

## Recursos y licencias

- Inter variable de la PC y JetBrains Mono Regular y SemiBold de la laptop: [OFL de Inter](assets/fonts/Inter-OFL.txt) y [OFL de JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt). Se cargan con `memfd` en el proceso y Pango mediante `/proc/self/fd`. Se fija el eje óptico de Inter para mantener la misma geometría entre versiones de Pango.
- Los 93 SVG proceden de `lucide-react` 1.14.0, exportados por `apps/desktop/visual/resources.cjs` con su [licencia](assets/icons/LICENSE). `node scripts/export-demo.cjs` regenera el catálogo y las 32 portadas sintéticas de fase 1. La compilación normal solo necesita los recursos ya versionados.
- El ejecutable muestra los avisos completos con `target/release/ritmiq-native --licenses`.
