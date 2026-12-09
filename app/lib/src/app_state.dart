import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:fileforge_native/fileforge_native.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import 'platform/notifications.dart';
import 'tools.dart';

/// A job as reported by the engine (engine/src/jobs.rs `Status`).
class Job {
  Job(this.raw);
  final Map<String, dynamic> raw;

  int get id => raw['id'] as int;
  String get op => raw['op'] as String;
  String get state => raw['state'] as String;
  double get progress => (raw['progress'] as num).toDouble();
  String get message => raw['message'] as String? ?? '';
  String? get current => raw['current'] as String?;
  List<Map<String, dynamic>> get outputs => (raw['outputs'] as List).cast<Map<String, dynamic>>();
  List<Map<String, dynamic>> get errors => (raw['errors'] as List).cast<Map<String, dynamic>>();
  int get createdMs => raw['created_ms'] as int;
  int? get startedMs => raw['started_ms'] as int?;
  int? get finishedMs => raw['finished_ms'] as int?;
  bool get isFinal => !(state == 'queued' || state == 'running');
  Tool get tool => toolFor(op);
}

/// One finished job, persisted between sessions.
class HistoryEntry {
  HistoryEntry(this.raw);
  final Map<String, dynamic> raw;

  factory HistoryEntry.fromJob(Job j, List<String> inputs) => HistoryEntry({
        ...j.raw,
        'inputs': inputs,
      });

  Job get job => Job(raw);
  List<String> get inputs => (raw['inputs'] as List? ?? const []).cast<String>();
}

class Settings {
  Settings(this.raw);
  final Map<String, dynamic> raw;

  ThemeMode get themeMode => ThemeMode.values.byName(raw['theme'] as String? ?? 'system');
  set themeMode(ThemeMode m) => raw['theme'] = m.name;
  int get maxConcurrency => raw['max_concurrency'] as int? ?? 2;
  set maxConcurrency(int v) => raw['max_concurrency'] = v;
  int get maxImageMb => raw['max_image_alloc_mb'] as int? ?? 1024;
  set maxImageMb(int v) => raw['max_image_alloc_mb'] = v;
  String? get ffmpegPath => raw['ffmpeg_path'] as String?;
  set ffmpegPath(String? v) => raw['ffmpeg_path'] = (v == null || v.isEmpty) ? null : v;
  String? get outputDir => raw['output_dir'] as String?;
  set outputDir(String? v) => raw['output_dir'] = v;
  bool get notifications => raw['notifications'] as bool? ?? true;
  set notifications(bool v) => raw['notifications'] = v;
  bool get closeToTray => raw['close_to_tray'] as bool? ?? true;
  set closeToTray(bool v) => raw['close_to_tray'] = v;
  bool get openWhenDone => raw['open_when_done'] as bool? ?? false;
  set openWhenDone(bool v) => raw['open_when_done'] = v;
}

bool get isDesktop => Platform.isWindows || Platform.isLinux || Platform.isMacOS;
bool get isMobile => Platform.isAndroid || Platform.isIOS;

class AppState extends ChangeNotifier {
  FileForgeNative? engine;
  String? engineError;
  Map<String, dynamic> info = const {};
  Settings settings = Settings({});
  final Map<int, Job> jobs = {};
  final Map<int, List<String>> _inputs = {};
  List<HistoryEntry> history = [];
  late Directory dataDir;
  Timer? _poll;

  /// Files waiting to be processed (dropped, opened from the OS, picked).
  final List<String> pending = [];

  /// Called when files arrive from outside (OS open, share, drag & drop).
  final ValueNotifier<int> incoming = ValueNotifier(0);

  /// Tray tooltip / taskbar updates.
  void Function(String summary, double? progress)? onActivity;

  Future<void> init() async {
    dataDir = Directory(p.join((await getApplicationSupportDirectory()).path, 'FileForge'));
    await dataDir.create(recursive: true);
    settings = Settings(await _readJson('settings.json') as Map<String, dynamic>? ?? {});
    history = ((await _readJson('history.json') as List?) ?? const [])
        .map((e) => HistoryEntry((e as Map).cast<String, dynamic>()))
        .toList();
    try {
      engine = FileForgeNative.load();
      _applyConfig();
      info = engine!.info();
    } catch (e) {
      engineError = '$e';
    }
    notifyListeners();
  }

