import 'dart:async';
import 'dart:convert';

import 'package:file_selector/file_selector.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/services.dart';

import 'common.dart';

class CloudPage extends StatefulWidget {
  const CloudPage({super.key, required this.state});
  final AppState state;

  /// Files dropped from the OS while Cloud Drive is visible.
  static final dropped = ValueNotifier<List<String>?>(null);

  @override
  State<CloudPage> createState() => _CloudPageState();
}

class _CloudPageState extends State<CloudPage> {
  AppState get s => widget.state;
  String? folder; // null = root
  List<Map<String, dynamic>> path = [];
  List<Map<String, dynamic>>? items;
  Set<String> selected = {};
  String? error;
  String sort = 'name';
  bool desc = false;
  final _search = TextEditingController();
  List<Map<String, dynamic>>? results;
  final _menu = FlyoutController();

  @override
  void initState() {
    super.initState();
    CloudPage.dropped.addListener(_onDrop);
    s.addListener(_onState);
    if (s.loggedIn) _load();
  }

  @override
  void dispose() {
    CloudPage.dropped.removeListener(_onDrop);
    s.removeListener(_onState);
    _menu.dispose();
    _search.dispose();
    super.dispose();
  }

  bool _wasLogged = false;
  int _finished = 0;
  void _onState() {
    if (s.loggedIn && !_wasLogged) _load();
    _wasLogged = s.loggedIn;
    // Refresh the listing when an upload/conversion finishes.
    final done = s.jobs.values.where((j) => j.isFinal && (j.op == 'cloud.upload' || j.op == 'cloud.convert' || j.op == 'cloud.sync')).length;
    if (done != _finished) {
      _finished = done;
      if (s.loggedIn) _load(quiet: true);
    }
  }

  void _onDrop() {
    final paths = CloudPage.dropped.value;
    if (paths == null || paths.isEmpty) return;
    CloudPage.dropped.value = null;
    _uploadPaths(paths);
  }

  Future<void> _load({bool quiet = false}) async {
    if (!quiet) setState(() => error = null);
    try {
      final r = (await s.api('GET', '/nodes?parent=${folder ?? 'root'}&sort=$sort&order=${desc ? 'desc' : 'asc'}') as Map).cast<String, dynamic>();
      if (!mounted) return;
      setState(() {
        items = (r['items'] as List).cast<Map<String, dynamic>>();
        path = (r['path'] as List).cast<Map<String, dynamic>>();
        selected.removeWhere((id) => !items!.any((i) => i['id'] == id));
        error = null;
      });
    } on EngineError catch (e) {
      if (mounted) setState(() => error = e.message);
    }
  }

  void _open(String? id) {
    setState(() {
      folder = id;
      items = null;
      selected = {};
      results = null;
      _search.clear();
    });
    _load();
  }

  List<Map<String, dynamic>> get _sel => (results ?? items ?? []).where((i) => selected.contains(i['id'])).toList();

  Future<void> _uploadPaths(List<String> paths) async {
    if (paths.isEmpty) return;
    await s.run('cloud.upload', paths, {'parent_id': folder ?? 'root', 'on_conflict': 'rename'}, useDefaultDir: false);
    if (mounted) showOk(context, 'Subiendo ${paths.length} elemento(s)', 'Progreso en Transferencias');
  }

  Future<void> _uploadFiles() async => _uploadPaths((await openFiles()).map((f) => f.path).toList());

  Future<void> _uploadFolder() async {
    final d = await getDirectoryPath(confirmButtonText: 'Subir');
    if (d != null) await _uploadPaths([d]);
  }

  Future<void> _download() async {
    final ids = _sel.map((e) => e['id'] as String).toList();
    if (ids.isEmpty) return;
    final dir = await getDirectoryPath(confirmButtonText: 'Descargar aquí');
    if (dir == null) return;
    await s.run('cloud.download', const [], {'node_ids': ids}, outputDir: dir, useDefaultDir: false);
    if (mounted) showOk(context, 'Descarga iniciada', 'Progreso en Transferencias');
  }

