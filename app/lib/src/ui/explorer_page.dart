import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;

import 'common.dart';
import 'dialogs.dart';

/// One directory entry (listed off the UI thread).
class Entry {
  Entry(this.path, this.name, this.isDir, this.size, this.modified, this.hidden, this.isLink);
  final String path, name;
  final bool isDir, hidden, isLink;
  final int size;
  final DateTime? modified;
  String get ext => isDir ? '' : p.extension(name).replaceFirst('.', '').toLowerCase();
}

Future<List<Entry>> listDir(String dir) => Isolate.run(() {
      final out = <Entry>[];
      for (final e in Directory(dir).listSync(followLinks: false)) {
        try {
          final link = e is Link;
          final st = link ? FileStat.statSync(e.path) : e.statSync();
          final name = p.basename(e.path);
          final isDir = st.type == FileSystemEntityType.directory;
          out.add(Entry(e.path, name, isDir, isDir ? 0 : st.size, st.modified, name.startsWith('.'), link));
        } catch (_) {}
      }
      return out;
    });

/// Places for the side column: user folders and drives/volumes.
List<(String, String, IconData)> userPlaces() {
  final home = Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'] ?? '/';
  final names = Platform.isWindows
      ? [('Escritorio', 'Desktop'), ('Documentos', 'Documents'), ('Descargas', 'Downloads'), ('Imágenes', 'Pictures'), ('Música', 'Music'), ('Vídeos', 'Videos')]
      : [('Escritorio', 'Escritorio|Desktop'), ('Documentos', 'Documentos|Documents'), ('Descargas', 'Descargas|Downloads'), ('Imágenes', 'Imágenes|Pictures'), ('Música', 'Música|Music'), ('Vídeos', 'Vídeos|Videos')];
  final icons = [FluentIcons.desktop_flow, FluentIcons.documentation, FluentIcons.download, FluentIcons.photo2, FluentIcons.music_note, FluentIcons.video];
  final out = <(String, String, IconData)>[('Carpeta personal', home, FluentIcons.home)];
  for (var i = 0; i < names.length; i++) {
    for (final cand in names[i].$2.split('|')) {
      final d = p.join(home, cand);
      if (Directory(d).existsSync()) {
        out.add((names[i].$1, d, icons[i]));
        break;
      }
    }
  }
  return out;
}

List<(String, String)> drives() {
  if (Platform.isWindows) {
    return [for (var c = 65; c <= 90; c++) if (Directory('${String.fromCharCode(c)}:\\').existsSync()) ('Disco ${String.fromCharCode(c)}:', '${String.fromCharCode(c)}:\\')];
  }
  if (Platform.isMacOS) {
    return [('Macintosh HD', '/'), for (final d in (Directory('/Volumes').existsSync() ? Directory('/Volumes').listSync() : <FileSystemEntity>[])) (p.basename(d.path), d.path)];
  }
  final out = <(String, String)>[('Sistema de archivos', '/')];
  try {
    for (final line in File('/proc/mounts').readAsLinesSync()) {
      final f = line.split(' ');
      if (f.length > 2 && (f[1].startsWith('/media/') || f[1].startsWith('/run/media/') || f[1].startsWith('/mnt/'))) {
        out.add((p.basename(f[1].replaceAll(r'\040', ' ')), f[1].replaceAll(r'\040', ' ')));
      }
    }
  } catch (_) {}
  return out;
}

/// App-wide clipboard for files (cut/copy/paste between panes and tabs).
class FileClipboard {
  static List<String> paths = [];
  static bool cut = false;
  static void set(List<String> p, {required bool cut}) {
    paths = p;
    FileClipboard.cut = cut;
  }
}

class ExplorerPage extends StatefulWidget {
  const ExplorerPage({super.key, required this.state});
  final AppState state;
  @override
  State<ExplorerPage> createState() => ExplorerPageState();
}

class _TabData {
  _TabData(String path) : left = PaneModel(path), right = PaneModel(path);
  final PaneModel left, right;
  bool dual = false;
  bool rightActive = false;
  PaneModel get active => dual && rightActive ? right : left;
}

class ExplorerPageState extends State<ExplorerPage> {
  final tabs = <_TabData>[];
  int current = 0;
  bool showPlaces = true;
  bool showPreview = true;
  bool _previewFits = true;

  AppState get s => widget.state;

  @override
  void initState() {
    super.initState();
    tabs.add(_TabData(userPlaces().first.$2));
  }

  void openPath(String path) {
    final dir = FileSystemEntity.isDirectorySync(path) ? path : p.dirname(path);
    setState(() => tabs[current].active.go(dir));
    if (!FileSystemEntity.isDirectorySync(path)) tabs[current].active.selected = {path};
  }

  void dropFromOs(List<String> paths) => _paneKey(tabs[current].active).currentState?.copyInto(paths, move: false);

