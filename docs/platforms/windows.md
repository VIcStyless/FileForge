# Windows 10 / 11

**Estado:** proyecto, integración e instalador escritos; **no compilado en la
máquina de desarrollo** (Linux). Se compila en GitHub Actions (`windows-latest`),
que también ejecuta la prueba de integración y genera el instalador.

## Compilar
Requisitos: Visual Studio 2022 con "Desarrollo para el escritorio con C++",
Flutter 3.50+, Rust (`rustup`, toolchain MSVC).
```powershell
cd app; flutter build windows --release
# → app\build\windows\x64\runner\Release\FileForge.exe + fileforge_engine.dll
```
Instalador: Inno Setup 6 →
`iscc /DAppVersion=0.1.0 packaging\windows\fileforge.iss` → `dist\FileForge-0.1.0-windows-x64-setup.exe`.

## Integración nativa
| Función | Implementación |
|---|---|
| Diseño Fluent | barra de título propia (botones `WindowCaptionButton`), barra lateral con indicador, esquinas redondeadas |
| Mica / Acrylic | `flutter_acrylic`: Mica en Windows 11 (build ≥ 22000), Acrylic en Windows 10 |
| Barra de tareas | icono propio, progreso de las conversiones en el botón (`ITaskbarList3` vía window_manager) |
| Bandeja del sistema | icono, menú (mostrar / cancelar todo / salir), cerrar = minimizar a bandeja |
| Notificaciones | toasts de Windows (`flutter_local_notifications_windows`, AUMID `FileForge.FileForge.Desktop`) |
| Explorador | "Convertir con FileForge" en el menú contextual de archivos y "Comprimir con FileForge" en carpetas (registro HKCU/HKLM, opcional en el instalador); "Abrir con" para 27 extensiones |
| Arrastrar y soltar | `desktop_drop` (OLE DnD) |
| Diálogos | `file_selector` (IFileDialog) |
| "Mostrar en carpeta" | `explorer.exe /select,` |
| FFmpeg | incluido en el instalador (BtbN GPL, ver THIRD_PARTY.md) en `ffmpeg\` junto al .exe |

## Limitaciones
* Instalador sin firma Authenticode: SmartScreen avisará hasta firmarlo.
* El menú contextual es el clásico (en Windows 11, "Mostrar más opciones").
