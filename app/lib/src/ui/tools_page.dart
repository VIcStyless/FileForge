import 'dart:convert';

import 'package:file_selector/file_selector.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:path/path.dart' as p;

import 'common.dart';
import 'dialogs.dart';

class ToolsPage extends StatefulWidget {
  const ToolsPage({super.key, required this.state});
  final AppState state;
  @override
  State<ToolsPage> createState() => _ToolsPageState();
}

const _tools = [
  ('qr', 'Generador QR', FluentIcons.q_r_code),
  ('units', 'Conversor de unidades', FluentIcons.calculator),
  ('size', 'Calculadora de tamaño', FluentIcons.hard_drive),
  ('compare', 'Comparador de archivos', FluentIcons.compare),
  ('meta', 'Visor de metadatos', FluentIcons.info),
  ('detect', 'Detector de formatos', FluentIcons.search),
  ('rename', 'Renombrado masivo', FluentIcons.rename),
  ('hash', 'Generador de hashes', FluentIcons.number_symbol),
  ('strip', 'Eliminar metadatos', FluentIcons.blocked2),
  ('verify', 'Verificación de integridad', FluentIcons.certificate),
];

class _ToolsPageState extends State<ToolsPage> {
  String tool = 'qr';
  AppState get s => widget.state;

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return FfPage(
      title: 'Herramientas',
      subtitle: 'Utilidades locales: nada sale de tu equipo',
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        SizedBox(
          width: 230,
          child: ListView(children: [
            for (final x in _tools) ListTile.selectable(selected: tool == x.$1, leading: Icon(x.$3, size: 16, color: t.accentColor), title: Text(x.$2), onPressed: () => setState(() => tool = x.$1)),
          ]),
        ),
        const SizedBox(width: 16),
        Expanded(
          child: SingleChildScrollView(
            child: KeyedSubtree(
              key: ValueKey(tool),
              child: switch (tool) {
                'qr' => _Qr(s),
                'units' => const _Units(),
                'size' => _Size(s),
                'compare' => _Compare(s),
                'meta' => _PickRun(s, title: 'Visor de metadatos', body: 'Tamaño, fechas, permisos, EXIF, streams de audio/vídeo, páginas PDF, contenido de archivos comprimidos…', button: 'Elegir archivo', run: (ctx, files) => showPropertiesDialog(ctx, s, files.first)),
                'detect' => _Detect(s),
                'rename' => _Rename(s),
                'hash' => _PickRun(s, title: 'Generador de hashes', body: 'MD5, SHA-1, SHA-256, SHA-512, BLAKE3 y CRC32 en una sola lectura del archivo.', button: 'Elegir archivo', run: (ctx, files) => showHashDialog(ctx, s, files.first)),
                'strip' => _PickRun(s, title: 'Eliminar metadatos', body: 'Quita EXIF (incluida la ubicación GPS), XMP, IPTC y comentarios. En JPEG y PNG se hace sin recomprimir: los píxeles no cambian. Se guarda una copia «(sin metadatos)».', button: 'Elegir imágenes', multi: true, run: (ctx, files) async {
                    final id = await s.run('meta.strip', files, {});
                    final j = await s.wait(id);
                    if (ctx.mounted) j.state == 'done' ? showOk(ctx, 'Metadatos eliminados', '${j.outputs.length} archivo(s)') : showError(ctx, j.errors.isNotEmpty ? j.errors.first['error'] : j.message);
                  }),
                _ => _Verify(s),
              },
            ),
          ),
        ),
      ]),
    );
  }
}

class _PickRun extends StatelessWidget {
  const _PickRun(this.s, {required this.title, required this.body, required this.button, required this.run, this.multi = false});
  final AppState s;
  final String title, body, button;
  final bool multi;
  final Future<void> Function(BuildContext, List<String>) run;
  @override
  Widget build(BuildContext context) => SectionCard(
        title: title,
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(body),
          const SizedBox(height: 14),
          FilledButton(
            child: Text(button),
            onPressed: () async {
              final files = multi ? (await openFiles()).map((f) => f.path).toList() : [if (await openFile() case final f?) f.path];
              if (files.isNotEmpty && context.mounted) await run(context, files);
            },
          ),
        ]),
      );
}

