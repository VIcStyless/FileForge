#!/usr/bin/env bash
# Packs app/build/macos/Build/Products/Release/FileForge.app into dist/FileForge-<v>-macos.dmg.
# Without a Developer ID the app is ad-hoc signed and Gatekeeper blocks the first
# launch (macOS 15+: System Settings → Privacy & Security → Open Anyway; macOS
# 12–14: right-click → Open). See docs/platforms/macos.md for notarization.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="${1:-0.2.1}"
APP="$ROOT/app/build/macos/Build/Products/Release/FileForge.app"
DIST="$ROOT/dist"
mkdir -p "$DIST"
if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --deep --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP"
else
  codesign --deep --force --sign - "$APP"
fi
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "FileForge" -srcfolder "$STAGE" -ov -format UDZO "$DIST/FileForge-$VERSION-macos-universal.dmg"
rm -rf "$STAGE"
