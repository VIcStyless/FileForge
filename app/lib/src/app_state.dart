import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:fileforge_native/fileforge_native.dart';
import 'package:flutter/material.dart' show ThemeMode;
import 'package:flutter/widgets.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:url_launcher/url_launcher.dart';

import 'platform/notifications.dart';

export 'package:fileforge_native/fileforge_native.dart' show EngineError;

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
  List<Map<String, dynamic>> get outputs => (raw['outputs'] as List? ?? const []).cast<Map<String, dynamic>>();
  List<Map<String, dynamic>> get errors => (raw['errors'] as List? ?? const []).cast<Map<String, dynamic>>();
  List<String> get inputs => (raw['inputs'] as List? ?? const []).cast<String>();
  Map<String, dynamic> get options => (raw['options'] as Map?)?.cast<String, dynamic>() ?? const {};
  int get bytesDone => (raw['bytes_done'] as num?)?.toInt() ?? 0;
  int get bytesTotal => (raw['bytes_total'] as num?)?.toInt() ?? 0;
  double get rate => (raw['rate'] as num?)?.toDouble() ?? 0;
  dynamic get result => raw['result'];
  int get createdMs => raw['created_ms'] as int? ?? 0;
  int? get startedMs => raw['started_ms'] as int?;
  int? get finishedMs => raw['finished_ms'] as int?;
  bool get isFinal => !(state == 'queued' || state == 'running');
  bool get isTransfer => op == 'cloud.upload' || op == 'cloud.download' || op == 'cloud.sync' || op == 'cloud.convert';
  Duration? get eta => rate > 1 && bytesTotal > bytesDone ? Duration(seconds: ((bytesTotal - bytesDone) / rate).round()) : null;
}

/// Human labels for engine ops (engine/src/ops/mod.rs OPS).
const opLabels = <String, String>{
  'image.convert': 'Imágenes',
  'media.convert': 'Audio y vídeo',
  'media.frames': 'Fotogramas',
  'pdf.merge': 'Unir PDF',
  'pdf.split': 'Separar PDF',
  'pdf.from_images': 'Imágenes → PDF',
  'doc.convert': 'Documentos',
  'data.convert': 'Datos',
  'archive.zip': 'Comprimir ZIP',
  'archive.tar_gz': 'Comprimir TAR.GZ',
  'archive.create': 'Comprimir',
  'archive.extract': 'Extraer',
  'archive.test': 'Verificar archivo',
  'tools.hash': 'Hashes',
  'tools.verify': 'Verificar sumas',
  'tools.du': 'Análisis de espacio',
  'meta.strip': 'Quitar metadatos',
  'fs.copy': 'Copiar',
  'fs.move': 'Mover',
  'fs.delete': 'Eliminar',
  'cloud.upload': 'Subida',
  'cloud.download': 'Descarga',
  'cloud.sync': 'Sincronización',
  'cloud.convert': 'Conversión en la nube',
};

String opLabel(String op) => opLabels[op] ?? op;

class Settings {
  Settings(this.raw);
  final Map<String, dynamic> raw;

  ThemeMode get themeMode => ThemeMode.values.byName(raw['theme'] as String? ?? 'system');
  set themeMode(ThemeMode m) => raw['theme'] = m.name;
  int get accent => raw['accent'] as int? ?? 0xFF6D3DF0;
  set accent(int v) => raw['accent'] = v;
  bool get mica => raw['mica'] as bool? ?? true;
  set mica(bool v) => raw['mica'] = v;
  int get maxConcurrency => raw['max_concurrency'] as int? ?? 2;
  set maxConcurrency(int v) => raw['max_concurrency'] = v;
  int get maxImageMb => raw['max_image_alloc_mb'] as int? ?? 1024;
  set maxImageMb(int v) => raw['max_image_alloc_mb'] = v;
  String? get ffmpegPath => raw['ffmpeg_path'] as String?;
  set ffmpegPath(String? v) => raw['ffmpeg_path'] = (v == null || v.isEmpty) ? null : v;
  String? get sofficePath => raw['soffice_path'] as String?;
  set sofficePath(String? v) => raw['soffice_path'] = (v == null || v.isEmpty) ? null : v;
  String? get outputDir => raw['output_dir'] as String?;
  set outputDir(String? v) => raw['output_dir'] = v;
  bool get notifications => raw['notifications'] as bool? ?? true;
  set notifications(bool v) => raw['notifications'] = v;
  bool get closeToTray => raw['close_to_tray'] as bool? ?? true;
  set closeToTray(bool v) => raw['close_to_tray'] = v;
  bool get openWhenDone => raw['open_when_done'] as bool? ?? false;
  set openWhenDone(bool v) => raw['open_when_done'] = v;
  // Explorer
  String get viewMode => raw['view_mode'] as String? ?? 'details';
  set viewMode(String v) => raw['view_mode'] = v;
  bool get showHidden => raw['show_hidden'] as bool? ?? false;
  set showHidden(bool v) => raw['show_hidden'] = v;
  String get sortBy => raw['sort_by'] as String? ?? 'name';
  set sortBy(String v) => raw['sort_by'] = v;
  bool get sortDesc => raw['sort_desc'] as bool? ?? false;
  set sortDesc(bool v) => raw['sort_desc'] = v;
  bool get confirmDelete => raw['confirm_delete'] as bool? ?? true;
  set confirmDelete(bool v) => raw['confirm_delete'] = v;
  List<String> get favorites => (raw['favorites'] as List? ?? const []).cast<String>();
  set favorites(List<String> v) => raw['favorites'] = v;
  List<String> get recent => (raw['recent'] as List? ?? const []).cast<String>();
  set recent(List<String> v) => raw['recent'] = v;
  // Cloud
  int get autoSyncMinutes => raw['auto_sync_minutes'] as int? ?? 0;
  set autoSyncMinutes(int v) => raw['auto_sync_minutes'] = v;
}

