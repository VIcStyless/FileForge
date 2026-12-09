# Arquitectura

```
┌───────────────────────── app/ (Flutter, AOT nativo) ─────────────────────────┐
│ UI adaptable: barra lateral Fluent (escritorio) · NavigationBar (Android) ·  │
│ CupertinoTabBar (iOS)                                                         │
│ AppState ── cola, historial (JSON), ajustes, sondeo del motor cada 200 ms    │
│ platform/: desktop.dart (ventana, Mica/Acrylic, bandeja, barra de tareas)    │
│            notifications.dart (notificaciones nativas, servicio Android)     │
│            intake.dart (argv, Apple Events, intents Android, Inbox iOS,      │
│                         diálogos nativos)                                     │
└──────────────┬───────────────────────────────────────────────────────────────┘
               │ dart:ffi (JSON por la frontera)
┌──────────────▼──────────── fileforge_native/ (plugin FFI) ───────────────────┐
│ Linux/Windows: CMake ejecuta `cargo build` y empaqueta la .so/.dll           │
│ Android: tarea Gradle `cargo ndk` → jniLibs (arm64-v8a, armeabi-v7a, x86_64) │
│ iOS/macOS: fase de script CocoaPods → staticlib + `-force_load`              │
└──────────────┬───────────────────────────────────────────────────────────────┘
               │ C ABI: ff_info, ff_submit, ff_jobs, ff_cancel, ff_forget,
               │        ff_set_config, ff_free
┌──────────────▼──────────────── engine/ (Rust) ───────────────────────────────┐
│ jobs.rs  cola: un hilo por tarea, ranuras limitadas por max_concurrency,     │
│          cancelación por bandera atómica, captura de panics                  │
│ ops/     image_ops · media (proceso ffmpeg + -progress) · pdf (lopdf) ·      │
│          archive (zip/tar/gz en streaming) · data (csv/json/markdown)        │
│ TempOutput: escribe en `.nombre.fileforge-tmp`, verifica y renombra          │
└──────────────────────────────────────────────────────────────────────────────┘
```

## Decisiones

* **JSON sobre FFI, sin callbacks.** La frontera tiene 7 funciones y ninguna
  bloquea. Dart sondea `ff_jobs()` solo mientras hay tareas activas. Así no hay
  hilos nativos llamando a Dart ni riesgo de bloquear la UI.
* **Un hilo por tarea + semáforo.** Las tareas esperan una ranura libre
  (`max_concurrency`, configurable en Ajustes). Cancelar una tarea en cola la
  termina sin llegar a ejecutarse.
* **Progreso real.** Imágenes: por fases de decodificación/redimensión/codificación
  y por archivo. Compresión: bytes copiados. Multimedia: `out_time_us` de
  `ffmpeg -progress` frente a la duración de `ffprobe`. PDF: páginas.
* **Memoria.** Las imágenes se decodifican con `image::Limits` (MB máximos
  configurables). Compresión y extracción van en streaming con búferes de
  64 KiB. FFmpeg corre en su propio proceso.
* **Verificación.** Cada salida se vuelve a abrir: cabecera de imagen (o marca
  `ftypavif`), `lopdf::Document::load`, `ZipArchive::new`, lectura completa del
  TAR.GZ, `ffprobe` para multimedia, parseo de JSON/CSV. Se calcula SHA-256.
* **Seguridad.** Extracción protegida contra zip-slip (rutas absolutas y `..`
  descartadas; `unpack_in` para TAR). Nunca se sobrescribe: `nombre (1).ext`.
* **FFmpeg como proceso**, no enlazado: evita problemas de licencia/ABI y
  permite usar el FFmpeg del sistema con aceleración por hardware. Si el
  codificador por hardware falla, se reintenta con libx264.

## Pruebas

* `engine/tests/engine.rs` — 10 pruebas de integración: todos los formatos de
  imagen, entrada corrupta (estado `partial`), PDF de imágenes → unir → separar,
  ida y vuelta ZIP/TAR.GZ con carpetas, zip-slip, CSV/JSON/Markdown, 9 presets
  de FFmpeg reales, cancelación que mata a ffmpeg y limpia temporales, límite
  de concurrencia, FFI.
* `app/test/` — pruebas unitarias de Dart (selección de herramienta).
* `app/integration_test/` — arranca la app real, carga el motor nativo, pulsa
  la UI y convierte un archivo de verdad. Se ejecuta en CI en Linux (Xvfb),
  Windows y macOS.
