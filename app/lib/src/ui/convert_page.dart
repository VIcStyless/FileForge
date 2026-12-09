import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../app_state.dart';
import '../platform/intake.dart';
import '../tools.dart';
import 'widgets.dart';

class ConvertPage extends StatefulWidget {
  const ConvertPage({super.key, required this.state, required this.onSubmitted});
  final AppState state;
  final VoidCallback onSubmitted;

  @override
  State<ConvertPage> createState() => _ConvertPageState();
}

class _ConvertPageState extends State<ConvertPage> {
  Tool tool = tools.first;
  final Map<String, Map<String, Object?>> _options = {};
  bool _dragging = false;
  bool _busy = false;
  String? _outputDir;
  int _seenIncoming = 0;

  AppState get s => widget.state;

  Map<String, Object?> get opts => _options.putIfAbsent(tool.op, () => {for (final o in tool.options) o.key: o.initial});

  @override
  void initState() {
    super.initState();
    s.incoming.addListener(_onIncoming);
    _onIncoming();
  }

  @override
  void dispose() {
    s.incoming.removeListener(_onIncoming);
    super.dispose();
  }

  /// New files from the OS: pick the best tool automatically.
  void _onIncoming() {
    if (s.incoming.value == _seenIncoming) return;
    _seenIncoming = s.incoming.value;
    if (s.pending.isNotEmpty && !s.pending.every(tool.accepts)) {
      setState(() => tool = suggestTool(s.pending));
    }
  }

  Future<void> _add() async {
    final files = await pickFiles(extensions: tool.extensions);
    s.addFiles(files);
  }

  Future<void> _addFolder() async {
    final d = await pickFolder();
    if (d != null) s.addFiles([d]);
  }

  Future<void> _chooseOutputDir() async {
    final d = await pickFolder();
    if (d != null) setState(() => _outputDir = d);
  }

