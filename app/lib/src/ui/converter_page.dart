import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:path/path.dart' as p;

import 'common.dart';

const _imageOut = ['png', 'jpg', 'webp', 'avif', 'gif', 'bmp', 'tiff', 'ico', 'tga', 'qoi', 'svg'];
const _audioOut = ['mp3', 'm4a', 'aac', 'opus', 'ogg', 'flac', 'wav', 'wma'];
const _videoOut = ['mp4', 'webm', 'mkv', 'mov', 'avi', 'mpeg', 'gif'];
const _docOut = ['pdf', 'docx', 'odt', 'rtf', 'txt', 'md', 'html', 'xlsx', 'csv', 'json', 'doc', 'pptx'];
const _archOut = ['zip', '7z', 'tar', 'tar.gz', 'tar.bz2', 'tar.xz'];

/// Pick files, choose a target format the engine supports for all of them,
/// tune options and queue the work. Same routing as `fileforge convert`.
class ConverterPage extends StatefulWidget {
  const ConverterPage({super.key, required this.state});
  final AppState state;
  @override
  State<ConverterPage> createState() => _ConverterPageState();
}

class _ConverterPageState extends State<ConverterPage> {
  AppState get s => widget.state;
  List<String> targets = [];
  String? to;
  String? special; // pdf.merge, pdf.split, pdf.from_images, archive.extract, archive.test, meta.strip
  String? outDir;
  // options
  double quality = 85;
  final width = TextEditingController(), height = TextEditingController();
  String mode = 'fit';
  String bitrate = '';
  String sampleRate = '';
  double crf = 23;
  String videoHeight = '';
  String fps = '';
  bool hardware = true;
  String docEngine = 'auto';
  double level = 6;
  int _pendingHash = 0;

  @override
  void initState() {
    super.initState();
    s.addListener(_onState);
    _refreshTargets();
  }

  @override
  void dispose() {
    s.removeListener(_onState);
    super.dispose();
  }

  void _onState() {
    final h = Object.hashAll(s.pending);
    if (h != _pendingHash) {
      _pendingHash = h;
      _refreshTargets();
    }
  }

  Future<void> _refreshTargets() async {
    _pendingHash = Object.hashAll(s.pending);
    if (s.pending.isEmpty) {
      setState(() {
        targets = [];
        to = null;
        special = null;
      });
      return;
    }
    try {
      final r = (await s.call('targets', {'paths': s.pending}) as Map)['targets'] as List;
      if (!mounted) return;
      setState(() {
        targets = r.cast<String>();
        if (to != null && !targets.contains(to)) to = null;
      });
    } catch (_) {}
  }

  String _kind() {
    final kinds = s.pending.map((x) => FileSystemEntity.isDirectorySync(x) ? 'dir' : kindOf(x)).toSet();
    return kinds.length == 1 ? kinds.first : 'mixed';
  }

  Map<String, Object?> _options(String op) {
    final o = <String, Object?>{};
    int? n(String v) => int.tryParse(v.trim());
    switch (op) {
      case 'image.convert':
        o['quality'] = quality.round();
        if (n(width.text) != null) o['width'] = n(width.text);
        if (n(height.text) != null) o['height'] = n(height.text);
        o['mode'] = mode;
        if (quality < 85) o['optimize'] = true;
      case 'media.convert':
        if (bitrate.isNotEmpty) o['audio_bitrate'] = bitrate;
        if (n(sampleRate) != null) o['sample_rate'] = n(sampleRate);
        o['crf'] = crf.round();
        if (n(videoHeight) != null) o['height'] = n(videoHeight);
        if (double.tryParse(fps) != null) o['fps'] = double.parse(fps);
        o['hardware'] = hardware;
      case 'media.frames':
        if (double.tryParse(fps) != null) o['fps'] = double.parse(fps);
      case 'doc.convert':
        o['engine'] = docEngine;
      case 'archive.create':
        o['level'] = level.round();
      case 'pdf.from_images':
        o['quality'] = quality.round();
    }
    return o;
  }