  final _keys = <PaneModel, GlobalKey<FilePaneState>>{};
  GlobalKey<FilePaneState> _paneKey(PaneModel m) => _keys.putIfAbsent(m, () => GlobalKey<FilePaneState>());

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final width = MediaQuery.sizeOf(context).width;
    final wide = width > 1050;
    _previewFits = width > 1380;
    final tab = tabs[current];
    return ScaffoldPage(
      padding: EdgeInsets.zero,
      content: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        // Tab strip (Windows 11 Explorer style).
        Container(
          height: 38,
          padding: const EdgeInsets.only(left: 8, top: 4),
          child: Row(children: [
            Flexible(
              child: ListView(scrollDirection: Axis.horizontal, children: [
                for (var i = 0; i < tabs.length; i++) _tabChip(i, t),
              ]),
            ),
            IconButton(icon: const Icon(FluentIcons.add, size: 12), onPressed: () => setState(() {
                  tabs.add(_TabData(tabs[current].active.path));
                  current = tabs.length - 1;
                })),
          ]),
        ),
        Expanded(
          child: Container(
            decoration: BoxDecoration(color: t.resources.layerFillColorDefault, border: Border(top: BorderSide(color: t.resources.dividerStrokeColorDefault))),
            child: KeyedSubtree(key: ObjectKey(tab), child: _tabBody(tab, t, wide)),
          ),
        ),
      ]),
    );
  }

  Widget _tabChip(int i, FluentThemeData t) {
    final sel = i == current;
    final path = tabs[i].active.path;
    final name = p.basename(path).isEmpty ? path : p.basename(path);
    return HoverButton(
      onPressed: () => setState(() => current = i),
      builder: (context, st) => Container(
        constraints: const BoxConstraints(minWidth: 120, maxWidth: 220),
        margin: const EdgeInsets.only(right: 2),
        padding: const EdgeInsets.only(left: 12, right: 4),
        decoration: BoxDecoration(
          color: sel ? t.resources.layerFillColorDefault : (st.isHovered ? t.resources.subtleFillColorSecondary : Colors.transparent),
          borderRadius: const BorderRadius.vertical(top: Radius.circular(8)),
          border: sel ? Border(top: BorderSide(color: t.resources.dividerStrokeColorDefault), left: BorderSide(color: t.resources.dividerStrokeColorDefault), right: BorderSide(color: t.resources.dividerStrokeColorDefault)) : null,
        ),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          const Icon(FluentIcons.fabric_folder_fill, color: Color(0xFFF2C14E), size: 14),
          const SizedBox(width: 8),
          Flexible(child: Text(name, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: sel ? FontWeight.w600 : FontWeight.normal))),
          const SizedBox(width: 4),
          if (tabs.length > 1)
            IconButton(
              icon: const Icon(FluentIcons.chrome_close, size: 8),
              onPressed: () => setState(() {
                tabs.removeAt(i);
                current = current >= tabs.length ? tabs.length - 1 : (i < current ? current - 1 : current);
              }),
            )
          else
            const SizedBox(width: 8),
        ]),
      ),
    );
  }

  Widget _tabBody(_TabData tab, FluentThemeData t, bool wide) {
    Widget pane(PaneModel m, bool right) => FilePane(
          key: _paneKey(m),
          state: s,
          model: m,
          active: !tab.dual || tab.rightActive == right,
          onFocus: () => setState(() => tab.rightActive = right),
          other: tab.dual ? (right ? tab.left : tab.right) : null,
          dual: tab.dual,
          onToggleDual: () => setState(() => tab.dual = !tab.dual),
          onTogglePreview: () => setState(() => showPreview = !showPreview),
          onTogglePlaces: () => setState(() => showPlaces = !showPlaces),
          onChanged: () => setState(() {}),
        );
    return Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (showPlaces && wide) SizedBox(width: 210, child: _Places(state: s, onOpen: (path) => setState(() => tab.active.go(path)), current: tab.active.path)),
      if (showPlaces && wide) Divider(direction: Axis.vertical, style: DividerThemeData(decoration: BoxDecoration(color: t.resources.dividerStrokeColorDefault))),
      Expanded(child: pane(tab.left, false)),
      if (tab.dual) ...[Divider(direction: Axis.vertical, style: DividerThemeData(decoration: BoxDecoration(color: t.resources.dividerStrokeColorDefault))), Expanded(child: pane(tab.right, true))],
      if (showPreview && !tab.dual && _previewFits) SizedBox(width: 280, child: PreviewPanel(state: s, model: tab.active)),
    ]);
  }
}

class _Places extends StatelessWidget {
  const _Places({required this.state, required this.onOpen, required this.current});
  final AppState state;
  final void Function(String) onOpen;
  final String current;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    Widget head(String s) => Padding(padding: const EdgeInsets.fromLTRB(14, 14, 8, 4), child: Text(s, style: t.typography.caption?.copyWith(color: t.resources.textFillColorSecondary, fontWeight: FontWeight.w600)));
    Widget item(String label, String path, IconData icon, {Color? color}) => ListTile.selectable(
          selected: current == path,
          leading: Icon(icon, size: 16, color: color),
          title: Text(label, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 13)),
          onPressed: () => onOpen(path),
        );
    return ListenableBuilder(
      listenable: state,
      builder: (context, _) => ListView(padding: const EdgeInsets.only(bottom: 12), children: [
        head('ACCESO RÁPIDO'),
        for (final pl in userPlaces()) item(pl.$1, pl.$2, pl.$3, color: t.accentColor),
        if (state.settings.favorites.isNotEmpty) head('FAVORITOS'),
        for (final f in state.settings.favorites) item(p.basename(f).isEmpty ? f : p.basename(f), f, FileSystemEntity.isDirectorySync(f) ? FluentIcons.favorite_star_fill : iconFor(f), color: const Color(0xFFF2B01E)),
        head('UNIDADES'),
        for (final d in drives()) item(d.$1, d.$2, FluentIcons.hard_drive),
      ]),
    );
  }
}

/// State of one pane: current folder, history, selection, filter.
class PaneModel {
  PaneModel(this.path);
  String path;
  final back = <String>[];
  final forward = <String>[];
  Set<String> selected = {};
  String filter = '';

  void go(String dir) {
    if (dir == path) return;
    back.add(path);
    forward.clear();
    path = dir;
    selected = {};
    filter = '';
  }
}

class FilePane extends StatefulWidget {
  const FilePane({
    super.key,
    required this.state,
    required this.model,
    required this.active,
    required this.onFocus,
    required this.dual,
    required this.onToggleDual,
    required this.onTogglePreview,
    required this.onTogglePlaces,
    required this.onChanged,
    this.other,
  });
  final AppState state;
  final PaneModel model;
  final PaneModel? other;
  final bool active, dual;
  final VoidCallback onFocus, onToggleDual, onTogglePreview, onTogglePlaces, onChanged;
  @override
  State<FilePane> createState() => FilePaneState();
}

class FilePaneState extends State<FilePane> {
  List<Entry>? entries;
  String? error;
  StreamSubscription<FileSystemEvent>? _watch;
  Timer? _debounce;
  String? _loaded;
  int? _anchor;
  final _focus = FocusNode();
  final _menu = FlyoutController();
  final _search = TextEditingController();
  List<Entry>? _deep; // recursive search results
  bool _deepRunning = false;

