# Software de terceros

FileForge (código propio: MIT) usa:

| Componente | Uso | Licencia |
|---|---|---|
| [Flutter](https://flutter.dev) / Dart | Interfaz compilada para cada plataforma | BSD-3-Clause |
| [image](https://github.com/image-rs/image), rav1e/ravif | Codificación/decodificación de imágenes, AVIF | MIT / Apache-2.0 / BSD-2 |
| [lopdf](https://github.com/J-F-Liu/lopdf) | Lectura y escritura de PDF | MIT |
| [zip](https://github.com/zip-rs/zip2), [tar](https://github.com/alexcrichton/tar-rs), [flate2](https://github.com/rust-lang/flate2-rs) | Compresión | MIT / Apache-2.0 |
| [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark), [csv](https://github.com/BurntSushi/rust-csv), serde_json | Datos | MIT / Apache-2.0 / Unlicense |
| Plugins de Flutter (file_selector, desktop_drop, flutter_local_notifications, window_manager, tray_manager, flutter_acrylic, share_plus, path_provider, url_launcher) | Integraciones nativas | BSD / MIT |

## FFmpeg

FileForge **no enlaza** FFmpeg: ejecuta el programa `ffmpeg` como proceso
independiente.

* **Windows**: el instalador y el zip portable de GitHub Releases incluyen
  `ffmpeg.exe` y `ffprobe.exe` de [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds)
  (variante GPL, con libx264). Esos dos ejecutables se distribuyen bajo la
  **GPL v3**; su código fuente está en https://github.com/FFmpeg/FFmpeg y la
  receta de compilación en el repositorio de BtbN.
* **macOS / Linux**: se usa el FFmpeg del sistema (Homebrew, apt, pacman…) o
  la ruta indicada en Ajustes.
* **Android / iOS**: la versión actual no incluye FFmpeg (ver ROADMAP).

## Bibliotecas añadidas en 0.2.0

| Componente | Uso | Licencia |
|---|---|---|
| fluent_ui | Interfaz Fluent Design (app) | BSD-3-Clause |
| resvg / usvg / tiny-skia | Renderizado SVG | Apache-2.0 / MIT |
| libwebp (crate `webp`) | WebP con pérdida | BSD-3-Clause |
| sevenz-rust2 | 7Z | Apache-2.0 |
| bzip2 · liblzma (xz) | TAR.BZ2 / TAR.XZ | bzip2 · 0BSD/dominio público |
| calamine · rust_xlsxwriter | Leer/escribir hojas de cálculo | MIT · MIT/Apache-2.0 |
| quick-xml · pulldown-cmark · lopdf | DOCX/ODT/PPTX, Markdown, PDF | MIT |
| kamadak-exif · infer · qrcode · similar | EXIF, detección, QR, diff | BSD-2 · MIT · MIT/Apache-2.0 · Apache-2.0 |
| blake3 · md-5 · sha1 · sha2 · crc32fast | Hashes | CC0/Apache-2.0 · MIT/Apache-2.0 |
| trash | Papelera del sistema | MIT |
| ureq · rustls · ring | Cliente HTTPS | MIT/Apache-2.0 · Apache-2.0/ISC/MIT · ISC-style |
| clap · indicatif · rpassword · ctrlc | CLI | MIT/Apache-2.0 |
| axum · tokio · sqlx · rusty-s3 · argon2 | Backend | MIT · MIT · MIT/Apache-2.0 · BSD-2 · MIT/Apache-2.0 |

Servicios: Fly.io (cómputo y PostgreSQL), Tigris (almacenamiento S3) — sujetos a sus propios términos.
