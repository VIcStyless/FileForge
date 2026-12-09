import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:window_manager/legacy.dart';

import 'cloud_page.dart';
import 'common.dart';
import 'converter_page.dart';
import 'explorer_page.dart';
import 'home_page.dart';
import 'lists_pages.dart';
import 'settings_page.dart';
import 'tools_page.dart';
import 'transfers_page.dart';

class _Dest {
  const _Dest(this.key, this.label, this.icon);
  final String key, label;
  final IconData icon;
}

const _main = [
  _Dest('home', 'Inicio', FluentIcons.home),
  _Dest('explorer', 'Mi equipo', FluentIcons.this_p_c),
  _Dest('cloud', 'Cloud Drive', FluentIcons.cloud),
  _Dest('recent', 'Recientes', FluentIcons.recent),
  _Dest('favorites', 'Favoritos', FluentIcons.favorite_star),
  _Dest('shared', 'Compartidos', FluentIcons.share),
  _Dest('transfers', 'Transferencias', FluentIcons.sync),
  _Dest('trash', 'Papelera', FluentIcons.delete),
  _Dest('converter', 'Conversor', FluentIcons.lightning_bolt),
  _Dest('tools', 'Herramientas', FluentIcons.toolbox),
  _Dest('history', 'Historial', FluentIcons.history),
];
const _settings = _Dest('settings', 'Configuración', FluentIcons.settings);

class Shell extends StatefulWidget {
  const Shell({super.key, required this.state});
  final AppState state;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int index = 0;
  bool dragging = false;
  final _explorerKey = GlobalKey<ExplorerPageState>();

  AppState get s => widget.state;
  List<_Dest> get _all => [..._main, _settings];

  @override
  void initState() {
    super.initState();
    s.navigate.addListener(_onNavigate);
    // Files opened with the app ("Abrir con") may arrive before the first frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (s.navigate.value != null) {
        _onNavigate();
      } else if (s.pending.isNotEmpty) {
        s.navigate.value = 'converter';
      }
    });
  }

  @override
  void dispose() {
    s.navigate.removeListener(_onNavigate);
    super.dispose();
  }

  void _onNavigate() {
    final k = s.navigate.value;
    if (k == null) return;
    final parts = k.split(':');
    final i = _all.indexWhere((d) => d.key == parts.first);
    if (i >= 0) setState(() => index = i);
    if (parts.first == 'explorer' && parts.length > 1) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _explorerKey.currentState?.openPath(k.substring('explorer:'.length)));
    }
    s.navigate.value = null;
  }

  Widget _page(String key) => switch (key) {
        'home' => HomePage(state: s),
        'explorer' => ExplorerPage(key: _explorerKey, state: s),
        'cloud' => CloudPage(state: s),
        'recent' => RecentPage(state: s),
        'favorites' => FavoritesPage(state: s),
        'shared' => SharedPage(state: s),
        'transfers' => TransfersPage(state: s),
        'trash' => TrashPage(state: s),
        'converter' => ConverterPage(state: s),
        'tools' => ToolsPage(state: s),
        'history' => HistoryPage(state: s),
        _ => SettingsPage(state: s),
      };

  PaneItem _item(_Dest d) {
    Widget icon = Icon(d.icon);
    return PaneItem(
      key: ValueKey(d.key),
      icon: ListenableBuilder(
        listenable: s,
        builder: (_, _) {
          final n = d.key == 'transfers' ? s.activeTransfers : (d.key == 'converter' ? s.jobs.values.where((j) => !j.isFinal && !j.isTransfer && !j.op.startsWith('fs.')).length : 0);
          return n > 0 ? Stack(clipBehavior: Clip.none, children: [icon, Positioned(right: -6, top: -6, child: InfoBadge(source: Text('$n')))]) : icon;
        },
      ),
      title: Text(d.label),
      body: _Body(child: _page(d.key)),
    );
  }

  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final view = NavigationView(
      transitionBuilder: MediaQuery.disableAnimationsOf(context) ? (child, _) => child : null,
      titleBar: TitleBar(
        isBackButtonVisible: false,
        height: isDesktop ? 40 : 48,
        icon: Padding(padding: const EdgeInsets.only(left: 6), child: Image.asset('assets/app_icon.png', width: 18, height: 18)),
        title: _DragArea(
          child: Row(children: [
            Text('FileForge', style: t.typography.caption?.copyWith(fontWeight: FontWeight.w600, fontSize: 13)),
            const SizedBox(width: 10),
            ListenableBuilder(
              listenable: s,
              builder: (_, _) => s.engine == null ? Text('· motor no disponible', style: TextStyle(color: Colors.red, fontSize: 12)) : const SizedBox(),
            ),
          ]),
        ),
        content: const _DragArea(child: SizedBox.expand()),
        captionControls: Platform.isWindows ? const _WindowButtons() : null,
      ),
      pane: NavigationPane(
        selected: index,
        onChanged: (i) => setState(() => index = i),
        displayMode: isMobile ? PaneDisplayMode.minimal : PaneDisplayMode.auto,
        size: const NavigationPaneSize(openWidth: 248),
        header: Padding(
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
          child: ListenableBuilder(listenable: s, builder: (_, _) => _CloudBadge(state: s)),
        ),
        items: [
          for (final d in _main.take(3)) _item(d),
          PaneItemSeparator(),
          for (final d in _main.skip(3).take(5)) _item(d),
          PaneItemSeparator(),
          for (final d in _main.skip(8)) _item(d),
        ],
        footerItems: [_item(_settings)],
      ),
    );
    if (!isDesktop) return view;
    return DropTarget(
      onDragEntered: (_) => setState(() => dragging = true),
      onDragExited: (_) => setState(() => dragging = false),
      onDragDone: (d) {
        setState(() => dragging = false);
        final paths = d.files.map((f) => f.path).toList();
        final key = _all[index].key;
        if (key == 'explorer') {
          _explorerKey.currentState?.dropFromOs(paths);
        } else if (key == 'cloud') {
          s.navigate.value = 'cloud';
          CloudPage.dropped.value = paths;
        } else {
          s.addFiles(paths);
        }
      },
      child: Stack(children: [
        view,
        if (dragging)
          Positioned.fill(
            child: IgnorePointer(
              child: Container(
                margin: const EdgeInsets.all(10),
                decoration: BoxDecoration(
                  color: t.accentColor.withValues(alpha: 0.08),
                  border: Border.all(color: t.accentColor, width: 2),
                  borderRadius: BorderRadius.circular(12),
                ),
                child: Center(
                  child: Acrylic(
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 16),
                      child: Text('Suelta para ${switch (_all[index].key) { 'explorer' => 'copiar aquí', 'cloud' => 'subir a Cloud Drive', _ => 'convertir' }}', style: t.typography.subtitle),
                    ),
                  ),
                ),
              ),
            ),
          ),
      ]),
    );
  }
}

