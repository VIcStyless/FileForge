# Pendiente

Lista honesta de lo que falta. El estado de cada plataforma está en el README.

## Plataformas

- **Windows**: compila y pasa la prueba de integración en GitHub Actions
  (instalador y ZIP portable como artefactos); falta probarlo a mano en un PC.
- **macOS / iOS**: compilan en GitHub Actions en máquinas Intel
  (`macos-15-intel`), porque las arm64 no se asignaban por falta de capacidad.
  macOS pasa la prueba de integración y genera el DMG; iOS genera la app sin
  firmar. Falta probar en un Mac y en un iPhone reales. Flutter avisa de que
  dejará de soportar compilar en Mac Intel: habrá que volver a `macos-latest`
  (arm64) cuando GitHub tenga capacidad. Se fija Xcode 16.x porque la imagen
  `macos-15` de diciembre de 2026 rompía la compilación de iOS sin firma.
- **Android**: APKs compilados en local (arm64-v8a, armeabi-v7a, x86_64) con
  el motor Rust; no se ha probado en un dispositivo real con la interfaz nueva.
- **Firma**: Windows (Authenticode), macOS (Developer ID + notarización), iOS
  (App Store/TestFlight) y Android (clave de Play) necesitan certificados y
  cuentas que no están configurados.
- **Instaladores adicionales**: MSI (hoy instalador Inno Setup `.exe`), DEB y
  RPM (hoy AppImage + `.tar.gz`), Microsoft Store/MSIX.

## Gestor de archivos

- Arrastrar desde FileForge **hacia** otras aplicaciones (hoy: dentro de la app
  y desde el sistema hacia la app).
- Miniaturas de vídeo y PDF (hoy: imágenes).
- Menú contextual de Windows 11 (`IExplorerCommand`), acciones de Finder y
  scripts de Nautilus más allá de "Abrir con".
- Instancia única en escritorio (cada "Abrir con" abre otra ventana).

## Cloud

- Recuperación de cuenta por correo (hoy: códigos de recuperación de un solo
  uso; el servidor no envía correo).
- Sincronización en segundo plano en Android (WorkManager) e iOS (BGTasks):
  hoy la sincronización automática funciona mientras la app está abierta y en
  la CLI con `--watch`.
- Detección de cambios por eventos del sistema de archivos para sync
  instantánea (hoy: comparación periódica eficiente por tamaño/mtime + SHA-256).
- Borrado de carpetas vacías durante la sincronización.
- Cifrado de extremo a extremo opcional (hoy: cifrado en tránsito y en reposo
  del proveedor; el servidor no ve contraseñas ni tokens en claro).
- Copias de seguridad de PostgreSQL más allá de los snapshots diarios de
  volumen de Fly (`fly postgres create --enable-backups` o `pg_dump` programado).
- Panel web de administración (cuotas por usuario: hoy por variable de entorno).

## Conversión

- Audio/vídeo en Android e iOS (no hay FFmpeg en móviles).
- Decodificación AVIF y HEIC.
- Vectorización real de imágenes a SVG (hoy: SVG con la imagen incrustada).
- OCR para PDF escaneados.
- Maquetación fiel de DOCX/PPTX → PDF sin LibreOffice (el motor nativo
  conserva texto y estructura).
