#!/usr/bin/env bash
# Builds drypt-wasm for wasm32 and generates the portal glue in public/wasm/.
#
#   ./build-wasm.sh          # release artifact (default)
#   ./build-wasm.sh debug    # faster, unoptimized artifact
#
# Requires the wasm32 target and the matching wasm-bindgen CLI
# (crates/drypt-wasm pins wasm-bindgen =0.2.130):
#
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.130
#
# The portal loads the bundle lazily at runtime; without it the portal keeps
# talking to `drypt serve` over HTTP.
set -euo pipefail
cd "$(dirname "$0")/.."

# docs/audit-snapshot.sha256 pins Cargo.lock, so this script must never
# rewrite it: a wasm build that needs lock changes is a dependency decision
# to make in a normal build and review, never a side effect of shipping glue.
cargo() { command cargo "$@" --locked; }

profile=${1:-release}
if [ "$profile" = debug ]; then
  cargo build -p drypt-wasm --target wasm32-unknown-unknown
else
  profile=release
  cargo build -p drypt-wasm --target wasm32-unknown-unknown --release
fi

target_dir=${CARGO_TARGET_DIR:-target}
wasm-bindgen "$target_dir/wasm32-unknown-unknown/$profile/drypt_wasm.wasm" \
  --target web --out-dir portal/public/wasm --out-name drypt_wasm

echo "portal glue written to portal/public/wasm/ ($profile)"
