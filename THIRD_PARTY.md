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
