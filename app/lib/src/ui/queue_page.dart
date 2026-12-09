import 'package:flutter/material.dart';

import '../app_state.dart';
import 'widgets.dart';

class QueuePage extends StatelessWidget {
  const QueuePage({super.key, required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) {
        final list = state.jobs.values.toList()..sort((a, b) => b.id.compareTo(a.id));
        return ListView(
          padding: EdgeInsets.fromLTRB(isMobile ? 16 : 28, isMobile ? 12 : 22, isMobile ? 16 : 28, 28),
          children: [
            PageHeader(
              'Cola',
              '${state.activeCount} en curso · máximo ${state.settings.maxConcurrency} a la vez',
              trailing: Wrap(spacing: 8, children: [
                if (state.activeCount > 0)
                  OutlinedButton.icon(onPressed: state.cancelAll, icon: const Icon(Icons.stop_circle_outlined), label: const Text('Cancelar todo')),
                if (list.any((j) => j.isFinal)) TextButton(onPressed: state.clearFinished, child: const Text('Limpiar terminadas')),
              ]),
            ),
            if (list.isEmpty)
              const _Empty(icon: Icons.inbox_outlined, text: 'No hay tareas. Las conversiones que inicies aparecerán aquí.'),
            for (final j in list) ...[JobCard(job: j, state: state), const SizedBox(height: 10)],
          ],
        );
      },
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.icon, required this.text});
  final IconData icon;
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 60),
        child: Column(children: [
          Icon(icon, size: 56, color: Theme.of(context).colorScheme.outline),
          const SizedBox(height: 12),
          Text(text, textAlign: TextAlign.center, style: TextStyle(color: Theme.of(context).colorScheme.onSurfaceVariant)),
        ]),
      );
}

class JobCard extends StatelessWidget {
  const JobCard({super.key, required this.job, this.state, this.inputs, this.onRemove});
  final Job job;
  final AppState? state;
  final List<String>? inputs;
  final VoidCallback? onRemove;

  String _elapsed() {
    final start = job.startedMs ?? job.createdMs;
    final end = job.finishedMs ?? DateTime.now().millisecondsSinceEpoch;
    final s = ((end - start) / 1000);
    return s < 60 ? '${s.toStringAsFixed(1)} s' : '${(s / 60).floor()} min ${(s % 60).round()} s';
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final t = job.tool;
    final when = DateTime.fromMillisecondsSinceEpoch(job.createdMs);
    final totalBytes = job.outputs.fold<num>(0, (a, o) => a + (o['bytes'] as num));
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            ToolBadge(t.icon, t.color, size: 36),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Row(children: [
                  Flexible(child: Text(t.title, style: const TextStyle(fontWeight: FontWeight.w600), overflow: TextOverflow.ellipsis)),
                  const SizedBox(width: 8),
                  StateChip(job.state),
                ]),
                const SizedBox(height: 2),
                Text(
                  [
                    if (job.current != null) shortName(job.current!),
                    job.message,
                    if (job.isFinal) '${when.day}/${when.month} ${when.hour.toString().padLeft(2, '0')}:${when.minute.toString().padLeft(2, '0')}',
                    _elapsed(),
                    if (totalBytes > 0) formatBytes(totalBytes),
                  ].join(' · '),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 12.5, color: cs.onSurfaceVariant),
                ),
              ]),
            ),
            if (!job.isFinal && state != null)
              IconButton(tooltip: 'Cancelar', icon: const Icon(Icons.close_rounded), onPressed: () => state!.cancel(job.id)),
            if (job.isFinal && state != null)
              IconButton(tooltip: 'Quitar', icon: const Icon(Icons.close_rounded, size: 18), onPressed: () => state!.dismiss(job.id)),
            if (onRemove != null) IconButton(tooltip: 'Borrar del historial', icon: const Icon(Icons.delete_outline_rounded, size: 18), onPressed: onRemove),
          ]),
          if (!job.isFinal) ...[
            const SizedBox(height: 12),
            Row(children: [
              Expanded(
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(4),
                  child: TweenAnimationBuilder<double>(
                    tween: Tween(end: job.progress),
                    duration: const Duration(milliseconds: 250),
                    builder: (_, v, _) => LinearProgressIndicator(value: job.state == 'queued' ? null : v, minHeight: 6),
                  ),
                ),
              ),
              const SizedBox(width: 10),
              SizedBox(width: 44, child: Text('${(job.progress * 100).round()} %', textAlign: TextAlign.end)),
            ]),
          ],
          if (job.outputs.isNotEmpty) ...[
            const SizedBox(height: 8),
            for (final o in job.outputs.take(8))
              Padding(
                padding: const EdgeInsets.only(left: 48),
                child: Row(children: [
                  Icon(o['verified'] == true ? Icons.verified_rounded : Icons.help_outline, size: 15, color: o['verified'] == true ? const Color(0xFF16A34A) : cs.outline),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Tooltip(
                      message: '${o['path']}\nSHA-256: ${o['sha256']}',
                      child: Text('${shortName(o['path'] as String)}  ·  ${formatBytes(o['bytes'] as num)}', maxLines: 1, overflow: TextOverflow.ellipsis),
                    ),
                  ),
                  OutputActions(o['path'] as String),
                ]),
              ),
            if (job.outputs.length > 8)
              Padding(padding: const EdgeInsets.only(left: 48), child: Text('… y ${job.outputs.length - 8} más')),
          ],
          if (job.errors.isNotEmpty) ...[
            const SizedBox(height: 6),
            for (final e in job.errors.take(5))
              Padding(
                padding: const EdgeInsets.only(left: 48, top: 2),
                child: Text('✕ ${shortName(e['input'] as String)}: ${e['error']}', style: TextStyle(color: cs.error, fontSize: 12.5)),
              ),
          ],
        ]),
      ),
    );
  }
}
