# AGENT.md

Orientation for agents and humans working in this repository.

## Repository layout

- `crates/`: the Rust workspace: crypto, note, ledger, rpc, node, stable, amm,
  connectors, agent, consensus, wasm, research prototypes, and the `drypt` CLI.
- `portal/`: the Vite + TypeScript web portal (wallet, vault, trade, cloud).
- `docs/`: integration notes, e.g. `docs/thaypley-connector.md`, and the
  constitution, `docs/dryptographi-manifest.md`: read it before changing an
  invariant; `docs/adr/` records the decisions behind the primitives.
  `docs/launch-readiness.md` is the gate scorecard, `docs/run-a-node.md` the
  operator guide and `docs/mirroring.md` the remote policy.

## Rust workspace

Requires Rust 1.87+ (edition 2024).

    cargo test --workspace                  # the whole suite
    cargo run -p drypt-cli -- demo          # narrated protocol walkthrough
    cargo run -p drypt-cli -- serve         # node contract on http://127.0.0.1:8787
    cargo run -p drypt-cli -- node start    # same node, detached (no window)
    cargo run -p drypt-cli -- serve --data-dir ./node-data  # ... with a durable chain
    cargo run --release -p drypt-cli -- bench  # primitive sizes and timings

## Portal (pnpm)

The app lives in `portal/` and is a member of the pnpm workspace declared in
`pnpm-workspace.yaml` at the repository root. Start a node first with
`drypt serve`, then from `portal/`:

    pnpm install        # once
    pnpm dev            # Vite on :5173, proxying /rpc /vault /health to :8787
    pnpm build          # tsc typecheck + production build into dist/
    pnpm preview        # serve the built app
    pnpm typecheck      # tsc --noEmit only
    pnpm test           # node's built-in runner over portal/tests

`scripts/repro-check.sh [package] [artifact]` rebuilds one artifact twice
(incremental compilation off, a fresh target dir for the second build, target
paths remapped, and on macOS the linker UUID and ad-hoc signature stripped)
and compares the bytes: a clean rebuild of the same source must reproduce the
existing build exactly. Rust embeds the source path in codegen hashes, so this
checks determinism at a fixed path, not path-independence; the shipped app is
ad-hoc signed at packaging time.

`pnpm dist` from the repository root builds both release binaries (root
`drypt` and `desktop/drypt-desktop`) and packages them for this machine via
`desktop/bundle.sh`: `dist/Drypt.dmg` on macOS (`bundle-macos.sh`),
`dist/drypt_<version>_<arch>.deb` on Linux (`bundle-linux.sh`, which installs
both binaries into `/usr/bin` beside the desktop entry, icon and AppStream
metadata). Building the Linux shell needs Tauri's system libraries and the
Secret Service client library (libwebkit2gtk-4.1-dev, libgtk-3-dev,
librsvg2-dev, libdbus-1-dev, pkg-config); at runtime it needs a Secret Service
provider (GNOME Keyring or KWallet) to hold the vault's master key.

`pnpm wasm` builds `drypt-wasm` for wasm32 and generates the glue in
`portal/public/wasm/` (needs `rustup target add wasm32-unknown-unknown` and
`cargo install wasm-bindgen-cli --version 0.2.130`). The portal loads it lazily:
with `VITE_DRYPT_TRANSPORT=wasm` the `/rpc` calls run in the page and the vault
sandbox keeps using HTTP; without the bundle it falls back to HTTP. The same
bundle carries `WasmWallet`, which the Wallet screen uses to derive keys from a
phrase and spend notes in the page: the portal's Spend card needs it even when
the node transport is HTTP. It also carries the issuer helpers
(`issuer_commitment`, `sign_mint`): the Assets screen generates an issuer seed,
keeps it in local storage, seals the mint note and signs the mint record in the
page, so the seed is never sent to the node.

`pnpm dev` is the intended workflow: the dev server proxies the three HTTP
surfaces to `drypt serve`. A built or previewed app has no proxy, so point it at
the node at build time (the server answers CORS):

    VITE_DRYPT_ENDPOINT=http://127.0.0.1:8787 pnpm build