class _Qr extends StatefulWidget {
  const _Qr(this.s);
  final AppState s;
  @override
  State<_Qr> createState() => _QrState();
}

class _QrState extends State<_Qr> {
  final text = TextEditingController(text: 'https://github.com/VIcStyless/FileForge');
  String ecc = 'M';
  Map<String, dynamic>? qr;

  Future<void> _gen() async {
    try {
      final r = (await widget.s.call('qr', {'text': text.text, 'size': 512, 'ecc': ecc}) as Map).cast<String, dynamic>();
      setState(() => qr = r);
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  @override
  void initState() {
    super.initState();
    _gen();
  }

  @override
  Widget build(BuildContext context) {
    return SectionCard(
      title: 'Generador QR',
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        InfoLabel(label: 'Texto, URL o datos', child: TextBox(controller: text, maxLines: 3, onChanged: (_) => _gen())),
        const SizedBox(height: 10),
        Row(children: [
          const Text('Corrección de errores: '),
          ComboBox<String>(value: ecc, items: const [ComboBoxItem(value: 'L', child: Text('Baja (7 %)')), ComboBoxItem(value: 'M', child: Text('Media (15 %)')), ComboBoxItem(value: 'Q', child: Text('Alta (25 %)')), ComboBoxItem(value: 'H', child: Text('Máxima (30 %)'))], onChanged: (v) {
            setState(() => ecc = v!);
            _gen();
          }),
        ]),
        const SizedBox(height: 14),
        if (qr != null) ...[
          Container(color: Colors.white, padding: const EdgeInsets.all(8), child: Image.memory(base64Decode(qr!['png_base64'] as String), width: 240, height: 240, gaplessPlayback: true)),
          const SizedBox(height: 8),
          Text('${qr!['modules']} × ${qr!['modules']} módulos'),
          const SizedBox(height: 10),
          Wrap(spacing: 8, children: [
            for (final fmt in ['png', 'svg'])
              Button(
                child: Text('Guardar ${fmt.toUpperCase()}'),
                onPressed: () async {
                  final loc = await getSaveLocation(suggestedName: 'qr.$fmt');
                  if (loc == null) return;
                  await widget.s.call('qr', {'text': text.text, 'size': 1024, 'ecc': ecc, 'save': loc.path});
                  if (context.mounted) showOk(context, 'QR guardado', loc.path);
                },
              ),
          ]),
        ],
      ]),
    );
  }
}

class _Units extends StatefulWidget {
  const _Units();
  @override
  State<_Units> createState() => _UnitsState();
}

class _UnitsState extends State<_Units> {
  static final cats = <String, Map<String, double>>{
    'Datos': {'B': 1, 'KB': 1e3, 'MB': 1e6, 'GB': 1e9, 'TB': 1e12, 'KiB': 1024, 'MiB': 1048576, 'GiB': 1073741824, 'TiB': 1099511627776, 'bit': 0.125, 'Mbit': 125000, 'Gbit': 125000000},
    'Velocidad de datos': {'bit/s': 0.125, 'kbit/s': 125, 'Mbit/s': 125000, 'Gbit/s': 125000000, 'B/s': 1, 'KB/s': 1e3, 'MB/s': 1e6, 'GB/s': 1e9},
    'Longitud': {'mm': 0.001, 'cm': 0.01, 'm': 1, 'km': 1000, 'in': 0.0254, 'ft': 0.3048, 'yd': 0.9144, 'mi': 1609.344, 'px (96 ppp)': 0.0254 / 96, 'pt': 0.0254 / 72},
    'Masa': {'mg': 1e-6, 'g': 0.001, 'kg': 1, 't': 1000, 'oz': 0.028349523125, 'lb': 0.45359237},
    'Tiempo': {'ms': 0.001, 's': 1, 'min': 60, 'h': 3600, 'día': 86400, 'semana': 604800},
    'Temperatura': {'°C': 0, '°F': 0, 'K': 0},
  };
  String cat = 'Datos';
  String from = 'GB', to = 'GiB';
  final value = TextEditingController(text: '1');

  double? _convert(double v) {
    if (cat == 'Temperatura') {
      final c = switch (from) { '°F' => (v - 32) * 5 / 9, 'K' => v - 273.15, _ => v };
      return switch (to) { '°F' => c * 9 / 5 + 32, 'K' => c + 273.15, _ => c };
    }
    final u = cats[cat]!;
    return v * u[from]! / u[to]!;
  }

