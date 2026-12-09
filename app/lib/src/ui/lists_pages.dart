import 'dart:io';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;

import 'cloud_page.dart';
import 'common.dart';

/// Cloud list loader shared by several pages.
class _CloudList extends StatefulWidget {
  const _CloudList({required this.state, required this.path, required this.itemBuilder, this.empty});
  final AppState state;
  final String path;
  final Widget? empty;
  final Widget Function(BuildContext, Map<String, dynamic>, VoidCallback reload) itemBuilder;
  @override
  State<_CloudList> createState() => _CloudListState();
}

class _CloudListState extends State<_CloudList> {
  List<Map<String, dynamic>>? items;
  String? error;
  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final r = (await widget.state.api('GET', widget.path) as Map);
      if (mounted) setState(() => items = (r['items'] as List).cast<Map<String, dynamic>>());
    } on EngineError catch (e) {
      if (mounted) setState(() => error = e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (error != null) return EmptyState(icon: FluentIcons.cloud_not_synced, title: 'No se pudo cargar', body: error);
    if (items == null) return const Skeleton(rows: 4);
    if (items!.isEmpty) return widget.empty ?? const SizedBox();
    return Column(children: [for (final i in items!) widget.itemBuilder(context, i, _load)]);
  }
}

Widget _signInHint(AppState s) => EmptyState(icon: FluentIcons.cloud, title: 'Inicia sesión en Cloud Drive', body: 'Para ver también tus archivos de la nube', action: FilledButton(child: const Text('Iniciar sesión'), onPressed: () => s.navigate.value = 'cloud'));

class RecentPage extends StatelessWidget {
  const RecentPage({super.key, required this.state});
  final AppState state;
  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) {
        final local = state.settings.recent.where((x) => FileSystemEntity.typeSync(x) != FileSystemEntityType.notFound).toList();
        return FfPage(
          title: 'Recientes',
          subtitle: 'Archivos usados en este dispositivo y cambios recientes en la nube',
          commands: [
            CommandBarButton(icon: const Icon(FluentIcons.clear), label: const Text('Limpiar lista local'), onPressed: () {
              state.settings.recent = [];
              state.saveSettings();
            }),
          ],
          child: ListView(children: [
            SectionCard(
              title: 'En este dispositivo',
              child: local.isEmpty
                  ? const Text('Nada todavía.')
                  : Column(children: [
                      for (final r in local)
                        ListTile(
                          leading: Thumb(r, size: 30),
                          title: Text(p.basename(r)),
                          subtitle: Text(p.dirname(r), overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 11)),
                          trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                            IconButton(icon: const Icon(FluentIcons.open_file), onPressed: () => openWithSystem(r)),
                            IconButton(icon: const Icon(FluentIcons.folder_open), onPressed: () => state.navigate.value = 'explorer:$r'),
                          ]),
                        ),
                    ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'En Cloud Drive',
              child: state.loggedIn
                  ? _CloudList(
                      state: state,
                      path: '/recent',
                      empty: const Text('Sin archivos en la nube.'),
                      itemBuilder: (context, n, _) => ListTile(
                        leading: FileIcon(n['name'] as String, size: 22),
                        title: Text('${n['name']}'),
                        subtitle: Text('${fmtDate(parseDate(n['updated_at']))} · ${fmtBytes(n['size'] as num?)}', style: const TextStyle(fontSize: 11)),
                        trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                          IconButton(icon: const Icon(FluentIcons.share), onPressed: () => showShareDialog(context, state, n)),
                          IconButton(icon: const Icon(FluentIcons.lightning_bolt), onPressed: () => showCloudConvertDialog(context, state, n)),
                        ]),
                      ),
                    )
                  : _signInHint(state),
            ),
          ]),
        );
      },
    );
  }
}

