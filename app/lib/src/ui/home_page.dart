import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:path/path.dart' as p;

import 'common.dart';

/// Dashboard: quick actions, storage (local and cloud), sync, active work,
/// recent files and conversions, favorites.
class HomePage extends StatefulWidget {
  const HomePage({super.key, required this.state});
  final AppState state;
  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  Map<String, dynamic>? disk;

  @override
  void initState() {
    super.initState();
    _disk();
  }

  /// Free/total space of the home volume (df / PowerShell), best effort.
  Future<void> _disk() async {
    try {
      final home = Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'] ?? '/';
      if (Platform.isWindows) {
        final r = await Process.run('powershell', ['-NoProfile', '-Command', '(Get-PSDrive -Name ${home[0]}) | % { "\$(\$_.Used) \$(\$_.Free)" }']);
        final parts = '${r.stdout}'.trim().split(RegExp(r'\s+'));
        if (parts.length == 2) setState(() => disk = {'used': int.parse(parts[0]), 'total': int.parse(parts[0]) + int.parse(parts[1])});
      } else {
        final r = await Process.run('df', ['-k', home]);
        final f = '${r.stdout}'.trim().split('\n').last.split(RegExp(r'\s+'));
        if (f.length >= 4 && mounted) setState(() => disk = {'used': int.parse(f[2]) * 1024, 'total': int.parse(f[1]) * 1024, 'mount': f.last});
      }
    } catch (_) {}
  }

  AppState get s => widget.state;

