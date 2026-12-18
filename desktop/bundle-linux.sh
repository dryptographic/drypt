#!/usr/bin/env bash
# Pack the desktop shell and the node sidecar into a .deb.
#
#   ./desktop/bundle-linux.sh              # -> dist/drypt_<version>_<arch>.deb
#   SKIP_BUILD=1 ./desktop/bundle-linux.sh # pack what target/ already holds
#
# The desktop binary embeds portal/dist (the `custom-protocol` feature) and
# spawns `drypt-serve` from its own directory, so both binaries install into
# /usr/bin and nothing else has to be on PATH.
#
# Building the shell needs Tauri's Linux system libraries and the Secret
# Service client library: libwebkit2gtk-4.1-dev, libgtk-3-dev, librsvg2-dev,
# libdbus-1-dev and pkg-config (Ubuntu 24.04 / Debian 12 names). At runtime the
# shell needs a Secret Service provider (GNOME Keyring or KWallet) to hold its
# vault master key.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
ARCH="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
STAGE="$ROOT/dist/deb"
PKG="$STAGE/drypt_${VERSION}_${ARCH}"
OUT="$ROOT/dist/drypt_${VERSION}_${ARCH}.deb"
# Pin the timestamps so two builds of the same source pack the same bytes.
# dpkg-deb honours SOURCE_DATE_EPOCH; the tar fallback below passes it on.
EPOCH="${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct 2>/dev/null || echo 0)}"
export SOURCE_DATE_EPOCH="$EPOCH"

# Build what the package contains instead of packaging whatever happens to be
# in target/. A stale shell is how a release once shipped a dev-mode window.
if [ "${SKIP_BUILD:-0}" != 1 ]; then
  (cd "$ROOT/portal" && pnpm build)
  cargo build --release --manifest-path "$ROOT/Cargo.toml" -p drypt-cli
  cargo build --release --manifest-path "$ROOT/desktop/Cargo.toml" --features custom-protocol
fi

rm -rf "$PKG"
install -d "$PKG/usr/bin" "$PKG/usr/share/applications" \
  "$PKG/usr/share/icons/hicolor/1024x1024/apps" "$PKG/usr/share/metainfo" "$PKG/DEBIAN"
install -m755 "$ROOT/desktop/target/release/drypt-desktop" "$PKG/usr/bin/drypt-desktop"
install -m755 "$ROOT/target/release/drypt" "$PKG/usr/bin/drypt-serve"
install -m644 "$ROOT/desktop/drypt.desktop" "$PKG/usr/share/applications/drypt.desktop"
install -m644 "$ROOT/desktop/icons/icon.png" "$PKG/usr/share/icons/hicolor/1024x1024/apps/drypt.png"
install -m644 "$ROOT/desktop/org.drypt.desktop.metainfo.xml" \
  "$PKG/usr/share/metainfo/org.drypt.desktop.metainfo.xml"

SIZE="$(du -sk "$PKG/usr" | cut -f1)"
cat > "$PKG/DEBIAN/control" <<EOF
Package: drypt
Version: $VERSION
Architecture: $ARCH
Maintainer: drypt contributors <maintainers@drypt.network>
Installed-Size: $SIZE
Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libglib2.0-0, libdbus-1-3
Recommends: gnome-keyring
Section: net
Priority: optional
Homepage: https://github.com/dryptographic/drypt
Description: Post-quantum money built from notes and hashes
 drypt is a post-quantum monetary substrate: an append-only commitment
 ledger, shielded notes, an issuer-gated asset registry, a USD-denominated
 stable unit, an ownerless AMM, a web portal and this desktop shell, with a
 local node as a sidecar.
 .
 Devnet software: unaudited, not for real funds.
EOF

mkdir -p "$ROOT/dist"
rm -f "$OUT"
if command -v dpkg-deb >/dev/null 2>&1; then
  dpkg-deb --build --root-owner-group "$PKG" "$OUT"
else
  # A .deb is an ar archive of three members; assemble it with the tools a
  # POSIX system already has, so the package can also be built and inspected
  # off Debian. This path is what the packaging test on macOS exercises.
  # Unlike dpkg-deb's, it keeps the builder's file ownership.
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  printf '2.0\n' > "$TMP/debian-binary"
  if tar --version 2>/dev/null | grep -q 'GNU tar'; then
    STAMP=(--sort=name --mtime="@$EPOCH" --owner=0 --group=0 --numeric-owner)
  else
    STAMP=()
  fi
  tar -C "$PKG/DEBIAN" "${STAMP[@]}" -cf - . | gzip -9n > "$TMP/control.tar.gz"
  tar -C "$PKG" "${STAMP[@]}" --exclude=./DEBIAN -cf - . | gzip -9n > "$TMP/data.tar.gz"
  # -S: no object-file symbol table, which BSD ar would otherwise inject as a
  # leading __.SYMDEF member and break the archive for dpkg.
  (cd "$TMP" && ar rcS "$OUT" debian-binary control.tar.gz data.tar.gz)
fi

echo "packed: $OUT"
if command -v dpkg-deb >/dev/null 2>&1; then
  dpkg-deb --info "$OUT"
fi
