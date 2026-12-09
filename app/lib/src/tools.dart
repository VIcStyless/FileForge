import 'package:flutter/material.dart';

/// One option shown for a tool.
class ToolOption {
  const ToolOption.choice(this.key, this.label, this.choices, this.initial)
      : min = 0,
        max = 0;
  const ToolOption.slider(this.key, this.label, this.min, this.max, this.initial) : choices = const [];
  const ToolOption.toggle(this.key, this.label, bool value)
      : choices = const [],
        min = 0,
        max = 0,
        initial = value;

  final String key;
  final String label;
  final List<(String, String)> choices; // (value, label)
  final int min, max;
  final Object initial;

  bool get isChoice => choices.isNotEmpty;
  bool get isToggle => initial is bool;
}

/// A conversion the engine offers (op ids match engine/src/ops/mod.rs).
class Tool {
  const Tool({
    required this.op,
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.color,
    required this.extensions,
    this.options = const [],
    this.manyToOne = false,
    this.acceptsFolders = false,
    this.defaultOutputName,
    this.needsFfmpeg = false,
  });

  final String op;
  final String title;
  final String subtitle;
  final IconData icon;
  final Color color;
  /// Accepted input extensions (lower case, no dot). Empty = anything.
  final List<String> extensions;
  final List<ToolOption> options;
  /// Produces a single file from all inputs.
  final bool manyToOne;
  final bool acceptsFolders;
  final String? defaultOutputName;
  final bool needsFfmpeg;

  bool accepts(String path) {
    if (extensions.isEmpty) return true;
    final p = path.toLowerCase();
    return extensions.any((e) => p.endsWith('.$e'));
  }
}

const imageExts = ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'gif', 'tif', 'tiff', 'ico', 'tga', 'qoi', 'pnm', 'pbm', 'ppm', 'hdr', 'exr', 'dds', 'ff'];
const mediaExts = [
  'mp4', 'mkv', 'mov', 'avi', 'webm', 'm4v', 'flv', 'wmv', 'mpg', 'mpeg', 'ts', '3gp',
  'mp3', 'wav', 'flac', 'ogg', 'opus', 'm4a', 'aac', 'wma', 'aiff', 'aif', 'amr',
];