  Widget _action(BuildContext context, IconData icon, String label, String sub, Color color, VoidCallback onTap) {
    final t = FluentTheme.of(context);
    return SizedBox(
      width: 210,
      child: HoverButton(
        onPressed: onTap,
        builder: (context, st) => AnimatedContainer(
          duration: MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 140),
          padding: const EdgeInsets.all(14),
          transform: st.isHovered && !MediaQuery.disableAnimationsOf(context) ? (Matrix4.identity()..translateByDouble(0.0, -2.0, 0.0, 1.0)) : Matrix4.identity(),
          decoration: BoxDecoration(
            color: st.isHovered ? t.resources.cardBackgroundFillColorSecondary : t.resources.cardBackgroundFillColorDefault,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: t.resources.cardStrokeColorDefault),
            boxShadow: st.isHovered ? [BoxShadow(color: Colors.black.withValues(alpha: 0.08), blurRadius: 12, offset: const Offset(0, 4))] : null,
          ),
          child: Row(children: [
            Container(width: 38, height: 38, decoration: BoxDecoration(color: color.withValues(alpha: 0.15), borderRadius: BorderRadius.circular(8)), child: Icon(icon, color: color, size: 18)),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(label, style: t.typography.bodyStrong),
                Text(sub, style: TextStyle(fontSize: 11, color: t.resources.textFillColorSecondary), maxLines: 1, overflow: TextOverflow.ellipsis),
              ]),
            ),
          ]),
        ),
      ),
    );
  }

  Widget _meter(BuildContext context, String title, IconData icon, num used, num total, String? note) {
    final t = FluentTheme.of(context);
    final pct = total > 0 ? (used / total * 100).clamp(0, 100).toDouble() : 0.0;
    return SectionCard(
      title: title,
      trailing: Icon(icon, size: 16, color: t.accentColor),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text('${fmtBytes(used)} de ${fmtBytes(total)}', style: t.typography.subtitle),
        const SizedBox(height: 8),
        ProgressBar(value: pct),
        const SizedBox(height: 6),
        Text(note ?? '${pct.toStringAsFixed(1)} % usado', style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        final t = FluentTheme.of(context);
        final hour = DateTime.now().hour;
        final greet = hour < 6 ? 'Buenas noches' : (hour < 13 ? 'Buenos días' : (hour < 21 ? 'Buenas tardes' : 'Buenas noches'));
        final name = (s.user['display_name'] as String?) ?? '';
        final active = s.jobs.values.where((j) => !j.isFinal && !j.op.startsWith('fs.')).toList();
        final conversions = s.history.where((h) => !(h['op'] as String).startsWith('cloud.')).take(6).toList();
        final recent = s.settings.recent.where((x) => FileSystemEntity.typeSync(x) != FileSystemEntityType.notFound).take(8).toList();
        final q = s.quota;
        final pairs = s.syncPairs;
        return ScaffoldPage.scrollable(
          header: Padding(
            padding: const EdgeInsets.fromLTRB(24, 22, 24, 6),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text('$greet${name.isNotEmpty ? ', $name' : ''}', style: t.typography.titleLarge),
              Text('Gestiona, convierte, comprime y sincroniza tus archivos — todo en local, con tu nube privada.', style: TextStyle(color: t.resources.textFillColorSecondary)),
            ]),
          ),
          children: [
            Wrap(spacing: 10, runSpacing: 10, children: [
              _action(context, FluentIcons.lightning_bolt, 'Convertir', 'Imágenes, audio, vídeo, documentos', const Color(0xFF8A5CF5), () async {
                final files = await openFiles();
                if (files.isNotEmpty) s.addFiles(files.map((f) => f.path));
              }),
              _action(context, FluentIcons.this_p_c, 'Explorar archivos', 'Pestañas y doble panel', const Color(0xFFF2B01E), () => s.navigate.value = 'explorer'),
              _action(context, FluentIcons.cloud_upload, 'Subir a la nube', s.loggedIn ? 'Cloud Drive' : 'Inicia sesión primero', const Color(0xFF2E9BF0), () async {
                if (!s.loggedIn) {
                  s.navigate.value = 'cloud';
                  return;
                }
                final files = await openFiles();
                if (files.isNotEmpty) await s.run('cloud.upload', files.map((f) => f.path).toList(), {'parent_id': 'root', 'on_conflict': 'rename'}, useDefaultDir: false);
                s.navigate.value = 'transfers';
              }),
              _action(context, FluentIcons.archive, 'Comprimir', 'ZIP, 7Z, TAR.GZ, TAR.XZ', const Color(0xFFB7791F), () async {
                final files = await openFiles();
                if (files.isEmpty) return;
                final id = await s.run('archive.create', files.map((f) => f.path).toList(), {'format': 'zip'});
                final j = await s.wait(id);
                if (context.mounted) j.state == 'done' ? showOk(context, 'ZIP creado', '${j.outputs.first['path']}') : showError(context, j.message);
              }),
              _action(context, FluentIcons.sync, 'Sincronizar ahora', pairs.isEmpty ? 'Configura carpetas en Ajustes' : '${pairs.length} carpeta(s)', const Color(0xFF16A34A), () async {
                if (!s.loggedIn || pairs.isEmpty) {
                  s.navigate.value = 'settings';
                  return;
                }
                await s.run('cloud.sync', const [], const {}, useDefaultDir: false);
                s.navigate.value = 'transfers';
              }),
              _action(context, FluentIcons.toolbox, 'Herramientas', 'QR, hashes, renombrado…', const Color(0xFF0EA5A4), () => s.navigate.value = 'tools'),
            ]),
            const SizedBox(height: 18),
            LayoutBuilder(builder: (context, c) {
              final cols = c.maxWidth > 1100 ? 3 : (c.maxWidth > 700 ? 2 : 1);
              final w = (c.maxWidth - (cols - 1) * 12) / cols;
              final cards = <Widget>[
                if (disk != null) _meter(context, 'Espacio local', FluentIcons.hard_drive, disk!['used'] as int, disk!['total'] as int, disk!['mount'] != null ? 'Volumen ${disk!['mount']}' : null),
                if (q != null)
                  _meter(context, 'Cloud Drive', FluentIcons.cloud, q['used_bytes'] as num, q['quota_bytes'] as num, '${q['files']} archivos · papelera ${fmtBytes(q['trash_bytes'] as num?)}')
                else
                  SectionCard(
                    title: 'Cloud Drive',
                    trailing: Icon(FluentIcons.cloud, size: 16, color: t.accentColor),
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(s.loggedIn ? 'Conectando…' : 'Tu nube privada en Fly.io + Tigris', style: t.typography.body),
                      const SizedBox(height: 8),
                      if (!s.loggedIn) FilledButton(child: const Text('Iniciar sesión'), onPressed: () => s.navigate.value = 'cloud'),
                    ]),
                  ),
                SectionCard(
                  title: 'Sincronización',
                  trailing: Icon(FluentIcons.sync, size: 16, color: t.accentColor),
                  child: pairs.isEmpty
                      ? Text(s.loggedIn ? 'Sin carpetas sincronizadas. Añádelas en Configuración → Sincronización.' : 'Disponible al iniciar sesión.', style: TextStyle(color: t.resources.textFillColorSecondary))
                      : Column(children: [
                          for (final pr in pairs.take(4))
                            Padding(
                              padding: const EdgeInsets.symmetric(vertical: 3),
                              child: Row(children: [
                                _SyncDot(status: pr['last_status'] as String? ?? 'never', paused: pr['paused'] == true),
                                const SizedBox(width: 8),
                                Expanded(child: Text(p.basename('${pr['local']}'), overflow: TextOverflow.ellipsis)),
                                Text(syncLabel(pr), style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
                              ]),
                            ),
                        ]),
                ),
              ];
              return Wrap(spacing: 12, runSpacing: 12, children: [for (final c in cards) SizedBox(width: w, child: c)]);
            }),
            if (active.isNotEmpty) ...[
              const SizedBox(height: 18),
              SectionCard(
                title: 'En curso',
                trailing: HyperlinkButton(child: const Text('Ver transferencias'), onPressed: () => s.navigate.value = 'transfers'),
                child: Column(children: [
                  for (final j in active.take(5))
                    Padding(
                      padding: const EdgeInsets.symmetric(vertical: 6),
                      child: Row(children: [
                        SizedBox(width: 150, child: Text(opLabel(j.op), style: t.typography.bodyStrong)),
                        Expanded(child: JobProgress(j)),
                        IconButton(icon: const Icon(FluentIcons.cancel, size: 12), onPressed: () => s.cancel(j.id)),
                      ]),
                    ),
                ]),
              ),
            ],
            const SizedBox(height: 18),
            LayoutBuilder(builder: (context, c) {
              final two = c.maxWidth > 900;
              final recentCard = SectionCard(
                title: 'Archivos recientes',
                trailing: HyperlinkButton(child: const Text('Ver todo'), onPressed: () => s.navigate.value = 'recent'),
                child: recent.isEmpty
                    ? Text('Los archivos que abras o conviertas aparecerán aquí.', style: TextStyle(color: t.resources.textFillColorSecondary))
                    : Column(children: [
                        for (final r in recent)
                          ListTile(
                            leading: Thumb(r, size: 28),
                            title: Text(p.basename(r), overflow: TextOverflow.ellipsis),
                            subtitle: Text(p.dirname(r), overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 11)),
                            onPressed: () => s.navigate.value = 'explorer:$r',
                          ),
                      ]),
              );
              final convCard = SectionCard(
                title: 'Conversiones recientes',
                trailing: HyperlinkButton(child: const Text('Historial'), onPressed: () => s.navigate.value = 'history'),
                child: conversions.isEmpty
                    ? Text('Todavía no has convertido nada.', style: TextStyle(color: t.resources.textFillColorSecondary))
                    : Column(children: [
                        for (final h in conversions)
                          ListTile(
                            leading: Icon(h['state'] == 'done' ? FluentIcons.completed_solid : FluentIcons.error_badge, color: h['state'] == 'done' ? Colors.green : Colors.red, size: 16),
                            title: Text('${opLabel(h['op'] as String)} · ${h['message']}', overflow: TextOverflow.ellipsis),
                            subtitle: Text(fmtDate(parseDate(h['finished_ms'])), style: const TextStyle(fontSize: 11)),
                            onPressed: () {
                              final outs = (h['outputs'] as List? ?? const []);
                              if (outs.isNotEmpty && !'${outs.first['path']}'.startsWith('cloud:')) revealInFolder('${outs.first['path']}');
                            },
                          ),
                      ]),
              );
              return two
                  ? Row(crossAxisAlignment: CrossAxisAlignment.start, children: [Expanded(child: recentCard), const SizedBox(width: 12), Expanded(child: convCard)])
                  : Column(children: [recentCard, const SizedBox(height: 12), convCard]);
            }),
            if (s.settings.favorites.isNotEmpty) ...[
              const SizedBox(height: 18),
              SectionCard(
                title: 'Favoritos',
                child: Wrap(spacing: 8, runSpacing: 8, children: [
                  for (final f in s.settings.favorites)
                    Button(
                      onPressed: () => s.navigate.value = 'explorer:$f',
                      child: Row(mainAxisSize: MainAxisSize.min, children: [FileIcon(f, dir: FileSystemEntity.isDirectorySync(f), size: 14), const SizedBox(width: 6), Text(p.basename(f).isEmpty ? f : p.basename(f))]),
                    ),
                ]),
              ),
            ],
            const SizedBox(height: 24),
          ],
        );
      },
    );
  }
}

String syncLabel(Map<String, dynamic> pr) {
  if (pr['paused'] == true) return 'En pausa';
  return switch (pr['last_status']) {
    'synced' => 'Sincronizado · ${fmtDate(parseDate(pr['last_sync_ms']))}',
    'syncing' => 'Sincronizando…',
    'conflicts' => 'Conflictos resueltos (copias guardadas)',
    'offline' => 'Sin conexión',
    'error' => 'Error: ${pr['last_error'] ?? ''}',
    'paused' => 'Pausado',
    _ => 'Pendiente',
  };
}

class _SyncDot extends StatelessWidget {
  const _SyncDot({required this.status, required this.paused});
  final String status;
  final bool paused;
  @override
  Widget build(BuildContext context) {
    final c = paused
        ? Colors.grey
        : switch (status) {
            'synced' => Colors.green,
            'syncing' => FluentTheme.of(context).accentColor,
            'conflicts' => Colors.orange,
            'error' || 'offline' => Colors.red,
            _ => Colors.grey,
          };
    return Container(width: 9, height: 9, decoration: BoxDecoration(color: c, shape: BoxShape.circle));
  }
}
