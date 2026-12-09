import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import '../app_state.dart';

/// Files arriving from the operating system:
/// * command-line arguments (Windows/Linux "Open with", Explorer context menu, .desktop %F)
/// * macOS Finder "Open With" / dock drops (Apple Events, see macos/Runner/AppDelegate.swift)
/// * Android ACTION_VIEW / ACTION_SEND / SEND_MULTIPLE (see MainActivity.kt)
/// * iOS "Open in…"/"Copy to FileForge" (Documents/Inbox)
class Intake with WidgetsBindingObserver {
  Intake(this.state);
  final AppState state;
  static const _channel = MethodChannel('dev.fileforge/intake');

  Future<void> init(List<String> args) async {
    state.addFiles(args.where((a) => !a.startsWith('-')));
    if (Platform.isMacOS || Platform.isAndroid) {
      _channel.setMethodCallHandler((call) async {
        if (call.method == 'files') {
          state.addFiles((call.arguments as List).cast<String>());
        }
      });
      try {
        final initial = await _channel.invokeListMethod<String>('initialFiles');
        state.addFiles(initial ?? const []);
      } catch (e) {
        debugPrint('intake: $e');
      }
    }
    if (Platform.isIOS) {
      await scanIosInbox();
      WidgetsBinding.instance.addObserver(this);
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) scanIosInbox();
  }

  /// iOS puts documents opened with the app into Documents/Inbox.
  Future<void> scanIosInbox() async {
    final inbox = Directory(p.join((await getApplicationDocumentsDirectory()).path, 'Inbox'));
    if (!await inbox.exists()) return;
    state.addFiles(inbox.listSync().whereType<File>().map((f) => f.path));
  }
}

/// Native pickers. On Android/iOS the picked documents are copied into the
/// app's cache (Storage Access Framework / security-scoped URLs), because the
/// engine works on real file paths.
Future<List<String>> pickFiles({List<String> extensions = const []}) async {
  final groups = extensions.isEmpty
      ? const <XTypeGroup>[]
      : [XTypeGroup(label: 'Compatibles', extensions: extensions, uniformTypeIdentifiers: Platform.isIOS || Platform.isMacOS ? const ['public.item'] : null)];
  final files = await openFiles(acceptedTypeGroups: groups);
  if (files.isEmpty) return const [];
  if (!(Platform.isAndroid || Platform.isIOS)) return files.map((f) => f.path).toList();
  final cache = Directory(p.join((await getTemporaryDirectory()).path, 'picked', DateTime.now().millisecondsSinceEpoch.toString()));
  await cache.create(recursive: true);
  final out = <String>[];
  for (final f in files) {
    final dest = p.join(cache.path, f.name.isEmpty ? p.basename(f.path) : f.name);
    await f.saveTo(dest);
    out.add(dest);
  }
  return out;
}

Future<String?> pickFolder() => getDirectoryPath(confirmButtonText: 'Elegir');

/// Native "Save as" dialog (desktop). Mobile returns null: outputs go to the
/// app's documents folder and are exported through the share sheet.
Future<String?> pickSaveLocation(String suggestedName) async {
  if (Platform.isAndroid || Platform.isIOS) return null;
  final ext = suggestedName.contains('.') ? suggestedName.split('.').last : null;
  final loc = await getSaveLocation(
    suggestedName: suggestedName,
    acceptedTypeGroups: ext == null ? const [] : [XTypeGroup(label: ext.toUpperCase(), extensions: [ext])],
  );
  return loc?.path;
}
