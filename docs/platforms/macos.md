# macOS

**Estado:** proyecto e integración escritos; **no compilado localmente**
(requiere macOS + Xcode). GitHub Actions (`macos-latest`) compila un binario
universal (Apple Silicon + Intel), ejecuta la prueba de integración y crea el DMG.

## Compilar
Requisitos: Xcode, CocoaPods, Flutter 3.50+, Rust con
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
```bash
cd app && flutter build macos --release
packaging/macos/build-dmg.sh 0.1.0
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
ad-hoc: la primera vez, clic derecho → Abrir. Para distribuir sin avisos hace
falta un certificado *Developer ID Application* (`MACOS_SIGN_IDENTITY`) y
notarización (`xcrun notarytool`).
