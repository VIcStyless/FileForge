# Instalación

## Binarios

Cada etiqueta `v*` publica en **GitHub Releases** lo que GitHub Actions
compila: AppImage y `.tar.gz` (Linux), instalador `.exe` y ZIP portable
(Windows, con FFmpeg incluido), DMG universal (macOS 12+), APK/AAB (Android,
firma de depuración si no hay clave configurada), IPA sin firmar (iOS 15+) y
la CLI `fileforge` para Linux x64, Windows x64 y macOS universal.

Sin firma de código, Windows SmartScreen y macOS Gatekeeper avisarán la
primera vez. En macOS 15 o posterior, intenta abrir la app y después ve a
**Ajustes del Sistema → Privacidad y seguridad → Abrir igualmente** (en macOS
12–14 basta con clic derecho → Abrir); también sirve
`xattr -dr com.apple.quarantine /Applications/FileForge.app`. La IPA de iOS
hay que firmarla con una cuenta de Apple para poder instalarla.

## Dependencias opcionales

| Herramienta | Para | Instalar |
|---|---|---|
| FFmpeg | Audio y vídeo | Linux: paquete `ffmpeg` · macOS: `brew install ffmpeg` · Windows: incluido en el instalador |
| LibreOffice | DOCX/PPTX/XLSX → PDF con maquetación exacta, DOC/PPT antiguos | paquete `libreoffice` / web oficial |
| poppler | PDF → PNG/JPG, mejor extracción de texto | `poppler-utils` / `brew install poppler` |

`fileforge doctor` (o Configuración → Acerca de) dice qué está disponible.

## Compilar desde el código

Requisitos: Rust estable, Flutter 3.50+, y las herramientas de cada plataforma
(Linux: clang, cmake, ninja, pkg-config, GTK 3, libayatana-appindicator3).

```bash
git clone https://github.com/VIcStyless/FileForge && cd FileForge

# Motor + CLI
cd engine
cargo test --release -- --test-threads=1
cargo install --path . --features cli     # instala `fileforge`

# App (el plugin compila el motor Rust automáticamente)
cd ../app
flutter build linux --release             # windows / macos
flutter build apk --release --split-per-abi   # Android (NDK + cargo-ndk + targets Rust)
flutter build ios --release --no-codesign     # iOS (en macOS con Xcode)

# Backend
cd ../backend
DATABASE_URL=postgres://user@localhost/fileforge STORAGE=local STORAGE_DIR=./data cargo run --release
```

Linux, instalación local del paquete: `packaging/linux/install-local.sh`
(crea la entrada de menú y la asociación de tipos de archivo).

## Nube local para desarrollo

```bash
scripts/dev-cloud.sh start     # PostgreSQL + API en http://127.0.0.1:8787 (almacenamiento local)
FILEFORGE_SERVER=http://127.0.0.1:8787 FF=engine/target/debug/fileforge scripts/e2e-cloud.sh
scripts/dev-cloud.sh stop
```

## Servidor propio de FileForge Cloud

Ver [docs/CLOUD.md](docs/CLOUD.md). En la app: Cloud Drive → Servidor; en la
CLI: `fileforge cloud server https://tu-servidor`.
