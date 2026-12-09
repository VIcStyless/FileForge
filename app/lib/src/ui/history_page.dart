import 'package:flutter/material.dart';

import '../app_state.dart';
import 'queue_page.dart';
import 'widgets.dart';

class HistoryPage extends StatelessWidget {
  const HistoryPage({super.key, required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) => ListView(
        padding: EdgeInsets.fromLTRB(isMobile ? 16 : 28, isMobile ? 12 : 22, isMobile ? 16 : 28, 28),
        children: [
          PageHeader(
            'Historial',
            '${state.history.length} conversiones guardadas en este dispositivo',
            trailing: state.history.isEmpty
                ? null
                : TextButton.icon(
                    onPressed: () async {
                      final ok = await showAdaptiveDialog<bool>(
                        context: context,
                        builder: (c) => AlertDialog.adaptive(
                          title: const Text('¿Borrar el historial?'),
                          content: const Text('Los archivos generados no se borran, solo la lista.'),
                          actions: [
                            TextButton(onPressed: () => Navigator.pop(c, false), child: const Text('Cancelar')),
                            TextButton(onPressed: () => Navigator.pop(c, true), child: const Text('Borrar')),
                          ],
                        ),
                      );
                      if (ok == true) state.clearHistory();
                    },
                    icon: const Icon(Icons.delete_sweep_outlined),
                    label: const Text('Borrar todo'),
                  ),
          ),
          if (state.history.isEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 60),
              child: Column(children: [
                Icon(Icons.history_rounded, size: 56, color: Theme.of(context).colorScheme.outline),
                const SizedBox(height: 12),
                const Text('Aún no hay conversiones terminadas.'),
              ]),
            ),
          for (final h in state.history) ...[
            JobCard(job: h.job, inputs: h.inputs, onRemove: () => state.removeHistory(h)),
            const SizedBox(height: 10),
          ],
        ],
      ),
    );
  }
}
