#!/usr/bin/env bash
# Installs the release bundle for the current user (~/.local), registering the
# .desktop entry, icon and MIME types so file managers offer "Open with FileForge".
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUNDLE="$ROOT/app/build/linux/x64/release/bundle"
DEST="$HOME/.local/opt/fileforge"
mkdir -p "$DEST" "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
cp -r "$BUNDLE"/. "$DEST/"
ln -sf "$DEST/fileforge" "$HOME/.local/bin/fileforge"
sed "s#^Exec=fileforge#Exec=$DEST/fileforge#" "$ROOT/packaging/linux/dev.fileforge.fileforge.desktop" > "$HOME/.local/share/applications/dev.fileforge.fileforge.desktop"
cp "$ROOT/app/assets/app_icon.png" "$HOME/.local/share/icons/hicolor/256x256/apps/dev.fileforge.fileforge.png"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "FileForge instalado en $DEST"
