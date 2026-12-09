// End-to-end on a real device/desktop: real native engine (Rust via FFI),
// real files, driven through the UI.
//   flutter test integration_test -d linux   (or -d windows / -d macos / an Android device)
import 'dart:io';

import 'package:fileforge/src/app.dart';
import 'package:fileforge/src/app_state.dart';
import 'package:fileforge_native/fileforge_native.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

Future<void> waitFor(WidgetTester t, bool Function() cond, {int seconds = 60}) async {
  final end = DateTime.now().add(Duration(seconds: seconds));
  while (!cond()) {
    if (DateTime.now().isAfter(end)) fail('timeout');
    await t.pump(const Duration(milliseconds: 100));
  }
}

/// Minimal valid 2x2 24-bit BMP, written by hand so the test needs no fixtures.
List<int> tinyBmp() => [
      0x42, 0x4D, 70, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, // file header
      40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 16, 0, 0, 0,
      0x13, 0x0B, 0, 0, 0x13, 0x0B, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // info header
      0, 0, 255, 0, 255, 0, 0, 0, // row 1 (2 px + padding)
      255, 0, 0, 255, 255, 255, 0, 0, // row 2
    ];

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('native engine loads, routes formats and answers calls', (t) async {
    final e = FileForgeNative.load();
    final info = e.info();
    expect(info['version'], isNotEmpty);
    expect((info['ops'] as List).length, greaterThanOrEqualTo(20));
    final formats = e.callSync('formats') as Map;
    expect((formats['image']['out'] as List), contains('webp'));
    final route = e.callSync('route', {'path': '/x/doc.md', 'to': 'pdf'}) as Map;
    expect(route['op'], 'doc.convert');
  });

  testWidgets('convert an image through the converter UI', (t) async {
    final dir = Directory(p.join((await getTemporaryDirectory()).path, 'ff-it-${DateTime.now().millisecondsSinceEpoch}'));
    await dir.create(recursive: true);
    final src = File(p.join(dir.path, 'pixel.bmp'))..writeAsBytesSync(tinyBmp());

    final state = AppState();
    await state.init();
    expect(state.engine, isNotNull, reason: state.engineError);
    state.settings.notifications = false;
    state.settings.outputDir = dir.path;

    t.view.physicalSize = const Size(1440, 960);
    t.view.devicePixelRatio = 1.0;
    addTearDown(t.view.reset);
    await t.pumpWidget(FileForgeApp(state: state));
    await t.pumpAndSettle();
    state.addFiles([src.path]); // same entry point as drag & drop / "Open with"
    await waitFor(t, () => find.text('PNG').evaluate().isNotEmpty, seconds: 20);

    await t.ensureVisible(find.text('PNG').first);
    await t.tap(find.text('PNG').first);
    await t.pumpAndSettle();
    final start = find.textContaining('Iniciar (1 archivo');
    await t.ensureVisible(start);
    await t.pumpAndSettle();
    await t.tap(start);
    await t.pump();

    await waitFor(t, () => state.jobs.values.any((j) => j.op == 'image.convert' && j.isFinal));
    final job = state.jobs.values.firstWhere((j) => j.op == 'image.convert');
    expect(job.state, 'done', reason: job.message);
    final out = File(job.outputs.first['path'] as String);
    expect(out.existsSync(), isTrue);
    expect(out.readAsBytesSync().sublist(1, 4), 'PNG'.codeUnits);
    expect(job.outputs.first['verified'], isTrue);
    expect(dir.listSync().where((f) => f.path.contains('fileforge-tmp')), isEmpty);
    await dir.delete(recursive: true);
  });

  testWidgets('file manager lists a folder and navigates into it', (t) async {
    final dir = Directory(p.join((await getTemporaryDirectory()).path, 'ff-fm-${DateTime.now().millisecondsSinceEpoch}'));
    await Directory(p.join(dir.path, 'subcarpeta')).create(recursive: true);
    File(p.join(dir.path, 'nota.txt')).writeAsStringSync('hola');

    final state = AppState();
    await state.init();
    t.view.physicalSize = const Size(1440, 960);
    t.view.devicePixelRatio = 1.0;
    addTearDown(t.view.reset);
    await t.pumpWidget(FileForgeApp(state: state));
    await t.pumpAndSettle();
    state.navigate.value = 'explorer:${dir.path}';
    await waitFor(t, () => find.text('nota.txt').evaluate().isNotEmpty, seconds: 20);
    expect(find.text('subcarpeta'), findsWidgets);
    await dir.delete(recursive: true);
  });
}
