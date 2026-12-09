# FileForge Terminal — `fileforge`

La CLI usa **el mismo motor** que las apps (crate `engine/`, binario con la
feature `cli`): cada conversión de la terminal sigue exactamente el mismo
código que la app de escritorio o móvil. En un mismo equipo comparten también
el historial y la sesión de FileForge Cloud.

```bash
cargo install --path engine --features cli        # o descarga el binario de Releases
fileforge --help
```

## Opciones globales

| Opción | Efecto |
|---|---|
| `--json` | Salida JSON (resultado o `{"error", "code"}`) para scripts |
| `-q, --quiet` | Sin mensajes ni barras de progreso |
| `-v, --verbose` | Más detalle: SHA-256 de cada salida, tiempos |
| `--no-progress` | Sin barra de progreso |
| `-V, --version` | Versión |

`Ctrl+C` cancela el trabajo en curso (mata FFmpeg/LibreOffice si estaban en
marcha y borra los temporales). Nunca se sobrescribe un archivo existente: la
salida se llama `nombre (1).ext`.

## Códigos de salida

| Código | Significado |
|---|---|
| 0 | Correcto |
| 1 | Error general |
| 2 | Uso incorrecto (argumentos) |
| 3 | No encontrado (archivo local o ruta remota) |
| 4 | Conversión no soportada / falta una herramienta |
| 5 | Parcial: algunos archivos fallaron |
| 6 | Sin conexión / red / límite de peticiones |
| 7 | Sin sesión o sesión caducada/revocada (`fileforge login`) |
| 8 | Conflicto de nombres o cuota agotada |
| 130 | Cancelado |

## Archivos locales

```bash
fileforge doctor                       # FFmpeg, LibreOffice, poppler, carpeta de datos, nube
fileforge formats                      # matriz de conversiones disponible en este equipo
fileforge info foto.jpg --hash         # metadatos, EXIF, streams, páginas… + hashes
fileforge detect archivo.bin           # tipo real por firma; avisa de extensiones engañosas

fileforge convert imagen.png --to webp --quality 80
fileforge convert documento.docx --to pdf          # LibreOffice si existe; si no, nativo
fileforge convert informe.md --to docx
fileforge convert video.mp4 --to webm --crf 30
fileforge convert video.mp4 --to mp3 --bitrate 192k
fileforge convert video.mp4 --to png --opt at=12.5 # un fotograma en el segundo 12,5
fileforge convert hoja.xlsx --to csv
fileforge convert *.jpg --to pdf -o album.pdf      # imágenes → un PDF

fileforge compress imagen.png --quality 70          # recomprime (PNG optimizado, JPEG/WebP con calidad)
fileforge resize imagen.png --width 1920 --height 1080 --mode fit   # fit | fill | exact
fileforge batch ./imagenes --to webp -r --only png,jpg -o ./webp

fileforge archive ./carpeta --format zip            # zip 7z tar tar.gz tar.bz2 tar.xz
fileforge extract archivo.zip -o destino            # protegido contra path traversal y bombas
fileforge list copia.7z                             # contenido sin extraer
fileforge test copia.7z otra.tar.xz                 # integridad (CRC/checksums)

fileforge hash a.iso -a sha256,blake3 --write       # escribe SHA256SUMS
fileforge verify SHA256SUMS
fileforge verify a.iso --expected 9f86d08…
fileforge strip fotos/*.jpg                         # quita EXIF/GPS/XMP sin recomprimir
fileforge qr "https://example.com" -o qr.svg
fileforge rename *.jpg --template "viaje_{n}" --dry-run
fileforge compare a.txt b.txt                       # diff unificado; también carpetas
fileforge du ~/Descargas                            # qué ocupa espacio
fileforge pdf merge a.pdf b.pdf -o todo.pdf
fileforge pdf split libro.pdf
fileforge history --limit 20
fileforge clean-temp
fileforge completions zsh > ~/.zfunc/_fileforge     # bash, zsh, fish, powershell, elvish
```

Opciones de conversión: `--quality`, `--width`, `--height`, `--mode`,
`--bitrate`, `--sample-rate`, `--fps`, `--crf` y `--opt clave=valor` para
cualquier opción del motor (p. ej. `--opt engine=native`, `--opt start=10
--opt duration=30` para recortar audio/vídeo, `--opt dpi=200` para PDF → PNG).

## FileForge Cloud

```bash
fileforge register --email tu@correo.com --name "Tu nombre"   # muestra códigos de recuperación
fileforge login [--email …] [--password-stdin] [--server URL]
fileforge logout
fileforge cloud status            # servidor, cuenta, espacio y estado de sincronización
fileforge cloud server https://mi-servidor.example   # servidor propio
fileforge cloud ls /Documentos
fileforge cloud upload informe.pdf fotos/ --to /Documentos    # carpetas incluidas
fileforge cloud download /Documentos/informe.pdf -o .
fileforge cloud mkdir /Proyectos/2026
fileforge cloud mv /a.pdf /Archivo/          # mover; con nombre final = renombrar
fileforge cloud cp /a.pdf /Copias/
fileforge cloud rm /viejo.zip                # a la papelera (30 días)
fileforge cloud trash [list|restore ID|purge ID|empty]
fileforge cloud versions /a.docx [--restore ID]
fileforge cloud search factura
fileforge cloud quota
fileforge cloud share /a.pdf --password clave --expires 48 --max-downloads 5
fileforge cloud shares
fileforge cloud unshare ID
fileforge cloud transfers                    # historial de subidas/descargas/sync
fileforge cloud convert /a.docx --to pdf --save cloud|local|both
fileforge cloud sessions                     # dispositivos con acceso
fileforge cloud revoke ID                    # cerrar sesión en otro dispositivo
fileforge cloud activity
fileforge cloud sync --add ~/Documentos/Trabajo --remote /Trabajo [--mode two_way|upload|download]
fileforge cloud sync                         # sincroniza todas las carpetas
fileforge cloud sync --watch 300             # automática cada 5 minutos
fileforge cloud sync --list | --log | --remove ID
```

Variables: `FILEFORGE_SERVER` (servidor), `FILEFORGE_TOKEN` (sesión para CI;
no la guardes en repositorios), `FILEFORGE_HOME` (carpeta de datos alternativa),
`FILEFORGE_SOFFICE` (ruta de LibreOffice).
