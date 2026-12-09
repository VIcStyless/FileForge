/// Dart bindings for the FileForge Rust engine (C ABI, see engine/src/ffi.rs).
///
/// All calls return quickly: conversions run on engine threads and the UI polls
/// [FileForgeNative.jobs]. Strings cross the boundary as UTF-8 JSON.
library;

import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

typedef _StrFn = Pointer<Utf8> Function();
typedef _StrArgFn = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);
typedef _CallFn = Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>);
typedef _IdC = Bool Function(Uint64);
typedef _IdD = bool Function(int);

class EngineUnavailable implements Exception {
  EngineUnavailable(this.reason);
  final String reason;
  @override
  String toString() => 'Motor nativo no disponible: $reason';
}

/// Error returned by the engine. [category] comes from the `[auth]`,
/// `[offline]`, `[conflict]`, `[notfound]`, `[quota]` prefixes of cloud errors.
class EngineError implements Exception {
  EngineError(String raw)
      : category = RegExp(r'^\[([a-z]+)[^\]]*\]').firstMatch(raw)?.group(1),
        message = raw.replaceFirst(RegExp(r'^\[[^\]]*\]\s*'), '');
  final String? category;
  final String message;
  bool get isAuth => category == 'auth';
  bool get isOffline => category == 'offline';
  @override
  String toString() => message;
}

class FileForgeNative {
  FileForgeNative._(DynamicLibrary lib)
      : _free = lib.lookupFunction<_FreeC, _FreeD>('ff_free'),
        _info = lib.lookupFunction<_StrFn, _StrFn>('ff_info'),
        _jobs = lib.lookupFunction<_StrFn, _StrFn>('ff_jobs'),
        _submit = lib.lookupFunction<_StrArgFn, _StrArgFn>('ff_submit'),
        _setConfig = lib.lookupFunction<_StrArgFn, _StrArgFn>('ff_set_config'),
        _call2 = lib.lookupFunction<_CallFn, _CallFn>('ff_call'),
        _cancel = lib.lookupFunction<_IdC, _IdD>('ff_cancel'),
        _forget = lib.lookupFunction<_IdC, _IdD>('ff_forget');

  final _FreeD _free;
  final _StrFn _info, _jobs;
  final _StrArgFn _submit, _setConfig;
  final _IdD _cancel, _forget;
  final _CallFn _call2;

  static FileForgeNative? _instance;

  /// Loads the engine library bundled by this plugin for the current platform.
  static FileForgeNative load() {
    if (_instance != null) return _instance!;
    final errors = <String>[];
    for (final open in _candidates()) {
      try {
        final lib = open();
        lib.lookup('ff_info'); // make sure it is really our engine
        return _instance = FileForgeNative._(lib);
      } catch (e) {
        errors.add('$e');
      }
    }
    throw EngineUnavailable(errors.join(' | '));
  }

  static List<DynamicLibrary Function()> _candidates() {
    if (Platform.isWindows) return [() => DynamicLibrary.open('fileforge_engine.dll')];
    if (Platform.isAndroid) return [() => DynamicLibrary.open('libfileforge_engine.so')];
    if (Platform.isLinux) {
      final dir = File(Platform.resolvedExecutable).parent.path;
      return [
        () => DynamicLibrary.open('libfileforge_engine.so'),
        () => DynamicLibrary.open('$dir/lib/libfileforge_engine.so'),
      ];
    }
    // iOS / macOS: the Rust static library is force-loaded into the plugin framework.
    return [
      () => DynamicLibrary.open('fileforge_native.framework/fileforge_native'),
      () => DynamicLibrary.process(),
    ];
  }

  dynamic _call(Pointer<Utf8> p) {
    try {
      return jsonDecode(p.toDartString());
    } finally {
      _free(p);
    }
  }

  dynamic _callArg(_StrArgFn f, Object arg) {
    final a = jsonEncode(arg).toNativeUtf8();
    try {
      return _call(f(a));
    } finally {
      malloc.free(a);
    }
  }

  /// Version, operations, image formats, media presets, FFmpeg detection, config.
  Map<String, dynamic> info() => _call(_info()) as Map<String, dynamic>;

  /// Every job the engine holds (queued, running and finished-but-not-forgotten).
  List<Map<String, dynamic>> jobs() => (_call(_jobs()) as List).cast<Map<String, dynamic>>();

  /// Enqueue a job; returns its id or throws with the engine's message.
  int submit(Map<String, dynamic> request) {
    final r = _callArg(_submit, request) as Map<String, dynamic>;
    if (r['error'] != null) throw ArgumentError(r['error']);
    return r['id'] as int;
  }

  Map<String, dynamic> setConfig(Map<String, dynamic> config) =>
      _callArg(_setConfig, config) as Map<String, dynamic>;

  /// Blocking request/response call (see engine/src/calls.rs). Prefer [call],
  /// which runs it on a background isolate so the UI never stalls.
  dynamic callSync(String method, [Object? args]) {
    final m = method.toNativeUtf8();
    final a = jsonEncode(args ?? const {}).toNativeUtf8();
    try {
      final r = _call(_call2(m, a)) as Map<String, dynamic>;
      if (r['ok'] == true) return r['data'];
      throw EngineError('${r['error']}');
    } finally {
      malloc.free(m);
      malloc.free(a);
    }
  }

  /// [callSync] on a short-lived isolate (network, hashing, archive listing…).
  static Future<dynamic> call(String method, [Object? args]) {
    final json = jsonEncode(args ?? const {});
    return Isolate.run(() => FileForgeNative.load().callSync(method, jsonDecode(json)));
  }

  bool cancel(int id) => _cancel(id);
  bool forget(int id) => _forget(id);
}
