# HANDOFF

Loop ledger for this repository. Read this first; keep it current as you work.
`TODO.md` is the human-facing work list; this file is the session-to-session state.

## Goal

drypt is a post-quantum monetary substrate: an append-only commitment ledger,
shielded notes, a stable unit, an ownerless AMM, connectors, an agent runtime,
and a web portal (wallet, vault, trade, cloud) with a Tauri desktop shell. The
portal is the product surface for moving funds and trading; the Rust crates are
the protocol underneath it.

## Tasks

- [x] Desktop shell: OS keychain + local storage wiring (Tauri 2, `desktop/`).
      Evidence: `desktop/src/settings.rs` (atomic JSON settings, corrupt-file
      quarantine, endpoint validation), `desktop/src/keychain.rs` (OS keychain
      via `keyring`, `SecretStore` trait), commands `settings_get`,
      `settings_set_node_endpoint`, `secret_set/get/delete` in
      `desktop/src/main.rs`; window placement saved/restored; portal bridge
      `portal/src/desktop.ts` feeds the stored endpoint into `rpc.ts`.
      `cargo test` in `desktop/`: 11 passed. Portal build green.
- [x] Portal wasm transport.
      Evidence: `crates/drypt-wasm` now builds for wasm32 (`cdylib` + `rlib`,
      wasm-bindgen pinned `=0.2.130`, getrandom `wasm_js`/`js` feature bridges);
      `portal/build-wasm.sh` (also `pnpm wasm`) generates the glue into
      `portal/public/wasm/`, `portal/src/wasm.ts` loads it lazily, and
      `setTransport("wasm")` routes `/rpc` through it (`VITE_DRYPT_TRANSPORT=wasm`,
      vault stays HTTP). `pnpm wasm:check` reports
      `wasm node ok: drypt/0, height 0, 0 notes`; headless Chrome on the dev
      server and on `vite preview` of the built app rendered the Cloud status
      from the in-page node with no HTTP node running.
- [x] thaypley-side connector adapter behind a feature flag (see `docs/thaypley-connector.md`).
      Evidence: `crates/drypt-connectors/src/thaypley.rs` behind the `thaypley`
      feature: `subject`, `ThaypleyVerifier` (binds the subject commitment and
      verifies the ML-DSA-65 signature over the challenge) and `register`;
      `drypt-cli` enables the feature and its demo now uses the library
      adapter. `cargo test -p drypt-connectors --features thaypley`: 11 passed;
      `drypt demo` connector section verifies a claim and rejects a forgery.
- [x] Peer networking and fork choice for the sequencer (`crates/drypt-consensus`).
      Evidence: `chain.rs` block tree + fork choice, `peer.rs` peer set /
      announcements / orphan pool, `wire.rs` framed TCP transport;
      `cargo test -p drypt-consensus`: 34 passed.
- [x] Research spikes 1-3: PQ threshold signatures, PQ VRFs, shielded staking.
      Evidence: `docs/research-spikes.md` now carries verified primary sources
      (ePrint 2025/872, 2025/849, 2025/1789, 2020/1222, RFC 9381), a
      construction comparison table per spike, a stake/unbond/slash state
      machine with a public/private/revealed field map, and written decisions.
      Spike 2's fallback is shipped: `crates/drypt-consensus/src/beacon.rs`
      (commit-reveal beacon, 10 tests; 128-peer round 69.6 µs via `drypt bench`).
      `cargo test -p drypt-consensus`: 44 passed.
- [x] Research spike 4: prototype circuit for a range proof + amount
      conservation on a shielded transfer, with measured proof size, prove time
      and verify time.
      Evidence: `crates/drypt-research` (Goldilocks field, NTT/LDE, BLAKE3
      Merkle commitments, FRI, and the range circuit) - 19 tests. Release
      measurement for a 2-in/2-out 64-bit transfer (256 rows, domain 4,096):
      proof 95,488 B, prove 18.9 ms, verify 1.22 ms. Adoption is still gated on
      the external audit (see `docs/research-spikes.md`).
- [x] Stability-pool share accounting (F4) and the internal-audit follow-ups.
      Evidence: `PoolShare` plus owner-keyed `deposit_stability` /
      `withdraw_stability` / `claim_collateral` in `drypt-stable`, with
      pro-rata liquidation distribution (exact sums, deterministic remainder);
      F5 atomicity on overflow paths; `SealError::Rng`, redacting
      `NotePlaintext` Debug, `DSA_CONTEXT`, and `Params::max_price` in the
      crypto/stable crates. `drypt-stable` 21 passed, `drypt-crypto` 12 + 4
      KATs, workspace clippy clean under `-D warnings`, portal typecheck and
      build green.