If the node requires a bearer token (`DRYPT_SERVE_TOKEN`), give the portal the
same value at build time: `VITE_DRYPT_TOKEN=... pnpm build`. The desktop shell
can call `setAuthToken` at runtime instead of embedding it.

If pnpm cannot read its global config or store (restricted sandboxes), redirect
HOME into the workspace:

    HOME=$PWD/.pnpm-home pnpm install

## The wire contract

- `crates/drypt-rpc` is the single JSON contract; `portal/src/wire.ts` is its
  typed mirror (types, request builders, strict decoders) and `portal/src/rpc.ts`
  is the transport. Requests are tagged by `method` (`status`, `note`, `assets`,
  `asset`, `draft`, `submit`). `draft` assembles the next block from notes,
  nullifiers and issuance records without applying it, so a wallet that knows
  its nullifier never reimplements the MMR. `assets` lists the fungible asset registry the node
  holds and `asset` looks one up by 32-byte hex id; a minted total, a cap, the
  remaining issuance and a per-mint limit cross the wire as decimal strings
  because they are `u128`/`u64`, and a policy crosses as the list of its key
  commitments with its threshold.
- `POST /rpc` serves that contract. `GET /health` is liveness.
- `POST /vault` is the portal's stable-unit sandbox (open, deposit, mint,
  stability, unstake, claim, liquidate, redeem, reset, status). It runs the
  real `drypt-stable` engine and is deliberately separate from `drypt-rpc`.
  With `serve --price-policy KEY[,KEY...]` (plus `--price-max-age-ms` and
  `--price-max-spread-bps`) a raw `price` is refused and the request must
  carry `price_quotes`, the ML-DSA-65-signed observations `drypt-oracle`
  checks against the feeder policy; the state reports `price_source` either
  way (`caller` or `quorum`). Without a policy the caller's price is used,
  which is the devnet default and says so.
- `POST /directory` is the signed @handle directory (status, lookup, register,
  reset). A claim signs the canonical handle plus the receiving address with a
  key derived from the wallet's spend seed; the node verifies it and enforces
  one owner per handle. It is node state, journaled beside the engines, not
  chain state.
- `POST /amm` is the portal's pool sandbox (add, remove, swap, quote, reset,
  status) over the real `drypt-amm` exchange. Pools are keyed by a canonical
  asset pair, so every action names `asset_a`/`asset_b` (32-byte hex ids) and
  side `a` is the smaller id; `quote` previews a swap without moving reserves,
  and a swap may pass `tolerance_bps` instead of a raw `min_out` (the node
  derives the floor from its own quote and enforces the stricter bound).
  `portal/src/sandbox.ts` strictly decodes both sandbox shapes (their golden
  shapes are covered by `portal/tests/sandbox.test.ts`). Pools are keyed by
  the pair **and a venue** (32-byte hex, default all zeros): the same pair can
  trade at several pools, each with its own reserves and its own program-owned
  custody, so no single pool is the only source of liquidity for an asset.
- `POST /asset` is the portal's asset sandbox (status, register, mint, mark,
  reset) over the node's `drypt-asset` registry: the same registry the
  `assets` and `asset` RPC methods read, so the sandbox and the contract
  cannot disagree. `mark` publishes an issuer-signed image sealed to the asset
  id (AES-GCM); the state carries it per asset and `reset` keeps only marks
  whose asset survived.
  A descriptor may carry an issuance policy (a set of ML-DSA-65 key
  commitments and a threshold, never below two thirds), a supply cap and a
  per-mint limit: the mint is a signed record inside a block, so its total is
  chain state that a restart rebuilds from the block log. The portal signs that
  record in the page and the node only drafts and submits it; the sandbox's own
  `mint` action still takes a seed for devnet/curl use, where no wallet is
  present. A mint request may carry `issuer_seed` or `issuer_seeds`, and
  `"final": true` makes it end the supply in the same block. An issuerless asset (the native unit)
  uses the journaled devnet faucet instead, and `reset` keeps whatever the
  chain issued. The counter a sealed note carries stays inside 2^53-1 because
  it crosses JSON as a JavaScript number (`drypt-wasm` refuses anything larger).
