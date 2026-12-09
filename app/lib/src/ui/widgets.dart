import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:share_plus/share_plus.dart';

import '../app_state.dart';

class PageHeader extends StatelessWidget {
  const PageHeader(this.title, this.subtitle, {super.key, this.trailing});
  final String title;
  final String subtitle;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(4, 4, 4, 18),
      child: Row(children: [
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(title, style: t.headlineSmall?.copyWith(fontWeight: FontWeight.w600, letterSpacing: -0.4)),
            const SizedBox(height: 4),
            Text(subtitle, style: t.bodyMedium?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant)),
          ]),
        ),
        ?trailing,
      ]),
    );
  }
}

class StateChip extends StatelessWidget {
  const StateChip(this.state, {super.key});
  final String state;

  @override
  Widget build(BuildContext context) {
    final (label, color, icon) = switch (state) {
      'queued' => ('En cola', Colors.blueGrey, Icons.schedule_rounded),
      'running' => ('Procesando', Theme.of(context).colorScheme.primary, Icons.autorenew_rounded),
      'done' => ('Completado', const Color(0xFF16A34A), Icons.check_circle_rounded),
      'partial' => ('Con errores', const Color(0xFFD97706), Icons.warning_amber_rounded),
      'cancelled' => ('Cancelado', Colors.grey, Icons.block_rounded),
      _ => ('Error', const Color(0xFFDC2626), Icons.error_outline_rounded),
    };
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(color: color.withValues(alpha: 0.13), borderRadius: BorderRadius.circular(20)),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        Icon(icon, size: 14, color: color),
        const SizedBox(width: 4),
        Text(label, style: TextStyle(fontSize: 12, color: color, fontWeight: FontWeight.w600)),
      ]),
    );
  }
}

class ToolBadge extends StatelessWidget {
  const ToolBadge(this.icon, this.color, {super.key, this.size = 40});
  final IconData icon;
  final Color color;
  final double size;

  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          gradient: LinearGradient(colors: [color, Color.lerp(color, Colors.black, 0.18)!], begin: Alignment.topLeft, end: Alignment.bottomRight),
          borderRadius: BorderRadius.circular(size * 0.28),
          boxShadow: [BoxShadow(color: color.withValues(alpha: 0.35), blurRadius: 10, offset: const Offset(0, 3))],
        ),
        child: Icon(icon, color: Colors.white, size: size * 0.52),
      );
}

/// Actions on an output file: open, reveal, share, copy path.
class OutputActions extends StatelessWidget {
  const OutputActions(this.path, {super.key});
  final String path;

  @override
  Widget build(BuildContext context) {
    final isDir = FileSystemEntity.isDirectorySync(path);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      if (isDesktop && !isDir)
        IconButton(tooltip: 'Abrir', icon: const Icon(Icons.open_in_new_rounded, size: 18), onPressed: () => openWithSystem(path)),
      if (isDesktop)
        IconButton(
          tooltip: Platform.isMacOS ? 'Mostrar en Finder' : 'Mostrar en la carpeta',
          icon: const Icon(Icons.folder_open_rounded, size: 18),
          onPressed: () => revealInFolder(path),
        ),
      if (!isDir && !Platform.isLinux)
        Builder(
          builder: (ctx) => IconButton(
            tooltip: 'Compartir',
            icon: Icon(Platform.isIOS || Platform.isMacOS ? Icons.ios_share_rounded : Icons.share_rounded, size: 18),
            onPressed: () {
              final box = ctx.findRenderObject() as RenderBox?;
              SharePlus.instance.share(ShareParams(
                files: [XFile(path)],
                sharePositionOrigin: box == null ? null : box.localToGlobal(Offset.zero) & box.size,
              ));
            },
          ),
        ),
      IconButton(
        tooltip: 'Copiar ruta',
        icon: const Icon(Icons.copy_rounded, size: 18),
        onPressed: () {
          Clipboard.setData(ClipboardData(text: path));
          ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Ruta copiada al portapapeles'), duration: Duration(seconds: 2)));
        },
      ),
    ]);
  }
}

String shortName(String path) => path.split(Platform.pathSeparator).last;