  @override
  Widget build(BuildContext context) {
    final units = cats[cat]!.keys.toList();
    final v = double.tryParse(value.text.replaceAll(',', '.'));
    final r = v == null ? null : _convert(v);
    String fmt(double x) => x.abs() >= 1e6 || (x.abs() < 1e-3 && x != 0) ? x.toStringAsExponential(4) : x.toStringAsFixed(6).replaceFirst(RegExp(r'\.?0+$'), '');
    return SectionCard(
      title: 'Conversor de unidades',
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Wrap(spacing: 6, runSpacing: 6, children: [
          for (final c in cats.keys)
            ToggleButton(checked: cat == c, onChanged: (_) => setState(() {
                  cat = c;
                  from = cats[c]!.keys.first;
                  to = cats[c]!.keys.elementAt(1);
                }), child: Text(c)),
        ]),
        const SizedBox(height: 14),
        Row(children: [
          Expanded(child: TextBox(controller: value, onChanged: (_) => setState(() {}))),
          const SizedBox(width: 8),
          ComboBox<String>(value: from, items: [for (final u in units) ComboBoxItem(value: u, child: Text(u))], onChanged: (x) => setState(() => from = x!)),
          IconButton(icon: const Icon(FluentIcons.switch_widget), onPressed: () => setState(() {
                final tmp = from;
                from = to;
                to = tmp;
              })),
          ComboBox<String>(value: to, items: [for (final u in units) ComboBoxItem(value: u, child: Text(u))], onChanged: (x) => setState(() => to = x!)),
        ]),
        const SizedBox(height: 16),
        Text(r == null ? 'Introduce un número' : '${value.text} $from = ${fmt(r)} $to', style: FluentTheme.of(context).typography.subtitle),
      ]),
    );
  }
}

class _Size extends StatefulWidget {
  const _Size(this.s);
  final AppState s;
  @override
  State<_Size> createState() => _SizeState();
}

class _SizeState extends State<_Size> {
  Job? job;
  final kbps = TextEditingController(text: '5000'), minutes = TextEditingController(text: '10');

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final r = job?.result as Map?;
    final total = r?['bytes'] as num? ?? 1;
    final kb = double.tryParse(kbps.text) ?? 0, mins = double.tryParse(minutes.text) ?? 0;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SectionCard(
        title: 'Analizar el tamaño de una carpeta',
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            FilledButton(
              child: const Text('Elegir carpeta'),
              onPressed: () async {
                final d = await getDirectoryPath();
                if (d == null) return;
                final id = await widget.s.run('tools.du', [d], {}, useDefaultDir: false);
                setState(() => job = null);
                final j = await widget.s.wait(id);
                if (mounted) setState(() => job = j);
              },
            ),
            const SizedBox(width: 10),
            if (job == null && widget.s.jobs.values.any((j) => j.op == 'tools.du' && !j.isFinal)) const SizedBox(width: 20, height: 20, child: ProgressRing(strokeWidth: 2)),
          ]),
          if (r != null) ...[
            const SizedBox(height: 12),
            Text('${fmtBytes(r['bytes'] as num)} · ${r['files']} archivos · ${r['folders']} carpetas', style: t.typography.subtitle),
            const SizedBox(height: 10),
            for (final c in (r['children'] as List).take(12))
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 3),
                child: Row(children: [
                  SizedBox(width: 220, child: Text('${c['name']}', overflow: TextOverflow.ellipsis)),
                  Expanded(child: ProgressBar(value: ((c['bytes'] as num) / total * 100).clamp(0, 100).toDouble())),
                  SizedBox(width: 90, child: Text(fmtBytes(c['bytes'] as num), textAlign: TextAlign.right)),
                ]),
              ),
            const SizedBox(height: 10),
            Text('Por tipo', style: t.typography.bodyStrong),
            Wrap(spacing: 6, runSpacing: 6, children: [for (final e in (r['by_extension'] as List).take(14)) Chip(text: '.${e['ext']} · ${fmtBytes(e['bytes'] as num)}')]),
          ],
        ]),
      ),
      const SizedBox(height: 12),
      SectionCard(
        title: 'Estimar el tamaño de un audio o vídeo',
        child: Row(children: [
          Expanded(child: InfoLabel(label: 'Bitrate total (kb/s)', child: TextBox(controller: kbps, onChanged: (_) => setState(() {})))),
          const SizedBox(width: 8),
          Expanded(child: InfoLabel(label: 'Duración (minutos)', child: TextBox(controller: minutes, onChanged: (_) => setState(() {})))),
          const SizedBox(width: 12),
          Text('≈ ${fmtBytes(kb * 1000 / 8 * mins * 60)}', style: t.typography.subtitle),
        ]),
      ),
    ]);
  }
}

