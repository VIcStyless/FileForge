# Changelog

## 0.2.1 — 2026-12-10

Primera versión con macOS e iOS. La app y el servidor no cambian: es la misma
funcionalidad que 0.2.0, compilada ahora también para Apple.

* **macOS**: app universal (Apple Silicon + Intel) en un DMG con firma ad-hoc,
  para macOS 12 o posterior. La prueba de integración de la app real pasa en
  GitHub Actions.
* **iOS**: IPA sin firmar, para iOS 15 o posterior. Hay que firmarla con una
  cuenta de Apple para instalarla.
* **CLI `fileforge` para macOS**: binario universal.
* **Compilación para Apple**:
  * el script del plugin ejecuta Rust siempre a través de `rustup`, porque en
    la imagen nueva de GitHub `rustup` viene de Homebrew y Xcode encontraba
    otro `cargo` sin los targets de Apple;
  * conserva el SDK de macOS para las dependencias en C y solo lo quita al
    compilar para iOS;
  * el plugin enlaza `Security` y `CoreFoundation`;
  * CI compila en `macos-15-intel` con Xcode 16.4.
* **liblzma se enlaza de forma estática**: en macOS x86_64 se enlazaba la
  biblioteca dinámica de Homebrew y fallaba el enlazado final.
* **Releases**: solo se publican si compilan todas las plataformas.
* El servidor sigue en 0.2.0 (https://fileforge-cloud.fly.dev).

## 0.2.0 — 2026-12-09

FileForge pasa de conversor a ecosistema completo de archivos.

* **App rediseñada con Fluent Design (Windows 11)** en todas las plataformas:
  NavigationView con Inicio, Mi equipo, Cloud Drive, Recientes, Favoritos,
  Compartidos, Transferencias, Papelera, Conversor, Herramientas, Historial y
  Configuración; tema claro/oscuro/sistema, color de acento, Mica/Acrylic,
  movimiento reducido respetado.
* **Gestor de archivos**: pestañas, doble panel, breadcrumbs, atrás/adelante/
  arriba, unidades y accesos rápidos, vistas detalles/lista/iconos con
  miniaturas, ordenación, filtro y búsqueda recursiva, selección múltiple
  (Ctrl/Mayús), atajos (Supr, F2, F5, Ctrl+A/C/X/V, Retroceso), menú
  contextual, arrastrar y soltar (entre paneles, a carpetas y desde el
  sistema), vista previa, propiedades con EXIF/streams/PDF, favoritos,
  copiar/mover con progreso y papelera del sistema con confirmación.
* **Motor**: pipeline de documentos nativo (MD/TXT/HTML/DOCX/ODT/PPTX/RTF/PDF/
  XLSX/CSV → TXT/MD/HTML/DOCX/PDF/RTF/XLSX/CSV/JSON) + LibreOffice opcional;
  SVG de entrada/salida, WebP con pérdida, modos de redimensionado; audio/vídeo
  AAC/OGG/WMA/MOV/AVI/MPEG con bitrate, frecuencia, FPS, resolución y recorte;
  extracción de fotogramas; archivos 7Z/TAR/TAR.BZ2/TAR.XZ/GZ/BZ2/XZ con
  listado y verificación; hashes, QR, renombrado masivo, comparador, análisis
  de espacio, eliminación de metadatos sin recomprimir, detector de formatos.
* **CLI `fileforge`** (clap): convert, compress, resize, batch, archive,
  extract, list, test, hash, verify, strip, qr, rename, compare, du, pdf,
  info, detect, formats, doctor, history, clean-temp, completions, login/
  logout/register y `cloud …`; JSON, silencioso, verbose, códigos de salida,
  progreso y Ctrl+C.
* **FileForge Cloud** (Rust + Axum + PostgreSQL + Tigris) desplegado en
  Fly.io: cuentas con Argon2id, sesiones por dispositivo revocables, códigos
  de recuperación, subidas multiparte reanudables por URL firmada, descargas
  con Range, versiones, papelera, compartir con contraseña/caducidad/límite,
  búsqueda, favoritos, cuota, actividad.
* **Sincronización** a tres bandas entre dispositivos con conflictos que
  conservan ambas versiones, modos bidireccional/subida/descarga, pausa,
  automática e historial; **transferencias** con velocidad, ETA, pausa/
  reanudar/reintentar.
* CI: binarios de la CLI por plataforma y prueba extremo a extremo del backend
  con PostgreSQL.

## 0.1.0 — 2026-12-09

Primera versión de FileForge como aplicación nativa.

* Motor de conversión en Rust (`engine/`) con API C, cola con concurrencia
  configurable, progreso real, cancelación, escritura atómica, verificación de
  cada salida (re-lectura + SHA-256) y limpieza de temporales.
* Imágenes: PNG, JPEG, WebP (sin pérdida), AVIF, BMP, GIF, TIFF, ICO, TGA, QOI con redimensionado.
* Audio/vídeo con FFmpeg: MP3, AAC, Opus, FLAC, WAV, MP4 (H.264, con codificador por hardware si existe), WebM VP9, MKV remux, GIF.
* PDF: unir, separar por páginas, imágenes → PDF.
* Compresión: ZIP y TAR.GZ (archivos y carpetas); extracción de ZIP/TAR/TAR.GZ/GZ con protección zip-slip.
* Datos: CSV ↔ JSON, Markdown → HTML.
* App Flutter para Windows, macOS, Linux, Android e iOS: arrastrar y soltar,
  "Abrir con" del sistema, diálogos nativos, notificaciones nativas, bandeja
  del sistema y progreso en la barra de tareas, Mica/Acrylic en Windows,
  historial persistente, compartir resultados.