final tools = <Tool>[
  Tool(
    op: 'image.convert',
    title: 'Imágenes',
    subtitle: 'PNG, JPEG, WebP, AVIF, ICO, TIFF… con redimensionado',
    icon: Icons.image_outlined,
    color: const Color(0xFF3B82F6),
    extensions: imageExts,
    options: const [
      ToolOption.choice('format', 'Formato de salida', [
        ('png', 'PNG'), ('jpeg', 'JPEG'), ('webp', 'WebP (sin pérdida)'), ('avif', 'AVIF'),
        ('bmp', 'BMP'), ('gif', 'GIF'), ('tiff', 'TIFF'), ('ico', 'ICO'), ('tga', 'TGA'), ('qoi', 'QOI'),
      ], 'webp'),
      ToolOption.slider('quality', 'Calidad (JPEG/AVIF)', 10, 100, 85),
      ToolOption.choice('max_width', 'Ancho máximo', [
        ('0', 'Original'), ('3840', '3840 px'), ('1920', '1920 px'), ('1280', '1280 px'), ('800', '800 px'), ('512', '512 px'),
      ], '0'),
    ],
  ),
  Tool(
    op: 'media.convert',
    title: 'Audio y vídeo',
    subtitle: 'FFmpeg local: MP3, AAC, Opus, FLAC, MP4, WebM, GIF',
    icon: Icons.movie_outlined,
    color: const Color(0xFFEF4444),
    extensions: mediaExts,
    needsFfmpeg: true,
    options: const [
      ToolOption.choice('preset', 'Formato', [
        ('mp3', 'MP3'), ('m4a', 'AAC (.m4a)'), ('opus', 'Opus'), ('flac', 'FLAC'), ('wav', 'WAV'),
        ('mp4', 'MP4 H.264'), ('webm', 'WebM VP9'), ('mkv', 'MKV (remux)'), ('gif', 'GIF animado'),
      ], 'mp4'),
      ToolOption.choice('max_height', 'Altura máxima de vídeo', [
        ('0', 'Original'), ('2160', '2160p'), ('1080', '1080p'), ('720', '720p'), ('480', '480p'),
      ], '0'),
      ToolOption.slider('crf', 'Compresión (CRF, menor = más calidad)', 14, 40, 23),
      ToolOption.toggle('hardware', 'Aceleración por hardware (si existe)', true),
    ],
  ),
  Tool(
    op: 'pdf.from_images',
    title: 'Imágenes → PDF',
    subtitle: 'Un PDF con una página por imagen, en el orden elegido',
    icon: Icons.picture_as_pdf_outlined,
    color: const Color(0xFFF97316),
    extensions: imageExts,
    manyToOne: true,
    defaultOutputName: 'imagenes.pdf',
    options: const [ToolOption.slider('quality', 'Calidad de imagen', 40, 100, 90)],
  ),
  const Tool(
    op: 'pdf.merge',
    title: 'Unir PDF',
    subtitle: 'Combina varios PDF en uno',
    icon: Icons.merge_type_rounded,
    color: Color(0xFFDC2626),
    extensions: ['pdf'],
    manyToOne: true,
    defaultOutputName: 'unido.pdf',
  ),
  const Tool(
    op: 'pdf.split',
    title: 'Separar PDF',
    subtitle: 'Un PDF por página',
    icon: Icons.call_split_rounded,
    color: Color(0xFFB91C1C),
    extensions: ['pdf'],
  ),
  const Tool(
    op: 'archive.zip',
    title: 'Comprimir ZIP',
    subtitle: 'Archivos y carpetas en un .zip',
    icon: Icons.folder_zip_outlined,
    color: Color(0xFF10B981),
    extensions: [],
    manyToOne: true,
    acceptsFolders: true,
    defaultOutputName: 'archivos.zip',
    options: [ToolOption.slider('level', 'Nivel de compresión', 0, 9, 6)],
  ),
  const Tool(
    op: 'archive.tar_gz',
    title: 'Comprimir TAR.GZ',
    subtitle: 'Formato estándar de Linux/macOS',
    icon: Icons.inventory_2_outlined,
    color: Color(0xFF059669),
    extensions: [],
    manyToOne: true,
    acceptsFolders: true,
    defaultOutputName: 'archivos.tar.gz',
  ),
  const Tool(
    op: 'archive.extract',
    title: 'Extraer',
    subtitle: 'ZIP, TAR, TAR.GZ, TGZ y GZ (protegido contra zip-slip)',
    icon: Icons.unarchive_outlined,
    color: Color(0xFF0D9488),
    extensions: ['zip', 'tar', 'gz', 'tgz'],
  ),
  const Tool(
    op: 'data.convert',
    title: 'Datos y texto',
    subtitle: 'CSV ↔ JSON · Markdown → HTML',
    icon: Icons.data_object_rounded,
    color: Color(0xFF8B5CF6),
    extensions: ['csv', 'json', 'md', 'markdown'],
  ),
];

Tool toolFor(String op) => tools.firstWhere((t) => t.op == op, orElse: () => tools.first);

/// Best tool for a set of dropped files.
Tool suggestTool(List<String> paths) {
  if (paths.isEmpty) return tools.first;
  bool all(List<String> exts) => paths.every((p) => exts.any((e) => p.toLowerCase().endsWith('.$e')));
  if (all(['pdf'])) return paths.length > 1 ? toolFor('pdf.merge') : toolFor('pdf.split');
  if (all(imageExts)) return toolFor('image.convert');
  if (all(mediaExts)) return toolFor('media.convert');
  if (all(['zip', 'tar', 'gz', 'tgz'])) return toolFor('archive.extract');
  if (all(['csv', 'json', 'md', 'markdown'])) return toolFor('data.convert');
  return toolFor('archive.zip');
}