class Chip extends StatelessWidget {
  const Chip({super.key, required this.text});
  final String text;
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
        decoration: BoxDecoration(color: FluentTheme.of(context).resources.subtleFillColorSecondary, borderRadius: BorderRadius.circular(12)),
        child: Text(text, style: const TextStyle(fontSize: 12)),
      );
}

class _Compare extends StatefulWidget {
  const _Compare(this.s);
  final AppState s;
  @override
  State<_Compare> createState() => _CompareState();
}

class _CompareState extends State<_Compare> {
  String? a, b;
  Map<String, dynamic>? r;
  bool folders = false;

  Future<String?> _pick() async => folders ? getDirectoryPath() : (await openFile())?.path;

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return SectionCard(
      title: 'Comparador de archivos y carpetas',
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        ToggleSwitch(checked: folders, onChanged: (v) => setState(() {
              folders = v;
              a = b = null;
              r = null;
            }), content: const Text('Comparar carpetas')),
        const SizedBox(height: 10),
        Row(children: [
          Button(child: Text(a == null ? 'Elegir A' : p.basename(a!)), onPressed: () async {
            final x = await _pick();
            if (x != null) setState(() => a = x);
          }),
          const SizedBox(width: 8),
          Button(child: Text(b == null ? 'Elegir B' : p.basename(b!)), onPressed: () async {
            final x = await _pick();
            if (x != null) setState(() => b = x);
          }),
          const SizedBox(width: 8),
          FilledButton(
            onPressed: a == null || b == null
                ? null
                : () async {
                    try {
                      final x = (await widget.s.call('compare', {'a': a, 'b': b}) as Map).cast<String, dynamic>();
                      setState(() => r = x);
                    } on EngineError catch (e) {
                      if (context.mounted) showError(context, e.message);
                    }
                  },
            child: const Text('Comparar'),
          ),
        ]),
        if (r != null) ...[
          const SizedBox(height: 14),
          InfoBar(
            title: Text(r!['identical'] == true ? 'Idénticos' : 'Distintos'),
            content: Text(r!['kind'] == 'folders'
                ? '${r!['same']} iguales · ${(r!['only_a'] as List).length} solo en A · ${(r!['only_b'] as List).length} solo en B · ${(r!['different'] as List).length} distintos'
                : '${fmtBytes(r!['size_a'] as num)} vs ${fmtBytes(r!['size_b'] as num)}${r!['similarity'] != null ? ' · ${r!['similarity']} % similares' : ''}'),
            severity: r!['identical'] == true ? InfoBarSeverity.success : InfoBarSeverity.warning,
          ),
          if (r!['diff'] != null) ...[
            const SizedBox(height: 10),
            Container(
              padding: const EdgeInsets.all(10),
              decoration: BoxDecoration(color: t.resources.subtleFillColorSecondary, borderRadius: BorderRadius.circular(6)),
              child: SelectableText.rich(TextSpan(children: [
                for (final line in '${r!['diff']}'.split('\n').take(400))
                  TextSpan(text: '$line\n', style: TextStyle(fontFamily: 'monospace', fontSize: 12, color: line.startsWith('+') ? Colors.green : (line.startsWith('-') ? Colors.red : null))),
              ])),
            ),
          ],
          if (r!['kind'] == 'folders')
            for (final k in [('only_a', 'Solo en A'), ('only_b', 'Solo en B'), ('different', 'Distintos')])
              if ((r![k.$1] as List).isNotEmpty) Expander(header: Text('${k.$2} (${(r![k.$1] as List).length})'), content: Text((r![k.$1] as List).take(300).join('\n'))),
        ],
      ]),
    );
  }
}

class _Detect extends StatefulWidget {
  const _Detect(this.s);
  final AppState s;
  @override
  State<_Detect> createState() => _DetectState();
}

