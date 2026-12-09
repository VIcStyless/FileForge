import 'dart:io';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:window_manager/legacy.dart';

import '../app_state.dart';
import '../platform/desktop.dart';
import 'convert_page.dart';
import 'history_page.dart';
import 'queue_page.dart';
import 'settings_page.dart';

class _Dest {
  const _Dest(this.label, this.icon, this.selectedIcon, this.cupertinoIcon);
  final String label;
  final IconData icon, selectedIcon, cupertinoIcon;
}

const _dests = [
  _Dest('Convertir', Icons.bolt_outlined, Icons.bolt_rounded, CupertinoIcons.bolt),
  _Dest('Cola', Icons.view_list_outlined, Icons.view_list_rounded, CupertinoIcons.list_bullet),
  _Dest('Historial', Icons.history_outlined, Icons.history_rounded, CupertinoIcons.clock),
  _Dest('Ajustes', Icons.settings_outlined, Icons.settings_rounded, CupertinoIcons.settings),
];

class Shell extends StatefulWidget {
  const Shell({super.key, required this.state});
  final AppState state;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int index = 0;

  @override
  void initState() {
    super.initState();
    widget.state.incoming.addListener(_toConvert);
  }

  @override
  void dispose() {
    widget.state.incoming.removeListener(_toConvert);
    super.dispose();
  }

  void _toConvert() => setState(() => index = 0);

  Widget _page() => switch (index) {
        0 => ConvertPage(state: widget.state, onSubmitted: () => setState(() => index = 1)),
        1 => QueuePage(state: widget.state),
        2 => HistoryPage(state: widget.state),
        _ => SettingsPage(state: widget.state),
      };

  @override
  Widget build(BuildContext context) {
    final body = AnimatedSwitcher(
      duration: const Duration(milliseconds: 220),
      switchInCurve: Curves.easeOutCubic,
      transitionBuilder: (child, a) => FadeTransition(
        opacity: a,
        child: SlideTransition(position: Tween(begin: const Offset(0, 0.015), end: Offset.zero).animate(a), child: child),
      ),
      child: KeyedSubtree(key: ValueKey(index), child: _page()),
    );
    final wide = MediaQuery.sizeOf(context).width >= 760;
    if (isDesktop || (wide && !Platform.isIOS)) return _desktop(context, body, compact: !isDesktop);
    return _mobile(context, body);
  }

  // ---- desktop: Fluent-style sidebar + content layer -------------------------

