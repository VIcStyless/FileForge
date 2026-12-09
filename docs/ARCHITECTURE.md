# Arquitectura

```
┌──────────────────────── app/ (Flutter, compilado AOT a código nativo) ─────────────────────┐
│ fluent_ui: NavigationView (Inicio, Mi equipo, Cloud Drive, Recientes, Favoritos,           │
│ Compartidos, Transferencias, Papelera, Conversor, Herramientas, Historial, Configuración)   │
│ Explorador: pestañas, doble panel, breadcrumbs, historial, vistas detalles/lista/iconos,    │
│ miniaturas, menú contextual, arrastrar y soltar, atajos, vista previa, propiedades          │
│ AppState: ajustes, trabajos (sondeo del motor), historial, sesión cloud, sync automática   │
│ platform/: ventana y Mica/Acrylic, bandeja, notificaciones, "Abrir con", diálogos nativos  │
└───────────────┬─────────────────────────────────────────────────────────────────────────────┘
                │ dart:ffi · JSON · ff_submit/ff_jobs (trabajos) · ff_call (en un isolate)
┌───────────────▼──────────── fileforge_native/ (plugin FFI) ────────────────────────────────┐
│ Linux/Windows: CMake ejecuta cargo · Android: cargo-ndk → jniLibs · iOS/macOS: staticlib   │
└───────────────┬─────────────────────────────────────────────────────────────────────────────┘
                │ C ABI: ff_info ff_submit ff_jobs ff_cancel ff_forget ff_set_config ff_call ff_free
┌───────────────▼──────────────────────── engine/ (Rust) ────────────────────────────────────┐
│ jobs.rs     cola con concurrencia limitada, progreso, bytes/velocidad, cancelación,        │
│             captura de panics, historial persistente (history.jsonl, compartido con la CLI)│
│ calls.rs    llamadas síncronas: detect, info, formats, targets, route, hash, qr, rename,   │
│             compare, archive.list, doctor, history, cloud.*                                 │
│ ops/        image_ops · media (FFmpeg) · docs (pipeline nativo + LibreOffice) · pdf ·       │
│             archive (zip/7z/tar/gz/bz2/xz) · data · tools · inspect · fsops (copiar/mover/  │
│             papelera)                                                                       │
│ cloud/      sesión (0600), API REST (ureq + rustls/ring), subidas multiparte reanudables,  │
│             descargas con Range + SHA-256, sincronización a tres bandas                     │
│ bin/fileforge.rs   CLI (clap) — feature `cli`, no se enlaza en la librería FFI             │
└───────────────┬─────────────────────────────────────────────────────────────────────────────┘
                │ HTTPS (JSON) · URLs firmadas directas al bucket
┌───────────────▼──────────────────────── backend/ (Rust, Fly.io) ───────────────────────────┐
│ Axum · sqlx/PostgreSQL (migraciones embebidas) · rusty-s3 (SigV4) · Argon2id · límites     │
│ auth.rs  files.rs  uploads.rs  shares.rs  storage.rs (S3 o local con HMAC)  main.rs        │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Decisiones

* **Un solo motor.** Conversión, archivos comprimidos, hashes, cliente cloud y
  sincronización están en Rust y los usan igual la app (FFI) y la CLI (rlib).
  La app no duplica lógica: la tabla de formatos y el enrutado vienen del motor.
* **JSON sobre FFI.** 8 funciones C; ninguna llamada de trabajo bloquea. Las
  llamadas síncronas que pueden tardar (red, hashing, listados) se hacen desde
  un isolate de Dart, nunca desde el hilo de la UI.
* **Trabajos con métricas de transferencia.** `bytes_done`, `bytes_total` y una
  velocidad suavizada permiten mostrar progreso, velocidad y tiempo restante en
  subidas, descargas, copias y compresiones.
* **Datos compartidos app ↔ CLI.** En escritorio la app y la CLI usan la misma
  carpeta de datos (`~/.local/share/fileforge`, `%APPDATA%`, `~/Library/...`):
  mismo historial, misma sesión de nube, mismas carpetas sincronizadas. En
  móvil la app usa su sandbox.
* **TLS con rustls + ring** en cliente y servidor: sin OpenSSL del sistema,
  portable a Android/iOS.
* **El servidor no toca los bytes.** URLs firmadas por parte y por descarga;
  el servidor solo guarda metadatos y verifica el tamaño final con `HEAD`.
* **Sincronización por instantáneas.** Cada pareja guarda el estado tras la
  última sincronización (tamaño, mtime, SHA-256, versión remota) y compara con
  el disco y con `GET /nodes/{id}/tree`. Cada acción completada se persiste al
  momento, así que pausar o perder la conexión no deja estados a medias.
  Conflicto = ambos lados cambiaron con contenido distinto → se guardan las dos
  versiones (`nombre (conflicto DISPOSITIVO fecha).ext`).
* **Seguridad por defecto.** Archivos privados, borrados a papeleras
  (sistema/nube), nunca sobrescribir, extracción segura, enlaces con hash.

## Pruebas

* `engine/tests/engine.rs` — integración del motor (formatos de imagen, PDF,
  ZIP/TAR, zip-slip, FFmpeg real, cancelación, concurrencia, FFI).
* `scripts/e2e-cloud.sh` — extremo a extremo con la CLI real contra un
  servidor real: cuentas, multiparte, integridad, versiones, compartir,
  papelera, sincronización entre dos dispositivos con conflictos, conversión en
  la nube y revocación de sesiones. Se ejecuta en CI con PostgreSQL de servicio.
* `app/test/` — pruebas unitarias de Dart.
* `app/integration_test/` — arranca la app real con el motor nativo, convierte
  un archivo desde la UI y navega por el explorador.
