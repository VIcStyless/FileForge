# Changelog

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