class FavoritesPage extends StatelessWidget {
  const FavoritesPage({super.key, required this.state});
  final AppState state;
  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) {
        final favs = state.settings.favorites;
        return FfPage(
          title: 'Favoritos',
          subtitle: 'Carpetas y archivos marcados con ★',
          child: ListView(children: [
            SectionCard(
              title: 'En este dispositivo',
              child: favs.isEmpty
                  ? const Text('Marca carpetas o archivos como favoritos desde el menú contextual del explorador.')
                  : Column(children: [
                      for (final f in favs)
                        ListTile(
                          leading: FileIcon(f, dir: FileSystemEntity.isDirectorySync(f), size: 22),
                          title: Text(p.basename(f).isEmpty ? f : p.basename(f)),
                          subtitle: Text(f, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 11)),
                          onPressed: () => state.navigate.value = 'explorer:$f',
                          trailing: IconButton(icon: const Icon(FluentIcons.favorite_star_fill, color: Color(0xFFF2B01E)), onPressed: () => state.toggleFavorite(f)),
                        ),
                    ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'En Cloud Drive',
              child: state.loggedIn
                  ? _CloudList(
                      state: state,
                      path: '/favorites',
                      empty: const Text('Sin favoritos en la nube.'),
                      itemBuilder: (context, n, reload) => ListTile(
                        leading: FileIcon(n['name'] as String, dir: n['is_dir'] == true, size: 22),
                        title: Text('${n['name']}'),
                        trailing: IconButton(
                          icon: const Icon(FluentIcons.favorite_star_fill, color: Color(0xFFF2B01E)),
                          onPressed: () async {
                            await state.api('PATCH', '/nodes/${n['id']}', {'favorite': false});
                            reload();
                          },
                        ),
                      ),
                    )
                  : _signInHint(state),
            ),
          ]),
        );
      },
    );
  }
}

class SharedPage extends StatefulWidget {
  const SharedPage({super.key, required this.state});
  final AppState state;
  @override
  State<SharedPage> createState() => _SharedPageState();
}

class _SharedPageState extends State<SharedPage> {
  List<Map<String, dynamic>>? items;
  String? error;
  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    if (!widget.state.loggedIn) return;
    try {
      final r = (await widget.state.call('cloud.shares') as Map);
      if (mounted) setState(() => items = (r['items'] as List).cast<Map<String, dynamic>>());
    } on EngineError catch (e) {
      if (mounted) setState(() => error = e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.state;
    final t = FluentTheme.of(context);
    return FfPage(
      title: 'Compartidos',
      subtitle: 'Enlaces que has creado: contraseña, caducidad, límite de descargas y revocación',
      commands: [CommandBarButton(icon: const Icon(FluentIcons.refresh), label: const Text('Actualizar'), onPressed: _load)],
      child: !s.loggedIn
          ? _signInHint(s)
          : error != null
              ? EmptyState(icon: FluentIcons.error, title: 'Error', body: error)
              : items == null
                  ? const Skeleton()
                  : items!.isEmpty
                      ? const EmptyState(icon: FluentIcons.share, title: 'No has compartido nada', body: 'En Cloud Drive, clic derecho → Compartir enlace')
                      : ListView(children: [
                          for (final sh in items!)
                            Card(
                              margin: const EdgeInsets.only(bottom: 8),
                              child: Row(children: [
                                FileIcon(sh['name'] as String, dir: sh['is_dir'] == true, size: 26),
                                const SizedBox(width: 12),
                                Expanded(
                                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                                    Text('${sh['name']}', style: t.typography.bodyStrong),
                                    Text(
                                      [
                                        sh['active'] == true ? 'Activo' : (sh['revoked'] == true ? 'Revocado' : 'Caducado'),
                                        if (sh['has_password'] == true) 'con contraseña',
                                        '${sh['downloads']}${sh['max_downloads'] != null ? '/${sh['max_downloads']}' : ''} descargas',
                                        if (sh['expires_at'] != null) 'caduca ${fmtDate(parseDate(sh['expires_at']))}',
                                      ].join(' · '),
                                      style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary),
                                    ),
                                  ]),
                                ),
                                if (sh['url'] != null) Tooltip(message: 'Copiar enlace', child: IconButton(icon: const Icon(FluentIcons.link), onPressed: () => Clipboard.setData(ClipboardData(text: '${sh['url']}')))),
                                if (sh['revoked'] != true)
                                  Button(
                                    child: const Text('Revocar'),
                                    onPressed: () async {
                                      if (!await confirm(context, 'Revocar enlace', 'El enlace dejará de funcionar inmediatamente.', ok: 'Revocar', danger: true)) return;
                                      await s.api('DELETE', '/shares/${sh['id']}');
                                      _load();
                                    },
                                  ),
                              ]),
                            ),
                        ]),
    );
  }
}