  // ---- persistence ----------------------------------------------------------

  Future<Object?> _readJson(String name) async {
    final f = File(p.join(dataDir.path, name));
    if (!await f.exists()) return null;
    try {
      return jsonDecode(await f.readAsString());
    } catch (_) {
      return null; // corrupt file: start fresh rather than crash
    }
  }

  Future<void> _writeJson(String name, Object data) async {
    final f = File(p.join(dataDir.path, name));
    final tmp = File('${f.path}.tmp');
    await tmp.writeAsString(jsonEncode(data));
    await tmp.rename(f.path);
  }

  Future<void> saveSettings() async {
    _applyConfig();
    await _writeJson('settings.json', settings.raw);
    notifyListeners();
  }

  void _applyConfig() {
    final e = engine;
    if (e == null) return;
    e.setConfig({
      'max_concurrency': settings.maxConcurrency,
      'max_image_alloc_mb': settings.maxImageMb,
      'ffmpeg_path': settings.ffmpegPath,
      'ffprobe_path': settings.ffmpegPath == null
          ? null
          : p.join(p.dirname(settings.ffmpegPath!), Platform.isWindows ? 'ffprobe.exe' : 'ffprobe'),
    });
    info = e.info();
  }

  void refreshInfo() {
    if (engine != null) info = engine!.info();
    notifyListeners();
  }

  bool get ffmpegAvailable => (info['ffmpeg'] as Map?)?['ffmpeg'] != null;
  String? get ffmpegVersion => (info['ffmpeg'] as Map?)?['version'] as String?;
  List<String> get hwEncoders => ((info['ffmpeg'] as Map?)?['hw_encoders'] as List? ?? const []).cast<String>();

  // ---- incoming files -------------------------------------------------------

  void addFiles(Iterable<String> paths) {
    var added = 0;
    for (final path in paths) {
      if (path.isEmpty || pending.contains(path)) continue;
      if (!File(path).existsSync() && !Directory(path).existsSync()) continue;
      pending.add(path);
      added++;
    }
    if (added > 0) {
      incoming.value++;
      notifyListeners();
    }
  }

  void removePending(String path) {
    pending.remove(path);
    notifyListeners();
  }

  /// [newIndex] is already adjusted for the removed item (onReorderItem).
  void reorderPending(int oldIndex, int newIndex) {
    pending.insert(newIndex, pending.removeAt(oldIndex));
    notifyListeners();
  }

  void clearPending() {
    pending.clear();
    notifyListeners();
  }

  // ---- jobs -----------------------------------------------------------------

  /// Where outputs go when the user did not choose: next to the input on
  /// desktop, the app's Documents/FileForge folder on mobile (visible in the
  /// iOS Files app, shareable on Android).
  Future<String?> defaultOutputDir() async {
    if (settings.outputDir != null) return settings.outputDir;
    if (isMobile) {
      final d = Directory(p.join((await getApplicationDocumentsDirectory()).path, 'FileForge'));
      await d.create(recursive: true);
      return d.path;
    }
    return null;
  }

  Future<int> submit(Tool tool, List<String> inputs, Map<String, Object?> options, {String? output, String? outputDir}) async {
    final e = engine;
    if (e == null) throw StateError(engineError ?? 'Motor no disponible');
    final opts = Map<String, Object?>.from(options)..removeWhere((k, v) => v == null || v == '0' || v == 0 && k.startsWith('max_'));
    for (final k in ['max_width', 'max_height', 'quality', 'crf', 'level']) {
      final v = opts[k];
      if (v is String) opts[k] = int.tryParse(v);
      if (v is double) opts[k] = v.round();
    }
    final id = e.submit({
      'op': tool.op,
      'inputs': inputs,
      'output_dir': outputDir ?? await defaultOutputDir(),
      'output': ?output,
      'options': opts,
    });
    _inputs[id] = List.of(inputs);
    _startPolling();
    _pollOnce();
    return id;
  }

  void cancel(int id) => engine?.cancel(id);

  void cancelAll() {
    for (final j in jobs.values.where((j) => !j.isFinal)) {
      engine?.cancel(j.id);
    }
  }

