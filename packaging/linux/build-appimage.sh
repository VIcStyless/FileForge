#!/usr/bin/env bash
# Builds dist/FileForge-<version>-x86_64.AppImage and a .tar.gz from the Flutter Linux bundle.
# Usage: packaging/linux/build-appimage.sh [version]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${1:-0.2.1}"
BUNDLE="$ROOT/app/build/linux/x64/release/bundle"
DIST="$ROOT/dist"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
[ -x "$BUNDLE/fileforge" ] || { echo "Build first: (cd app && flutter build linux --release)"; exit 1; }
mkdir -p "$DIST"

# Portable tarball
tar -C "$BUNDLE/.." -czf "$DIST/FileForge-$VERSION-linux-x64.tar.gz" --transform "s,^bundle,FileForge-$VERSION," bundle

# AppDir
APPDIR="$WORK/FileForge.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps" "$APPDIR/usr/share/metainfo"
cp -r "$BUNDLE"/. "$APPDIR/usr/bin/"
cp "$ROOT/packaging/linux/dev.fileforge.fileforge.desktop" "$APPDIR/usr/share/applications/"
cp "$ROOT/packaging/linux/dev.fileforge.fileforge.desktop" "$APPDIR/"
cp "$ROOT/packaging/linux/dev.fileforge.fileforge.metainfo.xml" "$APPDIR/usr/share/metainfo/"
cp "$ROOT/app/assets/app_icon.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/dev.fileforge.fileforge.png"
cp "$ROOT/app/assets/app_icon.png" "$APPDIR/dev.fileforge.fileforge.png"
cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/fileforge" "$@"
RUN
chmod +x "$APPDIR/AppRun"

TOOL="${APPIMAGETOOL:-$WORK/appimagetool}"
if [ ! -x "$TOOL" ]; then
  curl -fsSL -o "$TOOL" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod +x "$TOOL"
fi
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APPDIR" "$DIST/FileForge-$VERSION-x86_64.AppImage"
ls -la "$DIST"
