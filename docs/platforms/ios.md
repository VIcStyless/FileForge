# iOS / iPadOS

**Estado:** proyecto Xcode generado y configurado; **no compilado localmente**
(requiere macOS + Xcode). GitHub Actions hace `flutter build ios --no-codesign`
para comprobar que compila; ese `.app` sin firmar **no se puede instalar**.

## Compilar
Requisitos: macOS, Xcode, CocoaPods, Rust con
`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.
```bash
cd app && flutter build ios --release      # requiere equipo de firma en Xcode
flutter build ipa                           # para TestFlight / App Store
```
El motor Rust se compila como `staticlib` en la fase de script de CocoaPods y
se enlaza en el framework del plugin con `-force_load`.

## Distribución
Necesita una cuenta de Apple Developer: abre `app/ios/Runner.xcworkspace`,
elige tu *Team* en Signing & Capabilities, y usa `flutter build ipa` +
Transporter/`xcrun altool`. Nada de esto está configurado en el repositorio.

## Integración nativa
| Función | Implementación |
|---|---|
| App Archivos | `UIFileSharingEnabled`: la carpeta Documents/FileForge con los resultados es visible en Archivos › En mi iPhone |
| Document Picker | `file_selector` (`UIDocumentPickerViewController`), copia a caché |
| "Abrir en…/Copiar a FileForge" | `CFBundleDocumentTypes`; iOS deja el archivo en Documents/Inbox y la app lo recoge al abrirse o volver al primer plano |
| Share Sheet | `share_plus` (`UIActivityViewController`, con origen para iPad) |
| Notificaciones | UserNotifications |
| Interfaz | `CupertinoNavigationBar` + `CupertinoTabBar`, transiciones iOS, controles adaptativos |

## Limitaciones
* Sin audio/vídeo (no hay FFmpeg en iOS en esta versión).
* El procesamiento se detiene si iOS suspende la app en segundo plano.
* Sin Share Extension todavía.
