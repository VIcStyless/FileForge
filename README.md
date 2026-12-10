<p align="center"><img src="branding/icon-1024.png" width="112" alt=""></p>

<h1 align="center">FileForge</h1>
<p align="center"><b>Gestor de archivos, conversor universal, nube privada y CLI — un solo ecosistema nativo.</b><br>
Flutter compilado a código nativo · motor en Rust · FFmpeg · nube Rust + PostgreSQL + Tigris en Fly.io</p>

<p align="center">
<a href="https://github.com/VIcStyless/FileForge/actions/workflows/build.yml"><img src="https://github.com/VIcStyless/FileForge/actions/workflows/build.yml/badge.svg" alt="Build"></a>
<img src="https://img.shields.io/badge/licencia-MIT-6d3df0" alt="MIT">
</p>

![FileForge — explorador con miniaturas (Linux)](docs/img/explorer-dark.png)

<table>
<tr>
<td><img src="docs/img/home.png" alt="Inicio"><br><sub>Inicio: acciones rápidas, espacio local y en la nube, sincronización</sub></td>
<td><img src="docs/img/converter.png" alt="Conversor"><br><sub>Conversor: el motor calcula los formatos posibles para la selección</sub></td>
</tr>
<tr>
<td><img src="docs/img/cloud.png" alt="Cloud Drive"><br><sub>Cloud Drive con archivos reales en Fly.io + Tigris</sub></td>
<td><img src="docs/img/tools.png" alt="Herramientas"><br><sub>Herramientas locales (QR, hashes, renombrado, comparador…)</sub></td>
</tr>
</table>

FileForge no es una web dentro de Electron ni un WebView: la interfaz es
**Flutter compilado AOT** con **Fluent Design de Windows 11** (`fluent_ui`), y
todo el trabajo pesado lo hace un **motor en Rust** llamado por FFI. La
**CLI `fileforge` usa exactamente el mismo motor**, y la nube **FileForge
Cloud** es una API en Rust desplegada en Fly.io.

## Qué hace

| Área | Funciones |
|---|---|
| **Mi equipo** (gestor de archivos) | Pestañas, doble panel, breadcrumbs, atrás/adelante/arriba, accesos rápidos y unidades, vistas detalles/lista/iconos con miniaturas, ordenar, filtrar y buscar en subcarpetas, selección múltiple, atajos (Supr, F2, F5, Ctrl+A/C/X/V), menú contextual, arrastrar y soltar, vista previa, propiedades (EXIF, streams, páginas), favoritos, crear/renombrar/copiar/mover con progreso, papelera del sistema con confirmación |
| **Conversor** | Imágenes (PNG, JPEG, WebP, AVIF, GIF, BMP, TIFF, ICO, TGA, QOI, SVG), audio (MP3, AAC/M4A, Opus, OGG, FLAC, WAV, WMA), vídeo (MP4, WebM, MKV, MOV, AVI, MPEG, GIF, fotogramas), documentos (PDF, DOCX, ODT, RTF, TXT, MD, HTML, XLSX, CSV, JSON, PPTX), PDF (unir, separar, imágenes → PDF, PDF → imagen/texto), archivos (ZIP, 7Z, TAR, TAR.GZ/BZ2/XZ). Calidad, tamaño, bitrate, frecuencia, FPS, CRF. Lotes |
| **Cloud Drive** | Subir/descargar (multiparte, reanudable), carpetas, mover, copiar, renombrar, papelera con restauración, versiones, búsqueda, favoritos, compartir con contraseña/caducidad/límite de descargas, cuota, conversión de archivos de la nube en el dispositivo |
| **Sincronización** | Carpetas locales ↔ nube entre dispositivos, bidireccional o en un sentido, conflictos sin pérdida (se guardan ambas versiones), pausa, automática, historial |
| **Transferencias** | Progreso, velocidad, tiempo restante, pausar/reanudar/cancelar/reintentar, historial |
| **Cuenta** | Registro, inicio de sesión, recuperación con códigos, perfil, cambio de contraseña, sesiones por dispositivo y revocación, eliminar cuenta |
| **Herramientas** | QR, conversor de unidades, calculadora de tamaño, comparador, visor de metadatos, detector de formatos, renombrado masivo, hashes, eliminar metadatos, verificación de integridad |
| **CLI** | `fileforge convert/compress/resize/batch/archive/extract/hash/verify/qr/rename/compare/du/info/detect/doctor/history` y `fileforge cloud …` — JSON, códigos de salida, progreso, autocompletado |

## Estado real

