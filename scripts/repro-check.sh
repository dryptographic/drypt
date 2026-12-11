#!/usr/bin/env sh
# Rebuilds one artifact twice and compares the bytes.
#
# Rust embeds the source path in codegen hashes, so this checks determinism at
# a fixed path: a clean rebuild of the same source must reproduce the existing
# build exactly. That catches timestamps, unordered maps and build-order
# nondeterminism; path-independent builds need more than this check can prove.
#
# Usage: scripts/repro-check.sh [package] [target-relative artifact]
#   scripts/repro-check.sh                    # drypt-cli -> debug/drypt
#   scripts/repro-check.sh drypt-ledger debug/libdrypt_ledger.rlib
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

package=${1:-drypt-cli}
artifact=${2:-debug/drypt}

# Incremental compilation can repartition codegen units, which changes the
# artifact for reasons unrelated to the source.
export CARGO_INCREMENTAL=0

# The two builds use different target dirs, and OUT_DIR/build paths are
# embedded in the artifact, so both dirs are remapped to one fixed prefix (the
# source root is shared by both builds but remapped too, for stability).
target_a="$root/target"
target_a_real=$(CDPATH= cd -- "$target_a" && pwd -P)

digest() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

fresh=$(mktemp -d)
trap 'rm -rf "$fresh"' EXIT INT TERM
fresh_real=$(CDPATH= cd -- "$fresh" && pwd -P)

# Both the logical and the physical path of each target dir are remapped: on
# macOS a path under /var is reported as /private/var by the compiler, and a
# missed form leaks into the artifact.
RUSTFLAGS="--remap-path-prefix=$fresh_real=/target --remap-path-prefix=$fresh=/target --remap-path-prefix=$target_a_real=/target --remap-path-prefix=$target_a=/target --remap-path-prefix=$root=/drypt"
export RUSTFLAGS

# macOS links a random UUID and an ad-hoc signature into every Mach-O, so two
# identical links never match. They cannot be stripped at link time: the same
# flags also reach build scripts and proc macros, and arm64 macOS refuses to
# execute unsigned binaries, so the build dies with SIGKILL before linking
# anything. Normalize copies instead and compare those; the real artifacts
# stay signed and runnable.
#
# The debug map also records the object-file paths the linker was handed
# (N_OSO entries), which path remapping cannot rewrite, so strip -S drops the
# debug symbols first. What remains is code, data, symbols and the UUID - and
# the UUID is zeroed because it is random by design, not build nondeterminism.
normalized() {
    case $(uname -s) in
        Darwin)
            if command -v codesign >/dev/null 2>&1; then
                cp "$1" "$1.normalized"
                strip -S "$1.normalized" >/dev/null 2>&1 || true
                codesign --remove-signature "$1.normalized" >/dev/null 2>&1 || true
                if command -v otool >/dev/null 2>&1; then
                    uuid_off=$(otool -l "$1.normalized" | awk 'BEGIN{off=32} $1=="cmd"{cmd=$2} $1=="cmdsize"{ if(cmd=="LC_UUID"){print off+8; exit} off+=$2 }')
                    if [ -n "$uuid_off" ]; then
                        dd if=/dev/zero of="$1.normalized" bs=1 seek="$uuid_off" count=16 conv=notrunc 2>/dev/null
                    fi
                fi
                printf '%s\n' "$1.normalized"
                return
            fi
            ;;
    esac
    printf '%s\n' "$1"
}

# The first build must use the same remapping, so rebuild it under the same
# flags before comparing.
CARGO_TARGET_DIR="$target_a" cargo build -q -p "$package"
first="$target_a/$artifact"
[ -f "$first" ] || { echo "no artifact at $first" >&2; exit 1; }

CARGO_TARGET_DIR="$fresh" cargo build -q -p "$package"
second="$fresh/$artifact"
[ -f "$second" ] || { echo "no artifact at $second" >&2; exit 1; }

a=$(digest "$(normalized "$first")")
b=$(digest "$(normalized "$second")")
if [ "$a" = "$b" ]; then
    echo "reproducible: $package $artifact $a"
else
    echo "NOT reproducible: $package $artifact" >&2
    echo "  existing: $a" >&2
    echo "  rebuild:  $b" >&2
    exit 1
fi