  Future<void> _mkdir() async {
    final name = await prompt(context, 'Nueva carpeta en la nube', initial: 'Nueva carpeta', ok: 'Crear');
    if (name == null || name.isEmpty) return;
    try {
      await s.api('POST', '/folders', {'parent_id': folder ?? 'root', 'name': name});
      _load();
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Future<void> _rename(Map<String, dynamic> n) async {
    final name = await prompt(context, 'Cambiar nombre', initial: n['name'] as String, ok: 'Cambiar', selectStem: n['is_dir'] != true);
    if (name == null || name.isEmpty || name == n['name']) return;
    try {
      await s.api('PATCH', '/nodes/${n['id']}', {'name': name});
      _load();
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Future<void> _delete() async {
    final sel = _sel;
    if (sel.isEmpty) return;
    if (!await confirm(context, 'Mover a la papelera', '¿Mover ${sel.length == 1 ? '«${sel.first['name']}»' : '${sel.length} elementos'} a la papelera de Cloud Drive? Podrás restaurarlos durante 30 días.', ok: 'Mover a la papelera')) return;
    for (final n in sel) {
      try {
        await s.api('DELETE', '/nodes/${n['id']}');
      } on EngineError catch (e) {
        if (mounted) showError(context, e.message);
      }
    }
    _load();
    s.refreshCloud();
  }

  Future<void> _favorite(Map<String, dynamic> n) async {
    await s.api('PATCH', '/nodes/${n['id']}', {'favorite': n['favorite'] != true});
    _load(quiet: true);
  }

  Future<void> _moveOrCopy(bool copy) async {
    final sel = _sel;
    if (sel.isEmpty) return;
    final dest = await pickCloudFolder(context, s, title: copy ? 'Copiar a…' : 'Mover a…');
    if (dest == null) return;
    for (final n in sel) {
      try {
        if (copy) {
          await s.api('POST', '/nodes/${n['id']}/copy', {'parent_id': dest.isEmpty ? 'root' : dest});
        } else {
          await s.api('PATCH', '/nodes/${n['id']}', {'parent_id': dest.isEmpty ? 'root' : dest});
        }
      } on EngineError catch (e) {
        if (mounted) showError(context, e.message);
      }
    }
    _load();
    s.refreshCloud();
  }

  Future<void> _syncHere() async {
    final local = await getDirectoryPath(confirmButtonText: 'Sincronizar esta carpeta');
    if (local == null || folder == null) return;
    try {
      await s.call('cloud.sync.add', {'local': local, 'remote_id': folder, 'mode': 'two_way'});
      await s.refreshCloud();
      await s.run('cloud.sync', const [], const {}, useDefaultDir: false);
      if (mounted) showOk(context, 'Sincronización configurada', local);
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Future<void> _searchNow(String q) async {
    if (q.trim().isEmpty) {
      setState(() => results = null);
      return;
    }
    try {
      final r = (await s.api('GET', '/search?q=${Uri.encodeQueryComponent(q.trim())}') as Map);
      if (mounted) setState(() => results = (r['items'] as List).cast<Map<String, dynamic>>());
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  void _menuFor(Offset pos, Map<String, dynamic> n) {
    if (!selected.contains(n['id'])) setState(() => selected = {n['id'] as String});
    final dir = n['is_dir'] == true;
    _menu.showFlyout(
      position: pos,
      builder: (c) => MenuFlyout(items: [
        if (dir) MenuFlyoutItem(leading: const Icon(FluentIcons.open_file), text: const Text('Abrir'), onPressed: () => _open(n['id'] as String)),
        MenuFlyoutItem(leading: const Icon(FluentIcons.cloud_download), text: const Text('Descargar…'), onPressed: _download),
        MenuFlyoutItem(leading: const Icon(FluentIcons.share), text: const Text('Compartir enlace…'), onPressed: () => showShareDialog(context, s, n)),
        if (!dir) MenuFlyoutItem(leading: const Icon(FluentIcons.lightning_bolt), text: const Text('Convertir…'), onPressed: () => showCloudConvertDialog(context, s, n)),
        if (!dir) MenuFlyoutItem(leading: const Icon(FluentIcons.history), text: const Text('Versiones…'), onPressed: () => showVersionsDialog(context, s, n)),
        const MenuFlyoutSeparator(),
        MenuFlyoutItem(leading: const Icon(FluentIcons.rename), text: const Text('Cambiar nombre'), onPressed: () => _rename(n)),
        MenuFlyoutItem(leading: const Icon(FluentIcons.move), text: const Text('Mover a…'), onPressed: () => _moveOrCopy(false)),
        MenuFlyoutItem(leading: const Icon(FluentIcons.copy), text: const Text('Copiar a…'), onPressed: () => _moveOrCopy(true)),
        MenuFlyoutItem(leading: Icon(n['favorite'] == true ? FluentIcons.favorite_star_fill : FluentIcons.favorite_star), text: Text(n['favorite'] == true ? 'Quitar de favoritos' : 'Añadir a favoritos'), onPressed: () => _favorite(n)),
        const MenuFlyoutSeparator(),
        MenuFlyoutItem(leading: const Icon(FluentIcons.delete), text: const Text('Mover a la papelera'), onPressed: _delete),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        if (!s.loggedIn) return AuthView(state: s);
        final t = FluentTheme.of(context);
        final list = results ?? items;
        final one = _sel.length == 1 ? _sel.first : null;
        return FfPage(
          title: 'Cloud Drive',
          subtitle: '${s.user['email'] ?? ''} · ${s.cloudServer.replaceFirst('https://', '')}',
          padded: false,
          commands: [
            CommandBarButton(icon: const Icon(FluentIcons.cloud_upload), label: const Text('Subir archivos'), onPressed: _uploadFiles),
            CommandBarButton(icon: const Icon(FluentIcons.folder_open), label: const Text('Subir carpeta'), onPressed: _uploadFolder),
            CommandBarButton(icon: const Icon(FluentIcons.new_folder), label: const Text('Nueva carpeta'), onPressed: _mkdir),
            CommandBarButton(icon: const Icon(FluentIcons.cloud_download), label: const Text('Descargar'), onPressed: selected.isEmpty ? null : _download),
            CommandBarButton(icon: const Icon(FluentIcons.share), label: const Text('Compartir'), onPressed: one == null ? null : () => showShareDialog(context, s, one)),
            CommandBarButton(icon: const Icon(FluentIcons.delete), label: const Text('Eliminar'), onPressed: selected.isEmpty ? null : _delete),
            CommandBarButton(icon: const Icon(FluentIcons.sync), label: const Text('Sincronizar aquí'), onPressed: folder == null ? null : _syncHere),
          ],
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 0, 24, 8),
              child: Row(children: [
                IconButton(icon: const Icon(FluentIcons.up), onPressed: folder == null ? null : () => _open(path.length >= 2 ? path[path.length - 2]['id'] as String : null)),
                IconButton(icon: const Icon(FluentIcons.refresh), onPressed: _load),
                const SizedBox(width: 6),
                Expanded(
                  child: BreadcrumbBar<String?>(
                    items: [const BreadcrumbItem(label: Text('Cloud Drive'), value: null), for (final c in path) BreadcrumbItem(label: Text('${c['name']}'), value: c['id'] as String)],
                    onItemPressed: (i) => _open(i.value),
                  ),
                ),
                SizedBox(
                  width: 240,
                  child: TextBox(
                    controller: _search,
                    placeholder: 'Buscar en toda la nube',
                    prefix: const Padding(padding: EdgeInsets.only(left: 8), child: Icon(FluentIcons.search, size: 12)),
                    onSubmitted: _searchNow,
                    onChanged: (v) {
                      if (v.isEmpty) setState(() => results = null);
                    },
                  ),
                ),
                const SizedBox(width: 6),
                ComboBox<String>(
                  value: '$sort:$desc',
                  items: const [
                    ComboBoxItem(value: 'name:false', child: Text('Nombre A-Z')),
                    ComboBoxItem(value: 'name:true', child: Text('Nombre Z-A')),
                    ComboBoxItem(value: 'updated:true', child: Text('Más recientes')),
                    ComboBoxItem(value: 'size:true', child: Text('Más grandes')),
                    ComboBoxItem(value: 'type:false', child: Text('Tipo')),
                  ],
                  onChanged: (v) {
                    final parts = v!.split(':');
                    setState(() {
                      sort = parts[0];
                      desc = parts[1] == 'true';
                    });
                    _load();
                  },
                ),
              ]),
            ),
            if (s.cloudError != null) Padding(padding: const EdgeInsets.symmetric(horizontal: 24), child: InfoBar(title: const Text('Sin conexión con la nube'), content: Text(s.cloudError!), severity: InfoBarSeverity.warning)),
            Expanded(
              child: FlyoutTarget(
                controller: _menu,
                child: error != null
                    ? EmptyState(icon: FluentIcons.cloud_not_synced, title: 'No se pudo cargar', body: error, action: Button(onPressed: _load, child: const Text('Reintentar')))
                    : list == null
                        ? const Skeleton()
                        : list.isEmpty
                            ? EmptyState(icon: FluentIcons.cloud_upload, title: results != null ? 'Sin resultados' : 'Carpeta vacía', body: results != null ? null : 'Arrastra archivos aquí o usa «Subir archivos»', action: results != null ? null : FilledButton(onPressed: _uploadFiles, child: const Text('Subir archivos')))
                            : ListView.builder(
                                padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
                                itemExtent: 44,
                                itemCount: list.length,
                                itemBuilder: (context, i) {
                                  final n = list[i];
                                  final dir = n['is_dir'] == true;
                                  final sel = selected.contains(n['id']);
                                  return GestureDetector(
                                    onDoubleTap: () => dir ? _open(n['id'] as String) : showCloudConvertDialog(context, s, n),
                                    onSecondaryTapUp: (d) => _menuFor(d.globalPosition, n),
                                    child: HoverButton(
                                      onPressed: () => setState(() {
                                        final ctrl = HardwareKeyboard.instance.isControlPressed || HardwareKeyboard.instance.isMetaPressed;
                                        if (ctrl) {
                                          sel ? selected.remove(n['id']) : selected.add(n['id'] as String);
                                        } else {
                                          selected = {n['id'] as String};
                                        }
                                      }),
                                      builder: (context, st) => Container(
                                        margin: const EdgeInsets.symmetric(vertical: 2),
                                        padding: const EdgeInsets.symmetric(horizontal: 10),
                                        decoration: BoxDecoration(
                                          color: sel ? t.accentColor.withValues(alpha: 0.18) : (st.isHovered ? t.resources.subtleFillColorSecondary : Colors.transparent),
                                          borderRadius: BorderRadius.circular(6),
                                        ),
                                        child: Row(children: [
                                          FileIcon(n['name'] as String, dir: dir, size: 20),
                                          const SizedBox(width: 12),
                                          Expanded(
                                            child: Column(mainAxisAlignment: MainAxisAlignment.center, crossAxisAlignment: CrossAxisAlignment.start, children: [
                                              Text('${n['name']}', overflow: TextOverflow.ellipsis),
                                              if (results != null) Text('${n['path_text'] ?? ''}', style: TextStyle(fontSize: 11, color: t.resources.textFillColorSecondary)),
                                            ]),
                                          ),
                                          if (n['favorite'] == true) const Padding(padding: EdgeInsets.only(right: 10), child: Icon(FluentIcons.favorite_star_fill, size: 12, color: Color(0xFFF2B01E))),
                                          SizedBox(width: 140, child: Text(fmtDate(parseDate(n['updated_at'])), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary))),
                                          SizedBox(width: 90, child: Text(dir ? '' : fmtBytes(n['size'] as num?), maxLines: 1, overflow: TextOverflow.ellipsis, textAlign: TextAlign.right, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary))),
                                        ]),
                                      ),
                                    ),
                                  );
                                },
                              ),
              ),
            ),
          ]),
        );
      },
    );
  }
}

/// Folder chooser over the cloud tree. Returns '' for the root, null if cancelled.
Future<String?> pickCloudFolder(BuildContext context, AppState s, {String title = 'Elegir carpeta'}) {
  String? current;
  List<Map<String, dynamic>> crumbs = [];
  return showDialog<String>(
    context: context,
    builder: (c) => StatefulBuilder(
      builder: (c, set) => ContentDialog(
        title: Text(title),
        constraints: const BoxConstraints(maxWidth: 520, maxHeight: 560),
        content: FutureBuilder(
          key: ValueKey(current),
          future: s.api('GET', '/nodes?parent=${current ?? 'root'}'),
          builder: (context, snap) {
            if (!snap.hasData) return const SizedBox(height: 120, child: Center(child: ProgressRing()));
            final r = (snap.data as Map);
            crumbs = (r['path'] as List).cast<Map<String, dynamic>>();
            final dirs = (r['items'] as List).cast<Map<String, dynamic>>().where((n) => n['is_dir'] == true).toList();
            return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              BreadcrumbBar<String?>(items: [const BreadcrumbItem(label: Text('Cloud Drive'), value: null), for (final x in crumbs) BreadcrumbItem(label: Text('${x['name']}'), value: x['id'] as String)], onItemPressed: (i) => set(() => current = i.value)),
              const SizedBox(height: 8),
              SizedBox(
                height: 300,
                child: dirs.isEmpty
                    ? const Center(child: Text('Sin subcarpetas'))
                    : ListView(children: [for (final d in dirs) ListTile(leading: const FileIcon('', dir: true), title: Text('${d['name']}'), onPressed: () => set(() => current = d['id'] as String))]),
              ),
            ]);
          },
        ),
        actions: [Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c)), FilledButton(child: const Text('Elegir esta carpeta'), onPressed: () => Navigator.pop(c, current ?? ''))],
      ),
    ),
  );
}