/// Fade + slight lift when switching pages (instant with reduced motion).
class _Body extends StatelessWidget {
  const _Body({required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) => child;
}

class _DragArea extends StatelessWidget {
  const _DragArea({required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) => isDesktop ? DragToMoveArea(child: Align(alignment: AlignmentDirectional.centerStart, child: child)) : child;
}

class _CloudBadge extends StatelessWidget {
  const _CloudBadge({required this.state});
  final AppState state;
  @override
  Widget build(BuildContext context) {
    final t = FluentTheme.of(context);
    final s = state;
    final q = s.quota;
    final used = (q?['used_bytes'] as num?)?.toDouble() ?? 0;
    final total = (q?['quota_bytes'] as num?)?.toDouble() ?? 1;
    final offline = s.cloudError != null;
    return LayoutBuilder(builder: (context, c) {
      if (c.maxWidth < 140) {
        // Compact pane: just the icon.
        return IconButton(icon: Icon(s.loggedIn ? FluentIcons.cloud : FluentIcons.contact, size: 16, color: t.accentColor), onPressed: () => s.navigate.value = s.loggedIn ? 'cloud' : 'settings');
      }
      return _full(context, t, s, q, used, total, offline);
    });
  }

  Widget _full(BuildContext context, FluentThemeData t, AppState s, Map<String, dynamic>? q, double used, double total, bool offline) {
    return HoverButton(
      onPressed: () => s.navigate.value = s.loggedIn ? 'cloud' : 'settings',
      builder: (context, states) => Container(
        height: 46,
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
        decoration: BoxDecoration(color: states.isHovered ? t.resources.subtleFillColorSecondary : t.resources.subtleFillColorTertiary, borderRadius: BorderRadius.circular(8)),
        child: Row(children: [
          Icon(s.loggedIn ? (offline ? FluentIcons.cloud_not_synced : FluentIcons.cloud) : FluentIcons.contact, size: 16, color: offline ? Colors.orange : t.accentColor),
          const SizedBox(width: 10),
          Expanded(
            child: Column(mainAxisAlignment: MainAxisAlignment.center, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(s.loggedIn ? (s.user['display_name'] as String? ?? 'Cloud Drive') : 'Iniciar sesión en la nube', overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
              if (s.loggedIn && q != null) ...[
                const SizedBox(height: 3),
                ClipRRect(
                  borderRadius: BorderRadius.circular(2),
                  child: SizedBox(height: 3, child: Stack(children: [
                    Container(color: t.resources.controlStrongFillColorDisabled),
                    FractionallySizedBox(widthFactor: (used / total).clamp(0.0, 1.0), child: Container(color: offline ? Colors.orange : t.accentColor)),
                  ])),
                ),
                const SizedBox(height: 2),
                Text('${fmtBytes(used)} de ${fmtBytes(total)}${offline ? ' · sin conexión' : ''}', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 10, color: t.resources.textFillColorSecondary)),
              ],
            ]),
          ),
        ]),
      ),
    );
  }
}

class _WindowButtons extends StatelessWidget {
  const _WindowButtons();
  @override
  Widget build(BuildContext context) {
    final b = FluentTheme.of(context).brightness;
    return SizedBox(
      width: 138,
      height: 40,
      child: Row(children: [
        Expanded(child: WindowCaptionButton.minimize(brightness: b, onPressed: () => windowManager.minimize())),
        Expanded(
          child: WindowCaptionButton.maximize(brightness: b, onPressed: () async => await windowManager.isMaximized() ? windowManager.unmaximize() : windowManager.maximize()),
        ),
        Expanded(child: WindowCaptionButton.close(brightness: b, onPressed: () => windowManager.close())),
      ]),
    );
  }
}