  Future<void> _start() async {
    final inputs = s.pending.where((f) => tool.accepts(f) || (tool.acceptsFolders && FileSystemEntity.isDirectorySync(f))).toList();
    if (inputs.isEmpty) return;
    setState(() => _busy = true);
    try {
      String? output;
      if (tool.manyToOne && isDesktop) {
        var name = tool.defaultOutputName ?? 'salida';
        if (inputs.length == 1 && tool.op.startsWith('archive.')) {
          name = '${p.basenameWithoutExtension(inputs.first)}${name.substring(name.indexOf('.'))}';
        }
        output = await pickSaveLocation(name);
        if (output == null) return; // user cancelled the save dialog
      }
      await s.submit(tool, inputs, opts, output: output, outputDir: output == null ? _outputDir : null);
      s.pending.removeWhere(inputs.contains);
      s.clearPending();
      widget.onSubmitted();
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$e')));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width > 1000;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        final left = Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          _toolGrid(context),
          const SizedBox(height: 16),
          _dropZone(context),
          if (s.pending.isNotEmpty) ...[const SizedBox(height: 16), _fileList(context)],
        ]);
        final right = _optionsPanel(context);
        return ListView(
          padding: EdgeInsets.fromLTRB(isMobile ? 16 : 28, isMobile ? 12 : 22, isMobile ? 16 : 28, 28),
          children: [
            if (!isMobile) const PageHeader('Convertir', 'Todo se procesa en este dispositivo. Nada se sube a Internet.'),
            if (s.engineError != null) _engineBanner(context),
            if (wide)
              Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Expanded(flex: 3, child: left),
                const SizedBox(width: 20),
                SizedBox(width: 340, child: right),
              ])
            else ...[left, const SizedBox(height: 16), right],
          ],
        );
      },
    );
  }

  Widget _engineBanner(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 16),
        child: Card(
          color: Theme.of(context).colorScheme.errorContainer,
          child: ListTile(
            leading: const Icon(Icons.error_outline),
            title: const Text('El motor de conversión no se pudo cargar'),
            subtitle: Text(s.engineError!),
          ),
        ),
      );

  Widget _toolGrid(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return LayoutBuilder(builder: (context, c) {
      final cols = (c.maxWidth / 210).floor().clamp(2, 5);
      final w = (c.maxWidth - (cols - 1) * 10) / cols;
      return Wrap(
        spacing: 10,
        runSpacing: 10,
        children: [
          for (final t in tools)
            SizedBox(
              width: w,
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 180),
                curve: Curves.easeOut,
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: t == tool ? cs.primary : Colors.transparent, width: 2),
                ),
                child: Card(
                  clipBehavior: Clip.antiAlias,
                  child: InkWell(
                    onTap: () => setState(() => tool = t),
                    child: Padding(
                      padding: const EdgeInsets.all(12),
                      child: Row(children: [
                        ToolBadge(t.icon, t.color, size: 34),
                        const SizedBox(width: 10),
                        Expanded(
                          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            Text(t.title, style: const TextStyle(fontWeight: FontWeight.w600), maxLines: 1, overflow: TextOverflow.ellipsis),
                            Text(t.subtitle,
                                style: TextStyle(fontSize: 11.5, color: cs.onSurfaceVariant), maxLines: 2, overflow: TextOverflow.ellipsis),
                          ]),
                        ),
                      ]),
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    });
  }

  Widget _dropZone(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final zone = AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      padding: EdgeInsets.symmetric(vertical: isMobile ? 24 : 36, horizontal: 20),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(16),
        color: _dragging ? cs.primary.withValues(alpha: 0.12) : cs.primary.withValues(alpha: 0.04),
        border: Border.all(color: _dragging ? cs.primary : cs.outlineVariant, width: _dragging ? 2 : 1.2),
      ),
      child: Column(children: [
        AnimatedScale(
          scale: _dragging ? 1.15 : 1,
          duration: const Duration(milliseconds: 200),
          child: Icon(isDesktop ? Icons.file_download_outlined : Icons.add_circle_outline_rounded, size: 44, color: cs.primary),
        ),
        const SizedBox(height: 10),
        Text(
          isDesktop ? (_dragging ? 'Suelta para añadir' : 'Arrastra archivos aquí') : 'Añade archivos para convertir',
          style: Theme.of(context).textTheme.titleMedium?.copyWith(fontWeight: FontWeight.w600),
        ),
        const SizedBox(height: 4),
        Text(
          tool.extensions.isEmpty ? 'Cualquier archivo o carpeta' : tool.extensions.take(10).map((e) => '.$e').join('  '),
          style: TextStyle(color: cs.onSurfaceVariant, fontSize: 12.5),
          textAlign: TextAlign.center,
        ),
        const SizedBox(height: 16),
        Wrap(spacing: 10, runSpacing: 10, alignment: WrapAlignment.center, children: [
          FilledButton.tonalIcon(onPressed: _add, icon: const Icon(Icons.add_rounded), label: const Text('Elegir archivos')),
          if (tool.acceptsFolders && isDesktop)
            OutlinedButton.icon(onPressed: _addFolder, icon: const Icon(Icons.create_new_folder_outlined), label: const Text('Añadir carpeta')),
        ]),
      ]),
    );
    return DropTarget(
      onDragEntered: (_) => setState(() => _dragging = true),
      onDragExited: (_) => setState(() => _dragging = false),
      onDragDone: (d) {
        setState(() => _dragging = false);
        s.addFiles(d.files.map((f) => f.path));
      },
      child: zone,
    );
  }

  Widget _fileList(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return Card(
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 10, 8, 4),
          child: Row(children: [
            Text('${s.pending.length} elemento(s)', style: const TextStyle(fontWeight: FontWeight.w600)),
            if (tool.manyToOne) Text('  ·  arrastra para ordenar', style: TextStyle(color: cs.onSurfaceVariant, fontSize: 12)),
            const Spacer(),
            TextButton(onPressed: s.clearPending, child: const Text('Vaciar')),
          ]),
        ),
        ReorderableListView.builder(
          shrinkWrap: true,
          physics: const NeverScrollableScrollPhysics(),
          buildDefaultDragHandles: false,
          itemCount: s.pending.length,
          onReorderItem: s.reorderPending,
          itemBuilder: (context, i) {
            final f = s.pending[i];
            final isDir = FileSystemEntity.isDirectorySync(f);
            final ok = tool.accepts(f) || (tool.acceptsFolders && isDir);
            final size = isDir ? null : File(f).statSync().size;
            return ListTile(
              key: ValueKey(f),
              dense: true,
              leading: ReorderableDragStartListener(
                index: i,
                child: Icon(isDir ? Icons.folder_rounded : Icons.insert_drive_file_outlined, color: ok ? cs.primary : cs.error),
              ),
              title: Text(shortName(f), maxLines: 1, overflow: TextOverflow.ellipsis),
              subtitle: Text(
                ok ? (size == null ? 'Carpeta' : formatBytes(size)) : 'No compatible con “${tool.title}” — se omitirá',
                style: TextStyle(color: ok ? null : cs.error),
              ),
              trailing: IconButton(icon: const Icon(Icons.close_rounded, size: 18), onPressed: () => s.removePending(f)),
            );
          },
        ),
      ]),
    );
  }

  Widget _optionsPanel(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final ready = s.pending.where((f) => tool.accepts(f) || (tool.acceptsFolders && FileSystemEntity.isDirectorySync(f))).length;
    final blocked = tool.needsFfmpeg && !s.ffmpegAvailable;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(18),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            ToolBadge(tool.icon, tool.color, size: 30),
            const SizedBox(width: 10),
            Expanded(child: Text(tool.title, style: Theme.of(context).textTheme.titleMedium?.copyWith(fontWeight: FontWeight.w600))),
          ]),
          const SizedBox(height: 14),
          for (final o in tool.options) ...[_option(o), const SizedBox(height: 12)],
          if (tool.options.isEmpty)
            Text('Esta herramienta no necesita opciones.', style: TextStyle(color: cs.onSurfaceVariant)),
          if (isDesktop && !tool.manyToOne) ...[
            const Divider(height: 24),
            Text('Destino', style: TextStyle(fontSize: 12, color: cs.onSurfaceVariant)),
            const SizedBox(height: 4),
            Row(children: [
              Expanded(
                child: Text(_outputDir ?? s.settings.outputDir ?? 'Junto a cada archivo original',
                    maxLines: 2, overflow: TextOverflow.ellipsis),
              ),
              TextButton(onPressed: _chooseOutputDir, child: const Text('Cambiar')),
              if (_outputDir != null)
                IconButton(icon: const Icon(Icons.undo_rounded, size: 18), onPressed: () => setState(() => _outputDir = null)),
            ]),
          ],
          if (isDesktop && tool.manyToOne)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text('Al empezar elegirás dónde guardar el archivo.', style: TextStyle(fontSize: 12, color: cs.onSurfaceVariant)),
            ),
          if (isMobile)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text(
                Platform.isIOS
                    ? 'Los resultados se guardan en Archivos › En mi iPhone › FileForge.'
                    : 'Los resultados se guardan en la app; compártelos o guárdalos desde la cola.',
                style: TextStyle(fontSize: 12, color: cs.onSurfaceVariant),
              ),
            ),
          if (blocked)
            Padding(
              padding: const EdgeInsets.only(top: 10),
              child: Text(
                isMobile
                    ? 'La conversión de audio/vídeo aún no está disponible en móviles (FFmpeg no se incluye en esta versión).'
                    : 'FFmpeg no se encuentra. Instálalo o indica su ruta en Ajustes.',
                style: TextStyle(color: cs.error, fontSize: 12.5),
              ),
            ),
          const SizedBox(height: 16),
          FilledButton.icon(
            onPressed: ready == 0 || _busy || blocked || s.engine == null ? null : _start,
            icon: _busy
                ? const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))
                : const Icon(Icons.bolt_rounded),
            label: Text(ready == 0
                ? 'Añade archivos'
                : tool.manyToOne
                    ? 'Crear con $ready elemento(s)'
                    : 'Convertir $ready archivo(s)'),
          ),
        ]),
      ),
    );
  }

  Widget _option(ToolOption o) {
    final cs = Theme.of(context).colorScheme;
    final v = opts[o.key];
    if (o.isToggle) {
      return SwitchListTile.adaptive(
        contentPadding: EdgeInsets.zero,
        dense: true,
        title: Text(o.label),
        value: v as bool,
        onChanged: (x) => setState(() => opts[o.key] = x),
      );
    }
    if (o.isChoice) {
      return DropdownButtonFormField<String>(
        initialValue: v as String,
        decoration: InputDecoration(labelText: o.label),
        borderRadius: BorderRadius.circular(10),
        items: [for (final (value, label) in o.choices) DropdownMenuItem(value: value, child: Text(label))],
        onChanged: (x) => setState(() => opts[o.key] = x),
      );
    }
    final n = (v as num).toDouble();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        Expanded(child: Text(o.label, style: TextStyle(fontSize: 12.5, color: cs.onSurfaceVariant))),
        Text('${n.round()}', style: const TextStyle(fontWeight: FontWeight.w600)),
      ]),
      Slider.adaptive(
        value: n,
        min: o.min.toDouble(),
        max: o.max.toDouble(),
        divisions: o.max - o.min,
        onChanged: (x) => setState(() => opts[o.key] = x.round()),
      ),
    ]);
  }
}