**PROBADO** = ejecutado con archivos/servicios reales en esta sesión ·
**COMPILADO** = compila, sin prueba funcional completa · **IMPLEMENTADO** =
código escrito, pendiente de compilar en su plataforma · **PENDIENTE** = no hecho.

| Componente | Estado |
|---|---|
| Motor Rust (conversiones, archivos, herramientas) | **PROBADO** en Linux: imagen, audio, vídeo, documentos, 6 formatos de archivo con extracción idéntica bit a bit, zip-slip, EXIF |
| CLI `fileforge` (Linux) | **PROBADO** |
| Backend FileForge Cloud en Fly.io (Postgres + Tigris) | **PROBADO** en producción: https://fileforge-cloud.fly.dev |
| Sincronización y conflictos entre dos dispositivos | **PROBADO** (`scripts/e2e-cloud.sh`, 23 comprobaciones) |
| App de escritorio Linux | **COMPILADO y PROBADO** (pruebas de integración 3/3) |
| Windows | **COMPILADO y PROBADO** en CI (app con prueba de integración, instalador, CLI) |
| macOS | **COMPILADO y PROBADO** en CI (app universal con prueba de integración, DMG, CLI universal) |
| iOS | **COMPILADO** en CI (app sin firmar, sin probar en dispositivo) |
| Android | **COMPILADO** en local y en CI (APK + AAB, sin probar en dispositivo) |

Detalle de formatos y qué se probó: [docs/FORMATS.md](docs/FORMATS.md) ·
Pendiente: [docs/ROADMAP.md](docs/ROADMAP.md)

## Plataformas

| Plataforma | Estado | Cómo se compila |
|---|---|---|
| Linux x64 | **COMPILADO y PROBADO**: build release local, app ejecutada y revisada pantalla a pantalla, pruebas de integración 3/3 (motor real por FFI, conversión desde la UI, explorador) | local + CI |
| Windows 10/11 | **COMPILADO y PROBADO en CI**: app Flutter + motor Rust, prueba de integración real en verde, instalador Inno Setup y ZIP portable con FFmpeg; CLI `fileforge.exe` | CI (`windows-latest`) |
| Android | **COMPILADO** en local y en CI: APK arm64-v8a, armeabi-v7a y x86_64 + AAB, con el motor Rust compilado con cargo-ndk (sin probar en dispositivo) | local + CI |
| macOS | **COMPILADO y PROBADO en CI**: app universal (x86_64 + arm64), prueba de integración real en verde, DMG (firma ad-hoc); CLI `fileforge` universal | CI (`macos-15-intel`) |
| iOS | **COMPILADO en CI**: `Runner.app` sin firmar (instalarla en un iPhone requiere una cuenta de Apple Developer); sin probar en dispositivo | CI (`macos-15-intel`) |

## Empezar

```bash
fileforge doctor
fileforge convert foto.png --to webp --quality 80
fileforge convert informe.docx --to pdf
fileforge archive ./carpeta --format 7z
fileforge register --email tu@correo.com      # o: fileforge login
fileforge cloud upload informe.pdf --to /Documentos
fileforge cloud sync --add ~/Trabajo --remote /Trabajo && fileforge cloud sync
```

Referencia completa: [docs/CLI.md](docs/CLI.md) · Instalación y compilación:
[INSTALL.md](INSTALL.md)

## Estructura

```
app/               App Flutter (Windows, macOS, Linux, Android, iOS) — Fluent Design
fileforge_native/  Plugin FFI: compila el motor Rust para cada plataforma
engine/            Motor Rust: conversiones, archivos, herramientas, cliente cloud, sync, CLI
backend/           FileForge Cloud: Axum + PostgreSQL + S3/Tigris (Dockerfile, fly.toml)
scripts/           e2e-cloud.sh (prueba extremo a extremo)
packaging/         Inno Setup, AppImage/.desktop, DMG
docs/              ARCHITECTURE · CLI · CLOUD · FORMATS · ROADMAP · plataformas
```

Arquitectura: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Nube, API,
seguridad y costes: [docs/CLOUD.md](docs/CLOUD.md)

## Privacidad

Las conversiones se hacen en tu dispositivo. Los archivos de la nube son
privados por defecto; el servidor solo guarda metadatos y firma URLs de corta
duración para que tu dispositivo hable directamente con el almacenamiento.

## Licencia

MIT. Componentes de terceros (incluido FFmpeg en Windows): [THIRD_PARTY.md](THIRD_PARTY.md).
Seguridad: [SECURITY.md](SECURITY.md) · Contribuir: [CONTRIBUTING.md](CONTRIBUTING.md)