class TrashPage extends StatefulWidget {
  const TrashPage({super.key, required this.state});
  final AppState state;
  @override
  State<TrashPage> createState() => _TrashPageState();
}

class _TrashPageState extends State<TrashPage> {
  List<Map<String, dynamic>>? items;
  String? error;
  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    if (!widget.state.loggedIn) return;
    try {
      final r = (await widget.state.api('GET', '/trash') as Map);
      if (mounted) setState(() => items = (r['items'] as List).cast<Map<String, dynamic>>());
    } on EngineError catch (e) {
      if (mounted) setState(() => error = e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.state;
    final t = FluentTheme.of(context);
    return FfPage(
      title: 'Papelera',
      subtitle: 'Elementos borrados de Cloud Drive (se eliminan definitivamente a los 30 días). Lo borrado en este equipo va a la papelera del sistema.',
      commands: [
        CommandBarButton(icon: const Icon(FluentIcons.refresh), label: const Text('Actualizar'), onPressed: _load),
        CommandBarButton(
          icon: Icon(FluentIcons.delete, color: Colors.red),
          label: const Text('Vaciar papelera'),
          onPressed: items == null || items!.isEmpty
              ? null
              : () async {
                  if (!await confirm(context, 'Vaciar la papelera', 'Se eliminarán definitivamente ${items!.length} elementos y sus versiones. No se puede deshacer.', ok: 'Vaciar', danger: true)) return;
                  final r = await s.api('DELETE', '/trash') as Map;
                  if (context.mounted) showOk(context, 'Papelera vaciada', '${fmtBytes(r['purged_bytes'] as num?)} liberados');
                  _load();
                  s.refreshCloud();
                },
        ),
      ],
      child: !s.loggedIn
          ? _signInHint(s)
          : error != null
              ? EmptyState(icon: FluentIcons.error, title: 'Error', body: error)
              : items == null
                  ? const Skeleton()
                  : items!.isEmpty
                      ? const EmptyState(icon: FluentIcons.delete, title: 'La papelera está vacía')
                      : ListView(children: [
                          for (final n in items!)
                            ListTile(
                              leading: FileIcon(n['name'] as String, dir: n['is_dir'] == true, size: 22),
                              title: Text('${n['name']}'),
                              subtitle: Text('Borrado ${fmtDate(parseDate(n['deleted_at']))} · ${fmtBytes(n['size'] as num?)}', style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
                              trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                                Button(
                                  child: const Text('Restaurar'),
                                  onPressed: () async {
                                    await s.api('POST', '/nodes/${n['id']}/restore');
                                    if (context.mounted) showOk(context, 'Restaurado', '${n['name']}');
                                    _load();
                                  },
                                ),
                                const SizedBox(width: 6),
                                IconButton(
                                  icon: Icon(FluentIcons.blocked2, color: Colors.red),
                                  onPressed: () async {
                                    if (!await confirm(context, 'Eliminar definitivamente', '«${n['name']}» se borrará para siempre.', ok: 'Eliminar', danger: true)) return;
                                    await s.api('DELETE', '/trash/${n['id']}');
                                    _load();
                                    s.refreshCloud();
                                  },
                                ),
                              ]),
                            ),
                        ]),
    );
  }
}

