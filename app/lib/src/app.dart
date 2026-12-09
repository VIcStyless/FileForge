import 'dart:io';

import 'package:flutter/material.dart';

import 'app_state.dart';
import 'platform/desktop.dart';
import 'theme.dart';
import 'ui/shell.dart';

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

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.state,
      builder: (context, _) {
        final mode = widget.state.settings.themeMode;
        final platformB = WidgetsBinding.instance.platformDispatcher.platformBrightness;
        final b = mode == ThemeMode.system ? platformB : (mode == ThemeMode.dark ? Brightness.dark : Brightness.light);
        if (b != _applied && (Platform.isWindows || Platform.isMacOS)) {
          _applied = b;
          DesktopShell.applyMaterial(b == Brightness.dark);
        }
        final translucent = DesktopShell.materialEnabled;
        return MaterialApp(
          title: 'FileForge',
          debugShowCheckedModeBanner: false,
          themeMode: mode,
          theme: buildTheme(Brightness.light, translucent: translucent),
          darkTheme: buildTheme(Brightness.dark, translucent: translucent),
          home: Shell(state: widget.state),
        );
      },
    );
  }
}