class _DetectState extends State<_Detect> {
  final rows = <(String, Map<String, dynamic>)>[];
  @override
  Widget build(BuildContext context) {
    return SectionCard(
      title: 'Detector de formatos',
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        const Text('Identifica el tipo real por su firma binaria y su contenido, y avisa si la extensión engaña (p. ej. un ejecutable renombrado a .pdf).'),
        const SizedBox(height: 12),
        Align(
          alignment: Alignment.centerLeft,
          child: FilledButton(
            child: const Text('Elegir archivos'),
            onPressed: () async {
              final files = await openFiles();
              for (final f in files) {
                try {
                  final d = (await widget.s.call('detect', {'path': f.path}) as Map).cast<String, dynamic>();
                  setState(() => rows.insert(0, (f.path, d)));
                } catch (_) {}
              }
            },
          ),
        ),
        const SizedBox(height: 10),
        for (final r in rows)
          ListTile(
            leading: FileIcon(r.$1, size: 22),
            title: Text(p.basename(r.$1)),
            subtitle: Text('${r.$2['description']} · ${r.$2['mime']} · por ${r.$2['by']}'),
            trailing: r.$2['mismatch'] == true ? Tooltip(message: 'La extensión no coincide con el contenido', child: Icon(FluentIcons.warning, color: Colors.orange)) : const Icon(FluentIcons.completed, size: 14),
          ),
      ]),
    );
  }
}

class _Rename extends StatefulWidget {
  const _Rename(this.s);
  final AppState s;
  @override
  State<_Rename> createState() => _RenameState();
}

class _RenameState extends State<_Rename> {
  List<String> files = [];
  final find = TextEditingController(), replace = TextEditingController(), template = TextEditingController();
  bool regex = false;
  String casing = '';
  List<Map<String, dynamic>> plan = [];

  Map<String, Object?> get _args => {'paths': files, 'find': find.text, 'replace': replace.text, 'regex': regex, 'case': casing, 'template': template.text, 'start': 1, 'pad': 2};

  Future<void> _preview() async {
    if (files.isEmpty) return;
    try {
      final r = (await widget.s.call('rename.preview', _args) as Map);
      setState(() => plan = (r['plan'] as List).cast<Map<String, dynamic>>());
    } on EngineError catch (e) {
      setState(() => plan = []);
      if (mounted) showError(context, e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    final conflicts = plan.where((x) => x['conflict'] == true).length;
    return SectionCard(
      title: 'Renombrado masivo',
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Row(children: [
          FilledButton(child: Text(files.isEmpty ? 'Elegir archivos' : '${files.length} archivos'), onPressed: () async {
            final f = await openFiles();
            if (f.isNotEmpty) {
              setState(() => files = f.map((x) => x.path).toList());
              _preview();
            }
          }),
        ]),
        const SizedBox(height: 10),
        Row(children: [
          Expanded(child: InfoLabel(label: 'Buscar', child: TextBox(controller: find, onChanged: (_) => _preview()))),
          const SizedBox(width: 8),
          Expanded(child: InfoLabel(label: 'Reemplazar por', child: TextBox(controller: replace, onChanged: (_) => _preview()))),
        ]),
        const SizedBox(height: 8),
        Row(children: [
          Checkbox(checked: regex, onChanged: (v) {
            setState(() => regex = v ?? false);
            _preview();
          }, content: const Text('Expresión regular')),
          const SizedBox(width: 16),
          ComboBox<String>(value: casing, items: const [ComboBoxItem(value: '', child: Text('Mayúsculas sin cambios')), ComboBoxItem(value: 'lower', child: Text('minúsculas')), ComboBoxItem(value: 'upper', child: Text('MAYÚSCULAS')), ComboBoxItem(value: 'title', child: Text('Tipo Título'))], onChanged: (v) {
            setState(() => casing = v!);
            _preview();
          }),
        ]),
        const SizedBox(height: 8),
        InfoLabel(label: 'Plantilla (opcional): {name} {n} {date}', child: TextBox(controller: template, placeholder: 'vacaciones_{n}', onChanged: (_) => _preview())),
        const SizedBox(height: 12),
        if (plan.isNotEmpty) ...[
          for (final x in plan.take(200))
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: Row(children: [
                Expanded(child: Text(p.basename('${x['from']}'), overflow: TextOverflow.ellipsis)),
                const Icon(FluentIcons.forward, size: 10),
                const SizedBox(width: 8),
                Expanded(child: Text('${x['name']}', overflow: TextOverflow.ellipsis, style: TextStyle(color: x['conflict'] == true ? Colors.red : (x['changed'] == true ? FluentTheme.of(context).accentColor : null)))),
              ]),
            ),
          const SizedBox(height: 10),
          if (conflicts > 0) InfoBar(title: Text('$conflicts conflicto(s)'), content: const Text('Dos archivos acabarían con el mismo nombre o ya existe uno así. Ajusta las reglas.'), severity: InfoBarSeverity.error),
          const SizedBox(height: 8),
          FilledButton(
            onPressed: conflicts > 0 || !plan.any((x) => x['changed'] == true)
                ? null
                : () async {
                    try {
                      final r = await widget.s.call('rename.apply', _args) as Map;
                      if (context.mounted) showOk(context, '${r['renamed']} archivo(s) renombrados');
                      setState(() {
                        files = (r['plan'] as List).map((x) => '${x['to']}').toList();
                        plan = [];
                        find.clear();
                        replace.clear();
                        template.clear();
                      });
                    } on EngineError catch (e) {
                      if (context.mounted) showError(context, e.message);
                    }
                  },
            child: const Text('Aplicar cambios'),
          ),
        ],
      ]),
    );
  }
}