  Future<void> _start() async {
    final files = List.of(s.pending);
    if (files.isEmpty) return;
    try {
      if (special != null) {
        await s.run(special!, files, _options(special!), outputDir: outDir);
      } else if (to != null) {
        // Group files by the op the engine routes them to.
        final groups = <String, (Map<String, Object?>, List<String>)>{};
        for (final f in files) {
          final r = (await s.call('route', {'path': f, 'to': to}) as Map);
          final op = r['op'] as String;
          final opts = {...(r['options'] as Map).cast<String, Object?>(), ..._options(op)};
          final key = '$op:${opts.toString()}';
          groups.putIfAbsent(key, () => (opts, <String>[])).$2.add(f);
        }
        for (final g in groups.entries) {
          await s.run(g.key.split(':').first, g.value.$2, g.value.$1, outputDir: outDir);
        }
      } else {
        return;
      }
      s.clearPending();
      if (mounted) showOk(context, 'Trabajo en cola', 'Puedes seguir usando FileForge mientras se procesa');
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Widget _fmtChips(String title, List<String> list) {
    final avail = list.where(targets.contains).toList();
    if (avail.isEmpty) return const SizedBox();
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(title, style: FluentTheme.of(context).typography.caption),
        const SizedBox(height: 4),
        Wrap(spacing: 6, runSpacing: 6, children: [
          for (final f in avail)
            ToggleButton(
              checked: to == f && special == null,
              onChanged: (_) => setState(() {
                to = f;
                special = null;
              }),
              child: Text(f.toUpperCase()),
            ),
        ]),
      ]),
    );
  }

  List<(String, String, IconData)> _specials() {
    final k = _kind();
    final n = s.pending.length;
    final pdfs = s.pending.every((x) => p.extension(x).toLowerCase() == '.pdf');
    return [
      if (pdfs && n > 1) ('pdf.merge', 'Unir en un PDF', FluentIcons.merge),
      if (pdfs) ('pdf.split', 'Separar páginas', FluentIcons.split_object),
      if (k == 'image') ('pdf.from_images', 'Imágenes → PDF', FluentIcons.pdf),
      if (k == 'image') ('meta.strip', 'Quitar metadatos (EXIF/GPS)', FluentIcons.blocked2),
      if (k == 'archive') ('archive.extract', 'Extraer', FluentIcons.open_in_new_window),
      if (k == 'archive') ('archive.test', 'Verificar integridad', FluentIcons.certificate),
    ];
  }

  Widget _optionsPanel(FluentThemeData t) {
    final op = special ?? (to == null ? null : (_imageOut.contains(to) && _kind() == 'image' ? 'image.convert' : (_audioOut.contains(to) || (_videoOut.contains(to) && _kind() == 'video') ? 'media.convert' : (_archOut.contains(to) ? 'archive.create' : (_kind() == 'video' && (to == 'png' || to == 'jpg') ? 'media.frames' : 'doc.convert')))));
    if (op == null) return const SizedBox();
    final rows = <Widget>[];
    Widget slider(String label, double v, double min, double max, ValueChanged<double> on) => InfoLabel(label: '$label: ${v.round()}', child: Slider(value: v, min: min, max: max, onChanged: (x) => setState(() => on(x))));
    switch (op) {
      case 'image.convert' || 'pdf.from_images':
        rows.add(slider('Calidad', quality, 10, 100, (x) => quality = x));
        if (op == 'image.convert') {
          rows.add(Row(children: [
            Expanded(child: InfoLabel(label: 'Ancho (px)', child: TextBox(controller: width, placeholder: 'Original'))),
            const SizedBox(width: 8),
            Expanded(child: InfoLabel(label: 'Alto (px)', child: TextBox(controller: height, placeholder: 'Original'))),
          ]));
          rows.add(InfoLabel(
            label: 'Redimensionado',
            child: ComboBox<String>(value: mode, isExpanded: true, items: const [ComboBoxItem(value: 'fit', child: Text('Encajar (mantiene proporción)')), ComboBoxItem(value: 'fill', child: Text('Rellenar y recortar')), ComboBoxItem(value: 'exact', child: Text('Exacto (deforma)'))], onChanged: (v) => setState(() => mode = v!)),
          ));
        }
      case 'media.convert':
        rows.add(InfoLabel(label: 'Bitrate de audio', child: ComboBox<String>(value: bitrate, isExpanded: true, items: const [ComboBoxItem(value: '', child: Text('Automático')), ComboBoxItem(value: '96k', child: Text('96 kb/s')), ComboBoxItem(value: '128k', child: Text('128 kb/s')), ComboBoxItem(value: '192k', child: Text('192 kb/s')), ComboBoxItem(value: '256k', child: Text('256 kb/s')), ComboBoxItem(value: '320k', child: Text('320 kb/s'))], onChanged: (v) => setState(() => bitrate = v!))));
        rows.add(InfoLabel(label: 'Frecuencia de muestreo', child: ComboBox<String>(value: sampleRate, isExpanded: true, items: const [ComboBoxItem(value: '', child: Text('Original')), ComboBoxItem(value: '22050', child: Text('22,05 kHz')), ComboBoxItem(value: '44100', child: Text('44,1 kHz')), ComboBoxItem(value: '48000', child: Text('48 kHz'))], onChanged: (v) => setState(() => sampleRate = v!))));
        if (_kind() == 'video' && _videoOut.contains(to)) {
          rows.add(slider('Calidad de vídeo (CRF, menor = mejor)', crf, 14, 40, (x) => crf = x));
          rows.add(InfoLabel(label: 'Resolución', child: ComboBox<String>(value: videoHeight, isExpanded: true, items: const [ComboBoxItem(value: '', child: Text('Original')), ComboBoxItem(value: '2160', child: Text('4K (2160p)')), ComboBoxItem(value: '1080', child: Text('1080p')), ComboBoxItem(value: '720', child: Text('720p')), ComboBoxItem(value: '480', child: Text('480p'))], onChanged: (v) => setState(() => videoHeight = v!))));
          rows.add(InfoLabel(label: 'FPS', child: ComboBox<String>(value: fps, isExpanded: true, items: const [ComboBoxItem(value: '', child: Text('Original')), ComboBoxItem(value: '60', child: Text('60')), ComboBoxItem(value: '30', child: Text('30')), ComboBoxItem(value: '24', child: Text('24')), ComboBoxItem(value: '12', child: Text('12'))], onChanged: (v) => setState(() => fps = v!))));
          rows.add(ToggleSwitch(checked: hardware, onChanged: (v) => setState(() => hardware = v), content: const Text('Aceleración por hardware (si existe)')));
        }
      case 'media.frames':
        rows.add(InfoLabel(label: 'Fotogramas por segundo a extraer', child: TextBox(placeholder: '1', onChanged: (v) => fps = v)));
      case 'doc.convert':
        rows.add(InfoLabel(
          label: 'Motor',
          child: ComboBox<String>(value: docEngine, isExpanded: true, items: const [ComboBoxItem(value: 'auto', child: Text('Automático (LibreOffice si está instalado)')), ComboBoxItem(value: 'native', child: Text('Nativo (texto y estructura)')), ComboBoxItem(value: 'libreoffice', child: Text('LibreOffice (alta fidelidad)'))], onChanged: (v) => setState(() => docEngine = v!)),
        ));
      case 'archive.create':
        rows.add(slider('Nivel de compresión', level, 0, 9, (x) => level = x));
    }
    if (rows.isEmpty) return const SizedBox();
    return SectionCard(title: 'Opciones', child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [for (final r in rows) Padding(padding: const EdgeInsets.only(bottom: 10), child: r)]));
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        final t = FluentTheme.of(context);
        final jobs = s.jobs.values.where((j) => !j.isTransfer && !j.op.startsWith('fs.')).toList()..sort((a, b) => b.id.compareTo(a.id));
        final ready = s.pending.isNotEmpty && (to != null || special != null);
        return FfPage(
          title: 'Conversor',
          subtitle: 'Todo se procesa en este dispositivo · ${s.ffmpegAvailable ? 'FFmpeg ${s.ffmpegVersion ?? ''}' : 'FFmpeg no encontrado (audio/vídeo no disponible)'}',
          commands: [
            CommandBarButton(icon: const Icon(FluentIcons.add), label: const Text('Añadir archivos'), onPressed: () async => s.addFiles((await openFiles()).map((f) => f.path))),
            CommandBarButton(icon: const Icon(FluentIcons.folder_open), label: const Text('Añadir carpeta'), onPressed: () async {
              final d = await getDirectoryPath();
              if (d != null) s.addFiles([d]);
            }),
            CommandBarButton(icon: const Icon(FluentIcons.clear), label: const Text('Vaciar'), onPressed: s.pending.isEmpty ? null : s.clearPending),
          ],
          child: LayoutBuilder(builder: (context, c) {
            final wide = c.maxWidth > 900;
            final filesCard = SectionCard(
              title: 'Archivos (${s.pending.length})',
              child: s.pending.isEmpty
                  ? Padding(
                      padding: const EdgeInsets.symmetric(vertical: 28),
                      child: Column(children: [
                        Icon(FluentIcons.cloud_upload, size: 36, color: t.accentColor),
                        const SizedBox(height: 8),
                        const Text('Arrastra archivos aquí o pulsa «Añadir archivos»', textAlign: TextAlign.center),
                      ]),
                    )
                  : ConstrainedBox(
                      constraints: const BoxConstraints(maxHeight: 320),
                      child: ListView(shrinkWrap: true, children: [
                        for (final f in s.pending)
                          ListTile(
                            leading: Thumb(f, size: 28, dir: FileSystemEntity.isDirectorySync(f)),
                            title: Text(p.basename(f), overflow: TextOverflow.ellipsis),
                            subtitle: Text(FileSystemEntity.isDirectorySync(f) ? 'Carpeta' : fmtBytes(File(f).existsSync() ? File(f).lengthSync() : 0), style: const TextStyle(fontSize: 11)),
                            trailing: IconButton(icon: const Icon(FluentIcons.cancel, size: 10), onPressed: () => s.removePending(f)),
                          ),
                      ]),
                    ),
            );
            final targetCard = SectionCard(
              title: 'Convertir a',
              child: s.pending.isEmpty
                  ? const Text('Añade archivos para ver los formatos disponibles.')
                  : Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                      _fmtChips('Imagen', _imageOut),
                      _fmtChips('Audio', _audioOut),
                      _fmtChips('Vídeo', _videoOut),
                      _fmtChips('Documento y datos', _docOut),
                      _fmtChips('Archivo comprimido', _archOut),
                      if (_kind() == 'video' && targets.contains('png')) Text('PNG/JPG en un vídeo = extraer fotogramas', style: TextStyle(fontSize: 11, color: t.resources.textFillColorSecondary)),
                      if (_specials().isNotEmpty) ...[
                        const SizedBox(height: 6),
                        Text('Operaciones', style: t.typography.caption),
                        const SizedBox(height: 4),
                        Wrap(spacing: 6, runSpacing: 6, children: [
                          for (final sp in _specials())
                            ToggleButton(
                              checked: special == sp.$1,
                              onChanged: (_) => setState(() {
                                special = sp.$1;
                                to = null;
                              }),
                              child: Row(mainAxisSize: MainAxisSize.min, children: [Icon(sp.$3, size: 12), const SizedBox(width: 6), Text(sp.$2)]),
                            ),
                        ]),
                      ],
                    ]),
            );
            final runCard = SectionCard(
              title: 'Destino',
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Row(children: [
                  Expanded(child: Text(outDir ?? s.settings.outputDir ?? 'Junto a cada archivo original', overflow: TextOverflow.ellipsis)),
                  Button(child: const Text('Cambiar…'), onPressed: () async {
                    final d = await getDirectoryPath();
                    if (d != null) setState(() => outDir = d);
                  }),
                  if (outDir != null) IconButton(icon: const Icon(FluentIcons.clear), onPressed: () => setState(() => outDir = null)),
                ]),
                const SizedBox(height: 10),
                Text('Nunca se sobrescribe nada: si existe, se guarda como «nombre (1)». Cada resultado se verifica antes de guardarse.', style: TextStyle(fontSize: 11, color: t.resources.textFillColorSecondary)),
                const SizedBox(height: 12),
                FilledButton(onPressed: ready ? _start : null, child: Padding(padding: const EdgeInsets.symmetric(vertical: 4), child: Text(ready ? 'Iniciar (${s.pending.length} archivo(s))' : 'Elige un formato'))),
              ]),
            );
            final queue = SectionCard(
              title: 'Cola',
              trailing: jobs.any((j) => j.isFinal) ? HyperlinkButton(onPressed: s.clearFinished, child: const Text('Limpiar terminadas')) : null,
              child: jobs.isEmpty
                  ? const Text('Sin trabajos.')
                  : Column(children: [
                      for (final j in jobs.take(30))
                        Padding(
                          padding: const EdgeInsets.symmetric(vertical: 6),
                          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            Icon(
                              switch (j.state) { 'done' => FluentIcons.completed_solid, 'failed' => FluentIcons.error_badge, 'partial' => FluentIcons.warning, 'cancelled' => FluentIcons.cancel, _ => FluentIcons.sync },
                              color: switch (j.state) { 'done' => Colors.green, 'failed' => Colors.red, 'partial' => Colors.orange, _ => t.accentColor },
                              size: 16,
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                                Text('${opLabel(j.op)} · ${j.message}', style: t.typography.bodyStrong, overflow: TextOverflow.ellipsis),
                                if (!j.isFinal) JobProgress(j),
                                for (final o in j.outputs.take(3)) Text('→ ${p.basename('${o['path']}')} (${fmtBytes(o['bytes'] as num?)})${o['verified'] == true ? ' ✔' : ''}', style: const TextStyle(fontSize: 12)),
                                for (final e in j.errors.take(3)) Text('✘ ${p.basename('${e['input']}')}: ${e['error']}', style: TextStyle(fontSize: 12, color: Colors.red)),
                              ]),
                            ),
                            if (!j.isFinal) IconButton(icon: const Icon(FluentIcons.cancel, size: 12), onPressed: () => s.cancel(j.id)),
                            if (j.isFinal && j.outputs.isNotEmpty && !'${j.outputs.first['path']}'.startsWith('cloud:')) IconButton(icon: const Icon(FluentIcons.folder_open, size: 14), onPressed: () => revealInFolder('${j.outputs.first['path']}')),
                          ]),
                        ),
                    ]),
            );
            final left = Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [filesCard, const SizedBox(height: 12), targetCard]);
            final right = Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [_optionsPanel(t), const SizedBox(height: 12), runCard, const SizedBox(height: 12), queue]);
            return SingleChildScrollView(
              child: wide ? Row(crossAxisAlignment: CrossAxisAlignment.start, children: [Expanded(flex: 5, child: left), const SizedBox(width: 12), Expanded(flex: 4, child: right)]) : Column(children: [left, const SizedBox(height: 12), right]),
            );
          }),
        );
      },
    );
  }
}
