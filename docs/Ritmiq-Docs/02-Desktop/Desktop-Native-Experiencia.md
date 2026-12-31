---
tipo: modulo
capa: desktop-renderer
plataforma: desktop
estado: beta
ultima-revision: 2026-12-31
archivo: apps/desktop-native/src/shell/highlights.rs
archivos:
  - apps/desktop-native/Cargo.toml
  - apps/desktop-native/Cargo.lock
  - apps/desktop-native/examples/audio.rs
  - apps/desktop-native/scripts/audio-test.py
  - apps/desktop-native/src/activity.css
  - apps/desktop-native/src/activity.rs
  - apps/desktop-native/src/audio.rs
  - apps/desktop-native/src/lib.rs
  - apps/desktop-native/src/spectrum.rs
  - apps/desktop-native/src/theme.rs
  - apps/desktop-native/src/shell/experience.css
  - apps/desktop-native/src/shell/account.rs
  - apps/desktop-native/src/shell/community.rs
  - apps/desktop-native/src/shell/history.rs
  - apps/desktop-native/src/shell/listening.rs
  - apps/desktop-native/src/shell/live.rs
  - apps/desktop-native/src/shell/local.rs
  - apps/desktop-native/src/shell/lyrics.rs
  - apps/desktop-native/src/shell/mod.rs
  - apps/desktop-native/src/shell/model.rs
  - apps/desktop-native/src/shell/panels.rs
  - apps/desktop-native/src/shell/player.rs
  - apps/desktop-native/src/shell/social.rs
  - apps/desktop-native/src/shell/stats.rs
  - apps/desktop-native/src/shell/store.rs
  - apps/desktop-native/src/shell/views.rs
  - apps/desktop-native/README.md
tags: [desktop, rust, gtk4, actividad, audio]
---

# Ritmiq Native — guía, actividad y panel de reproducción

Continuación de [[Desktop-Native-Interfaz]]. Electron 1.13.0 sigue en producción. La variante GTK usa los mismos contratos de cuenta y el motor de [[Desktop-Native-Audio]].

## Guía y actividad

La referencia actual de Onboarding.jsx contiene seis pasos. View::Welcome usa el mismo diálogo que Jam y Atajos, admite volver, saltar y elegir paso. Tras un acceso manual se muestra si falta la preferencia local welcome-v1. Se puede repetir desde Ajustes. Restaurar el llavero no fuerza el tutorial.

- `Session::summary` combina la fecha local de la cuenta con user_streaks, play_history, streak_milestones y hour_milestones. Las consultas de trofeos pueden fallar sin impedir el resto del resumen. Se actualiza al consultar la actividad y se programa una nueva lectura a medianoche.
- `StreakState::at` distingue inicio, racha cumplida, calma, riesgo, urgencia, última hora, pausa y ruptura. El aviso diario dura siete segundos. La celebración prioriza un hito de racha de hoy, luego uno de horas, y después el aviso diario. Se almacena una marca por UUID, sin marcar hitos en otros equipos. La galería de trofeos permite repetir las celebraciones.
- La recuperación usa get_streak_repair_offer y la confirmación del usuario. Se vuelven a comprobar coste, días, saldo y plazo antes de llamar a repair_streak. El servidor decide la disponibilidad y el resultado. Véase [[Racha]].
- `View::History` muestra hasta 500 eventos de la cuenta y combina los filtros de artista, texto y fecha. Las pistas eliminadas permanecen visibles como referencias históricas. Desde alpha.13, `apps/desktop-native/src/shell/reporting.rs` publica el historial y la presencia de las pistas de la cuenta según ADR-067.
- Amigos → Actividad consulta las 50 notificaciones más recientes y recibe cambios de Realtime mientras está abierta la vista de Amigos. Marcar como leído filtra por destinatario e identificador. Los avisos de cambio de pista se activan por perfil en Ajustes. Se pide a Linux que use un aviso silencioso, transitorio y reemplazable, solo sin foco. No requiere permisos de notificación web.

## Audio y letras