- [~] External audit of `drypt-crypto` and the stable-unit math before any launch decision.
      BLOCKED EXTERNALLY: needs an outside auditor; no in-workspace work can
      close it. Re-scoped in session 9 so the loop stops re-mining it.
      Progress 2026-12-10 (session 7): the package is re-grounded and pinned -
      `docs/audit-scope.md` (scope, trust model, invariants C1-C8 / S1-S8,
      findings F1-F5, notes N1-N10, open questions), every file:line citation
      checked against the tree and every cited test verified to exist, plus
      `docs/audit-snapshot.sha256` (SHA-256 pin; the workspace has no `.git`).
      New in-crate evidence for C6 and C8 (two tests in `seal.rs`). Remaining:
      engage an auditor.
      Progress 2026-12-10 (session 8): evidence hardened - `drypt-stable` has a
      differential 256-bit math test and a 2,000-step randomized state-machine
      test (S1-S7 plus atomicity), the N2 redaction assertion (which could
      never fail) is fixed, `docs/audit-scope.md` is updated and the snapshot
      re-pinned. Workspace 14 binaries / 164 tests green, clippy clean.
      Remaining: engage an auditor.
- [x] Trading surface in the portal over the real AMM (`/amm` sandbox).
      Evidence: `drypt serve` serves `POST /amm` (add, remove, swap, reset,
      status) over `drypt-amm`, gated by the same bearer token as `/vault`;
      `portal/src/screens/trade.ts` renders the live pool (price, reserves,
      shares, constant-product gauge) and drives every action. Verified:
      `cargo test -p drypt-cli` 8 passed (new `amm_surface_runs_the_pool`),
      clippy `-D warnings` clean, portal typecheck and build green, and
      headless Chrome on the built app rendered the pool after a swap
      (price 0.9803, reserves 101 / 99.012841965602938702, 100 shares).
- [x] Repository README (the root had none).
      Evidence: `README.md` - what drypt is, the quick-start commands, the
      served routes, the layout, the unaudited status, and the MIT license.
