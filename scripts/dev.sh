#!/usr/bin/env sh
# One command for the dev loop: a current node plus the portal pointed at it.
#
# The node defaults to 8788, not 8787: a `drypt serve` from an older build may
# already hold 8787, and the portal needs /amm and /asset as well as /rpc and
# /vault. This script never touches a port it did not start - if the port is
# taken it says so and exits. Ctrl-C stops the node it started.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

usage() {
    cat <<'EOF'
Usage: scripts/dev.sh [--node-port N] [--portal-port N] [--data-dir PATH]
  scripts/dev.sh --node-port 8790

Environment: DRYPT_NODE_PORT, PORTAL_PORT, DRYPT_DATA_DIR (defaults 8788,
5173, /tmp/drypt-devnet-<node port>). DRYPT_SERVE_TOKEN, when set, is used by
the node and handed to the portal as VITE_DRYPT_TOKEN.
EOF
}

node_port=${DRYPT_NODE_PORT:-8788}
portal_port=${PORTAL_PORT:-5173}
data_dir=${DRYPT_DATA_DIR:-}

while [ $# -gt 0 ]; do
    case $1 in
        --node-port) node_port=${2:?--node-port needs a value}; shift 2 ;;
        --portal-port) portal_port=${2:?--portal-port needs a value}; shift 2 ;;
        --data-dir) data_dir=${2:?--data-dir needs a value}; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
    esac
done

# Default the data dir after parsing so it follows --node-port.
: "${data_dir:=/tmp/drypt-devnet-$node_port}"

in_use() {
    if command -v lsof >/dev/null 2>&1; then
        lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1
    else
        nc -z 127.0.0.1 "$1" >/dev/null 2>&1
    fi
}

if in_use "$node_port"; then
    echo "port $node_port is already in use - pass --node-port N" >&2
    exit 1
fi
if in_use "$portal_port"; then
    echo "port $portal_port is already in use - pass --portal-port N" >&2
    exit 1
fi

echo "· building drypt-cli"
cargo build -p drypt-cli

mkdir -p "$data_dir"
node_url="http://127.0.0.1:$node_port"
./target/debug/drypt serve "127.0.0.1:$node_port" --data-dir "$data_dir" &
node_pid=$!

cleanup() {
    trap - EXIT INT TERM
    kill "$node_pid" 2>/dev/null || true
    wait "$node_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

i=0
while [ "$i" -lt 30 ]; do
    if curl -fsS --max-time 1 "$node_url/health" >/dev/null 2>&1; then
        break
    fi
    i=$((i + 1))
    sleep 1
done
if [ "$i" -ge 30 ]; then
    echo "the node did not answer $node_url/health within 30s" >&2
    exit 1
fi

echo "· node   $node_url  (data: $data_dir, pid $node_pid)"
echo "· portal http://localhost:$portal_port  (proxying to $node_url)"
echo "  Ctrl-C stops both."

cd portal
# The workspace binary avoids pnpm's global config, which restricted sandboxes
# cannot read; pnpm is the fallback when node_modules is not installed.
if [ -x node_modules/.bin/vite ]; then
    VITE_DRYPT_TOKEN=${VITE_DRYPT_TOKEN:-${DRYPT_SERVE_TOKEN:-}} \
    DRYPT_NODE="$node_url" \
        node_modules/.bin/vite --port "$portal_port" --strictPort
else
    VITE_DRYPT_TOKEN=${VITE_DRYPT_TOKEN:-${DRYPT_SERVE_TOKEN:-}} \
    DRYPT_NODE="$node_url" \
        pnpm exec vite --port "$portal_port" --strictPort
fi
