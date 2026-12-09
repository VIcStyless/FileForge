# Formatos y conversiones

Todas las conversiones se ejecutan **en el dispositivo**. La tabla de
enrutado es única (`engine/src/ops/mod.rs::route`) y la usan igual la app y la
CLI. Cada salida se escribe en un temporal oculto, se **vuelve a abrir y
verificar** (cabecera de imagen, `ffprobe`, `lopdf`, lectura completa del
archivo comprimido, parseo JSON/CSV/ZIP de Office) y solo entonces se renombra.
Nunca se sobrescribe: `nombre (1).ext`.

Leyenda del estado: **P** = probado con archivos reales en esta máquina
(Linux) · **I** = implementado, no probado aquí (depende de una herramienta
no instalada en el equipo de desarrollo).

## Imágenes (motor nativo: `image`, `resvg`, `libwebp`, `rav1e`)

| Entrada | Salida | Opciones | Estado |
|---|---|---|---|
| PNG, JPEG, WebP, GIF, BMP, TIFF, ICO, TGA, QOI, PNM, HDR, EXR, **SVG** | PNG, JPEG, **WebP con o sin pérdida**, AVIF, GIF, BMP, TIFF, ICO (≤256 px), TGA, QOI, SVG | calidad, ancho/alto, modo `fit`/`fill`/`exact`, optimizar PNG | P |
| AVIF (entrada) | — | El decodificador AVIF (dav1d) no está incluido | — |

* **SVG → raster** con `resvg` (renderizado vectorial real, a la resolución pedida).
* **Raster → SVG**: contenedor SVG con la imagen incrustada (no vectoriza).
* **Comprimir**: JPEG/WebP/AVIF por calidad; PNG con compresión máxima y filtros adaptativos.
* **Metadatos**: lectura EXIF (`kamadak-exif`); eliminación **sin recomprimir** en JPEG
  (segmentos APP1/APP13/COM) y PNG (tEXt/zTXt/iTXt/eXIf/tIME); WebP/TIFF/BMP/GIF se
  reescriben sin metadatos.

## Audio y vídeo (FFmpeg como proceso, con progreso real y cancelación)

| Destino | Códec | Estado |
|---|---|---|
| MP3 | libmp3lame (VBR alta calidad o bitrate fijo) | P |
| M4A / AAC | AAC | P (M4A) · I (AAC ADTS: mismo códec) |
| Opus | libopus | I (mismo flujo que OGG) |
| OGG | libvorbis | P |
| FLAC | flac | P |
| WAV | PCM 16 bits | P |
| WMA | wmav2 | P |
| MP4 | H.264 (NVENC/QSV/AMF/VideoToolbox si existe, si no libx264) + AAC | P (motor previo) |
| WebM | VP9 + Opus | P |
| MKV | remux sin recodificar (o H.264 si se cambia tamaño/FPS) | I |
| MOV | H.264 + AAC | I |
| AVI | MPEG-4 (Xvid) + MP3 | P |
| MPEG | MPEG-2 + MP2 | I |
| GIF | paleta optimizada (palettegen/paletteuse) | P |
| PNG/JPG desde vídeo | fotograma en un instante (`at`) o cada N s (`fps`) | P |

Opciones: bitrate de audio, frecuencia de muestreo, canales, CRF, resolución
(ancho/alto o altura máxima), FPS, recorte (`start`, `duration`). Extraer audio
= convertir un vídeo a MP3/M4A/OGG/FLAC/WAV.

En Android/iOS no hay FFmpeg (ver ROADMAP).

## Documentos

Dos motores:

1. **Nativo** (siempre disponible, todas las plataformas): lee MD, TXT, HTML,
   DOCX, ODT, PPTX, RTF, PDF (texto; `pdftotext` si existe), XLSX/XLS/ODS
   (`calamine`), CSV/TSV y JSON a un modelo común (títulos, párrafos con
   negrita/cursiva/código, listas, bloques de código, tablas) y escribe TXT,
   MD, HTML (con CSS claro/oscuro), **DOCX** (paquete OOXML propio con estilos),
   **PDF** (A4, Helvetica/Courier estándar, ajuste de líneas con métricas
   reales, numeración de páginas), RTF, XLSX (`rust_xlsxwriter`), CSV y JSON.
   Conserva texto y estructura, no la maquetación exacta.
2. **LibreOffice** (`soffice --headless`), si está instalado: DOCX/DOC/ODT/RTF/
   PPTX/PPT/ODP/XLSX/XLS/ODS → PDF y entre formatos de oficina con maquetación
   fiel. Se usa automáticamente para formatos de oficina (`--opt engine=native`
   fuerza el nativo).

| Conversión | Motor | Estado |
|---|---|---|
| MD → PDF / DOCX / HTML / TXT / RTF | nativo | P |
| DOCX → MD / TXT / HTML / PDF | nativo (LibreOffice si existe) | P (nativo) |
| HTML → PDF / TXT / MD | nativo | P |
| PDF → TXT / MD / HTML / DOCX | nativo (+ pdftotext) | P |
| PDF → PNG / JPG | pdftoppm (poppler) | P |
| CSV ↔ XLSX, XLSX → JSON / CSV / HTML | nativo | P |
| CSV ↔ JSON | nativo | P |
| ODT / PPTX / RTF → texto, MD, HTML, PDF | nativo | I (lectores probados con ficheros propios: RTF P) |
| DOC / PPT / ODP (binarios antiguos) | solo LibreOffice | I |
| → ODT / DOC / PPTX | solo LibreOffice | I |

PDF además: **unir**, **separar** por páginas, **imágenes → PDF** (lopdf).

## Archivos comprimidos

| Formato | Crear | Extraer | Listar | Verificar | Estado |
|---|---|---|---|---|---|
| ZIP (Deflate, niveles 0–9, ZIP64) | ✔ | ✔ | ✔ | ✔ (CRC) | P |
| 7Z (LZMA2) | ✔ | ✔ | ✔ | ✔ | P |
| TAR | ✔ | ✔ | ✔ | ✔ | P |
| TAR.GZ / TGZ | ✔ | ✔ | ✔ | ✔ | P |
| TAR.BZ2 | ✔ | ✔ | ✔ | ✔ | P |
| TAR.XZ | ✔ | ✔ | ✔ | ✔ | P |
| GZ / BZ2 / XZ (un archivo) | — | ✔ | ✔ | ✔ | P (GZ) |

Extracción segura: se descartan rutas absolutas y con `..` (zip-slip), nunca
se crean enlaces simbólicos ni duros, todo se extrae primero en una carpeta
temporal oculta, y un límite de tamaño detiene posibles bombas de
descompresión (`max_bytes` para ampliarlo). Si el archivo contiene una única
carpeta raíz, se extrae sin anidar `x/x/`.

## Herramientas

Hashes MD5/SHA-1/SHA-256/SHA-512/BLAKE3/CRC32 en una sola lectura · verificar
contra un hash o un archivo `SHA256SUMS` · comparador de archivos (diff
unificado, % de similitud) y carpetas · detector de formato por firma con aviso
de extensión engañosa · renombrado masivo (buscar/reemplazar, regex,
mayúsculas, plantilla `{name} {n} {date}`, vista previa y aplicación en dos
fases) · QR (PNG/SVG, nivel de corrección) · analizador de espacio · conversor
de unidades (en la app).