Future<void> showShareDialog(BuildContext context, AppState s, Map<String, dynamic> node) async {
  final pw = TextEditingController();
  int? hours = 168;
  int? maxDl;
  String? url;
  String? qr;
  await showDialog<void>(
    context: context,
    builder: (c) => StatefulBuilder(
      builder: (c, set) => ContentDialog(
        title: Text('Compartir «${node['name']}»'),
        constraints: const BoxConstraints(maxWidth: 520),
        content: url == null
            ? Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                const Text('Los archivos son privados: solo quien tenga el enlace (y la contraseña, si la pones) podrá descargarlos.'),
                const SizedBox(height: 12),
                InfoLabel(label: 'Contraseña (opcional)', child: PasswordBox(controller: pw, placeholder: 'Sin contraseña')),
                const SizedBox(height: 10),
                InfoLabel(
                  label: 'Caducidad',
                  child: ComboBox<int?>(
                    value: hours,
                    isExpanded: true,
                    items: const [ComboBoxItem(value: 1, child: Text('1 hora')), ComboBoxItem(value: 24, child: Text('1 día')), ComboBoxItem(value: 168, child: Text('7 días')), ComboBoxItem(value: 720, child: Text('30 días')), ComboBoxItem(value: null, child: Text('Sin caducidad'))],
                    onChanged: (v) => set(() => hours = v),
                  ),
                ),
                const SizedBox(height: 10),
                InfoLabel(
                  label: 'Límite de descargas',
                  child: ComboBox<int?>(
                    value: maxDl,
                    isExpanded: true,
                    items: const [ComboBoxItem(value: null, child: Text('Sin límite')), ComboBoxItem(value: 1, child: Text('1 descarga')), ComboBoxItem(value: 5, child: Text('5 descargas')), ComboBoxItem(value: 20, child: Text('20 descargas'))],
                    onChanged: (v) => set(() => maxDl = v),
                  ),
                ),
              ])
            : Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                const Text('Enlace creado. Cópialo ahora: por seguridad el servidor solo guarda su huella.'),
                const SizedBox(height: 10),
                Row(children: [Expanded(child: TextBox(controller: TextEditingController(text: url), readOnly: true)), IconButton(icon: const Icon(FluentIcons.copy), onPressed: () => Clipboard.setData(ClipboardData(text: url!)))]),
                if (qr != null) Padding(padding: const EdgeInsets.only(top: 12), child: Center(child: Image.memory(base64Decode(qr!), width: 180, height: 180))),
              ]),
        actions: url == null
            ? [
                Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c)),
                FilledButton(
                  child: const Text('Crear enlace'),
                  onPressed: () async {
                    try {
                      final r = (await s.call('cloud.share', {'node_id': node['id'], 'password': pw.text, 'expires_in_hours': hours, 'max_downloads': maxDl}) as Map);
                      final q = (await s.call('qr', {'text': r['url'], 'size': 360}) as Map);
                      set(() {
                        url = r['url'] as String;
                        qr = q['png_base64'] as String;
                      });
                    } on EngineError catch (e) {
                      if (c.mounted) showError(c, e.message);
                    }
                  },
                ),
              ]
            : [FilledButton(child: const Text('Listo'), onPressed: () => Navigator.pop(c))],
      ),
    ),
  );
}

