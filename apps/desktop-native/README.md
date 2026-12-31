# Ritmiq Native · Fase 2

Galería interactiva de componentes de escritorio para Linux, en Rust y GTK4. Ejecuta las muestras en memoria, en paralelo a Electron 1.13.0. El volumen y la reproducción son controles de demostración. La galería no inicia servicios, abre SQLite ni accede a una cuenta.

[Oscuro](samples/components-dark.png) · [Claro](samples/components-light.png) · [Iconos](samples/icons.png) · [Tipografía y color](samples/tokens.png) · [Electron y GTK4](samples/activity-comparison.png)

## Ejecutar

Desde `apps/desktop-native/`, dentro del monorepo, con Rust ≥1.92, `pkg-config`, GTK ≥4.22 y Pango ≥1.56, incluidas las bibliotecas de desarrollo:

```sh
cargo run --release --locked
```

El ejecutable `target/release/ritmiq-native` incorpora fuentes, iconos, marcas y CSS. Necesita las bibliotecas nativas de la distribución. El CSS de origen y los PNG de `packages/ui/src` solo se leen al compilar. El proyecto Cargo está separado de iOS, el servidor y la versión de escritorio instalada.

- Cambia entre **Oscuro**, **Claro** y **Sistema**. Si GTK no indica una preferencia, se usa oscuro. El ajuste **Reducir movimiento** detiene las animaciones del catálogo y respeta también la preferencia del escritorio.
- En **Componentes**, pulsa las tarjetas de actividad, alterna reproducción y pausa, mueve el volumen, silencia y restaura, prueba la confirmación y marca favoritas. El botón aleatorio muestra el estado desactivado.
- En **Iconos**, filtra por nombre de Lucide y pulsa un icono para copiar su nombre. **Ctrl+K** enfoca el filtro en las dos primeras pestañas. **Esc** limpia el texto o cierra la confirmación.
- En **Tipografía y color**, verifica el tamaño de Inter, los números en JetBrains Mono y los cambios de paleta. La galería no persiste preferencias entre sesiones.

## Verificar

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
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
- Los 93 SVG proceden de `lucide-react` 1.14.0, exportados por `apps/desktop/visual/resources.cjs` con su [licencia](assets/icons/LICENSE). Los tres ejemplos de portada provienen de `artwork(0..2)` en los datos ficticios de fase 1.
- El ejecutable muestra los avisos completos con `target/release/ritmiq-native --licenses`.
