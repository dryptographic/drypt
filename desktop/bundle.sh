#!/usr/bin/env bash
# `pnpm dist` on either machine: a DMG on macOS, a .deb on Linux.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

case "$(uname -s)" in
  Darwin) exec "$ROOT/desktop/bundle-macos.sh" ;;
  Linux) exec "$ROOT/desktop/bundle-linux.sh" ;;
  *)
    echo "unsupported platform: $(uname -s) (macOS builds the DMG, Linux the .deb)" >&2
    exit 1
    ;;
esac