  void dismiss(int id) {
    jobs.remove(id);
    notifyListeners();
  }

  void clearFinished() {
    jobs.removeWhere((_, j) => j.isFinal);
    notifyListeners();
  }

  int get activeCount => jobs.values.where((j) => !j.isFinal).length;

  void _startPolling() {
    _poll ??= Timer.periodic(const Duration(milliseconds: 200), (_) => _pollOnce());
  }

  void _pollOnce() {
    final e = engine;
    if (e == null) return;
    final list = e.jobs();
    for (final raw in list) {
      final j = Job(raw);
      final prev = jobs[j.id];
      jobs[j.id] = j;
      if (j.isFinal && (prev == null || !prev.isFinal)) _onFinished(j);
    }
    final active = jobs.values.where((j) => !j.isFinal).toList();
    if (active.isEmpty) {
      _poll?.cancel();
      _poll = null;
      onActivity?.call('FileForge — sin tareas', null);
      Notifications.instance.stopBackgroundWork();
    } else {
      final avg = active.map((j) => j.progress).reduce((a, b) => a + b) / active.length;
      onActivity?.call('FileForge — ${active.length} en curso (${(avg * 100).round()} %)', avg);
      Notifications.instance.backgroundWork(active.length, avg);
    }
    notifyListeners();
  }

  void _onFinished(Job j) {
    engine?.forget(j.id);
    history.insert(0, HistoryEntry.fromJob(j, _inputs.remove(j.id) ?? const []));
    if (history.length > 500) history = history.sublist(0, 500);
    unawaited(_writeJson('history.json', history.map((h) => h.raw).toList()));
    if (settings.notifications) {
      final title = switch (j.state) {
        'done' => '${j.tool.title}: completado',
        'partial' => '${j.tool.title}: completado con errores',
        'cancelled' => '${j.tool.title}: cancelado',
        _ => '${j.tool.title}: error',
      };
      final firstOut = j.outputs.isEmpty ? null : j.outputs.first['path'] as String;
      Notifications.instance.show(j.id, title, j.message, payload: firstOut);
    }
    if (settings.openWhenDone && j.state == 'done' && j.outputs.isNotEmpty && isDesktop) {
      revealInFolder(j.outputs.first['path'] as String);
    }
  }

  Future<void> clearHistory() async {
    history.clear();
    await _writeJson('history.json', []);
    notifyListeners();
  }

  Future<void> removeHistory(HistoryEntry h) async {
    history.remove(h);
    await _writeJson('history.json', history.map((h) => h.raw).toList());
    notifyListeners();
  }
}

/// Show a file in the system file manager (Explorer / Finder / Files).
Future<void> revealInFolder(String path) async {
  try {
    if (Platform.isWindows) {
      await Process.start('explorer.exe', ['/select,', path]);
    } else if (Platform.isMacOS) {
      await Process.start('open', ['-R', path]);
    } else if (Platform.isLinux) {
      // FileManager1 D-Bus (Nautilus, Dolphin, Nemo…) selects the file; fall back to xdg-open on the folder.
      final r = await Process.run('dbus-send', [
        '--session', '--print-reply', '--dest=org.freedesktop.FileManager1', '--type=method_call',
        '/org/freedesktop/FileManager1', 'org.freedesktop.FileManager1.ShowItems',
        'array:string:${Uri.file(path)}', 'string:',
      ]);
      if (r.exitCode != 0) {
        await Process.start('xdg-open', [FileSystemEntity.isDirectorySync(path) ? path : p.dirname(path)]);
      }
    }
  } catch (e) {
    debugPrint('revealInFolder: $e');
  }
}

/// Open a file with its default application.
Future<void> openWithSystem(String path) async {
  try {
    if (Platform.isWindows) {
      await Process.start('cmd', ['/c', 'start', '', path], runInShell: false);
    } else if (Platform.isMacOS) {
      await Process.start('open', [path]);
    } else if (Platform.isLinux) {
      await Process.start('xdg-open', [path]);
    }
  } catch (e) {
    debugPrint('openWithSystem: $e');
  }
}

String formatBytes(num b) {
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  var i = 0;
  var v = b.toDouble();
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return '${v.toStringAsFixed(i == 0 ? 0 : 1)} ${u[i]}';
}
