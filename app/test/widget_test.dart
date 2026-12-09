import 'package:fileforge/src/app_state.dart';
import 'package:fileforge/src/ui/common.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('formatBytes uses binary units', () {
    expect(formatBytes(0), '0 B');
    expect(formatBytes(1536), '1.5 KB');
    expect(formatBytes(20 * 1024 * 1024), '20.0 MB');
  });

  test('kindOf classifies by extension', () {
    expect(kindOf('foto.JPG'), 'image');
    expect(kindOf('song.flac'), 'audio');
    expect(kindOf('clip.mkv'), 'video');
    expect(kindOf('informe.pdf'), 'pdf');
    expect(kindOf('datos.xlsx'), 'sheet');
    expect(kindOf('copia.7z'), 'archive');
    expect(kindOf('sin_extension'), 'file');
  });

  test('settings defaults are safe', () {
    final s = Settings({});
    expect(s.confirmDelete, isTrue);
    expect(s.viewMode, 'details');
    expect(s.autoSyncMinutes, 0);
    expect(s.favorites, isEmpty);
  });

  test('job exposes transfer metrics', () {
    final j = Job({'id': 1, 'op': 'cloud.upload', 'state': 'running', 'progress': 0.5, 'bytes_done': 50, 'bytes_total': 100, 'rate': 10.0});
    expect(j.isTransfer, isTrue);
    expect(j.isFinal, isFalse);
    expect(j.eta, const Duration(seconds: 5));
    expect(opLabel('cloud.sync'), 'Sincronización');
  });
}