bool get isDesktop => Platform.isWindows || Platform.isLinux || Platform.isMacOS;
bool get isMobile => Platform.isAndroid || Platform.isIOS;

class AppState extends ChangeNotifier {
  FileForgeNative? engine;
  String? engineError;
  Map<String, dynamic> info = const {};
  Settings settings = Settings({});
  final Map<int, Job> jobs = {};
  List<Map<String, dynamic>> history = [];
  late Directory dataDir;
  Timer? _poll;
  Timer? _syncTimer;

  /// Files waiting to be processed (dropped, opened from the OS, picked).
  final List<String> pending = [];

  /// Bumped when files arrive from outside (OS "open with", share, drag & drop).
  final ValueNotifier<int> incoming = ValueNotifier(0);

  /// Navigation requests ("explorer", "cloud", "converter"…) from anywhere.
  final ValueNotifier<String?> navigate = ValueNotifier(null);

  /// Tray tooltip / taskbar updates.
  void Function(String summary, double? progress)? onActivity;

  // ---- cloud state ------------------------------------------------------------
  Map<String, dynamic> cloud = const {};
  Map<String, dynamic>? quota;
  List<Map<String, dynamic>> syncPairs = [];
  String? cloudError;
  bool cloudBusy = false;

  bool get loggedIn => cloud['logged_in'] == true;
  String get cloudServer => cloud['server'] as String? ?? '';
  Map<String, dynamic> get user => (cloud['user'] as Map?)?.cast<String, dynamic>() ?? const {};

  Future<void> init() async {
    dataDir = Directory(p.join((await getApplicationSupportDirectory()).path, 'FileForge'));
    await dataDir.create(recursive: true);
    settings = Settings(await _readJson('settings.json') as Map<String, dynamic>? ?? {});
    try {
      engine = FileForgeNative.load();
      _applyConfig();
      info = engine!.info();
    } catch (e) {
      engineError = '$e';
    }
    notifyListeners();
    if (engine != null) {
      unawaited(reloadHistory());
      unawaited(refreshCloud());
      _scheduleAutoSync();
    }
  }