Future<void> showVersionsDialog(BuildContext context, AppState s, Map<String, dynamic> node) async {
  await showDialog<void>(
    context: context,
    builder: (c) => StatefulBuilder(
      builder: (c, set) => ContentDialog(
        title: Text('Versiones de «${node['name']}»'),
        constraints: const BoxConstraints(maxWidth: 560),
        content: FutureBuilder(
          future: s.api('GET', '/nodes/${node['id']}/versions'),
          builder: (context, snap) {
            if (snap.hasError) return Text('${snap.error}');
            if (!snap.hasData) return const SizedBox(height: 100, child: Center(child: ProgressRing()));
            final vs = ((snap.data as Map)['items'] as List).cast<Map<String, dynamic>>();
            return SizedBox(
              height: 300,
              child: ListView(children: [
                for (final v in vs)
                  ListTile(
                    leading: Icon(v['current'] == true ? FluentIcons.radio_btn_on : FluentIcons.radio_btn_off, size: 14),
                    title: Text('${fmtDate(parseDate(v['created_at']))} · ${fmtBytes(v['size'] as num?)}'),
                    subtitle: Text('${v['device'] ?? ''}${v['current'] == true ? ' · actual' : ''}'),
                    trailing: v['current'] == true
                        ? null
                        : Button(
                            child: const Text('Restaurar'),
                            onPressed: () async {
                              await s.api('POST', '/nodes/${node['id']}/versions/${v['id']}/restore');
                              set(() {});
                            },
                          ),
                  ),
              ]),
            );
          },
        ),
        actions: [FilledButton(child: const Text('Cerrar'), onPressed: () => Navigator.pop(c))],
      ),
    ),
  );
}

