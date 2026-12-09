import 'package:flutter/material.dart';

import 'src/app.dart';
import 'src/app_state.dart';
import 'src/platform/desktop.dart';
import 'src/platform/intake.dart';
import 'src/platform/notifications.dart';

Future<void> main(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
  final state = AppState();
  await state.init();

  DesktopShell? desktop;
  if (isDesktop) {
    desktop = DesktopShell(state);
    await desktop.init();
  }
  await Notifications.instance.init();
  Notifications.instance.onTap = (payload) {
    desktop?.show();
    if (payload != null && isDesktop) revealInFolder(payload);
  };

  runApp(FileForgeApp(state: state));
  // Files passed by the OS ("Open with", Explorer/Finder/Files, share sheet).
  await Intake(state).init(args);
}
