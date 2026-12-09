import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;

import 'common.dart';

Widget _kv(BuildContext context, String k, Object? v, {bool mono = false}) {
  if (v == null || '$v'.isEmpty || '$v' == 'null') return const SizedBox();
  final t = FluentTheme.of(context);
  return Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
      SizedBox(width: 150, child: Text(k, style: TextStyle(color: t.resources.textFillColorSecondary))),
      Expanded(child: SelectableText('$v', style: TextStyle(fontFamily: mono ? 'monospace' : null, fontSize: mono ? 12 : null))),
    ]),
  );
}

/// Properties: everything the engine's `info` call knows (EXIF, streams, PDF…).
Future<void> showPropertiesDialog(BuildContext context, AppState s, String path) async {
  await showDialog<void>(
    context: context,
    barrierDismissible: true,
    builder: (c) => ContentDialog(
      constraints: const BoxConstraints(maxWidth: 640, maxHeight: 720),
      title: Row(children: [FileIcon(path, size: 26), const SizedBox(width: 10), Expanded(child: Text(p.basename(path).isEmpty ? path : p.basename(path), overflow: TextOverflow.ellipsis))]),
      content: FutureBuilder(
        future: s.call('info', {'path': path}),
        builder: (context, snap) {
          if (snap.hasError) return Text('${snap.error}');
          if (!snap.hasData) return const SizedBox(height: 80, child: Center(child: ProgressRing()));
          final i = (snap.data as Map).cast<String, dynamic>();
          final d = (i['detect'] as Map).cast<String, dynamic>();
          final img = i['image'] as Map?, media = i['media'] as Map?, pdf = i['pdf'] as Map?, folder = i['folder'] as Map?, text = i['text'] as Map?, arch = i['archive'] as Map?;
          final exif = (i['exif'] as List?) ?? const [];
          return SingleChildScrollView(
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              _kv(context, 'Tipo', '${d['description']} (${d['mime']})'),
              _kv(context, 'Detectado por', switch (d['by']) { 'magic' => 'firma binaria', 'content' => 'contenido', _ => 'extensión' }),
              if (d['mismatch'] == true) _kv(context, 'Aviso', 'La extensión no coincide con el contenido real (.${d['ext']})'),
              _kv(context, 'Ubicación', p.dirname(path)),
              _kv(context, 'Tamaño', folder != null ? '${fmtBytes(folder['bytes'])} · ${folder['files']} archivos, ${folder['folders']} carpetas' : '${fmtBytes(i['size'])} (${i['size']} bytes)'),
              _kv(context, 'Modificado', fmtDate(parseDate(i['modified_ms']))),
              _kv(context, 'Creado', fmtDate(parseDate(i['created_ms']))),
              _kv(context, 'Último acceso', fmtDate(parseDate(i['accessed_ms']))),
              _kv(context, 'Permisos', i['mode'] != null ? '${i['mode']}${i['readonly'] == true ? ' (solo lectura)' : ''}' : (i['readonly'] == true ? 'Solo lectura' : null)),
              if (img != null) _kv(context, 'Imagen', '${img['width']} × ${img['height']} px · ${img['format'] ?? ''}'),
              if (media != null) ...[
                _kv(context, 'Contenedor', media['format']),
                _kv(context, 'Duración', media['duration'] is num ? fmtDuration(Duration(seconds: (media['duration'] as num).round())) : null),
                _kv(context, 'Bitrate', media['bit_rate'] is num ? '${((media['bit_rate'] as num) / 1000).round()} kb/s' : null),
                for (final st in (media['streams'] as List? ?? const []))
                  _kv(context, 'Stream ${st['type']}', st['type'] == 'video' ? '${st['codec']} ${st['width']}×${st['height']} ${st['fps'] ?? ''} fps' : '${st['codec']} ${st['sample_rate'] ?? ''} Hz ${st['channels'] ?? ''} canales'),
              ],
              if (pdf != null) _kv(context, 'PDF', '${pdf['pages']} páginas · v${pdf['version']}${pdf['title'] != null ? ' · «${pdf['title']}»' : ''}${pdf['encrypted'] == true ? ' · cifrado' : ''}'),
              if (arch != null) _kv(context, 'Contenido', '${arch['entries']} entradas · ${fmtBytes(arch['uncompressed'])} sin comprimir'),
              if (text != null) _kv(context, 'Texto', '${text['lines']} líneas · ${text['words']} palabras · ${text['line_endings']}'),
              if (exif.isNotEmpty) ...[
                const SizedBox(height: 8),
                Expander(
                  header: Text('Metadatos EXIF (${exif.length})'),
                  content: Column(children: [for (final e in exif) _kv(context, '${e['tag']}', e['value'])]),
                ),
              ],
            ]),
          );
        },
      ),
      actions: [
        Button(child: const Text('Mostrar en carpeta'), onPressed: () => revealInFolder(path)),
        FilledButton(child: const Text('Cerrar'), onPressed: () => Navigator.pop(c)),
      ],
    ),
  );
}

Future<void> showHashDialog(BuildContext context, AppState s, String path) async {
  await showDialog<void>(
    context: context,
    builder: (c) => ContentDialog(
      constraints: const BoxConstraints(maxWidth: 720),
      title: Text('Hashes de ${p.basename(path)}'),
      content: FutureBuilder(
        future: s.call('hash', {'path': path, 'algorithms': ['md5', 'sha1', 'sha256', 'sha512', 'blake3', 'crc32']}),
        builder: (context, snap) {
          if (snap.hasError) return Text('${snap.error}');
          if (!snap.hasData) return const SizedBox(height: 80, child: Center(child: ProgressRing()));
          final h = (snap.data as Map).cast<String, dynamic>();
          return Column(mainAxisSize: MainAxisSize.min, children: [
            for (final k in ['md5', 'sha1', 'sha256', 'sha512', 'blake3', 'crc32'])
              Row(children: [
                Expanded(child: _kv(context, k.toUpperCase(), h[k], mono: true)),
                IconButton(icon: const Icon(FluentIcons.copy, size: 12), onPressed: () => Clipboard.setData(ClipboardData(text: '${h[k]}'))),
              ]),
          ]);
        },
      ),
      actions: [FilledButton(child: const Text('Cerrar'), onPressed: () => Navigator.pop(c))],
    ),
  );
}