/// Convert a cloud file on this device (download → engine → upload/save).
Future<void> showCloudConvertDialog(BuildContext context, AppState s, Map<String, dynamic> node) async {
  final targets = ((await s.call('targets', {'paths': ['/cloud/${node['name']}']}) as Map)['targets'] as List).cast<String>();
  if (!context.mounted) return;
  if (targets.isEmpty) {
    showError(context, 'No hay conversiones disponibles para este tipo de archivo');
    return;
  }
  String to = targets.first;
  String save = 'cloud';
  await showDialog<void>(
    context: context,
    builder: (c) => StatefulBuilder(
      builder: (c, set) => ContentDialog(
        title: Text('Convertir «${node['name']}»'),
        content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          const Text('Se descarga, se convierte en este dispositivo (privado) y se guarda donde elijas.'),
          const SizedBox(height: 12),
          InfoLabel(label: 'Formato de destino', child: ComboBox<String>(value: to, isExpanded: true, items: [for (final x in targets) ComboBoxItem(value: x, child: Text(x.toUpperCase()))], onChanged: (v) => set(() => to = v!))),
          const SizedBox(height: 10),
          InfoLabel(
            label: 'Guardar en',
            child: ComboBox<String>(value: save, isExpanded: true, items: const [ComboBoxItem(value: 'cloud', child: Text('La misma carpeta de la nube')), ComboBoxItem(value: 'local', child: Text('Este dispositivo')), ComboBoxItem(value: 'both', child: Text('Ambos'))], onChanged: (v) => set(() => save = v!)),
          ),
        ]),
        actions: [
          Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c)),
          FilledButton(
            child: const Text('Convertir'),
            onPressed: () async {
              String? dest;
              if (save != 'cloud') {
                dest = await getDirectoryPath(confirmButtonText: 'Guardar aquí');
                if (dest == null) return;
              }
              await s.run('cloud.convert', const [], {'node_id': node['id'], 'to': to, 'save': save, 'dest_dir': dest}, outputDir: dest, useDefaultDir: false);
              if (c.mounted) Navigator.pop(c);
            },
          ),
        ],
      ),
    ),
  );
}

