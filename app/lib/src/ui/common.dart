import 'dart:io';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:path/path.dart' as p;

import '../app_state.dart';

export '../app_state.dart';

// ---- formatting ------------------------------------------------------------------

String fmtBytes(num? b) => b == null ? '' : formatBytes(b);

String fmtDate(DateTime? d) {
  if (d == null) return '';
  final l = d.toLocal();
  final now = DateTime.now();
  String two(int v) => v.toString().padLeft(2, '0');
  if (l.year == now.year && l.month == now.month && l.day == now.day) return 'Hoy ${two(l.hour)}:${two(l.minute)}';
  return '${two(l.day)}/${two(l.month)}/${l.year} ${two(l.hour)}:${two(l.minute)}';
}

DateTime? parseDate(Object? v) => v is String ? DateTime.tryParse(v) : (v is int ? DateTime.fromMillisecondsSinceEpoch(v) : null);

String fmtDuration(Duration d) {
  if (d.inHours > 0) return '${d.inHours} h ${d.inMinutes % 60} min';
  if (d.inMinutes > 0) return '${d.inMinutes} min ${d.inSeconds % 60} s';
  return '${d.inSeconds} s';
}

String baseName(String path) => p.basename(path);

// ---- file kinds, icons and colors -----------------------------------------------

const _kinds = <String, List<String>>{
  'image': ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'tif', 'tiff', 'ico', 'svg', 'avif', 'heic', 'tga', 'qoi'],
  'audio': ['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus', 'wma', 'aiff'],
  'video': ['mp4', 'mkv', 'mov', 'avi', 'webm', 'mpeg', 'mpg', 'm4v', 'wmv', 'flv'],
  'pdf': ['pdf'],
  'doc': ['doc', 'docx', 'odt', 'rtf', 'txt', 'md', 'html', 'htm', 'epub'],
  'sheet': ['xlsx', 'xls', 'ods', 'csv', 'tsv'],
  'slides': ['pptx', 'ppt', 'odp', 'key'],
  'archive': ['zip', '7z', 'tar', 'gz', 'tgz', 'bz2', 'xz', 'rar', 'zst'],
  'code': ['rs', 'dart', 'py', 'js', 'ts', 'json', 'xml', 'yaml', 'yml', 'toml', 'c', 'cpp', 'h', 'java', 'go', 'sh', 'css'],
};

String kindOf(String name) {
  final e = p.extension(name).replaceFirst('.', '').toLowerCase();
  for (final k in _kinds.entries) {
    if (k.value.contains(e)) return k.key;
  }
  return 'file';
}

IconData iconFor(String name, {bool dir = false}) {
  if (dir) return FluentIcons.fabric_folder_fill;
  return switch (kindOf(name)) {
    'image' => FluentIcons.photo2,
    'audio' => FluentIcons.music_note,
    'video' => FluentIcons.video,
    'pdf' => FluentIcons.pdf,
    'doc' => FluentIcons.text_document,
    'sheet' => FluentIcons.excel_document,
    'slides' => FluentIcons.power_point_document,
    'archive' => FluentIcons.archive,
    'code' => FluentIcons.code,
    _ => FluentIcons.document,
  };
}

Color colorFor(String name, {bool dir = false}) {
  if (dir) return const Color(0xFFF2C14E);
  return switch (kindOf(name)) {
    'image' => const Color(0xFF2E9BF0),
    'audio' => const Color(0xFFE0457B),
    'video' => const Color(0xFF8A5CF5),
    'pdf' => const Color(0xFFE5484D),
    'doc' => const Color(0xFF3B82F6),
    'sheet' => const Color(0xFF16A34A),
    'slides' => const Color(0xFFF97316),
    'archive' => const Color(0xFFB7791F),
    'code' => const Color(0xFF0EA5A4),
    _ => const Color(0xFF8A8A8A),
  };
}