  AppState get s => widget.state;
  PaneModel get m => widget.model;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(covariant FilePane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_loaded != m.path) _load();
  }

  @override
  void dispose() {
    _watch?.cancel();
    _debounce?.cancel();
    _focus.dispose();
    _menu.dispose();
    _search.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final path = m.path;
    _loaded = path;
    _watch?.cancel();
    setState(() {
      error = null;
      _deep = null;
    });
    try {
      final list = await listDir(path);
      if (!mounted || _loaded != path) return;
      setState(() => entries = list);
      try {
        _watch = Directory(path).watch().listen((_) {
          _debounce?.cancel();
          _debounce = Timer(const Duration(milliseconds: 350), () => _refresh());
        });
      } catch (_) {}
    } catch (e) {
      if (!mounted) return;
      setState(() {
        entries = [];
        error = e is FileSystemException ? (e.osError?.message ?? e.message) : '$e';
      });
    }
  }

  Future<void> _refresh() async {
    if (!mounted) return;
    try {
      final list = await listDir(m.path);
      if (mounted) setState(() => entries = list);
    } catch (_) {}
  }

  void _go(String dir) {
    m.go(dir);
    _search.clear();
    widget.onChanged();
    _load();
  }

  void _up() {
    final parent = p.dirname(m.path);
    if (parent != m.path) _go(parent);
  }

  List<Entry> get visible {
    var list = (_deep ?? entries ?? []).where((e) => s.settings.showHidden || !e.hidden).toList();
    if (m.filter.isNotEmpty && _deep == null) list = list.where((e) => e.name.toLowerCase().contains(m.filter.toLowerCase())).toList();
    final by = s.settings.sortBy;
    int cmp(Entry a, Entry b) {
      if (a.isDir != b.isDir) return a.isDir ? -1 : 1;
      final r = switch (by) {
        'size' => a.size.compareTo(b.size),
        'date' => (a.modified ?? DateTime(0)).compareTo(b.modified ?? DateTime(0)),
        'type' => a.ext.compareTo(b.ext),
        _ => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
      };
      return s.settings.sortDesc ? -r : r;
    }

    list.sort(cmp);
    return list;
  }

  List<String> get selection => m.selected.toList();

  void _tap(List<Entry> list, int i) {
    widget.onFocus();
    _focus.requestFocus();
    final keys = HardwareKeyboard.instance;
    final path = list[i].path;
    setState(() {
      if (keys.isShiftPressed && _anchor != null) {
        final a = _anchor!.clamp(0, list.length - 1), b = i;
        m.selected = {for (var k = a < b ? a : b; k <= (a < b ? b : a); k++) list[k].path};
      } else if (keys.isControlPressed || keys.isMetaPressed) {
        m.selected.contains(path) ? m.selected.remove(path) : m.selected.add(path);
        _anchor = i;
      } else {
        m.selected = {path};
        _anchor = i;
      }
    });
    widget.onChanged();
  }

  void _open(Entry e) {
    if (e.isDir) {
      _go(e.path);
    } else {
      s.touchRecent([e.path]);
      openWithSystem(e.path);
    }
  }

  // ---- operations ------------------------------------------------------------------

  Future<void> copyInto(List<String> paths, {required bool move, String? dest}) async {
    final target = dest ?? m.path;
    final src = paths.where((x) => p.dirname(x) != target || !move).toList();
    if (src.isEmpty) return;
    try {
      final id = await s.run(move ? 'fs.move' : 'fs.copy', src, {'conflict': 'rename'}, outputDir: target, useDefaultDir: false);
      final j = await s.wait(id);
      if (!mounted) return;
      if (j.errors.isNotEmpty) showError(context, j.errors.first['error'] ?? j.message, move ? 'Error al mover' : 'Error al copiar');
      _refresh();
    } catch (e) {
      if (mounted) showError(context, e);
    }
  }

  Future<void> _paste() async {
    if (FileClipboard.paths.isEmpty) return;
    final paths = List.of(FileClipboard.paths);
    final cut = FileClipboard.cut;
    if (cut) FileClipboard.paths = [];
    await copyInto(paths, move: cut);
  }

  Future<void> _delete({bool permanent = false}) async {
    final sel = selection;
    if (sel.isEmpty) return;
    final what = sel.length == 1 ? '«${p.basename(sel.first)}»' : '${sel.length} elementos';
    if (permanent || s.settings.confirmDelete) {
      final ok = await confirm(context, permanent ? 'Eliminar permanentemente' : 'Enviar a la papelera', permanent ? '¿Eliminar $what de forma definitiva? No se podrá recuperar.' : '¿Mover $what a la papelera del sistema?', ok: permanent ? 'Eliminar' : 'Mover a la papelera', danger: permanent);
      if (!ok) return;
    }
    final id = await s.run('fs.delete', sel, {'permanent': permanent}, useDefaultDir: false);
    final j = await s.wait(id);
    if (!mounted) return;
    if (j.errors.isNotEmpty) showError(context, j.errors.first['error']);
    m.selected = {};
    _refresh();
  }

  Future<void> _rename() async {
    final sel = selection;
    if (sel.length != 1) return;
    final old = sel.first;
    final name = await prompt(context, 'Cambiar nombre', initial: p.basename(old), ok: 'Cambiar nombre', selectStem: !FileSystemEntity.isDirectorySync(old));
    if (name == null || name.isEmpty || name == p.basename(old)) return;
    if (name.contains('/') || name.contains('\\')) {
      if (mounted) showError(context, 'El nombre no puede contener / ni \\');
      return;
    }
    final dest = p.join(p.dirname(old), name);
    if (FileSystemEntity.typeSync(dest) != FileSystemEntityType.notFound) {
      if (mounted) showError(context, 'Ya existe «$name»');
      return;
    }
    try {
      await (FileSystemEntity.isDirectorySync(old) ? Directory(old).rename(dest) : File(old).rename(dest));
      m.selected = {dest};
      _refresh();
    } catch (e) {
      if (mounted) showError(context, e);
    }
  }

  Future<void> _newFolder() async {
    final name = await prompt(context, 'Nueva carpeta', initial: 'Nueva carpeta', ok: 'Crear');
    if (name == null || name.isEmpty) return;
    final d = Directory(p.join(m.path, name));
    if (d.existsSync()) {
      if (mounted) showError(context, 'Ya existe «$name»');
      return;
    }
    try {
      await d.create();
      m.selected = {d.path};
      _refresh();
    } catch (e) {
      if (mounted) showError(context, e);
    }
  }

  Future<void> _newTextFile() async {
    final name = await prompt(context, 'Nuevo documento de texto', initial: 'Nuevo documento.txt', ok: 'Crear', selectStem: true);
    if (name == null || name.isEmpty) return;
    final f = File(p.join(m.path, name));
    if (f.existsSync()) {
      if (mounted) showError(context, 'Ya existe «$name»');
      return;
    }
    await f.writeAsString('');
    _refresh();
  }

  Future<void> _compress(String format) async {
    final sel = selection;
    if (sel.isEmpty) return;
    final id = await s.run('archive.create', sel, {'format': format}, outputDir: m.path, useDefaultDir: false);
    final j = await s.wait(id);
    if (!mounted) return;
    j.state == 'done' ? showOk(context, 'Archivo creado', p.basename(j.outputs.first['path'] as String)) : showError(context, j.message);
    _refresh();
  }

  Future<void> _extract() async {
    final sel = selection;
    final id = await s.run('archive.extract', sel, {}, outputDir: m.path, useDefaultDir: false);
    final j = await s.wait(id);
    if (!mounted) return;
    j.state == 'done' ? showOk(context, 'Extraído', j.message) : showError(context, j.errors.isNotEmpty ? j.errors.first['error'] : j.message);
    _refresh();
  }

  Future<void> _upload() async {
    if (!s.loggedIn) {
      showError(context, 'Inicia sesión en Cloud Drive (Configuración → Cuenta)', 'Sin sesión');
      return;
    }
    await s.run('cloud.upload', selection, {'parent_id': 'root', 'on_conflict': 'rename'}, useDefaultDir: false);
    if (mounted) showOk(context, 'Subida iniciada', 'Sigue el progreso en Transferencias');
  }

  KeyEventResult _key(FocusNode n, KeyEvent e) {
    if (e is! KeyDownEvent) return KeyEventResult.ignored;
    final ctrl = HardwareKeyboard.instance.isControlPressed || HardwareKeyboard.instance.isMetaPressed;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    final list = visible;
    switch (e.logicalKey) {
      case LogicalKeyboardKey.delete:
        _delete(permanent: shift);
      case LogicalKeyboardKey.f2:
        _rename();
      case LogicalKeyboardKey.f5:
        _refresh();
      case LogicalKeyboardKey.backspace:
        _up();
      case LogicalKeyboardKey.enter:
        if (m.selected.length == 1) {
          final en = list.where((x) => x.path == m.selected.first);
          if (en.isNotEmpty) _open(en.first);
        }
      case LogicalKeyboardKey.keyA when ctrl:
        setState(() => m.selected = list.map((x) => x.path).toSet());
      case LogicalKeyboardKey.keyC when ctrl:
        FileClipboard.paths = selection;
        FileClipboard.cut = false;
      case LogicalKeyboardKey.keyX when ctrl:
        FileClipboard.paths = selection;
        FileClipboard.cut = true;
      case LogicalKeyboardKey.keyV when ctrl:
        _paste();
      case LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowUp:
        if (list.isEmpty) break;
        final cur = list.indexWhere((x) => m.selected.contains(x.path));
        final next = (cur + (e.logicalKey == LogicalKeyboardKey.arrowDown ? 1 : -1)).clamp(0, list.length - 1);
        setState(() => m.selected = {list[next].path});
        _anchor = next;
        widget.onChanged();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Future<void> _deepSearch() async {
    final q = _search.text.trim().toLowerCase();
    if (q.isEmpty) return;
    setState(() => _deepRunning = true);
    final root = m.path, hidden = s.settings.showHidden;
    final res = await Isolate.run(() {
      final out = <Entry>[];
      try {
        for (final e in Directory(root).listSync(recursive: true, followLinks: false)) {
          final name = p.basename(e.path);
          if (!hidden && e.path.split(Platform.pathSeparator).any((seg) => seg.startsWith('.') && seg.length > 1)) continue;
          if (name.toLowerCase().contains(q)) {
            final st = e.statSync();
            out.add(Entry(e.path, name, st.type == FileSystemEntityType.directory, st.size, st.modified, name.startsWith('.'), false));
            if (out.length >= 2000) break;
          }
        }
      } catch (_) {}
      return out;
    });
    if (mounted) {
      setState(() {
        _deep = res;
        _deepRunning = false;
      });
    }
  }

  void _showMenu(Offset pos, Entry? e) {
    if (e != null && !m.selected.contains(e.path)) {
      setState(() => m.selected = {e.path});
      widget.onChanged();
    }
    final sel = selection;
    final one = sel.length == 1;
    final isArchive = sel.isNotEmpty && sel.every((x) => kindOf(x) == 'archive');
    _menu.showFlyout(
      position: pos,
      barrierDismissible: true,
      dismissOnPointerMoveAway: false,
      builder: (c) => MenuFlyout(items: [
        if (e != null) ...[
          MenuFlyoutItem(leading: const Icon(FluentIcons.open_file), text: const Text('Abrir'), onPressed: () => _open(e)),
          if (!e.isDir) MenuFlyoutItem(leading: const Icon(FluentIcons.folder_open), text: const Text('Mostrar en el gestor del sistema'), onPressed: () => revealInFolder(e.path)),
          const MenuFlyoutSeparator(),
          MenuFlyoutItem(leading: const Icon(FluentIcons.cut), text: const Text('Cortar'), trailing: const Text('Ctrl+X'), onPressed: () => FileClipboard.set(sel, cut: true)),
          MenuFlyoutItem(leading: const Icon(FluentIcons.copy), text: const Text('Copiar'), trailing: const Text('Ctrl+C'), onPressed: () => FileClipboard.set(sel, cut: false)),
        ],
        if (FileClipboard.paths.isNotEmpty) MenuFlyoutItem(leading: const Icon(FluentIcons.paste), text: Text('Pegar (${FileClipboard.paths.length})'), trailing: const Text('Ctrl+V'), onPressed: _paste),
        if (widget.other != null && sel.isNotEmpty) ...[
          MenuFlyoutItem(leading: const Icon(FluentIcons.double_column), text: const Text('Copiar al otro panel'), onPressed: () => copyInto(sel, move: false, dest: widget.other!.path)),
          MenuFlyoutItem(leading: const Icon(FluentIcons.double_column), text: const Text('Mover al otro panel'), onPressed: () => copyInto(sel, move: true, dest: widget.other!.path)),
        ],
        if (e != null) ...[
          if (one) MenuFlyoutItem(leading: const Icon(FluentIcons.rename), text: const Text('Cambiar nombre'), trailing: const Text('F2'), onPressed: _rename),
          MenuFlyoutItem(leading: const Icon(FluentIcons.delete), text: const Text('Enviar a la papelera'), trailing: const Text('Supr'), onPressed: _delete),
          MenuFlyoutItem(leading: Icon(FluentIcons.blocked2, color: Colors.red), text: const Text('Eliminar permanentemente'), trailing: const Text('Mayús+Supr'), onPressed: () => _delete(permanent: true)),
          const MenuFlyoutSeparator(),
          MenuFlyoutItem(leading: const Icon(FluentIcons.lightning_bolt), text: const Text('Convertir…'), onPressed: () {
            s.addFiles(sel);
          }),
          MenuFlyoutSubItem(leading: const Icon(FluentIcons.archive), text: const Text('Comprimir'), items: (_) => [
                for (final f in ['zip', '7z', 'tar.gz', 'tar.xz']) MenuFlyoutItem(text: Text(f.toUpperCase()), onPressed: () => _compress(f)),
              ]),
          if (isArchive) MenuFlyoutItem(leading: const Icon(FluentIcons.open_in_new_window), text: const Text('Extraer aquí'), onPressed: _extract),
          MenuFlyoutItem(leading: const Icon(FluentIcons.cloud_upload), text: const Text('Subir a Cloud Drive'), onPressed: _upload),
          if (one && !e.isDir) MenuFlyoutItem(leading: const Icon(FluentIcons.number_symbol), text: const Text('Calcular hashes'), onPressed: () => showHashDialog(context, s, e.path)),
          MenuFlyoutItem(
            leading: Icon(s.isFavorite(e.path) ? FluentIcons.favorite_star_fill : FluentIcons.favorite_star),
            text: Text(s.isFavorite(e.path) ? 'Quitar de favoritos' : 'Añadir a favoritos'),
            onPressed: () => s.toggleFavorite(e.path),
          ),
          MenuFlyoutItem(leading: const Icon(FluentIcons.copy), text: const Text('Copiar ruta'), onPressed: () => Clipboard.setData(ClipboardData(text: sel.join('\n')))),
          const MenuFlyoutSeparator(),
          MenuFlyoutItem(leading: const Icon(FluentIcons.info), text: const Text('Propiedades'), onPressed: () => showPropertiesDialog(context, s, e.path)),
        ] else ...[
          MenuFlyoutItem(leading: const Icon(FluentIcons.new_folder), text: const Text('Nueva carpeta'), onPressed: _newFolder),
          MenuFlyoutItem(leading: const Icon(FluentIcons.text_document), text: const Text('Nuevo documento de texto'), onPressed: _newTextFile),
          MenuFlyoutItem(leading: const Icon(FluentIcons.refresh), text: const Text('Actualizar'), trailing: const Text('F5'), onPressed: _refresh),
          MenuFlyoutItem(leading: const Icon(FluentIcons.info), text: const Text('Propiedades de la carpeta'), onPressed: () => showPropertiesDialog(context, s, m.path)),
        ],
      ]),
    );
  }

  // ---- UI ---------------------------------------------------------------------------

  List<BreadcrumbItem<String>> _crumbs() {
    final out = <BreadcrumbItem<String>>[];
    var cur = m.path;
    while (true) {
      final name = p.basename(cur);
      out.insert(0, BreadcrumbItem(label: Text(name.isEmpty ? (Platform.isWindows ? cur : 'Raíz') : name), value: cur));
      final parent = p.dirname(cur);
      if (parent == cur) break;
      cur = parent;
    }
    return out;
  }

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final list = visible;
    final view = s.settings.viewMode;
    final selSize = list.where((e) => m.selected.contains(e.path) && !e.isDir).fold<int>(0, (a, e) => a + e.size);
    final fsJobs = s.jobs.values.where((j) => j.op.startsWith('fs.') && !j.isFinal).toList();
    return Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      child: GestureDetector(
        onTap: widget.onFocus,
        behavior: HitTestBehavior.translucent,
        child: Container(
          decoration: BoxDecoration(border: widget.dual && widget.active ? Border(top: BorderSide(color: t.accentColor, width: 2)) : null),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            // Navigation row
            Padding(
              padding: const EdgeInsets.fromLTRB(8, 8, 8, 4),
              child: Row(children: [
                IconButton(icon: const Icon(FluentIcons.back), onPressed: m.back.isEmpty ? null : () => setState(() {
                      m.forward.add(m.path);
                      m.path = m.back.removeLast();
                      m.selected = {};
                      _load();
                      widget.onChanged();
                    })),
                IconButton(icon: const Icon(FluentIcons.forward), onPressed: m.forward.isEmpty ? null : () => setState(() {
                      m.back.add(m.path);
                      m.path = m.forward.removeLast();
                      m.selected = {};
                      _load();
                      widget.onChanged();
                    })),
                IconButton(icon: const Icon(FluentIcons.up), onPressed: p.dirname(m.path) == m.path ? null : _up),
                IconButton(icon: const Icon(FluentIcons.refresh), onPressed: _refresh),
                const SizedBox(width: 6),
                Expanded(
                  child: Container(
                    height: 32,
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    decoration: BoxDecoration(color: t.resources.controlFillColorDefault, borderRadius: BorderRadius.circular(6), border: Border.all(color: t.resources.controlStrokeColorDefault)),
                    child: Align(alignment: Alignment.centerLeft, child: BreadcrumbBar<String>(items: _crumbs(), onItemPressed: (i) => _go(i.value))),
                  ),
                ),
                const SizedBox(width: 6),
                SizedBox(
                  width: 180,
                  child: TextBox(
                    controller: _search,
                    placeholder: 'Buscar en ${p.basename(m.path).isEmpty ? m.path : p.basename(m.path)}',
                    prefix: const Padding(padding: EdgeInsets.only(left: 8), child: Icon(FluentIcons.search, size: 12)),
                    suffix: _deepRunning
                        ? const Padding(padding: EdgeInsets.all(6), child: SizedBox(width: 14, height: 14, child: ProgressRing(strokeWidth: 2)))
                        : IconButton(icon: const Icon(FluentIcons.filter, size: 12), onPressed: _deepSearch),
                    onChanged: (v) => setState(() {
                      m.filter = v;
                      _deep = null;
                    }),
                    onSubmitted: (_) => _deepSearch(),
                  ),
                ),
              ]),
            ),
            // Command bar
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8),
              child: CommandBar(
                overflowBehavior: CommandBarOverflowBehavior.dynamicOverflow,
                primaryItems: [
                  CommandBarButton(icon: const Icon(FluentIcons.new_folder), label: const Text('Nueva carpeta'), onPressed: _newFolder),
                  const CommandBarSeparator(),
                  CommandBarButton(icon: const Icon(FluentIcons.cut), label: const Text('Cortar'), onPressed: m.selected.isEmpty ? null : () => FileClipboard.set(selection, cut: true)),
                  CommandBarButton(icon: const Icon(FluentIcons.copy), label: const Text('Copiar'), onPressed: m.selected.isEmpty ? null : () => FileClipboard.set(selection, cut: false)),
                  CommandBarButton(icon: const Icon(FluentIcons.paste), label: const Text('Pegar'), onPressed: FileClipboard.paths.isEmpty ? null : _paste),
                  CommandBarButton(icon: const Icon(FluentIcons.rename), label: const Text('Renombrar'), onPressed: m.selected.length == 1 ? _rename : null),
                  CommandBarButton(icon: const Icon(FluentIcons.delete), label: const Text('Eliminar'), onPressed: m.selected.isEmpty ? null : _delete),
                  const CommandBarSeparator(),
                  CommandBarButton(icon: const Icon(FluentIcons.lightning_bolt), label: const Text('Convertir'), onPressed: m.selected.isEmpty ? null : () => s.addFiles(selection)),
                  CommandBarButton(icon: const Icon(FluentIcons.cloud_upload), label: const Text('Subir'), onPressed: m.selected.isEmpty ? null : _upload),
                  const CommandBarSeparator(),
                  CommandBarButton(
                    icon: Icon(view == 'grid' ? FluentIcons.grid_view_medium : (view == 'list' ? FluentIcons.view_list : FluentIcons.column_options)),
                    label: Text(switch (view) { 'grid' => 'Iconos', 'list' => 'Lista', _ => 'Detalles' }),
                    onPressed: () {
                      s.settings.viewMode = switch (view) { 'details' => 'list', 'list' => 'grid', _ => 'details' };
                      s.saveSettings();
                    },
                  ),
                  CommandBarButton(icon: const Icon(FluentIcons.double_column), label: Text(widget.dual ? 'Un panel' : 'Dos paneles'), onPressed: widget.onToggleDual),
                ],
                secondaryItems: [
                  CommandBarButton(icon: const Icon(FluentIcons.text_document), label: const Text('Nuevo documento de texto'), onPressed: _newTextFile),
                  CommandBarButton(icon: Icon(s.settings.showHidden ? FluentIcons.hide3 : FluentIcons.view), label: Text(s.settings.showHidden ? 'Ocultar archivos ocultos' : 'Mostrar archivos ocultos'), onPressed: () {
                    s.settings.showHidden = !s.settings.showHidden;
                    s.saveSettings();
                  }),
                  CommandBarButton(icon: const Icon(FluentIcons.favorite_star), label: Text(s.isFavorite(m.path) ? 'Quitar carpeta de favoritos' : 'Añadir carpeta a favoritos'), onPressed: () => s.toggleFavorite(m.path)),
                  CommandBarButton(icon: const Icon(FluentIcons.archive), label: const Text('Comprimir en ZIP'), onPressed: m.selected.isEmpty ? null : () => _compress('zip')),
                  CommandBarButton(icon: const Icon(FluentIcons.info), label: const Text('Propiedades'), onPressed: () => showPropertiesDialog(context, s, m.selected.length == 1 ? m.selected.first : m.path)),
                  CommandBarButton(icon: const Icon(FluentIcons.open_pane), label: const Text('Panel de vista previa'), onPressed: widget.onTogglePreview),
                  CommandBarButton(icon: const Icon(FluentIcons.dock_left), label: const Text('Panel de accesos'), onPressed: widget.onTogglePlaces),
                ],
              ),
            ),
            if (view == 'details') LayoutBuilder(builder: (context, c) => _header(t, c.maxWidth)),
            Expanded(
              child: FlyoutTarget(
                controller: _menu,
                child: DragTarget<List<String>>(
                  onWillAcceptWithDetails: (d) => d.data.isNotEmpty && d.data.every((x) => p.dirname(x) != m.path),
                  onAcceptWithDetails: (d) => copyInto(d.data, move: HardwareKeyboard.instance.isShiftPressed),
                  builder: (context, cand, _) => GestureDetector(
                    onSecondaryTapUp: (d) => _showMenu(d.globalPosition, null),
                    onTap: () => setState(() => m.selected = {}),
                    child: Container(
                      color: cand.isNotEmpty ? t.accentColor.withValues(alpha: 0.06) : Colors.transparent,
                      child: entries == null
                          ? const Skeleton()
                          : error != null
                              ? EmptyState(icon: FluentIcons.blocked2, title: 'No se puede abrir esta carpeta', body: error)
                              : list.isEmpty
                                  ? EmptyState(icon: FluentIcons.fabric_folder, title: _deep != null ? 'Sin resultados' : (m.filter.isEmpty ? 'Esta carpeta está vacía' : 'Sin coincidencias'), body: _deep == null && m.filter.isNotEmpty ? 'Pulsa Intro para buscar también en subcarpetas' : null)
                                  : view == 'grid'
                                      ? _grid(list, t)
                                      : _list(list, t, view == 'details'),
                    ),
                  ),
                ),
              ),
            ),
            // Status bar
            Container(
              height: 26,
              padding: const EdgeInsets.symmetric(horizontal: 12),
              decoration: BoxDecoration(border: Border(top: BorderSide(color: t.resources.dividerStrokeColorDefault))),
              child: Row(children: [
                Text('${list.length} elementos${m.selected.isNotEmpty ? ' · ${m.selected.length} seleccionados${selSize > 0 ? ' (${fmtBytes(selSize)})' : ''}' : ''}${_deep != null ? ' · resultados de búsqueda' : ''}', style: const TextStyle(fontSize: 12)),
                const Spacer(),
                if (fsJobs.isNotEmpty) ...[
                  SizedBox(width: 120, child: ProgressBar(value: fsJobs.first.progress * 100)),
                  const SizedBox(width: 8),
                  Text('${opLabel(fsJobs.first.op)} ${fmtBytes(fsJobs.first.bytesDone)}', style: const TextStyle(fontSize: 12)),
                  IconButton(icon: const Icon(FluentIcons.cancel, size: 10), onPressed: () => s.cancel(fsJobs.first.id)),
                ],
              ]),
            ),
          ]),
        ),
      ),
    );
  }

  /// Which detail columns fit in a pane of [w] pixels.
  (bool date, bool type) _cols(double w) => (w > 520, w > 700);

  Widget _header(FluentThemeData t, double w) {
    final (showDate, showType) = _cols(w);
    Widget col(String label, String key, {int flex = 0, double? width, TextAlign align = TextAlign.left}) {
      final active = s.settings.sortBy == key;
      final child = HoverButton(
        onPressed: () {
          if (active) {
            s.settings.sortDesc = !s.settings.sortDesc;
          } else {
            s.settings.sortBy = key;
            s.settings.sortDesc = false;
          }
          s.saveSettings();
        },
        builder: (context, st) => Container(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          color: st.isHovered ? t.resources.subtleFillColorSecondary : Colors.transparent,
          child: Row(mainAxisAlignment: align == TextAlign.right ? MainAxisAlignment.end : MainAxisAlignment.start, children: [
            Flexible(child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary, fontWeight: active ? FontWeight.w600 : FontWeight.normal))),
            if (active) Icon(s.settings.sortDesc ? FluentIcons.chevron_down : FluentIcons.chevron_up, size: 8),
          ]),
        ),
      );
      return width != null ? SizedBox(width: width, child: child) : Expanded(flex: flex, child: child);
    }

    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
      child: Row(children: [
        const SizedBox(width: 30),
        col('Nombre', 'name', flex: 5),
        if (showDate) col('Fecha de modificación', 'date', width: 150),
        if (showType) col('Tipo', 'type', width: 110),
        col('Tamaño', 'size', width: 90, align: TextAlign.right),
      ]),
    );
  }

  Widget _draggable(Entry e, Widget child) {
    final paths = m.selected.contains(e.path) ? selection : [e.path];
    final w = Draggable<List<String>>(
      data: paths,
      feedback: Acrylic(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
        child: Padding(padding: const EdgeInsets.all(8), child: Row(mainAxisSize: MainAxisSize.min, children: [FileIcon(e.name, dir: e.isDir), const SizedBox(width: 6), Text(paths.length == 1 ? e.name : '${paths.length} elementos')])),
      ),
      child: child,
    );
    if (!e.isDir) return w;
    return DragTarget<List<String>>(
      onWillAcceptWithDetails: (d) => !d.data.contains(e.path) && d.data.every((x) => p.dirname(x) != e.path),
      onAcceptWithDetails: (d) => copyInto(d.data, move: HardwareKeyboard.instance.isShiftPressed, dest: e.path),
      builder: (context, cand, _) => Container(decoration: BoxDecoration(border: cand.isNotEmpty ? Border.all(color: FluentTheme.of(context).accentColor) : null, borderRadius: BorderRadius.circular(4)), child: w),
    );
  }

  Widget _list(List<Entry> list, FluentThemeData t, bool details) {
    return LayoutBuilder(builder: (context, c) => _listIn(list, t, details, c.maxWidth));
  }

  Widget _listIn(List<Entry> list, FluentThemeData t, bool details, double w) {
    final (showDate, showType) = _cols(w);
    return ListView.builder(
      padding: const EdgeInsets.fromLTRB(8, 2, 8, 8),
      itemExtent: details ? 34 : 30,
      itemCount: list.length,
      itemBuilder: (context, i) {
        final e = list[i];
        final sel = m.selected.contains(e.path);
        return _draggable(
          e,
          GestureDetector(
            onDoubleTap: () => _open(e),
            onSecondaryTapUp: (d) => _showMenu(d.globalPosition, e),
            child: HoverButton(
              onPressed: () => _tap(list, i),
              builder: (context, st) => Container(
                margin: const EdgeInsets.symmetric(vertical: 1),
                padding: const EdgeInsets.symmetric(horizontal: 4),
                decoration: BoxDecoration(
                  color: sel ? t.accentColor.withValues(alpha: t.brightness == Brightness.dark ? 0.28 : 0.16) : (st.isHovered ? t.resources.subtleFillColorSecondary : Colors.transparent),
                  borderRadius: BorderRadius.circular(4),
                ),
                child: Row(children: [
                  SizedBox(width: 30, child: Center(child: FileIcon(e.name, dir: e.isDir, size: 18))),
                  Expanded(flex: 5, child: Padding(padding: const EdgeInsets.symmetric(horizontal: 8), child: Text(e.name, overflow: TextOverflow.ellipsis, style: TextStyle(color: e.hidden ? t.resources.textFillColorTertiary : null)))),
                  if (details) ...[
                    if (showDate) SizedBox(width: 150, child: Padding(padding: const EdgeInsets.symmetric(horizontal: 8), child: Text(fmtDate(e.modified), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)))),
                    if (showType) SizedBox(width: 110, child: Padding(padding: const EdgeInsets.symmetric(horizontal: 8), child: Text(e.isDir ? 'Carpeta' : (e.ext.isEmpty ? 'Archivo' : e.ext.toUpperCase()), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)))),
                    SizedBox(width: 90, child: Padding(padding: const EdgeInsets.symmetric(horizontal: 8), child: Text(e.isDir ? '' : fmtBytes(e.size), maxLines: 1, overflow: TextOverflow.ellipsis, textAlign: TextAlign.right, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)))),
                  ],
                ]),
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _grid(List<Entry> list, FluentThemeData t) {
    return GridView.builder(
      padding: const EdgeInsets.all(10),
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: 128, mainAxisExtent: 128, crossAxisSpacing: 6, mainAxisSpacing: 6),
      itemCount: list.length,
      itemBuilder: (context, i) {
        final e = list[i];
        final sel = m.selected.contains(e.path);
        return _draggable(
          e,
          GestureDetector(
            onDoubleTap: () => _open(e),
            onSecondaryTapUp: (d) => _showMenu(d.globalPosition, e),
            child: HoverButton(
              onPressed: () => _tap(list, i),
              builder: (context, st) => AnimatedContainer(
                duration: MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 120),
                padding: const EdgeInsets.all(6),
                decoration: BoxDecoration(
                  color: sel ? t.accentColor.withValues(alpha: 0.18) : (st.isHovered ? t.resources.subtleFillColorSecondary : Colors.transparent),
                  borderRadius: BorderRadius.circular(8),
                  border: sel ? Border.all(color: t.accentColor.withValues(alpha: 0.6)) : null,
                ),
                child: Column(children: [
                  Expanded(child: Center(child: Thumb(e.path, dir: e.isDir, size: 72))),
                  const SizedBox(height: 4),
                  Text(e.name, maxLines: 2, overflow: TextOverflow.ellipsis, textAlign: TextAlign.center, style: const TextStyle(fontSize: 12)),
                ]),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Right-hand preview: image, text excerpt, metadata from the engine.
class PreviewPanel extends StatefulWidget {
  const PreviewPanel({super.key, required this.state, required this.model});
  final AppState state;
  final PaneModel model;
  @override
  State<PreviewPanel> createState() => _PreviewPanelState();
}

class _PreviewPanelState extends State<PreviewPanel> {
  String? _path;
  Map<String, dynamic>? info;
  String? text;

  Future<void> _load(String path) async {
    _path = path;
    info = null;
    text = null;
    try {
      final i = (await widget.state.call('info', {'path': path}) as Map).cast<String, dynamic>();
      String? t;
      final k = (i['detect'] as Map?)?['kind'];
      if (!FileSystemEntity.isDirectorySync(path) && (k == 'text' || k == 'code' || k == 'data' || ['md', 'csv', 'txt', 'json'].contains((i['detect'] as Map?)?['ext']))) {
        final f = File(path).openSync();
        final bytes = f.readSync(4096);
        f.closeSync();
        t = String.fromCharCodes(bytes.where((b) => b == 10 || b == 9 || b >= 32));
        try {
          t = const SystemEncodingLike().decode(bytes);
        } catch (_) {}
      }
      if (mounted && _path == path) {
        setState(() {
          info = i;
          text = t;
        });
      }
    } catch (e) {
      if (mounted && _path == path) setState(() => info = {'error': '$e'});
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final sel = widget.model.selected;
    if (sel.length != 1) {
      return Container(
        decoration: BoxDecoration(border: Border(left: BorderSide(color: t.resources.dividerStrokeColorDefault))),
        child: EmptyState(icon: FluentIcons.preview, title: sel.isEmpty ? 'Selecciona un archivo' : '${sel.length} elementos seleccionados', body: sel.isEmpty ? 'Verás aquí la vista previa y sus propiedades' : null),
      );
    }
    final path = sel.first;
    if (path != _path) _load(path);
    final i = info;
    final d = (i?['detect'] as Map?)?.cast<String, dynamic>();
    Widget row(String k, Object? v) => v == null || '$v'.isEmpty
        ? const SizedBox()
        : Padding(
            padding: const EdgeInsets.symmetric(vertical: 3),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              SizedBox(width: 92, child: Text(k, style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary))),
              Expanded(child: SelectableText('$v', style: const TextStyle(fontSize: 12))),
            ]),
          );
    final img = (i?['image'] as Map?);
    final media = (i?['media'] as Map?);
    return Container(
      decoration: BoxDecoration(border: Border(left: BorderSide(color: t.resources.dividerStrokeColorDefault))),
      child: ListView(padding: const EdgeInsets.all(14), children: [
        SizedBox(height: 170, child: Center(child: isImagePath(path) ? Image.file(File(path), fit: BoxFit.contain, cacheWidth: 560, errorBuilder: (_, _, _) => FileIcon(path, size: 80)) : FileIcon(path, dir: FileSystemEntity.isDirectorySync(path), size: 80))),
        const SizedBox(height: 10),
        Text(p.basename(path), style: t.typography.bodyStrong),
        Text(d?['description'] as String? ?? '', style: TextStyle(color: t.resources.textFillColorSecondary, fontSize: 12)),
        if (d?['mismatch'] == true) Padding(padding: const EdgeInsets.only(top: 6), child: InfoBar(title: const Text('Extensión engañosa'), content: Text('El contenido es ${d?['ext']}'), severity: InfoBarSeverity.warning)),
        const SizedBox(height: 10),
        if (i == null) const ProgressBar() else ...[
          row('Tamaño', i['folder'] != null ? '${fmtBytes(i['folder']['bytes'])} · ${i['folder']['files']} archivos' : fmtBytes(i['size'] as num?)),
          row('Modificado', fmtDate(parseDate(i['modified_ms']))),
          row('Creado', fmtDate(parseDate(i['created_ms']))),
          row('Tipo MIME', d?['mime']),
          if (img != null) row('Dimensiones', '${img['width']} × ${img['height']} px'),
          if (media != null) row('Duración', media['duration'] is num ? fmtDuration(Duration(seconds: (media['duration'] as num).round())) : null),
          if (i['pdf'] != null) row('Páginas', i['pdf']['pages']),
          if (i['text'] != null) row('Líneas', i['text']['lines']),
          if (i['exif'] is List && (i['exif'] as List).isNotEmpty) row('EXIF', '${(i['exif'] as List).length} campos'),
          row('Ruta', path),
        ],
        if (text != null) ...[
          const SizedBox(height: 10),
          Container(
            padding: const EdgeInsets.all(8),
            decoration: BoxDecoration(color: t.resources.subtleFillColorSecondary, borderRadius: BorderRadius.circular(6)),
            child: Text(text!, maxLines: 18, overflow: TextOverflow.fade, style: const TextStyle(fontFamily: 'monospace', fontSize: 11)),
          ),
        ],
        const SizedBox(height: 12),
        Wrap(spacing: 6, runSpacing: 6, children: [
          Button(child: const Text('Abrir'), onPressed: () => openWithSystem(path)),
          Button(child: const Text('Convertir'), onPressed: () => widget.state.addFiles([path])),
          Button(child: const Text('Propiedades'), onPressed: () => showPropertiesDialog(context, widget.state, path)),
        ]),
      ]),
    );
  }
}

/// UTF-8 decoding that tolerates a cut multi-byte sequence at the end.
class SystemEncodingLike {
  const SystemEncodingLike();
  String decode(List<int> b) => String.fromCharCodes(b).contains('Ã') ? _utf8(b) : _utf8(b);
  String _utf8(List<int> b) {
    try {
      return const Utf8Decoder(allowMalformed: true).convert(b);
    } catch (_) {
      return String.fromCharCodes(b);
    }
  }
}
