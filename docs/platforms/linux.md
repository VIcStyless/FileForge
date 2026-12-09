# Linux

**Estado:** compilado y probado en CachyOS (KDE Plasma, Wayland) con Flutter
3.50.2 y Rust 1.100. La prueba de integración (`flutter test integration_test
-d linux`) arranca la app, convierte un archivo por la UI y pasa.

## Dependencias de compilación
`clang cmake ninja pkg-config libgtk-3-dev libayatana-appindicator3-dev` y Rust.
En Debian/Ubuntu: `sudo apt install clang cmake ninja-build pkg-config libgtk-3-dev libayatana-appindicator3-dev`.

## Compilar
```bash
cd app && flutter build linux --release
# → app/build/linux/x64/release/bundle/ (fileforge + lib/libfileforge_engine.so)
```

## Paquetes
* `packaging/linux/build-appimage.sh [versión]` → `dist/FileForge-<v>-x86_64.AppImage` y `.tar.gz`.
* `packaging/linux/install-local.sh` instala en `~/.local` con entrada `.desktop`,
  icono y tipos MIME (aparece en "Abrir con" de Dolphin, Nautilus, Nemo…).

## Integración nativa
| Función | Implementación |
|---|---|
| Arrastrar y soltar | `desktop_drop` (GTK DnD) |
| Abrir archivos desde el gestor | `.desktop` con `MimeType=` y `Exec=fileforge %F` → argumentos |
| Diálogos | `file_selector` (GTK / portal) |
| Notificaciones | freedesktop D-Bus (`flutter_local_notifications_linux`) |
| Bandeja | StatusNotifierItem / AppIndicator (`tray_manager`) |
| "Mostrar en carpeta" | D-Bus `org.freedesktop.FileManager1.ShowItems`, con `xdg-open` de respaldo |
| FFmpeg | el del sistema (`pacman -S ffmpeg`, `apt install ffmpeg`) o ruta en Ajustes |

Mica/Acrylic no existen en Linux: la ventana usa fondo sólido con el mismo diseño.