bool isImagePath(String path) => const ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'ico'].contains(p.extension(path).replaceFirst('.', '').toLowerCase());

class FileIcon extends StatelessWidget {
  const FileIcon(this.name, {super.key, this.dir = false, this.size = 20});
  final String name;
  final bool dir;
  final double size;
  @override
  Widget build(BuildContext context) => Icon(iconFor(name, dir: dir), size: size, color: colorFor(name, dir: dir));
}

/// Image thumbnail with a decoded size cap (never decodes full-size photos for a grid).
class Thumb extends StatelessWidget {
  const Thumb(this.path, {super.key, this.size = 96, this.dir = false});
  final String path;
  final double size;
  final bool dir;
  @override
  Widget build(BuildContext context) {
    if (!dir && isImagePath(path)) {
      final f = File(path);
      if (f.existsSync() && f.lengthSync() < 64 << 20) {
        return ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: Image.file(f, width: size, height: size, fit: BoxFit.cover, cacheWidth: (size * 2).round(), gaplessPlayback: true, errorBuilder: (_, _, _) => FileIcon(path, size: size * 0.6)),
        );
      }
    }
    return FileIcon(path, dir: dir, size: size * 0.62);
  }
}

// ---- feedback ----------------------------------------------------------------------

void showOk(BuildContext context, String title, [String? body]) {
  displayInfoBar(context, builder: (c, close) => InfoBar(title: Text(title), content: body == null ? null : Text(body), severity: InfoBarSeverity.success, action: IconButton(icon: const Icon(FluentIcons.clear), onPressed: close)));
}

void showError(BuildContext context, Object e, [String title = 'No se pudo completar']) {
  displayInfoBar(context, duration: const Duration(seconds: 6), builder: (c, close) => InfoBar(title: Text(title), content: Text('$e'), severity: InfoBarSeverity.error, isLong: '$e'.length > 80, action: IconButton(icon: const Icon(FluentIcons.clear), onPressed: close)));
}

Future<bool> confirm(BuildContext context, String title, String body, {String ok = 'Aceptar', bool danger = false}) async {
  final r = await showDialog<bool>(
    context: context,
    builder: (c) => ContentDialog(
      title: Text(title),
      content: Text(body),
      actions: [
        Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c, false)),
        FilledButton(
          style: danger ? ButtonStyle(backgroundColor: WidgetStatePropertyAll(Colors.red.dark)) : null,
          onPressed: () => Navigator.pop(c, true),
          child: Text(ok),
        ),
      ],
    ),
  );
  return r == true;
}

Future<String?> prompt(BuildContext context, String title, {String initial = '', String ok = 'Aceptar', String? placeholder, bool selectStem = false}) async {
  final ctl = TextEditingController(text: initial);
  if (selectStem && initial.contains('.')) {
    ctl.selection = TextSelection(baseOffset: 0, extentOffset: initial.lastIndexOf('.'));
  } else {
    ctl.selection = TextSelection(baseOffset: 0, extentOffset: initial.length);
  }
  return showDialog<String>(
    context: context,
    builder: (c) => ContentDialog(
      title: Text(title),
      content: TextBox(controller: ctl, autofocus: true, placeholder: placeholder, onSubmitted: (v) => Navigator.pop(c, v.trim())),
      actions: [
        Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c)),
        FilledButton(child: Text(ok), onPressed: () => Navigator.pop(c, ctl.text.trim())),
      ],
    ),
  );
}

// ---- layout helpers -----------------------------------------------------------------

class SectionCard extends StatelessWidget {
  const SectionCard({super.key, this.title, this.trailing, required this.child, this.padding = const EdgeInsets.all(16)});
  final String? title;
  final Widget? trailing;
  final Widget child;
  final EdgeInsets padding;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return Card(
      padding: padding,
      borderRadius: BorderRadius.circular(8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        if (title != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Row(children: [Expanded(child: Text(title!, style: t.typography.bodyStrong)), ?trailing]),
          ),
        child,
      ]),
    );
  }
}