/// Sign in / create account / recover, with the server choice.
class AuthView extends StatefulWidget {
  const AuthView({super.key, required this.state});
  final AppState state;
  @override
  State<AuthView> createState() => _AuthViewState();
}

class _AuthViewState extends State<AuthView> {
  String mode = 'login';
  final email = TextEditingController(), pw = TextEditingController(), pw2 = TextEditingController(), name = TextEditingController(), code = TextEditingController();
  late final server = TextEditingController(text: widget.state.cloudServer);
  bool busy = false;
  List<String>? codes;

  Future<void> _submit() async {
    final s = widget.state;
    setState(() => busy = true);
    try {
      if (mode == 'recover') {
        await s.call('cloud.recover', {'email': email.text.trim(), 'recovery_code': code.text.trim(), 'new_password': pw.text});
        if (mounted) {
          showOk(context, 'Contraseña restablecida', 'Inicia sesión con la nueva contraseña');
          setState(() => mode = 'login');
        }
      } else {
        if (mode == 'register' && pw.text != pw2.text) throw EngineError('Las contraseñas no coinciden');
        final r = await s.login(email.text.trim(), pw.text, server: server.text.trim(), register: mode == 'register', name: name.text.trim());
        final rc = (r['recovery_codes'] as List?)?.cast<String>();
        if (rc != null && mounted) {
          await showDialog<void>(
            context: context,
            builder: (c) => ContentDialog(
              title: const Text('Guarda tus códigos de recuperación'),
              content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                const Text('Si olvidas la contraseña, cada código permite restablecerla una vez. Solo se muestran ahora.'),
                const SizedBox(height: 12),
                SelectableText(rc.join('\n'), style: const TextStyle(fontFamily: 'monospace', fontSize: 15)),
              ]),
              actions: [Button(child: const Text('Copiar'), onPressed: () => Clipboard.setData(ClipboardData(text: rc.join('\n')))), FilledButton(child: const Text('Los he guardado'), onPressed: () => Navigator.pop(c))],
            ),
          );
        }
      }
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    return ScaffoldPage(
      content: Center(
        child: SingleChildScrollView(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 440),
            child: Card(
              padding: const EdgeInsets.all(28),
              borderRadius: BorderRadius.circular(12),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
                Icon(FluentIcons.cloud, size: 40, color: t.accentColor),
                const SizedBox(height: 10),
                Text(switch (mode) { 'register' => 'Crear cuenta en FileForge Cloud', 'recover' => 'Recuperar la cuenta', _ => 'Iniciar sesión en FileForge Cloud' }, style: t.typography.subtitle, textAlign: TextAlign.center),
                const SizedBox(height: 4),
                Text('Tu nube privada: archivos privados por defecto, sincronización entre dispositivos y enlaces seguros.', textAlign: TextAlign.center, style: TextStyle(color: t.resources.textFillColorSecondary, fontSize: 12)),
                const SizedBox(height: 18),
                if (mode == 'register') ...[InfoLabel(label: 'Nombre', child: TextBox(controller: name, placeholder: 'Tu nombre')), const SizedBox(height: 10)],
                InfoLabel(label: 'Correo', child: TextBox(controller: email, placeholder: 'tu@correo.com', keyboardType: TextInputType.emailAddress, autofocus: true)),
                const SizedBox(height: 10),
                if (mode == 'recover') ...[InfoLabel(label: 'Código de recuperación', child: TextBox(controller: code, placeholder: 'XXXX-XXXX')), const SizedBox(height: 10)],
                InfoLabel(label: mode == 'recover' ? 'Nueva contraseña' : 'Contraseña', child: PasswordBox(controller: pw, placeholder: mode == 'login' ? '' : 'Mínimo 10 caracteres', onSubmitted: mode == 'login' ? (_) => _submit() : null)),
                if (mode == 'register') ...[const SizedBox(height: 10), InfoLabel(label: 'Repite la contraseña', child: PasswordBox(controller: pw2))],
                const SizedBox(height: 10),
                Expander(header: const Text('Servidor'), content: TextBox(controller: server, placeholder: 'https://fileforge-cloud.fly.dev')),
                const SizedBox(height: 18),
                FilledButton(onPressed: busy ? null : _submit, child: busy ? const SizedBox(height: 16, width: 16, child: ProgressRing(strokeWidth: 2)) : Text(switch (mode) { 'register' => 'Crear cuenta', 'recover' => 'Restablecer contraseña', _ => 'Iniciar sesión' })),
                const SizedBox(height: 10),
                Wrap(alignment: WrapAlignment.center, children: [
                  if (mode != 'login') HyperlinkButton(child: const Text('Ya tengo cuenta'), onPressed: () => setState(() => mode = 'login')),
                  if (mode != 'register') HyperlinkButton(child: const Text('Crear una cuenta'), onPressed: () => setState(() => mode = 'register')),
                  if (mode != 'recover') HyperlinkButton(child: const Text('Olvidé la contraseña'), onPressed: () => setState(() => mode = 'recover')),
                ]),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}