  // ---- persistence -------------------------------------------------------------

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
    _scheduleAutoSync();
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
      'ffprobe_path': settings.ffmpegPath == null ? null : p.join(p.dirname(settings.ffmpegPath!), Platform.isWindows ? 'ffprobe.exe' : 'ffprobe'),
      'soffice_path': settings.sofficePath,
      // Mobile apps keep their data in the sandbox; desktop shares the CLI's folder.
      if (isMobile) 'data_dir': p.join(dataDir.path, 'engine'),
    });
    info = e.info();
  }

  bool get ffmpegAvailable => (info['ffmpeg'] as Map?)?['ffmpeg'] != null;
  String? get ffmpegVersion {
    final v = (info['ffmpeg'] as Map?)?['version'] as String?;
    return v == null ? null : (RegExp(r'version\s+(\S+)').firstMatch(v)?.group(1) ?? v.split('\n').first);
  }

  // ---- engine calls ------------------------------------------------------------

  /// Request/response call to the engine on a background isolate.
  Future<dynamic> call(String method, [Map<String, Object?> args = const {}]) async {
    if (engine == null) throw EngineError(engineError ?? 'Motor no disponible');
    return FileForgeNative.call(method, args);
  }

  /// Authenticated FileForge Cloud REST call. Session loss updates the UI.
  Future<dynamic> api(String method, String path, [Object? body]) async {
    try {
      final r = await call('cloud.api', {'method': method, 'path': path, 'body': ?body});
      if (cloudError != null) {
        cloudError = null;
        notifyListeners();
      }
      return r;
    } on EngineError catch (e) {
      if (e.isAuth) {
        await refreshCloud();
      } else if (e.isOffline) {
        cloudError = e.message;
        notifyListeners();
      }
      rethrow;
    }
  }

  Future<void> refreshCloud({bool withQuota = true}) async {
    if (engine == null) return;
    try {
      cloud = (await call('cloud.session') as Map).cast<String, dynamic>();
      syncPairs = ((await call('cloud.sync.pairs') as Map)['pairs'] as List).cast<Map<String, dynamic>>();
      if (loggedIn && withQuota) {
        quota = (await call('cloud.api', {'method': 'GET', 'path': '/quota'}) as Map).cast<String, dynamic>();
        cloudError = null;
      }
    } on EngineError catch (e) {
      if (e.isAuth) {
        cloud = (await call('cloud.session') as Map).cast<String, dynamic>();
        quota = null;
      } else {
        cloudError = e.message;
      }
    } catch (e) {
      cloudError = '$e';
    }
    notifyListeners();
  }

  Future<Map<String, dynamic>> login(String email, String password, {String? server, bool register = false, String? name}) async {
    cloudBusy = true;
    notifyListeners();
    try {
      final r = (await call(register ? 'cloud.register' : 'cloud.login', {
        'email': email,
        'password': password,
        'server': ?server,
        'display_name': ?name,
        'device_name': deviceName,
      }) as Map)
          .cast<String, dynamic>();
      await refreshCloud();
      return r;
    } finally {
      cloudBusy = false;
      notifyListeners();
    }
  }

  Future<void> logout() async {
    await call('cloud.logout');
    quota = null;
    await refreshCloud();
  }

  String get deviceName {
    final n = cloud['device_name'] as String?;
    if (n != null && n.isNotEmpty) return n;
    return Platform.localHostname;
  }

  void _scheduleAutoSync() {
    _syncTimer?.cancel();
    final m = settings.autoSyncMinutes;
    if (m <= 0) return;
    _syncTimer = Timer.periodic(Duration(minutes: m), (_) {
      final busy = jobs.values.any((j) => j.op == 'cloud.sync' && !j.isFinal);
      if (loggedIn && !busy && syncPairs.any((p) => p['paused'] != true)) {
        unawaited(run('cloud.sync', const [], const {}).catchError((_) => 0));
      }
    });
  }

  // ---- favorites / recents -------------------------------------------------------

  bool isFavorite(String path) => settings.favorites.contains(path);

  Future<void> toggleFavorite(String path) async {
    final f = List.of(settings.favorites);
    f.contains(path) ? f.remove(path) : f.add(path);
    settings.favorites = f;
    await saveSettings();
  }

  void touchRecent(Iterable<String> paths) {
    final r = List.of(settings.recent);
    for (final path in paths) {
      r.remove(path);
      r.insert(0, path);
    }
    settings.recent = r.take(40).toList();
    unawaited(_writeJson('settings.json', settings.raw));
  }

  // ---- incoming files ------------------------------------------------------------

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
      navigate.value = 'converter';
      notifyListeners();
    }
  }

  void removePending(String path) {
    pending.remove(path);
    notifyListeners();
  }

  void clearPending() {
    pending.clear();
    notifyListeners();
  }

  // ---- jobs ------------------------------------------------------------------------

  /// Where outputs go when the user did not choose: next to the input on
  /// desktop, the app's Documents/FileForge folder on mobile.
  Future<String?> defaultOutputDir() async {
    if (settings.outputDir != null) return settings.outputDir;
    if (isMobile) {
      final d = Directory(p.join((await getApplicationDocumentsDirectory()).path, 'FileForge'));
      await d.create(recursive: true);
      return d.path;
    }
    return null;
  }

  /// Submit any engine op; returns the job id.
  Future<int> run(String op, List<String> inputs, Map<String, Object?> options, {String? output, String? outputDir, bool useDefaultDir = true}) async {
    final e = engine;
    if (e == null) throw EngineError(engineError ?? 'Motor no disponible');
    final opts = Map<String, Object?>.from(options)..removeWhere((k, v) => v == null);
    final id = e.submit({
      'op': op,
      'inputs': inputs,
      'output_dir': outputDir ?? (useDefaultDir ? await defaultOutputDir() : null),
      'output': ?output,
      'options': opts,
    });
    if (!op.startsWith('fs.') && !op.startsWith('cloud.')) touchRecent(inputs);
    _startPolling();
    _pollOnce();
    return id;
  }

  /// Wait for a job to finish (dialogs that need the result).
  Future<Job> wait(int id) async {
    while (true) {
      final j = jobs[id];
      if (j != null && j.isFinal) return j;
      await Future<void>.delayed(const Duration(milliseconds: 120));
    }
  }

  void cancel(int id) => engine?.cancel(id);

  void cancelAll() {
    for (final j in jobs.values.where((j) => !j.isFinal)) {
      engine?.cancel(j.id);
    }
  }

  void dismiss(int id) {
    jobs.remove(id);
    engine?.forget(id);
    notifyListeners();
  }

  void clearFinished() {
    for (final j in jobs.values.where((j) => j.isFinal).toList()) {
      engine?.forget(j.id);
    }
    jobs.removeWhere((_, j) => j.isFinal);
    notifyListeners();
  }

  int get activeCount => jobs.values.where((j) => !j.isFinal).length;
  int get activeTransfers => jobs.values.where((j) => j.isTransfer && !j.isFinal).length;

  void _startPolling() {
    _poll ??= Timer.periodic(const Duration(milliseconds: 200), (_) => _pollOnce());
  }

  void _pollOnce() {
    final e = engine;
    if (e == null) return;
    final now = e.jobs();
    var anyActive = false;
    for (final raw in now) {
      final j = Job(raw);
      final prev = jobs[j.id];
      jobs[j.id] = j;
      if (!j.isFinal) anyActive = true;
      if (j.isFinal && (prev == null || !prev.isFinal)) _onFinished(j);
    }
    if (!anyActive) {
      _poll?.cancel();
      _poll = null;
      onActivity?.call('FileForge', null);
      unawaited(Notifications.instance.stopBackgroundWork());
    } else {
      final active = jobs.values.where((j) => !j.isFinal).toList();
      final prog = active.fold<double>(0, (a, j) => a + j.progress) / active.length;
      onActivity?.call('${active.length} tarea(s) · ${(prog * 100).round()} %', prog);
      if (isMobile) unawaited(Notifications.instance.backgroundWork(active.length, prog));
    }
    notifyListeners();
  }

  void _onFinished(Job j) {
    unawaited(reloadHistory());
    if (j.op.startsWith('cloud.')) unawaited(refreshCloud());
    if (j.op.startsWith('fs.') || j.op == 'tools.du') return;
    final ok = j.state == 'done';
    if (settings.notifications && j.op != 'cloud.sync') {
      final title = switch (j.state) {
        'done' => '${opLabel(j.op)}: completado',
        'partial' => '${opLabel(j.op)}: completado con errores',
        'cancelled' => '${opLabel(j.op)}: cancelado',
        _ => '${opLabel(j.op)}: error',
      };
      unawaited(Notifications.instance.show(j.id, title, j.message, payload: j.outputs.isNotEmpty ? j.outputs.first['path'] as String? : null));
    }
    if (ok && settings.openWhenDone && isDesktop && j.outputs.isNotEmpty) {
      final path = j.outputs.first['path'] as String;
      if (!path.startsWith('cloud:')) unawaited(revealInFolder(path));
    }
  }

  Future<void> reloadHistory() async {
    try {
      history = ((await call('history.list', {'limit': 400}) as Map)['items'] as List).cast<Map<String, dynamic>>();
      notifyListeners();
    } catch (_) {}
  }

  Future<void> clearHistory() async {
    await call('history.clear');
    history = [];
    notifyListeners();
  }
}

/// Show a file in the system file manager (selects it where supported).
Future<void> revealInFolder(String path) async {
  try {
    if (Platform.isWindows) {
      await Process.start('explorer.exe', ['/select,', path]);
    } else if (Platform.isMacOS) {
      await Process.start('open', ['-R', path]);
    } else if (Platform.isLinux) {
      final dir = FileSystemEntity.isDirectorySync(path) ? path : p.dirname(path);
      await Process.start('xdg-open', [dir]);
    } else {
      await openWithSystem(path);
    }
  } catch (e) {
    debugPrint('revealInFolder: $e');
  }
}

/// Open a file with its default application.
Future<void> openWithSystem(String path) async {
  try {
    if (Platform.isLinux) {
      await Process.start('xdg-open', [path]);
    } else if (Platform.isWindows) {
      await Process.start('cmd', ['/c', 'start', '', path]);
    } else {
      await launchUrl(Uri.file(path));
    }
  } catch (e) {
    debugPrint('openWithSystem: $e');
  }
}

String formatBytes(num b) {
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  var v = b.toDouble();
  var i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return '${v.toStringAsFixed(i == 0 ? 0 : 1)} ${u[i]}';
}
