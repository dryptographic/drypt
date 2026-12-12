# drypt

Post-quantum monetary substrate: an append-only commitment ledger, shielded
notes, a stable unit, an ownerless AMM, connectors, an agent runtime, and a web
portal with a Tauri desktop shell.

Everything here is a working prototype on production primitives (ML-DSA-65,
ML-KEM-768, BLAKE3) and is **unaudited** - do not put real funds anywhere near
it yet. The audit brief lives in `docs/audit-scope.md`.

## Quick start

Requires Rust 1.87+ (edition 2024) and, for the portal, pnpm.

    cargo test --workspace                    # the Rust suite
    cargo run -p drypt-cli -- demo             # narrated protocol walkthrough
    cargo run -p drypt-cli -- serve            # node + sandboxes on 127.0.0.1:8787
    cargo run --release -p drypt-cli -- bench  # primitive sizes and timings

    pnpm install                              # in the repo root
    pnpm -C portal dev                        # Vite on :5173, proxying the node

`drypt serve` exposes `POST /rpc` (the node contract), `POST /vault` (stable
unit sandbox), `POST /amm` (pool sandbox), `POST /asset` (coin registry and
mint marks), `POST /directory` (the signed @handle directory), and `GET
/health` (which advertises the API level, so a client can refuse a stale
node). Set
`DRYPT_SERVE_TOKEN` to require a bearer token on the POST routes; build the
portal with the same value in `VITE_DRYPT_TOKEN` so it can send it.

Pass `--data-dir PATH` (or set `DRYPT_DATA_DIR`) to make the served state
durable: the node replays its block log and the sandboxes replay their action
journal at boot, and every accepted block or sandbox action is fsynced before
the client hears about it - so a wallet's funds, its vault position and the
pool survive a restart. The desktop shell passes its app-local data directory
automatically.

The portal has six screens - Home, Wallet, Create, Stable, Market and Network -
and can run the node in the page with `VITE_DRYPT_TRANSPORT=wasm` after `pnpm
-C portal wasm`.
The Wallet screen also spends notes: `WasmWallet` derives keys from a recovery
phrase in the page, and the node only ever sees commitments and nullifiers.
One unlock is shared by every screen for the session, and locking drops it.
The desktop shell (`desktop/`) embeds the built portal in Tauri 2 and keeps
secrets in the OS keychain.

## Layout

- `crates/` - the Rust workspace: crypto, note, wallet, ledger, rpc, node,
  stable, amm, connectors, agent, consensus, wasm, research prototypes, and the
  `drypt` CLI.
- `portal/` - the Vite + TypeScript web portal.
- `desktop/` - the Tauri 2 macOS shell (keychain, settings, sidecar node).
- `docs/` - audit scope, research spikes, connector contract, and ADRs
  (`docs/adr/`).

The node's durable state is two append-only files: `<data-dir>/blocks.log`
(hex blocks, one per line) and `<data-dir>/sandbox.jsonl` (the vault, pool,
asset and directory requests, replayed in order). A torn final line from a crash is truncated on
the next open; any other malformed line is reported as corruption instead of
being skipped.

`AGENT.md` is the orientation for agents and humans working in the repo;
`HANDOFF.md` is the loop ledger and `TODO.md` the human-facing work list.
`docs/dryptographic-manifest.md` is the constitution: what drypt is, what it
claims, and the gates it has not passed yet.

## License

MIT - see `LICENSE`.
