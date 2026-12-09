# Pendiente

Lista honesta de lo que falta. Ver el estado de cada plataforma en el README.

## Plataformas
- **Windows / macOS / iOS**: el proyecto y la integración están escritos, pero
  no se han compilado en la máquina de desarrollo (Linux). Se compilan en
  GitHub Actions; hasta que un run salga verde no hay que darlos por buenos.
- **Android**: APK/AAB compilados, pero **no probados en un dispositivo** todavía.
- **Firma**: Windows (Authenticode), macOS (Developer ID + notarización),
  iOS (App Store / TestFlight) y Android (clave de Play) necesitan
  certificados y cuentas que no están configurados. Los builds actuales van
  sin firmar (macOS: firma ad-hoc; Android: clave de depuración salvo que se
  definan los secretos `ANDROID_KEYSTORE_*`).

## Funciones
- **Audio/vídeo en Android e iOS**: no hay FFmpeg en móviles (ffmpeg-kit está
  retirado). Opciones: compilar FFmpeg para Android/iOS y enlazarlo desde el
  motor, o usar MediaCodec / AVFoundation por canales de plataforma.
- **Instancia única en escritorio**: al abrir varios archivos desde el
  Explorador cada uno abre otra ventana; falta reenviar los argumentos a la
  instancia existente.
- **Varias ventanas**: no implementado.
- **Extensión de compartir en iOS** (Share Extension): hoy iOS recibe archivos
  por "Abrir en…/Copiar a FileForge" (carpeta Inbox) y el selector de documentos.
- **Menú contextual de Windows 11** (menú moderno, `IExplorerCommand` + MSIX):
  hoy se registra el menú clásico ("Mostrar más opciones").
- **Integración con Finder/Nautilus** más allá de "Abrir con" (acciones rápidas,
  scripts de Nautilus).
- **WebP con pérdida, HEIC, DOCX/ODT → PDF**: no soportados aún.
- **Migración a `material_ui`/`cupertino_ui`** (Flutter 3.47+ marca como
  obsoletos `package:flutter/material.dart` y `cupertino.dart`) y a la API
  nueva de `window_manager`/`tray_manager` basada en `nativeapi`.
