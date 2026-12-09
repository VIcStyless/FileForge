<p align="center"><img src="branding/icon-1024.png" width="112" alt=""></p>

<h1 align="center">FileForge</h1>
<p align="center"><b>Conversor de archivos nativo, multiplataforma y 100 % local.</b><br>
Imágenes · audio y vídeo · PDF · compresión · datos — sin subir nada a Internet.</p>

<p align="center">
<a href="https://github.com/VIcStyless/FileForge/actions/workflows/build.yml"><img src="https://github.com/VIcStyless/FileForge/actions/workflows/build.yml/badge.svg" alt="Build"></a>
</p>

FileForge es una **aplicación compilada** para cada sistema (no es una web
dentro de Electron ni de un WebView): interfaz en **Flutter** (compilada AOT a
código máquina), motor de conversión en **Rust** llamado por FFI, y
**FFmpeg** para multimedia.

![FileForge en Linux](docs/img/linux-dark.png)

## Qué convierte

| Herramienta | Formatos |
|---|---|
| Imágenes | PNG, JPEG, WebP (sin pérdida), AVIF, BMP, GIF, TIFF, ICO, TGA, QOI — con redimensionado |
| Audio y vídeo (FFmpeg) | MP3, AAC (.m4a), Opus, FLAC, WAV, MP4 H.264 (+ hardware: NVENC, QSV, AMF, VideoToolbox), WebM VP9, MKV remux, GIF |
| PDF | Unir, separar por páginas, imágenes → PDF |
| Compresión | ZIP y TAR.GZ (archivos y carpetas), extraer ZIP / TAR / TAR.GZ / GZ |
| Datos | CSV ↔ JSON, Markdown → HTML |

Cada salida se escribe en un temporal, se **verifica** (se vuelve a abrir y
analizar) y solo entonces se renombra; nunca se sobrescriben archivos
existentes. Cancelar una tarea detiene el trabajo (incluido el proceso de
FFmpeg) y borra los temporales.

## Estado por plataforma

| Plataforma | Estado | Cómo se compila | Documentación |
|---|---|---|---|
| Linux x64 | ✅ Compilada y probada (prueba de integración real) | local + CI | [docs/platforms/linux.md](docs/platforms/linux.md) |
| Android | ✅ APK/AAB compilados (sin probar en dispositivo) | local + CI | [docs/platforms/android.md](docs/platforms/android.md) |
| Windows 10/11 | 🛠️ Proyecto e instalador listos, compila en CI | CI (windows-latest) | [docs/platforms/windows.md](docs/platforms/windows.md) |
| macOS | 🛠️ Proyecto listo, compila en CI | CI (macos-latest) | [docs/platforms/macos.md](docs/platforms/macos.md) |
| iOS / iPadOS | 🛠️ Proyecto listo, build sin firmar en CI | CI (macos-latest) | [docs/platforms/ios.md](docs/platforms/ios.md) |

El estado real de cada build está en la pestaña **Actions**. Los instaladores
se publican en **Releases** solo cuando CI los genera a partir de una etiqueta `v*`.

## Estructura

```
engine/            Motor Rust (cdylib/staticlib + CLI) — conversiones, cola, FFI
fileforge_native/  Plugin FFI de Flutter: compila el motor para cada plataforma
app/               App Flutter (Windows, macOS, Linux, Android, iOS)
packaging/         Instalador Inno Setup, AppImage/.desktop, DMG
web/               Web complementaria (presentación y descargas)
docs/              Arquitectura y guías por plataforma
```

Arquitectura detallada: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) ·
Pendiente: [docs/ROADMAP.md](docs/ROADMAP.md)

## Compilar

Requisitos: Flutter 3.50+, Rust estable, y las herramientas de cada plataforma.

```bash
# Motor + pruebas (incluye conversiones reales con FFmpeg)
cd engine && cargo test --release -- --test-threads=1

# App de escritorio (el plugin compila el motor Rust automáticamente)
cd app && flutter build linux --release     # o: windows / macos
flutter test integration_test -d linux      # prueba E2E con la app real

# Android (necesita NDK + cargo-ndk + targets de Rust)
flutter build apk --release --split-per-abi && flutter build appbundle

# CLI del motor
cd engine && cargo run --release --bin fileforge-cli -- image.convert --opt format=webp foto.png
```

## Licencia

MIT. Componentes de terceros (incluido FFmpeg en Windows): [THIRD_PARTY.md](THIRD_PARTY.md).
