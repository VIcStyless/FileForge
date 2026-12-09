import 'dart:io';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/material.dart' as m;
import 'package:flutter_localizations/flutter_localizations.dart';

import 'app_state.dart';
import 'platform/desktop.dart';
import 'ui/shell.dart';

/// Windows 11 Fluent look on every platform (Segoe UI Variable on Windows,
/// system fonts elsewhere), light/dark/system theme and a custom accent.
class FileForgeApp extends StatefulWidget {
  const FileForgeApp({super.key, required this.state});
  final AppState state;

  @override
  State<FileForgeApp> createState() => _FileForgeAppState();
}

class _FileForgeAppState extends State<FileForgeApp> with WidgetsBindingObserver {
  Brightness? _applied;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangePlatformBrightness() => setState(() {});

  FluentThemeData _theme(Brightness b, Color accent, bool translucent) {
    final dark = b == Brightness.dark;
    return FluentThemeData(
      brightness: b,
      accentColor: accent.toAccentColor(),
      visualDensity: isMobile ? VisualDensity.standard : VisualDensity.compact,
      fontFamily: Platform.isWindows ? 'Segoe UI Variable Text' : null,
      scaffoldBackgroundColor: translucent ? Colors.transparent : (dark ? const Color(0xFF202020) : const Color(0xFFF3F3F3)),
      micaBackgroundColor: dark ? const Color(0xFF1C1C1C) : const Color(0xFFF3F3F3),
      focusTheme: FocusThemeData(glowFactor: is10footScreen(context) ? 2.0 : 0.0),
      navigationPaneTheme: NavigationPaneThemeData(backgroundColor: translucent ? Colors.transparent : null),
    );
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.state,
      builder: (context, _) {
        final s = widget.state.settings;
        final platformB = WidgetsBinding.instance.platformDispatcher.platformBrightness;
        final b = s.themeMode == m.ThemeMode.system ? platformB : (s.themeMode == m.ThemeMode.dark ? Brightness.dark : Brightness.light);
        if (b != _applied && (Platform.isWindows || Platform.isMacOS)) {
          _applied = b;
          DesktopShell.applyMaterial(b == Brightness.dark);
        }
        final translucent = DesktopShell.materialEnabled && s.mica;
        final accent = Color(s.accent);
        return FluentApp(
          title: 'FileForge',
          debugShowCheckedModeBanner: false,
          themeMode: ThemeMode.values.byName(s.themeMode.name),
          theme: _theme(Brightness.light, accent, translucent),
          darkTheme: _theme(Brightness.dark, accent, translucent),
          locale: const Locale('es'),
          supportedLocales: const [Locale('es'), Locale('en')],
          localizationsDelegates: const [
            FluentLocalizations.delegate,
            GlobalMaterialLocalizations.delegate,
            GlobalWidgetsLocalizations.delegate,
            GlobalCupertinoLocalizations.delegate,
          ],
          builder: (context, child) => m.Theme(
            data: m.ThemeData(brightness: b, colorSchemeSeed: accent, useMaterial3: true),
            child: Directionality(textDirection: TextDirection.ltr, child: child!),
          ),
          home: Shell(state: widget.state),
        );
      },
    );
  }
}