class EmptyState extends StatelessWidget {
  const EmptyState({super.key, required this.icon, required this.title, this.body, this.action});
  final IconData icon;
  final String title;
  final String? body;
  final Widget? action;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Icon(icon, size: 48, color: t.accentColor.defaultBrushFor(t.brightness).withValues(alpha: 0.8)),
          const SizedBox(height: 14),
          Text(title, style: t.typography.subtitle, textAlign: TextAlign.center),
          if (body != null) ...[const SizedBox(height: 6), Text(body!, textAlign: TextAlign.center, style: TextStyle(color: t.resources.textFillColorSecondary))],
          if (action != null) ...[const SizedBox(height: 16), action!],
        ]),
      ),
    );
  }
}

/// Simple skeleton row used while lists load (respects reduced motion).
class Skeleton extends StatefulWidget {
  const Skeleton({super.key, this.rows = 6});
  final int rows;
  @override
  State<Skeleton> createState() => _SkeletonState();
}

class _SkeletonState extends State<Skeleton> with SingleTickerProviderStateMixin {
  late final AnimationController _c = AnimationController(vsync: this, duration: const Duration(milliseconds: 1100));
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _c.stop();
    } else if (!_c.isAnimating) {
      _c.repeat(reverse: true);
    }
  }

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final base = FluentTheme.of(context).resources.subtleFillColorSecondary;
    return AnimatedBuilder(
      animation: _c,
      builder: (_, _) => Column(
        children: List.generate(
          widget.rows,
          (i) => Container(
            height: 34,
            margin: const EdgeInsets.symmetric(vertical: 4, horizontal: 8),
            decoration: BoxDecoration(color: base.withValues(alpha: 0.4 + 0.5 * _c.value), borderRadius: BorderRadius.circular(6)),
          ),
        ),
      ),
    );
  }
}

/// Page scaffold with a Fluent header and an optional command bar.
class FfPage extends StatelessWidget {
  const FfPage({super.key, required this.title, this.subtitle, this.commands = const [], required this.child, this.padded = true});
  final String title;
  final String? subtitle;
  final List<CommandBarItem> commands;
  final Widget child;
  final bool padded;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return ScaffoldPage(
      padding: EdgeInsets.zero,
      header: Padding(
        padding: const EdgeInsets.fromLTRB(24, 18, 16, 8),
        child: Row(crossAxisAlignment: CrossAxisAlignment.center, children: [
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(title, style: t.typography.title),
              if (subtitle != null) Text(subtitle!, style: TextStyle(color: t.resources.textFillColorSecondary)),
            ]),
          ),
          if (commands.isNotEmpty) Flexible(child: CommandBar(mainAxisAlignment: MainAxisAlignment.end, overflowBehavior: CommandBarOverflowBehavior.dynamicOverflow, primaryItems: commands)),
        ]),
      ),
      content: padded ? Padding(padding: const EdgeInsets.fromLTRB(24, 4, 24, 16), child: child) : child,
    );
  }
}

/// Rounded progress line with label (transfers, jobs).
class JobProgress extends StatelessWidget {
  const JobProgress(this.job, {super.key});
  final Job job;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final pct = (job.progress * 100).clamp(0, 100).toDouble();
    final bytes = job.bytesTotal > 0 ? '${fmtBytes(job.bytesDone)} de ${fmtBytes(job.bytesTotal)}' : '${pct.round()} %';
    final speed = job.rate > 0 && !job.isFinal ? ' · ${fmtBytes(job.rate)}/s' : '';
    final eta = job.eta != null && !job.isFinal ? ' · quedan ${fmtDuration(job.eta!)}' : '';
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (!job.isFinal) ProgressBar(value: job.state == 'queued' ? null : pct),
      const SizedBox(height: 4),
      Text('$bytes$speed$eta', style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
    ]);
  }
}