- [x] Portal test runner (Node's built-in runner, zero new dependencies).
      Evidence: `portal/tests/format.test.ts` covers parseWad boundaries and
      rejection, exact formatWad rendering, the format/parse round-trip,
      basis-point percentages and shortHex; `pnpm -C portal test`: 6 passed.
      The boundary test caught a wrong assumption about parseWad's range.
- [x] Wallet spend/send flow in the portal and strict sandbox decoders.
      Evidence: `drypt-wallet` (phrase -> view/spend seeds, open/scan, seal
      output, spend = commitment + nullifier; seeds zeroized, `Debug`
      redacted); `drypt-rpc` gains `draft`/`drafted` (the node assembles the
      next block without applying it; `portal/src/wire.ts` and the golden
      fixture updated); `drypt-wasm` exposes `WasmWallet` (address, open_note,
      seal_note) next to `WasmNode`; `portal/src/screens/wallet.ts` spends a
      note end to end and `portal/src/sandbox.ts` strictly decodes the vault
      and pool sandboxes. Verified: workspace 174 tests / 16 binaries green,
      clippy `-D warnings` clean on the changed crates, portal 18 tests,
      typecheck and build green, `pnpm wasm:check` ran the whole seal -> open
      -> draft -> submit loop on the built wasm, and headless Chrome sent 400
      drops with 600 change through the Wallet screen (block at height 4).
- [x] Wire-contract parity between `drypt-rpc` and the portal's TS mirror.
      Evidence: `crates/drypt-rpc/tests/wire_fixture.rs` renders every Request
      and Response variant from the real types into
      `crates/drypt-rpc/tests/fixtures/wire.json` (regenerate with
      `DRYPT_UPDATE_WIRE_FIXTURES=1`); `portal/src/wire.ts` is the mirror
      (types, request builders, strict decoders rejecting unknown, missing or
      mistyped fields) and `portal/src/rpc.ts` is transport only;
      `portal/tests/wire.test.ts` pins the mirror to the fixture. Verified:
      `cargo test -p drypt-rpc` 5 passed, clippy `-D warnings` clean, portal 11
      tests, typecheck and build green; drift proven red in both directions
      (changed fixture value → Rust gate fails; injected field → portal gate
      fails with `Malformed status`).

- [x] Durable node state so a wallet's funds survive a restart.
      Evidence: `crates/drypt-node/src/store.rs` - an append-only hex block log
      (`<data-dir>/blocks.log`) with a crash-safe tail: a torn final line is
      truncated on open, any other malformed line is reported as corruption,
      and every append is flushed and fsynced. `Node::open(dir)` replays the
      chain and rebuilds the commitment index; `Node::submit` validates on a
      copy and persists before committing, so memory never runs ahead of disk.
      The vault and pool sandboxes are journaled the same way
      (`<data-dir>/sandbox.jsonl`, write-ahead, replayed in order), so vault
      positions and pool reserves also survive a restart.
      `drypt serve [addr] [--data-dir PATH]` (or `DRYPT_DATA_DIR`), and the
      desktop shell passes its app-local data dir to the sidecar. Verified:
      `drypt-node` 13 tests (5 new: reopen/index, torn tail, corrupt middle,
      rejected block not persisted, replay mismatch), `drypt-cli` 12 tests (4
      new: serve option parsing, an HTTP submit replayed after reopen, a
      sandbox reopen, a torn journal tail), desktop 12 tests (new
      `node_args`), and a live check on the real binary: submit, kill,
      restart kept height 1, 1 note, same tip and roots.

## State

- Session 12 (2026-12-11): made the node durable. `drypt-node` gained a
  crash-safe block log: `Node::open(dir)` replays the chain and the
  commitment index, `submit` persists before committing, and a torn tail from
  a crash is truncated while real corruption is reported. `drypt serve` takes
  `--data-dir` (or `DRYPT_DATA_DIR`) and the desktop sidecar uses the shell's
  app-local data dir, so the wallet's funds survive both a node restart and an
  app relaunch; the vault and pool sandboxes are journaled the same way. Verified:
  workspace 183 tests / 16 binaries, clippy `-D warnings` clean on node + cli,
  desktop 12 tests, portal 18 tests + typecheck + build, and a live
  submit/kill/restart on the real binary kept height 1 with the same tip.
- Session 11 (2026-12-11): closed the two product gaps the session 10 Resume
  named. A new `drypt-wallet` crate owns phrase expansion, note opening and
  the spend derivation; `drypt-rpc` gained a stateless `draft` method so a
  wallet never reimplements the MMR; `drypt-wasm` gained `WasmWallet`; the
  Wallet screen now spends notes end to end; and `portal/src/sandbox.ts`
  strictly decodes the vault/pool sandbox shapes instead of casting. Verified:
  workspace 174 tests / 16 binaries, clippy `-D warnings` clean, portal 18
  tests, typecheck and build green, `pnpm wasm:check` (seal -> open -> draft ->
  submit on the real wasm artifact) and a headless-Chrome send through the UI.
- Session 10 (2026-12-11): closed the wire-contract parity gap the Resume
  named. `portal/src/wire.ts` is now the TS mirror of `drypt-rpc` with strict
  decoders (unknown, missing or mistyped fields are rejected instead of cast),
  `portal/src/rpc.ts` is transport only, and
  `crates/drypt-rpc/tests/fixtures/wire.json` is a golden fixture rendered from
  the Rust types: the Rust test fails when the contract drifts and the portal
  test fails when the mirror drifts. Verified: `drypt-rpc` 5 tests, clippy
  `-D warnings` clean, portal 11 tests, typecheck and build green; both failure
  directions were demonstrated by mutating the fixture and restoring it.
- Session 9 (2026-12-10): the external audit is the only task left and it is
  blocked on an outside auditor, so it is re-scoped to `[~]` and the next real
  product gaps were taken instead: trading, docs and tests. `drypt serve` now
  has a `POST /amm` sandbox over the real AMM, the portal has a Trade screen,
  the root README was written, and the portal has its first test suite (Node's
  runner over `portal/tests`). Verified: `drypt-cli` 8 passed, clippy clean,
  portal typecheck and build green, 6 portal tests passed, live pool rendered
  in headless Chrome.
- Environment: a stale `drypt serve` (PID 19479) has held 127.0.0.1:8787 since
  an earlier session and a stale Vite dev server holds 5173; signal delivery is
  denied in this sandbox, so neither can be reaped from here. Bind another port
  instead (session 9 used node 8788 and `vite preview` 4174).
- Session 8 (2026-12-10): evidence hardening for the audit package. Added
  `mul_div_matches_a_limb_reference` (S2: `full_mul` against an independent
  32-bit-limb schoolbook product; `div_rem_256` checked by `q * d + r == a * b`,
  `r < d`, and the exact `None` condition) and
  `random_operations_preserve_invariants_and_failure_is_atomic` (S1-S7:
  2,000 deterministic random operations over every mutating method with
  `u128::MAX`-scale amounts and prices, asserting accounting after each step
  and that an `Err` leaves the engine unchanged). Fixed the N2 test, whose rho
  assertion could never fail. Updated `docs/audit-scope.md` and re-pinned
  `docs/audit-snapshot.sha256`. Verified: crypto 14 + 4 KATs, stable 23,
  workspace 14 binaries / 164 tests, workspace clippy `-D warnings` exit 0.
- Session 7 (2026-12-10): audit-package hardening. Re-grounded every line
  citation in `docs/audit-scope.md` against the post-F4/F5 tree (the
  `drypt-stable` citations had all drifted), added
  `docs/audit-snapshot.sha256` as the pin (no VCS here), and added two crypto
  tests: a real-ML-KEM view-only test (C6) and a byte-level tamper sweep (C8).
  The view-only test exposed N10: `Envelope::open` with a wrong-but-well-formed
  spend key returns keys, not an error (ML-KEM implicit rejection), so callers
  must match the owner tag; documented for the auditor. Verified: crypto 14 +
  4 KATs, stable 21, workspace 14 binaries / 162 tests, workspace clippy
  `-D warnings` exit 0, portal `tsc` green.
- Session 6 (2026-12-10): the internal audit was carried to the end of what
  the workspace can do. F4 (stability-pool shares) and F5 (overflow atomicity)
  are fixed, N1-N5 are resolved (typed RNG error, redacted Debug, documented
  scan ambiguity, ML-DSA context string, `max_price`), and the whole workspace
  is clippy-clean. Verified: `drypt-stable` 21 passed, `drypt-crypto` 12 + 4
  KATs, `drypt-cli` 7 passed, workspace clippy `-D warnings` exit 0, portal
  `tsc --noEmit` and `vite build` green. The only open item is the external
  audit itself.
- Session 5 (2026-12-10): the external-audit package is written
  (`docs/audit-scope.md`) and three internal findings are fixed in
  `drypt-crypto` / `drypt-stable`. Verified this session: `drypt-crypto` 11
  passed, `drypt-stable` 13 passed, the new KATs 4 passed, clippy clean on both
  crates (`--no-deps -- -D warnings`), and all 14 workspace test binaries exit
  0 when run directly.
- Environment: `cargo test --workspace` (and `cargo test -p ...`) can hang in
  this sandbox during orchestration even though every compiled test binary
  passes. Work around it with `cargo test --workspace --no-run`, then run each
  executable it prints. `pnpm -C portal typecheck` hung the same way this
  session and was not re-run; no portal code changed.
- Verified 2026-12-10 (loop session 3): `cargo test --workspace --offline`
  green (142 passed, 0 failed); `pnpm -C portal typecheck` green; `drypt bench`
  runs in release; `cargo clippy -p drypt-research` clean. `desktop/` was not
  touched this session, so its suite was not re-run.
- New this session: `drypt bench` (a reproducible measurement command in
  `drypt-cli`), the commit-reveal `Beacon` in `drypt-consensus`, and
  `crates/drypt-research` - a prototype STARK (Goldilocks field, NTT/LDE,
  BLAKE3 Merkle commitments, FRI) proving a range + amount-conservation
  statement. It is research code: no zero-knowledge masking, fixed parameters,
  unaudited. Measured on
  this dev machine (macOS aarch64, release): ML-DSA-65 signature 3,309 B,
  verify 101 µs, sign 1.2 ms; ML-KEM-768 ciphertext 1,088 B, encaps 17 µs,
  decaps 23 µs; BLAKE3 673 MiB/s; MMR inclusion proof at 100,000 notes 720 B
  worst case, verify 4.4 µs; 128-peer beacon round 69.6 µs; range +
  conservation STARK proof 95,488 B, prove 18.9 ms, verify 1.22 ms.
- Environment: no `.git` directory in this workspace, so nothing can be
  committed. Rustup needs the real `HOME`; dependencies come from
  `CARGO_HOME=$PWD/.cargo-home` for cargo and `HOME=$PWD/.pnpm-home` for pnpm.
- wasm builds in this sandbox: the real rustup home is read-only, so the
  wasm32 target was installed under a workspace-local `RUSTUP_HOME=.rustup-home`
  (its rustc hangs with a macOS provenance check, so `.wasm-sysroot/` symlinks
  the working toolchain's rustlib plus that wasm32 std and builds pass
  `RUSTFLAGS=--sysroot=$PWD/.wasm-sysroot`). A stale cargo process holds the
  `target/` lock, so wasm work uses `CARGO_TARGET_DIR=target/wasm-build`. Both
  `.rustup-home` and `.wasm-sysroot` are gitignored scaffolding.
- `drypt-consensus` is now a fork-aware sequencer: `Chain` keeps every block in
  a parent-linked tree, elects the highest tip (smaller id breaks ties), and
  reorgs; `Consensus` adds peer heads, block requests, orphan pooling and the
  framed TCP `Connection`.
- The desktop shell persists settings in
  `app_local_data_dir()/settings.json` and secrets in the OS keychain under
  service `org.drypt.desktop`. The portal uses the stored node endpoint on boot
  when running inside Tauri (`withGlobalTauri`), and keeps the Vite proxy /
  `VITE_DRYPT_ENDPOINT` behavior on the web.
- A mistake in session 2: `portal/src/format.ts` was overwritten without being
  read first. It was reconstructed exactly from the shipped bundle
  (`portal/dist/assets`) and typechecks. Lesson: read before every overwrite.

## Resume

The external audit (`[~]`) is blocked on an outside auditor: the package is
ready and pinned in `docs/audit-scope.md` + `docs/audit-snapshot.sha256`, no
internal finding is open (F1-F5 fixed, N1-N5 resolved, N6-N10 documented).
Session 12 closed the last durability gap in the product surface: the node's
chain (and therefore a wallet's funds) now survives restarts, and the desktop
shell passes its data dir to the sidecar. The audit is the only remaining gate
before a launch decision.

## Log

### 2026-12-11 - loop session 12

- Surveyed the ledger and the tree first: every plan item except the
  externally-blocked audit was already checked, so I took the most important
  remaining product gap - the node forgot the whole chain on restart, which
  makes a wallet's funds vanish when `drypt serve` (or the desktop app) exits.
- `drypt-node`: new `store` module. `BlockLog::open` replays `blocks.log`
  (one hex block per line), truncates a torn final line (a crash mid-append),
  and errors on any other undecodable line rather than skipping acknowledged
  data. `BlockLog::append` opens in append mode, writes, flushes and fsyncs,
  rolling the file back on failure. `Node::open(dir)` replays every block
  through the same path as a submission, so the commitment index is rebuilt
  too; `Node::submit` now validates on a ledger copy and persists before
  committing, so memory can never run ahead of disk.
- `drypt serve`: `serve_options` parses `[addr] [--data-dir PATH]` with
  `DRYPT_DATA_DIR` as the fallback (the flag wins), and the server opens the
  durable node when a dir is given. Help text and startup line say where the
  data lives. The vault and AMM sandboxes got the same treatment through a
  write-ahead journal (`sandbox.jsonl`): every request is synced before it
  runs and replayed in order at boot, so a failed action replays as a failed
  action and the engines land in the same state.
- Desktop: `node_args` passes `--data-dir <app-local data>/node` to the
  sidecar, so the chain survives an app relaunch, not just a node restart.
- Docs: README and AGENT.md describe the durable mode and the log format.
- Verified: `drypt-node` 13 passed (5 new), `drypt-cli` 12 passed (4 new),
  workspace 183 tests across 16 binaries all green, clippy `-D warnings` clean
  on node + cli, desktop 12 passed, portal 18 tests + typecheck + build green,
  and a live run on the real binary (submit on 8799, kill, restart) reported
  height 1, 1 note, the same tip and the commitment index intact. The wasm
  bundle was rebuilt (the node is compiled into it) and
  `node portal/scripts/check-wasm.mjs` passed: `wasm ok: drypt/0, spent 1 note
  into height 1, 1 note`.

### 2026-12-11 - loop session 11

- Closed the two gaps session 10's Resume named, then stopped: the external
  audit is the only plan item left and it needs an outside auditor.
- `drypt-wallet` (new crate): `Wallet::from_phrase` expands a phrase into
  view/spend seeds under `drypt/wallet/seed/v0`, `address`, `open`, view-only
  `scan`, `seal_output`, and `spend` (commitment + nullifier). Seeds are
  zeroized; `Debug` is redacted. 4 tests.
- `drypt-rpc`: `Request::Draft { notes, nullifiers }` -> `Response::Drafted
  { block, height }`. `drypt-node` serves it with `Ledger::draft`, so the header
  (height, prev, post-state roots) is never recomputed by a client. The golden
  fixture in `crates/drypt-rpc/tests/fixtures/wire.json` was regenerated and
  `portal/src/wire.ts` mirrors the new variant. Node 8 tests, rpc 4 + fixture.
- `drypt-wasm`: `DryptWallet` facade (host-testable) and `WasmWallet` binding
  (`address`, `open_note`, `seal_note`); 6 tests.
- Portal: `sandbox.ts` strictly decodes `/vault` and `/amm` (no more casts in
  `rpc.ts`), with 7 new tests; the Wallet screen's Spend card unlocks from a
  phrase, opens the input note, checks its commitment on chain, seals the
  recipient output plus change back to the wallet, drafts and submits. A bug
  found in the browser check: recipient keys are ML-KEM encapsulation keys
  (1184 B), not 32-byte commitments, so the form validates hex and lets the
  wasm check the key length.
- Dev-server note: Vite 8 appends `?import` to dynamic imports even with
  `@vite-ignore`, and its dev middleware refuses imports from `public/`. The
  portal's wasm loader now falls back to fetching the glue and running it as a
  blob module with the wasm binary passed to `init`; the built app keeps the
  direct path. `vite.config.ts` also accepts `DRYPT_NODE` for the dev proxy
  (useful when 8787 is held by a stale node, which it is here).
- Verified: `cargo test --workspace` 174 tests / 16 binaries; clippy `-D
  warnings` on wallet/rpc/node/wasm; portal 18 tests, typecheck and build; the
  wasm bundle rebuilt and `pnpm wasm:check` ran seal -> open -> draft -> submit;
  headless Chrome sent 400 drops with 600 change (block at height 4).
- Environment: a stale Vite dev server (PID 55506) and a stale `drypt serve`
  hold 4175 and 8787; both were worked around (port 4176 with `--bypass-lock`,
  node on 8788) rather than reaped.

### 2026-12-11 - loop session 10

- Diagnosed the ledger first: the only open task is the external audit, which
  no in-workspace work can close (re-scoped in session 9), so I took the gap the
  Resume itself named - end-to-end coverage of the wire contract's TS mirror.
- Split the contract out of `portal/src/rpc.ts` into `portal/src/wire.ts`:
  types, request builders and strict decoders. The decoders check every
  variant's exact field set and types, so a response with an unknown, missing
  or mistyped field is rejected with a `Malformed <path>` error instead of
  being cast and half-read. `rpc.ts` keeps endpoint/wasm/fetch plus the
  vault/amm sandbox clients (their shapes are `drypt serve`'s, not drypt-rpc's).
- Added `crates/drypt-rpc/tests/wire_fixture.rs`: it renders every Request and
  Response variant from the real Rust types into
  `crates/drypt-rpc/tests/fixtures/wire.json` and asserts the file on disk.
  Regeneration is `DRYPT_UPDATE_WIRE_FIXTURES=1`; without it a contract change
  fails with a message saying what to regenerate and update.
- Added `portal/tests/wire.test.ts`: request builders must equal the fixture's
  requests, every response fixture must decode to exactly its own fields, and
  15 off-contract shapes (null, an array, two variants, unknown variant, extra,
  missing, mistyped, fractional, negative, wrong nested types) must throw.
- Proved the gate can fail instead of assuming it: changing a fixture value
  turned the Rust test red (the portal test rightly ignores pure values);
  injecting an extra status field turned two portal tests red with
  `Malformed status: expected exactly the fields ...`. Restored, both green.
- Verified: `cargo test -p drypt-rpc` 5 passed (4 unit + fixture), `cargo
  clippy -p drypt-rpc --all-targets -- -D warnings` clean, `pnpm -C portal
  test` 11 passed, `pnpm -C portal typecheck` and `build` green.
- No `.git` in this workspace, so nothing was committed.

### 2026-12-10 - loop session 9

- Diagnosed the stall from the log: sessions 7 and 8 both mined the same
  external-audit task, which no in-workspace work can close. Re-scoped it to
  `[~]` (blocked externally) instead of re-mining it.
- Took the next real gap in the Goal: the portal is the surface for moving
  funds *and trading*, but the AMM only existed in the CLI demo.
- `drypt serve`: new `POST /amm` sandbox over `drypt-amm` (add, remove, swap,
  reset, status) sharing the vault's bearer-token gate; `amm_state` renders
  reserves, shares and the WAD price. New test `amm_surface_runs_the_pool`
  covers liquidity, a fee-paying swap, a slippage rejection, a removal, a
  missing field and a reset.
- Portal: `portal/src/screens/trade.ts` (live pool card with a
  constant-product gauge plus add/remove/swap/reset controls), the `amm`
  client in `rpc.ts`, the route in `main.ts`, `/amm` in the Vite proxy, and
  shared `.pool-card` / `.pool-head` styles. `AGENT.md` and the portal
  package description updated.
- Wrote the missing root `README.md`, and added the portal's first tests
  (`portal/tests/format.test.ts` on Node's built-in runner, no new
  dependencies; the boundary case immediately caught a wrong assumption about
  `parseWad`'s range).
- Verified: `cargo test -p drypt-cli` 8 passed, `cargo clippy -p drypt-cli
  --all-targets -- -D warnings` clean, `pnpm -C portal typecheck` and `build`
  green, and headless Chrome on the built app showed the Trade screen reading
  the live pool (after a swap: 0.9803 B per A, reserves 101 /
  99.012841965602938702, 100 shares) with the Vault screen unchanged.
- Sandbox note: the stale node on 8787 and Vite on 5173 cannot be killed
  (signals denied), so the end-to-end check used 8788 / 4174.
- No `.git` in this workspace, so nothing was committed.

### 2026-12-10 - loop session 8

- Worked the only open task (external audit) as far as the workspace allows:
  added real evidence instead of re-reading the brief.
- `drypt-stable`: `mul_div_matches_a_limb_reference` checks `full_mul` against
  an independent 32-bit-limb schoolbook product over edge and seeded random
  values, then checks `div_rem_256` by the definition of division
  (`q * d + r == a * b`, `r < d`, `None` iff `d == 0` or `hi >= d`).
- `drypt-stable`: `random_operations_preserve_invariants_and_failure_is_atomic`
  drives 2,000 deterministic random operations over every mutating method
  (amounts near `u128::MAX`, prices from 0 to `u128::MAX`), asserting
  vault/pool accounting after every step, that any error leaves the engine
  unchanged - the general form of F5 - and the per-operation bounds: health
  after mint/withdraw (S3), exact pool deltas after liquidation (S4/S5), and
  collateral value <= stable burned after redemption (S6).
- `drypt-crypto`: fixed `debug_output_redacts_note_contents`. The old rho
  assertion compared a decimal Debug rendering against `"07".repeat(32)` and
  could never fail; it now checks decimal and hex renderings of every field
  and that exactly three fields are redacted (N2).
- Updated `docs/audit-scope.md` (test counts, S1/S2/S5/S7 evidence, N2) and
  regenerated `docs/audit-snapshot.sha256`.
- Verified: `drypt-crypto` 14 + 4 KATs, `drypt-stable` 23, workspace 14 test
  binaries / 164 tests green, workspace clippy `-D warnings` exit 0.
- No `.git` in this workspace, so nothing was committed. The external audit
  task stays open: it needs an outside auditor.

### 2026-12-10 - loop session 7

- Worked the only open task (external audit) as far as the workspace allows.
- Verified the audit brief against the code instead of trusting it: ran the
  gates (crypto+stable 35 passed + 4 KATs, portal typecheck), then checked
  every file:line citation and every cited test name. All test names exist;
  the `drypt-stable` line citations had drifted after session 6's F4/F5 work,
  and C6's second test lives in `drypt-note`, not the audited crate.
- Added two tests to `crates/drypt-crypto/src/seal.rs`:
  `view_only_holder_reads_the_amount_but_cannot_open_owner_keys` (C6, real
  ML-KEM) and `malformed_envelopes_and_payloads_fail_closed_without_panicking`
  (C8: every payload truncation, a long extension, and every single-byte flip
  in the payload, counter and both KEM ciphertexts).
- The C6 test found N10: `Envelope::open` with a wrong-but-well-formed spend
  seed succeeds via ML-KEM implicit rejection and returns non-matching keys,
  so callers must compare the derived owner tag with the note's owner. Only
  the CLI demo and the note tests call it today; documented for the auditor.
- Re-grounded all citations in `docs/audit-scope.md` and generated
  `docs/audit-snapshot.sha256` (the no-VCS pin the brief asks for).
- Verified: workspace 14 test binaries / 162 tests green, workspace clippy
  `-D warnings` exit 0, portal `tsc --noEmit` green.

### 2026-12-10 - loop session 6

- Audited the build plan against the running code instead of trusting the
  ledger: 14 workspace test binaries (151 tests) green when run directly,
  `desktop/` 11 passed, portal `tsc` and `vite build` green, clippy red with
  two findings (and more behind them).
- Implemented F4 as owner-keyed per-depositor shares: `PoolShare`, deposit /
  withdraw / claim on the pool, and a liquidation that burns each stake
  pro-rata and credits collateral by the same fraction with exact sums. The
  aggregate `Pool` is always the sum of the shares. Exposed it through the CLI
  `/vault` sandbox (`stability`, `unstake`, `claim`, `pool_share`) and the
  portal Vault screen.
- Found and fixed F5: `deposit`, `mint` and `liquidate` could mutate state and
  then fail on a checked total overflow. All fallible work now precedes the
  first mutation, with three regression tests.
- Resolved N1 (typed `SealError::Rng`), N2 (redacting Debug), N3 (documented
  indistinguishability), N4 (`DSA_CONTEXT` context string, KAT updated) and
  N5 (`Params::max_price`). Fixed the workspace clippy debt.
- Verified: `drypt-stable` 21, `drypt-crypto` 12 + 4 KATs, `drypt-cli` 7,
  workspace clippy exit 0, portal typecheck and build green.

### 2026-12-10 - loop session 5

- Took the one open task (external audit) as far as this workspace allows:
  wrote `docs/audit-scope.md` - scope by file:line, trust model, 8 crypto and
  8 stable-unit invariants each mapped to its test, findings, open questions
  and reproduction commands.
- Reviewed both crates line by line and fixed three findings: F1 the note
  payload AAD did not bind `spend_ct` (a swapped spend ciphertext still
  authenticated and a view-only scan accepted the note); F2 `redeem` could
  return an error after mutating earlier vaults; F3 `redeem` burned the full
  vault debt even when the collateral could not cover it.
- Added regression tests and known-answer vectors
  (`crates/drypt-crypto/tests/vectors.rs`) for the hash framing, note key
  derivation, commitment/nullifier and deterministic ML-DSA encoding.
- Verified: drypt-crypto 11 passed, drypt-stable 13 passed, vectors 4 passed,
  clippy clean on both crates, and all 14 workspace test binaries exit 0.
  `cargo test --workspace` itself hangs during orchestration in this sandbox
  (see State); the binaries are green when run directly.
- Left F4 open on purpose: the stability pool has no share accounting, so
  liquidation collateral cannot be withdrawn. That is a design decision, not a
  rush fix.

### 2026-12-10 - loop session 4

- Re-verified the two claimed blockers instead of trusting them: the wasm32
  target *could* be installed by pointing rustup at a workspace-local
  `RUSTUP_HOME`, so the wasm transport was in reach after all.
- Shipped it end to end: `crates/drypt-wasm` now emits a wasm artifact
  (`cdylib` + `rlib`, wasm-bindgen pinned `=0.2.130`, getrandom `wasm_js` and
  `js` bridges for the 0.4 and 0.2 copies), `portal/build-wasm.sh` (pnpm wasm)
  generates the glue, `portal/src/wasm.ts` loads it lazily and
  `VITE_DRYPT_TRANSPORT=wasm` routes `/rpc` through it while the vault stays on
  HTTP.
- Verified: wasm build finished (13m 25s cold) and `pnpm wasm:check` reports
  `wasm node ok: drypt/0, height 0, 0 notes`; the portal rendered Cloud status
  from the in-page node in headless Chrome on both the dev server and a
  `vite preview` of the built app with no HTTP node running; workspace suite
  142 passed, 0 failed; portal typecheck and build green.
- Sandbox note: the wasm toolchain lives in `.rustup-home` with a
  `.wasm-sysroot` shim and wasm builds use `CARGO_TARGET_DIR=target/wasm-build`
  because a stale cargo process holds the default target lock.
- The external audit task stays open: it needs an outside auditor.

### 2026-12-10 - loop session 3

- Moved the research task for real: fetched primary sources for all four
  spikes and recorded them in `docs/research-spikes.md` (threshold survey,
  threshold Dilithium, TRaccoon, Olingo, RFC 9381, LB-VRF, LaBRADOR toolkit,
  RoKoko, RoK and Roll, Greyhound). Every _[verify]_ on spikes 1, 2 and 4 is
  now either sourced or replaced with a measured number.
- Shipped the commit-reveal randomness beacon
  (`crates/drypt-consensus/src/beacon.rs`, 10 tests) as spike 2's documented
  fallback: epoch-bound commitments and output, reveal order cannot affect the
  result, withheld reveals stall instead of biasing.
- Added `drypt bench` to the CLI: exact sizes and per-op timings for ML-DSA-65,
  ML-KEM-768, BLAKE3, MMR inclusion proofs and the beacon. These numbers back
  the decisions: a ~100 KB lattice proof is ~3x a devnet block payload, and a
  720 B MMR proof verifies in 4.4 µs.
- Wrote spike 1's comparison table and recommendation (policy multisig for
  custody now, threshold ML-DSA only after standardization) and spike 3's
  stake/unbond/slash state machine with its visibility map and stage-1
  decision.
- Built the spike-4 prototype in `crates/drypt-research`: field, NTT/LDE,
  Merkle commitments, FRI and the range + conservation circuit (19 tests).
  Release numbers: 95,488 B proof, 18.9 ms prove, 1.22 ms verify. It is a
  measurement prototype (no ZK masking), so adoption stays behind the audit.
- No `.git` in this workspace, so nothing was committed.

### 2026-12-10 - loop session 2

- Wrote `docs/research-spikes.md`: PQ threshold signatures, PQ VRFs, shielded
  staking and lattice SNARKs, each with why it matters, sourced background,
  options, risks and an exit criterion. Spikes stay open until measured.
- Search access was partial this session; unsourced specifics are marked
  _[verify]_ rather than asserted.

- Confirmed the previous session's consensus work against the real gate:
  `drypt-consensus` has 34 passing tests covering fork choice, reorgs, peer
  bookkeeping, orphan handling and the wire codec; checked it off.
- Implemented the desktop keychain + local-storage wiring end to end (Rust
  modules, Tauri commands, portal bridge, endpoint consumption, window
  placement) and verified with `cargo test` in `desktop/` (11 passed) plus the
  portal build.
- Shipped the thaypley connector verifier behind a `thaypley` feature in
  `drypt-connectors` and moved the CLI demo onto it; workspace suite now 113
  passed, 0 failed.
- Recovered `portal/src/format.ts` from the built bundle after an accidental
  overwrite; portal typecheck and build are green again.

### 2026-12-10 - loop session 1

- Bootstrapped this ledger from `TODO.md`.
- Baseline gates: Rust suite 78 passed; portal typecheck green.
- Started the consensus peer/fork-choice task.
