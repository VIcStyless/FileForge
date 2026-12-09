import 'package:fileforge/src/tools.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('suggestTool picks the right tool for dropped files', () {
    expect(suggestTool(['/a/x.png', '/a/y.JPG']).op, 'image.convert');
    expect(suggestTool(['/a/x.pdf']).op, 'pdf.split');
    expect(suggestTool(['/a/x.pdf', '/a/y.pdf']).op, 'pdf.merge');
    expect(suggestTool(['/a/song.flac']).op, 'media.convert');
    expect(suggestTool(['/a/b.tar.gz']).op, 'archive.extract');
    expect(suggestTool(['/a/data.csv']).op, 'data.convert');
    expect(suggestTool(['/a/mixed.png', '/a/doc.pdf']).op, 'archive.zip');
  });

  test('every tool maps to an engine op and accepts its own extensions', () {
    const engineOps = {
      'image.convert', 'media.convert', 'pdf.merge', 'pdf.split', 'pdf.from_images',
      'archive.zip', 'archive.tar_gz', 'archive.extract', 'data.convert',
    };
    for (final t in tools) {
      expect(engineOps, contains(t.op));
      for (final e in t.extensions) {
        expect(t.accepts('/x/file.$e'), isTrue);
      }
    }
  });
}
