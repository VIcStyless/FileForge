import 'package:fluent_ui/fluent_ui.dart';
import 'package:path/path.dart' as p;

import 'common.dart';

/// Uploads, downloads, syncs and cloud conversions: live progress, speed,
/// ETA, pause (keeps resumable state) / resume / cancel / retry, and history.
class TransfersPage extends StatelessWidget {
  const TransfersPage({super.key, required this.state});
  final AppState state;

  Future<void> _retry(BuildContext context, Map<String, dynamic> h) async {
    try {
      final inputs = (h['inputs'] as List? ?? const []).cast<String>();
      final opts = (h['options'] as Map?)?.cast<String, Object?>() ?? {};
      String? outDir;
      final outs = (h['outputs'] as List? ?? const []);
      if (h['op'] == 'cloud.download' && outs.isNotEmpty) outDir = p.dirname('${outs.first['path']}');
      await state.run(h['op'] as String, inputs, opts, outputDir: outDir, useDefaultDir: false);
    } on EngineError catch (e) {
      if (context.mounted) showError(context, e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) {
        final t = FluentTheme.of(context);
        final live = state.jobs.values.where((j) => j.isTransfer).toList()..sort((a, b) => b.id.compareTo(a.id));
        final active = live.where((j) => !j.isFinal).toList();
        final hist = state.history.where((h) => ['cloud.upload', 'cloud.download', 'cloud.sync', 'cloud.convert'].contains(h['op'])).take(100).toList();
        final speed = active.fold<double>(0, (a, j) => a + j.rate);
        return FfPage(
          title: 'Transferencias',
          subtitle: active.isEmpty ? 'Sin transferencias activas' : '${active.length} activa(s) · ${fmtBytes(speed)}/s',
          commands: [
            CommandBarButton(icon: const Icon(FluentIcons.sync), label: const Text('Sincronizar ahora'), onPressed: state.loggedIn && state.syncPairs.isNotEmpty ? () => state.run('cloud.sync', const [], const {}, useDefaultDir: false) : null),
            CommandBarButton(icon: const Icon(FluentIcons.pause), label: const Text('Pausar todo'), onPressed: active.isEmpty
                  ? null
                  : () {
                      for (final j in active) {
                        state.cancel(j.id);
                      }
                    }),
            CommandBarButton(icon: const Icon(FluentIcons.clear), label: const Text('Limpiar terminadas'), onPressed: state.clearFinished),
          ],
          child: ListView(children: [
            if (state.cloudError != null) Padding(padding: const EdgeInsets.only(bottom: 10), child: InfoBar(title: const Text('Sin conexión'), content: Text('${state.cloudError}. Las transferencias se reanudan desde la última parte completada al reintentar.'), severity: InfoBarSeverity.warning)),
            if (live.isEmpty && hist.isEmpty) const EmptyState(icon: FluentIcons.cloud_upload, title: 'Nada por aquí', body: 'Las subidas, descargas y sincronizaciones aparecerán aquí con su progreso'),
            for (final j in live)
              Card(
                margin: const EdgeInsets.only(bottom: 8),
                child: Row(children: [
                  Icon(switch (j.op) { 'cloud.upload' => FluentIcons.cloud_upload, 'cloud.download' => FluentIcons.cloud_download, 'cloud.sync' => FluentIcons.sync, _ => FluentIcons.lightning_bolt }, color: t.accentColor),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                      Row(children: [
                        Expanded(child: Text('${opLabel(j.op)} · ${j.current != null ? p.basename(j.current!.replaceFirst('cloud:', '')) : (j.inputs.isNotEmpty ? p.basename(j.inputs.first) : '')}', style: t.typography.bodyStrong, overflow: TextOverflow.ellipsis)),
                        Text(switch (j.state) { 'queued' => 'En cola', 'running' => 'En curso', 'done' => 'Completada', 'partial' => 'Con errores', 'cancelled' => 'Pausada', _ => 'Error' }, style: TextStyle(fontSize: 12, color: j.state == 'failed' ? Colors.red : t.resources.textFillColorSecondary)),
                      ]),
                      const SizedBox(height: 4),
                      JobProgress(j),
                      Text(j.message, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 11, color: t.resources.textFillColorTertiary)),
                    ]),
                  ),
                  const SizedBox(width: 8),
                  if (!j.isFinal) Tooltip(message: 'Pausar (se reanuda desde la última parte)', child: IconButton(icon: const Icon(FluentIcons.pause), onPressed: () => state.cancel(j.id))),
                  if (j.isFinal && j.state != 'done') Tooltip(message: 'Reanudar', child: IconButton(icon: const Icon(FluentIcons.play), onPressed: () => _retry(context, j.raw))),
                  if (j.isFinal) Tooltip(message: 'Quitar de la lista', child: IconButton(icon: const Icon(FluentIcons.clear), onPressed: () => state.dismiss(j.id))),
                ]),
              ),
            if (hist.isNotEmpty) ...[
              const SizedBox(height: 12),
              Text('Historial', style: t.typography.bodyStrong),
              const SizedBox(height: 6),
              for (final h in hist)
                ListTile(
                  leading: Icon(h['state'] == 'done' ? FluentIcons.completed_solid : FluentIcons.error_badge, size: 14, color: h['state'] == 'done' ? Colors.green : Colors.orange),
                  title: Text('${opLabel(h['op'] as String)} · ${h['message']}', overflow: TextOverflow.ellipsis),
                  subtitle: Text('${fmtDate(parseDate(h['finished_ms']))}${(h['bytes'] as num? ?? 0) > 0 ? ' · ${fmtBytes(h['bytes'] as num)}' : ''}', style: const TextStyle(fontSize: 11)),
                  trailing: h['state'] != 'done' ? Button(child: const Text('Reintentar'), onPressed: () => _retry(context, h)) : null,
                ),
            ],
          ]),
        );
      },
    );
  }
}
