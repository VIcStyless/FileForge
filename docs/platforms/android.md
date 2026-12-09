# Android

**Estado:** APK (por ABI) y AAB compilados localmente con Flutter 3.50.2,
NDK 28.2 y cargo-ndk. **No se ha probado todavía en un dispositivo o emulador.**

## Compilar
Requisitos: JDK 17+, Android SDK (plataforma 36), NDK 28.2.13676358, Rust con
`rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`
y `cargo install cargo-ndk`.
```bash
cd app
flutter build apk --release --split-per-abi   # arm64-v8a, armeabi-v7a, x86_64
flutter build appbundle --release             # para Google Play
```
La tarea Gradle `buildRustEngine` del plugin ejecuta `cargo ndk` antes de cada
build y empaqueta `libfileforge_engine.so` como jniLib.

### Firma
Crea `app/android/key.properties` (no se versiona):
```
storeFile=/ruta/release.jks
storePassword=…
keyAlias=…
keyPassword=…
```
Sin ese archivo el build *release* se firma con la clave de depuración
(instalable, no apto para Play). En CI: secretos `ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`.

## Integración nativa
| Función | Implementación |
|---|---|
| Selector de documentos (SAF) | `file_selector` (`ACTION_OPEN_DOCUMENT`); los URI se copian a caché |
| "Abrir con" y "Compartir con FileForge" | filtros `VIEW` / `SEND` / `SEND_MULTIPLE` en el manifiesto; `MainActivity.kt` copia los `content://` en un hilo y los pasa a Dart |
| Compartir resultados | hoja de compartir (`share_plus`, FileProvider) |
| Notificaciones | canal "Conversiones"; permiso `POST_NOTIFICATIONS` (Android 13+) |
| Segundo plano | servicio en primer plano `dataSync` con notificación de progreso mientras hay tareas |
| Interfaz | Material 3, NavigationBar, transición *predictive back*; NavigationRail en tablets |

## Limitaciones
* Audio/vídeo no disponible (no hay FFmpeg en Android en esta versión).
* Los resultados se guardan en el almacenamiento de la app; se exportan con
  "Compartir".
