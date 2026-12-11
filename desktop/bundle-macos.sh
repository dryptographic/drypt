#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE="$ROOT/dist/dmg"
APP="$STAGE/Drypt.app"
rm -rf "$ROOT/dist"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/desktop/target/release/drypt-desktop" "$APP/Contents/MacOS/Drypt"
cp "$ROOT/target/release/drypt" "$APP/Contents/Resources/drypt-serve"
cp "$ROOT/desktop/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/desktop/icons/Drypt.icns" "$APP/Contents/Resources/Drypt.icns"
ln -s /Applications "$STAGE/Applications"
codesign --force --sign - "$APP/Contents/Resources/drypt-serve"
codesign --force --sign - "$APP"
codesign --verify --strict --verbose=2 "$APP"
rm -f "$ROOT/dist/Drypt.dmg"
if ! hdiutil create -volname "Drypt" -srcfolder "$STAGE" -ov -format UDZO "$ROOT/dist/Drypt.dmg"; then
  # Sandboxes that cannot attach a disk device fall back to a hybrid HFS image.
  hdiutil makehybrid -hfs -hfs-volume-name "Drypt" -o "$ROOT/dist/Drypt.dmg" "$STAGE"
fi