- The contract fixture lives at `crates/drypt-rpc/tests/fixtures/wire.json`: the
  Rust test renders it from the real types and `portal/tests/wire.test.ts`
  decodes it. After an intentional contract change run
  `DRYPT_UPDATE_WIRE_FIXTURES=1 cargo test -p drypt-rpc --test wire_fixture`,
  then update `portal/src/wire.ts`.
- The sandbox shapes have the same guard at
  `crates/drypt-cli/tests/fixtures/sandbox.json`: the handlers render it and
  `portal/tests/sandbox.test.ts` decodes it. Regenerate with
  `DRYPT_UPDATE_SANDBOX_FIXTURE=1 cargo test -p drypt-cli --test sandbox_fixture`,
  then update `portal/src/sandbox.ts`.

## Notes

- `drypt serve --data-dir PATH` persists the served state: `blocks.log`
  (the chain) and `sandbox.jsonl` (vault/pool/asset actions) are replayed at
  boot. Without it everything lives in memory. A `blocks.log` line is
  `<unix_ms> <hex block>`; a legacy bare-hex line still replays, with no time.
- A block header carries **no timestamp** (`Header` in `drypt-ledger`). The
  arrival time is node metadata: `BlockHead.observed_at` on the wire, and the
  `series` RPC re-derives each asset's minted history from the block log. The
  portal's dryp wave (`portal/src/wave.ts`, `wave-data.ts`) is built on exactly
  that; never on a guessed time.
- `drypt-wasm` bindings are gated to `wasm32`. The portal prefers the HTTP
  node by default and can run the node in the page with
  `VITE_DRYPT_TRANSPORT=wasm` once `pnpm wasm` has produced the bundle.
- The sequencer in `drypt-consensus` is the devnet block producer: FIFO mempool,
  deterministic ordering, invalid entries dropped and reported.
- `drypt-cli` is a library plus a thin binary: the command is `drypt_cli::run`
  in `src/lib.rs`, and the `/vault` `/amm` `/asset` sandbox handlers are
  public, so `tests/fuzz_sandbox_json.rs` can fuzz them (answers stay faithful
  to the engines, refused actions never move them).
- CORS is an allowlist, not `*`: `drypt serve` echoes only
  `http://localhost:5173`, `http://127.0.0.1:5173` (debug builds) and the Tauri
  origins (`tauri://localhost`, `http(s)://tauri.localhost`), plus any origin
  the operator configured with `--cors-origin` or `DRYPT_CORS_ORIGINS`
  (comma-separated, validated, never `*`), and refuses a preflight from
  anything else. Requests without an `Origin` (curl, the shell's health probe)
  still work and get no CORS headers.
- The desktop shell spawns its sidecar with a per-launch bearer token
  (`DRYPT_SERVE_TOKEN`) and hands it to the portal through `node_token`;
  `DRYPT_SERVE_TOKEN` still works for manual runs, paired with
  `VITE_DRYPT_TOKEN`. The shell also keeps the sidecar's recent output in a
  ring buffer (`node_log`) and starts it off the UI thread. Before reusing a
  node already on the configured port it probes `/health`'s `api` level and
  the tokenless contract; an incompatible (stale or token-protected) node is
  left alone and the bundled sidecar starts on the next free port for that
  launch, so the app never shows ONLINE while every screen fails.
- Portal custody is one sealed document, `drypt.vault.v1` (`portal/src/custody.ts`):
  notes, issuer seeds, minted notes and tracked commitments migrate into it on
  unlock, and a legacy key is deleted only after the sealed write succeeded.
  The vault gate (`portal/src/vault-gate.ts`) unlocks it with the macOS
  Keychain master key in the desktop shell (`desktop/src/vault.rs`) or an
  Argon2id-derived passphrase key on the web (`drypt-wasm`'s `vault_key`,
  `vault_seal`, `vault_open`). Five idle minutes, a hidden window (desktop) or
  the header's lock button drop the key and reload into the gate
  (`portal/src/lock.ts`).
- The desktop shell ships a strict CSP (`desktop/tauri.conf.json`); a Rust test
  fails the build if it is removed or gains `'unsafe-eval'`.
