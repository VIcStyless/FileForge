# macOS

**Estado:** **compilado y probado en GitHub Actions** (`macos-15-intel`,
Xcode 16.4): binario universal (Apple Silicon + Intel), prueba de integración
de la app real y DMG, publicado en las releases desde v0.2.1. Las máquinas de
CI son Intel, así que solo se ejecuta la parte x86_64; falta probarla en un Mac
real.

## Compilar
Requisitos: Xcode, CocoaPods, Flutter 3.50+, Rust con
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
```bash
cd app && flutter build macos --release
packaging/macos/build-dmg.sh 0.2.1
```
El plugin `fileforge_native` añade una fase de script a CocoaPods
(`fileforge_native/tool/build_apple.sh`) que compila el motor para cada
arquitectura de `$ARCHS`, las une con `lipo` y las enlaza con `-force_load`.

## Integración nativa
| Función | Implementación |
|---|---|
| Finder "Abrir con", soltar en el Dock | `CFBundleDocumentTypes` + `application(_:open:)` en `AppDelegate.swift` → canal `dev.fileforge/intake` |
| Material translúcido | `NSVisualEffectView` *sidebar* (`flutter_acrylic`), barra de título transparente |
| Menús | menú de aplicación nativo (MainMenu.xib) + icono en la barra de menús |
| Notificaciones | UserNotifications |
| Compartir | `NSSharingServicePicker` (`share_plus`) |
| "Mostrar en Finder" | `open -R` |
| Progreso | barra de progreso en el icono del Dock |
| FFmpeg | Homebrew (`brew install ffmpeg`), MacPorts o ruta en Ajustes |

## Firma y sandbox
La app se distribuye **fuera de la Mac App Store** sin App Sandbox (necesita
ejecutar FFmpeg y escribir junto a los originales). El DMG de CI va con firma
ad-hoc y Gatekeeper la bloquea la primera vez: en macOS 15+ hay que permitirla
en Ajustes del Sistema → Privacidad y seguridad → Abrir igualmente (en macOS
12–14, clic derecho → Abrir). Para distribuir sin avisos hace
falta un certificado *Developer ID Application* (`MACOS_SIGN_IDENTITY`) y
notarización (`xcrun notarytool`).