  Widget _desktop(BuildContext context, Widget body, {bool compact = false}) {
    final cs = Theme.of(context).colorScheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final translucent = DesktopShell.materialEnabled;
    final topInset = Platform.isMacOS ? 28.0 : (Platform.isWindows ? 0.0 : 0.0);
    final sidebar = SizedBox(
      width: 248,
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SizedBox(height: topInset + (Platform.isWindows ? 40 : 18)),
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 0, 16, 18),
          child: Row(children: [
            Image.asset('assets/app_icon.png', width: 30, height: 30),
            const SizedBox(width: 10),
            Text('FileForge', style: Theme.of(context).textTheme.titleLarge?.copyWith(fontWeight: FontWeight.w700, letterSpacing: -0.5)),
          ]),
        ),
        for (var i = 0; i < _dests.length; i++) _navItem(context, i),
        const Spacer(),
        _engineStatus(context),
      ]),
    );
    final content = Container(
      margin: EdgeInsets.only(top: Platform.isWindows ? 40 : topInset),
      decoration: BoxDecoration(
        color: translucent
            ? (dark ? const Color(0xFF202027).withValues(alpha: 0.72) : Colors.white.withValues(alpha: 0.62))
            : (dark ? const Color(0xFF1C1C22) : const Color(0xFFF9F9FB)),
        borderRadius: const BorderRadius.only(topLeft: Radius.circular(10)),
        border: Border(
          left: BorderSide(color: cs.outlineVariant.withValues(alpha: 0.5)),
          top: BorderSide(color: cs.outlineVariant.withValues(alpha: 0.5)),
        ),
      ),
      child: ClipRRect(borderRadius: const BorderRadius.only(topLeft: Radius.circular(10)), child: body),
    );
    return Scaffold(
      backgroundColor: translucent ? Colors.transparent : (dark ? const Color(0xFF15151A) : const Color(0xFFEDEDF3)),
      body: Stack(children: [
        Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          if (compact) _rail(context) else sidebar,
          Expanded(child: content),
        ]),
        if (Platform.isWindows) Positioned(top: 0, left: 0, right: 0, height: 40, child: _windowsTitleBar(context)),
        if (Platform.isMacOS) const Positioned(top: 0, left: 0, right: 0, height: 28, child: DragToMoveArea(child: SizedBox.expand())),
      ]),
    );
  }

  Widget _windowsTitleBar(BuildContext context) {
    final b = Theme.of(context).brightness;
    return Row(children: [
      Expanded(
        child: DragToMoveArea(
          child: Padding(
            padding: const EdgeInsets.only(left: 16),
            child: Align(alignment: Alignment.centerLeft, child: Text('FileForge', style: TextStyle(fontSize: 12, color: Theme.of(context).colorScheme.onSurfaceVariant))),
          ),
        ),
      ),
      WindowCaptionButton.minimize(brightness: b, onPressed: () => windowManager.minimize()),
      FutureBuilder<bool>(
        future: windowManager.isMaximized(),
        builder: (context, snap) => snap.data == true
            ? WindowCaptionButton.unmaximize(brightness: b, onPressed: () async {
                await windowManager.unmaximize();
                setState(() {});
              })
            : WindowCaptionButton.maximize(brightness: b, onPressed: () async {
                await windowManager.maximize();
                setState(() {});
              }),
      ),
      WindowCaptionButton.close(brightness: b, onPressed: () => windowManager.close()),
    ]);
  }

  Widget _badge(int i, Widget icon) {
    final n = widget.state.activeCount;
    return i == 1 && n > 0 ? Badge(label: Text('$n'), child: icon) : icon;
  }

  Widget _navItem(BuildContext context, int i) {
    final cs = Theme.of(context).colorScheme;
    final sel = i == index;
    final d = _dests[i];
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
      child: Material(
        color: Colors.transparent,
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: () => setState(() => index = i),
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            height: 40,
            decoration: BoxDecoration(
              color: sel ? cs.onSurface.withValues(alpha: 0.07) : Colors.transparent,
              borderRadius: BorderRadius.circular(8),
            ),
            child: Row(children: [
              // Fluent selection pill
              AnimatedContainer(
                duration: const Duration(milliseconds: 200),
                curve: Curves.easeOutBack,
                width: 3,
                height: sel ? 18 : 0,
                margin: const EdgeInsets.only(right: 10),
                decoration: BoxDecoration(color: cs.primary, borderRadius: BorderRadius.circular(3)),
              ),
              ListenableBuilder(
                listenable: widget.state,
                builder: (_, _) => _badge(i, Icon(sel ? d.selectedIcon : d.icon, size: 20, color: sel ? cs.primary : cs.onSurfaceVariant)),
              ),
              const SizedBox(width: 12),
              Text(d.label, style: TextStyle(fontWeight: sel ? FontWeight.w600 : FontWeight.w400)),
            ]),
          ),
        ),
      ),
    );
  }

  Widget _rail(BuildContext context) => ListenableBuilder(
        listenable: widget.state,
        builder: (context, _) => NavigationRail(
          backgroundColor: Colors.transparent,
          selectedIndex: index,
          labelType: NavigationRailLabelType.all,
          leading: Padding(padding: const EdgeInsets.symmetric(vertical: 12), child: Image.asset('assets/app_icon.png', width: 32)),
          onDestinationSelected: (i) => setState(() => index = i),
          destinations: [
            for (var i = 0; i < _dests.length; i++)
              NavigationRailDestination(icon: _badge(i, Icon(_dests[i].icon)), selectedIcon: Icon(_dests[i].selectedIcon), label: Text(_dests[i].label)),
          ],
        ),
      );

  Widget _engineStatus(BuildContext context) {
    final s = widget.state;
    final cs = Theme.of(context).colorScheme;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) => Padding(
        padding: const EdgeInsets.all(16),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          _dot(s.engine != null, s.engine != null ? 'Motor Rust ${s.info['version'] ?? ''}' : 'Motor no disponible', cs),
          const SizedBox(height: 6),
          _dot(s.ffmpegAvailable, s.ffmpegAvailable ? 'FFmpeg listo${s.hwEncoders.isNotEmpty ? ' · HW' : ''}' : 'FFmpeg no encontrado', cs),
          const SizedBox(height: 6),
          _dot(true, '100 % local · sin conexión', cs),
        ]),
      ),
    );
  }

  Widget _dot(bool ok, String text, ColorScheme cs) => Row(children: [
        Container(width: 7, height: 7, decoration: BoxDecoration(shape: BoxShape.circle, color: ok ? const Color(0xFF22C55E) : cs.error)),
        const SizedBox(width: 8),
        Expanded(child: Text(text, style: TextStyle(fontSize: 12, color: cs.onSurfaceVariant), overflow: TextOverflow.ellipsis)),
      ]);

  // ---- mobile: platform navigation --------------------------------------------

  Widget _mobile(BuildContext context, Widget body) {
    final s = widget.state;
    final title = Text(_dests[index].label);
    if (Platform.isIOS) {
      return Scaffold(
        appBar: CupertinoNavigationBar(middle: title, automaticBackgroundVisibility: false),
        body: SafeArea(child: body),
        bottomNavigationBar: ListenableBuilder(
          listenable: s,
          builder: (context, _) => CupertinoTabBar(
            currentIndex: index,
            onTap: (i) => setState(() => index = i),
            items: [
              for (var i = 0; i < _dests.length; i++) BottomNavigationBarItem(icon: _badge(i, Icon(_dests[i].cupertinoIcon)), label: _dests[i].label),
            ],
          ),
        ),
      );
    }
    return Scaffold(
      appBar: AppBar(
        title: Row(children: [Image.asset('assets/app_icon.png', width: 26), const SizedBox(width: 10), title]),
        backgroundColor: Colors.transparent,
        scrolledUnderElevation: 0,
      ),
      body: body,
      bottomNavigationBar: ListenableBuilder(
        listenable: s,
        builder: (context, _) => NavigationBar(
          selectedIndex: index,
          onDestinationSelected: (i) => setState(() => index = i),
          destinations: [
            for (var i = 0; i < _dests.length; i++)
              NavigationDestination(icon: _badge(i, Icon(_dests[i].icon)), selectedIcon: Icon(_dests[i].selectedIcon), label: _dests[i].label),
          ],
        ),
      ),
    );
  }
}
