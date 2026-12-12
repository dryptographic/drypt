#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE="$ROOT/dist/dmg"
APP="$STAGE/Drypt.app"

# Build what the bundle contains instead of packaging whatever happens to be
# in target/. A stale desktop binary is how the DMG once shipped a shell
# compiled in Tauri's dev mode: it loaded devUrl and opened a blank window.
(cd "$ROOT/portal" && pnpm build)
cargo build --release --manifest-path "$ROOT/Cargo.toml" -p drypt-cli
# `custom-protocol` embeds the portal; without it the webview points at
# http://localhost:5173. `tauri dev` leaves the feature off on purpose.
cargo build --release --manifest-path "$ROOT/desktop/Cargo.toml" --features custom-protocol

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