class HistoryPage extends StatefulWidget {
  const HistoryPage({super.key, required this.state});
  final AppState state;
  @override
  State<HistoryPage> createState() => _HistoryPageState();
}

class _HistoryPageState extends State<HistoryPage> {
  String filter = 'all';
  @override
  Widget build(BuildContext context) {
    final s = widget.state;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        final t = FluentTheme.of(context);
        final items = s.history.where((h) {
          final op = h['op'] as String;
          return switch (filter) { 'cloud' => op.startsWith('cloud.'), 'convert' => !op.startsWith('cloud.') && !op.startsWith('tools.'), 'tools' => op.startsWith('tools.') || op.startsWith('meta.'), _ => true };
        }).toList();
        return FfPage(
          title: 'Historial',
          subtitle: 'Operaciones de la app y de la CLI `fileforge` en este equipo',
          commands: [
            CommandBarButton(icon: const Icon(FluentIcons.refresh), label: const Text('Actualizar'), onPressed: s.reloadHistory),
            CommandBarButton(icon: const Icon(FluentIcons.clear), label: const Text('Borrar historial'), onPressed: () async {
              if (await confirm(context, 'Borrar historial', 'Se borrará el historial (los archivos no se tocan).', ok: 'Borrar')) s.clearHistory();
            }),
          ],
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Wrap(spacing: 6, children: [
              for (final f in [('all', 'Todo'), ('convert', 'Conversiones'), ('cloud', 'Nube'), ('tools', 'Herramientas')])
                ToggleButton(checked: filter == f.$1, onChanged: (_) => setState(() => filter = f.$1), child: Text(f.$2)),
            ]),
            const SizedBox(height: 10),
            Expanded(
              child: items.isEmpty
                  ? const EmptyState(icon: FluentIcons.history, title: 'Sin operaciones')
                  : ListView.builder(
                      itemCount: items.length,
                      itemBuilder: (context, i) {
                        final h = items[i];
                        final ok = h['state'] == 'done';
                        final outs = (h['outputs'] as List? ?? const []);
                        final errs = (h['errors'] as List? ?? const []);
                        return Expander(
                          leading: Icon(ok ? FluentIcons.completed_solid : (h['state'] == 'cancelled' ? FluentIcons.cancel : FluentIcons.error_badge), color: ok ? Colors.green : (h['state'] == 'cancelled' ? Colors.grey : Colors.red), size: 16),
                          header: Row(children: [
                            SizedBox(width: 170, child: Text(opLabel(h['op'] as String), style: t.typography.bodyStrong)),
                            Expanded(child: Text('${h['message']}', overflow: TextOverflow.ellipsis)),
                            Text(fmtDate(parseDate(h['finished_ms'])), style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
                          ]),
                          content: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                            for (final inp in (h['inputs'] as List? ?? const []).take(10)) Text('← $inp', style: const TextStyle(fontSize: 12)),
                            for (final o in outs.take(20))
                              Row(children: [
                                Expanded(child: Text('→ ${o['path']}  ${o['bytes'] != null && o['bytes'] != 0 ? '(${fmtBytes(o['bytes'] as num)})' : ''}${o['verified'] == true ? '  ✔ verificado' : ''}', style: const TextStyle(fontSize: 12))),
                                if (!'${o['path']}'.startsWith('cloud:') && !'${o['path']}'.startsWith('sync:') && File('${o['path']}').existsSync()) IconButton(icon: const Icon(FluentIcons.folder_open, size: 12), onPressed: () => revealInFolder('${o['path']}')),
                              ]),
                            for (final e in errs) Text('✘ ${e['input']}: ${e['error']}', style: TextStyle(fontSize: 12, color: Colors.red)),
                          ]),
                        );
                      },
                    ),
            ),
          ]),
        );
      },
    );
  }
}
