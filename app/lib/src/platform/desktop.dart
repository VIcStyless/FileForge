import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_acrylic/flutter_acrylic.dart' as acrylic;
import 'package:tray_manager/legacy.dart';
import 'package:window_manager/legacy.dart';

import '../app_state.dart';

/// Desktop integration: native window, Mica/Acrylic material, system tray,
/// taskbar progress, close-to-tray.
class DesktopShell with WindowListener, TrayListener {
  DesktopShell(this.state);
  final AppState state;
  static bool materialEnabled = false;
  bool _quitting = false;

  static bool get isWindows11 {
    if (!Platform.isWindows) return false;
    final m = RegExp(r'Build (\d+)').firstMatch(Platform.operatingSystemVersion);
    return (int.tryParse(m?.group(1) ?? '') ?? 0) >= 22000;
  }

  Future<void> init() async {
    await windowManager.ensureInitialized();
    if (Platform.isWindows || Platform.isMacOS) {
      try {
        await acrylic.Window.initialize();
        materialEnabled = true;
      } catch (e) {
        debugPrint('acrylic: $e');
      }
    }
    final options = WindowOptions(
      size: const Size(1200, 780),
      minimumSize: const Size(720, 540),
      center: true,
      title: 'FileForge',
      // Windows/macOS: content extends under the title bar (Fluent / unified look).
      titleBarStyle: Platform.isLinux ? TitleBarStyle.normal : TitleBarStyle.hidden,
      backgroundColor: materialEnabled ? Colors.transparent : null,
    );
    await windowManager.waitUntilReadyToShow(options, () async {
      await windowManager.show();
      await windowManager.focus();
    });
    await windowManager.setPreventClose(true);
    windowManager.addListener(this);

    await _initTray();
    state.onActivity = (summary, progress) {
      trayManager.setToolTip(summary).catchError((_) {});
      // Taskbar (Windows) / dock (macOS) progress bar.
      windowManager.setProgressBar(progress ?? -1).catchError((_) {});
    };
  }

  /// Apply Mica (Windows 11), Acrylic (Windows 10) or the macOS sidebar material.
  static Future<void> applyMaterial(bool dark) async {
    if (!materialEnabled) return;
    try {
      if (Platform.isWindows) {
        await acrylic.Window.setEffect(
          effect: isWindows11 ? acrylic.WindowEffect.mica : acrylic.WindowEffect.acrylic,
          color: isWindows11 ? Colors.transparent : (dark ? const Color(0xCC1C1C22) : const Color(0xCCF3F3F7)),
          dark: dark,
        );
      } else if (Platform.isMacOS) {
        await acrylic.Window.setEffect(effect: acrylic.WindowEffect.sidebar, dark: dark);
      }
    } catch (e) {
      debugPrint('material: $e');
    }
  }

  Future<void> _initTray() async {
    try {
      await trayManager.setIcon(Platform.isWindows ? 'assets/tray_icon.ico' : 'assets/tray_icon.png');
      await trayManager.setToolTip('FileForge');
      await trayManager.setContextMenu(Menu(items: [
        MenuItem(key: 'show', label: 'Mostrar FileForge'),
        MenuItem(key: 'cancel_all', label: 'Cancelar todas las tareas'),
        MenuItem.separator(),
        MenuItem(key: 'quit', label: 'Salir'),
      ]));
      trayManager.addListener(this);
    } catch (e) {
      debugPrint('tray unavailable: $e');
    }
  }

  Future<void> show() async {
    await windowManager.show();
    await windowManager.focus();
  }

  Future<void> quit() async {
    _quitting = true;
    state.cancelAll();
    try {
      await trayManager.destroy();
    } catch (_) {}
    await windowManager.setPreventClose(false);
    await windowManager.close();
    exit(0);
  }

  @override
  void onWindowClose() async {
    if (_quitting) return;
    // Keep converting in the background: hide to the tray instead of quitting.
    if (state.settings.closeToTray) {
      await windowManager.hide();
    } else {
      await quit();
    }
  }

  @override
  void onTrayIconMouseDown() => show();

  @override
  void onTrayIconRightMouseDown() => trayManager.popUpContextMenu();

  @override
  void onTrayMenuItemClick(MenuItem menuItem) {
    switch (menuItem.key) {
      case 'show':
        show();
      case 'cancel_all':
        state.cancelAll();
      case 'quit':
        quit();
    }
  }
}