El interruptor del visualizador se guarda por equipo y empieza apagado. El panel del artista se abre desde la portada inferior. Mientras el panel está visible y el motor reproduce, `Engine::analyzer` conecta una sonda pasiva al pad de entrada del sink. El hilo de GStreamer usa try_lock y copia como máximo 512 muestras de audio intercalado a un búfer circular. El temporizador de interfaz calcula la FFT con rustfft, ventana Hann, 48 bandas logarítmicas y suavizado. Usa intervalos de 40 ms con aceleración, 83 ms con Cairo y 250 ms con movimiento reducido. Al cerrar el panel, pausar o cambiar de pista se retiran la sonda y el temporizador. No hay señal simulada en el modo normal.

`Shell::load_lyrics` busca un archivo hermano .lrc sin seguir enlaces simbólicos. En su ausencia consulta [[track_lyrics]] por el yt_id de la propia biblioteca con la sesión autenticada. Analiza marcas repetidas, milisegundos y el desplazamiento del archivo; rechaza letras mayores de 256 KiB o 1200 líneas. La generación de cuenta, la revisión del reproductor y el panel activo invalidan respuestas tardías. Las líneas usan búsqueda binaria por tiempo, desplazamiento al cambiar la línea activa y salto exacto en milisegundos al pulsar. No hay edición ni publicación de letras.

## Comprobaciones

Arch y Fedora: 43 pruebas normales y recorridos independientes de GTK, D-Bus y PipeWire. La prueba de avisos usa un servicio privado y una ventana sin foco. Se verifican reemplazo, título y silencio. El recorrido de audio usa ocho formatos sintéticos, un archivo LRC de calibración y una salida nula. Verifica selección de línea, espectro con señal y parada al pausar. Se verificó el rechazo de una oferta de recuperación modificada con HTTP local, sin gastar intentos reales.

En Arch pasaron las 40 escenas de ventana y 12 cambios de disposición. Frente a alpha.9 coincidieron 35 de 40 imágenes; cambiaron las cinco de Ajustes. Entre Arch y Fedora coincidieron exactamente 10 de 19 capturas de cuenta y audio. Las demás variaron en un pequeño tramo de la barra lateral, el progreso o el espectro en reproducción. Quedan por validar el servicio de notificaciones habitual, el audio físico y los resultados de cuenta en producción. Las muestras sintéticas y los comandos están en apps/desktop-native/README.md.

## Notas / Changelog

- 2026-12-31 — `scripts/audio-test.py --measure 20 --settle 15` separa la carga inicial de la medición. El valor predeterminado sigue siendo 3 s. Cada muestra registra el intervalo de estabilización.

- 2026-12-31 — RITMIQ_HISTORY=cortex selecciona historial propio y reintentos locales. Rachas y trofeos siguen en Supabase y requieren reconciliación antes del cambio. Ver [[Cortex-v2]].

- 2026-12-31 — Beta.7: [[Desktop-Native-Busqueda]]. Las escuchas temporales se mantienen fuera del historial y los permisos de edición.

- 2026-12-31 — Alpha.19 a beta.1: La prueba isolated_reporting verifica el envío, la recarga de las vistas de actividad, la privacidad y la retirada condicionada de presencia. ADR-069.

- 2026-12-31 — Alpha.14–18: Se actualiza la actividad tras confirmar las escuchas; se incorporan recomendaciones a Inicio. [[Desktop-Native-Catalogo]].

- 2026-12-31 — Alpha.13: reporting.rs: Meter controla el umbral de 30 s o 30 % y Reporting conserva el progreso. refresh_activity e invalidate_history renuevan las vistas tras confirmar el lote en Supabase. ADR-067.

- 2026-12-31 — Alpha.11: La llama y los auriculares tienen halos naranja y morado. Las partículas se reactivan al recuperar el foco y descansan tras 5,6 s. Véase [[Desktop-Native-Interfaz]].

- 2026-12-31 — 2.0.0-alpha.10: guía de seis pasos, estados de racha, trofeos, avisos, historial, letras sincronizadas y espectro de audio.