class _Verify extends StatefulWidget {
  const _Verify(this.s);
  final AppState s;
  @override
  State<_Verify> createState() => _VerifyState();
}

class _VerifyState extends State<_Verify> {
  final expected = TextEditingController();
  String? result;
  bool ok = false;

  Future<void> _job(String op, List<String> inputs, Map<String, Object?> opts) async {
    final id = await widget.s.run(op, inputs, opts, useDefaultDir: false);
    final j = await widget.s.wait(id);
    setState(() {
      ok = j.state == 'done' && (op != 'tools.verify' || ((j.result as Map?)?['failed'] ?? 1) == 0);
      result = op == 'archive.test'
          ? (j.result as List? ?? []).map((r) => '${r['result']['ok'] == true ? '✔' : '✘'} ${p.basename('${r['path']}')}: ${r['result']['entries']} entradas ${r['result']['error'] ?? ''}').join('\n')
          : ((j.result as Map?)?['checks'] as List? ?? []).map((c) => '${c['status'] == 'ok' ? '✔' : '✘'} ${p.basename('${c['path']}')} (${c['algorithm']})').join('\n');
      if (result!.isEmpty) result = j.message;
    });
  }

  @override
  Widget build(BuildContext context) {
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SectionCard(
        title: 'Comprobar un archivo con su suma',
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          InfoLabel(label: 'Hash esperado (MD5, SHA-1, SHA-256, SHA-512 o CRC32)', child: TextBox(controller: expected, placeholder: 'Pega aquí la suma publicada')),
          const SizedBox(height: 10),
          Align(alignment: Alignment.centerLeft, child: FilledButton(child: const Text('Elegir archivo y verificar'), onPressed: () async {
            final f = await openFile();
            if (f != null && expected.text.trim().isNotEmpty) await _job('tools.verify', [f.path], {'expected': expected.text.trim()});
          })),
        ]),
      ),
      const SizedBox(height: 12),
      SectionCard(
        title: 'Otras verificaciones',
        child: Wrap(spacing: 8, runSpacing: 8, children: [
          Button(child: const Text('Archivo de sumas (SHA256SUMS…)'), onPressed: () async {
            final f = await openFile();
            if (f != null) await _job('tools.verify', [f.path], {});
          }),
          Button(child: const Text('Integridad de ZIP/7Z/TAR'), onPressed: () async {
            final f = await openFiles();
            if (f.isNotEmpty) await _job('archive.test', f.map((x) => x.path).toList(), {});
          }),
        ]),
      ),
      if (result != null) ...[
        const SizedBox(height: 12),
        InfoBar(title: Text(ok ? 'Verificación correcta' : 'Verificación fallida'), content: SelectableText(result!), severity: ok ? InfoBarSeverity.success : InfoBarSeverity.error, isLong: true),
      ],
    ]);
  }
}

