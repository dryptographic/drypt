# HANDOFF

> dabba perpetual ledger — 1/16 tasks open · updated 2026-12-11T16:46:36.000Z

## Goal

drypt is a post-quantum monetary substrate: an append-only commitment ledger,
shielded notes, a stable unit, an ownerless AMM, connectors, an agent runtime,
and a web portal (wallet, vault, trade, cloud) with a Tauri desktop shell. The
portal is the product surface for moving funds and trading; the Rust crates are
the protocol underneath it.

## Tasks

- [x] Desktop shell: OS keychain + local storage wiring (Tauri 2, `desktop/`).
- [x] Portal wasm transport.
- [x] thaypley-side connector adapter behind a feature flag (see `docs/thaypley-connector.md`).
- [x] Peer networking and fork choice for the sequencer (`crates/drypt-consensus`).
- [x] Research spikes 1-3: PQ threshold signatures, PQ VRFs, shielded staking.
- [x] Research spike 4: prototype circuit for a range proof + amount
- [x] Stability-pool share accounting (F4) and the internal-audit follow-ups.
- [~] External audit of `drypt-crypto` and the stable-unit math before any launch decision.
- [x] Trading surface in the portal over the real AMM (`/amm` sandbox).
- [x] Repository README (the root had none).
- [x] Portal test runner (Node's built-in runner, zero new dependencies).
- [x] Wallet spend/send flow in the portal and strict sandbox decoders.
- [x] Wire-contract parity between `drypt-rpc` and the portal's TS mirror.
- [x] Durable node state so a wallet's funds survive a restart.
- [x] Wallet note custody in the portal: import, hold, spend, keep the change.
- [x] Trading desk: pools per asset pair, quotes and slippage (product spec roadmap 4).

## State

- Session 14 (2026-12-11): the trading surface caught up with the product
  spec's roadmap item 4. `drypt-amm` now keeps one constant-product pool per
  canonical asset pair (`Pair`, `Pools`), previews swaps with a read-only
  `Quote` (amount out, fee, price impact), and exposes `min_out(amount,
  tolerance_bps)`; `swap` shares the same fill formula and is unchanged. The
  `/amm` sandbox is pair-addressed, has a `quote` action and accepts
  `tolerance_bps` (an explicit `min_out` can only raise the floor), and resets
  one pair or all. The Trade screen picks a pair from the asset registry, shows
  that pool's reserves/price/shares, previews each swap live and executes with
  the slippage floor. Verified: `drypt-amm` 13 tests, `drypt-cli` 13, clippy
  `-D warnings` clean on both, portal 27 tests + typecheck + build, and a
  headless-Chrome run against a live node (add 100/100, quote 10 -> 9.0661 at
  9.34% impact, swap, re-quote).
- Session 13 (2026-12-11): the portal wallet can now hold and move funds
  instead of asking for raw ciphertexts. `portal/src/notes.ts` owns custody
  (strict decoding, a versioned store, dedupe), the Wallet screen imports a
  sender's sealed note, shows the balance, spends from the selected note and
  keeps the change, and the store reopens after a reload. Verified: portal 26
  tests (8 new), typecheck and build green, and a full headless-Chrome run on
  the built app against a live node: import 1,000 drops, send 400, hold 600
  change, reload, reopen to 600.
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

/daloop continue the HANDOFF.md ledger in this repo — the external audit is still blocked on an outside auditor (the only open task). Trading (product spec roadmap 4) is done. Next real gap: roadmap 5 (multi-node testnet, faucet, indexer), or close the desktop-shell item once a machine with screen capture can check it. Read HANDOFF.md first, verify state, then continue.

## Log

### 2026-12-11 - loop session 14

- Surveyed the ledger first: the only open task is the external audit, which
  no in-workspace work can close. The product spec (`docs/product-spec.md`)
  is now the live plan, and its roadmap item 4 - trading with pools per asset
  pair, quotes and slippage - was the next real product gap.
- `drypt-amm`: `Pair` (canonical, smaller id first; one asset is rejected),
  `Quote { amount_in, amount_out, fee, price_impact }`, `Amm::quote` (read-only;
  `swap` and `quote` now share `Amm::fill`, and `swap` keeps its exact
  behavior), `Pools` (a `BTreeMap` registry with add/remove/swap/quote,
  `remove` and `clear`), and `min_out(amount, tolerance_bps)` (rounds down,
  `None` above 100%). 6 new tests.
- `drypt serve` `/amm`: actions are pair-addressed with `asset_a`/`asset_b`
  hex ids, `quote` previews without moving reserves, `tolerance_bps` makes the
  node derive and enforce the slippage floor (validated before quoting), and
  `reset` is pair-scoped or global. The state is now
  `{pools:[{pair,pool,price}], quote, event, error}` and the write-ahead
  journal replays it (the reopen test passes).
- Portal: `sandbox.ts` strictly decodes the pool list and quote; the Trade
  screen has a canonical pair picker fed by the asset registry, a per-pair pool
  card (reserves, price, shares, gauge), a live quote (out, fee, impact, min
  out from the slippage %) and pair-scoped add/remove/swap/reset. A debounced
  quote re-runs after every action so the desk never shows a stale preview.
- Verified: `drypt-amm` 13 passed, `drypt-cli` 13 passed, clippy
  `-D warnings` clean on both, portal 27 tests, typecheck and build green; and
  a headless-Chrome run on a private build against `drypt serve` on 8792:
  added 100/100 liquidity, quoted 10 DRYPT -> 9.066108938801491315 SOLR
  (9.34% impact, 9.0207 min out at 0.5%), swapped, and saw the pool re-quote
  (5 in -> 3.6142 out) after the reserves moved.
- Environment: the desktop-shell roadmap item (3) cannot be verified here -
  `screencapture` is denied in this sandbox. The workspace was also edited
  concurrently by another session (desktop/*, portal main.ts/index.html/
  styles.css, titlebar.ts); I kept to my files, and after the shared
  `portal/dist` was rebuilt underneath me I used a private build directory for
  the browser check.

### 2026-12-11T16:17:58.588Z — loop session 11 (write)
- closed by: done · tasks 14/15 done
- Loop session 13 delivered the portal's wallet note-custody feature, the missing primitives ADR, and bearer-token support, all verified. - **Wallet custody** — `portal/src/notes.ts` strictly decodes se

### 2026-12-11 - loop session 13

- Surveyed the ledger first: the only open task is the external audit, which
  no in-workspace work can close (re-scoped in session 9). Took the next real
  product gap instead: the Wallet screen could spend a note only if the user
  pasted its raw ciphertexts, and it forgot the change it created - the portal
  could not actually hold funds.
- `portal/src/notes.ts` (new): the wallet's custody. `parseSealedNote` /
  `readSealedNote` strictly decode `{envelope:{view_ct,spend_ct,counter},
  payload}` (unknown, missing or mistyped fields are rejected; hex is
  canonicalized to lower case), and `loadNotes` / `saveNotes` / `addNote` /
  `removeNote` keep a versioned localStorage list keyed by commitment. `load`
  tolerates corrupt storage and skips undecodable entries instead of blocking
  the wallet; `save` surfaces quota failures to the caller.
- `portal/src/screens/wallet.ts`: one unlock now drives everything. Held notes
  list with amounts and a running balance once unlocked; an import box takes
  the sealed JSON a sender hands over, opens it, checks the commitment is on
  chain and stores it; the send card picks a held note instead of raw fields,
  seals the recipient output plus change, drafts and submits, then removes the
  spent note and stores the change output. Opening verifies the derived
  commitment against the stored one - ML-KEM rejects implicitly, so the
  commitment (not an error) is what proves the note is addressed here. An
  in-flight open cannot cross wallets (generation counter), and removing a
  held note needs a second confirming click.
- Portal CSS: `select` joins the input styling, `.card h3` gets the section
  hierarchy, and note rows wrap on narrow screens.
- `docs/adr/0001-primitives.md`: the ADR `crates/drypt-ledger/src/lib.rs:6`
  already cited but that never existed. It records the shipped choices
  (domain-separated BLAKE3 behind `NodeHasher`, ML-KEM-768 view/spend keys with
  the implicit-rejection caveat, context-bound deterministic ML-DSA-65, and the
  unadopted Goldilocks/FRI research code) with file citations and measured
  sizes. README points at `docs/adr/` now.
- Portal auth: `drypt serve` protects `/rpc`, `/vault`, `/amm` and `/asset`
  with a bearer token when `DRYPT_SERVE_TOKEN` is set, but the portal never
  sent one, so the documented deployment mode was unusable from the UI.
  `portal/src/rpc.ts` now carries a token (`VITE_DRYPT_TOKEN` at build time,
  `setAuthToken` for the desktop shell) on every POST; README and AGENT.md
  say how. Verified in headless Chrome against a token-protected node: the
  Cloud screen read height 0 / drypt/0, and the same request without the
  header got 401.
- Verified: `pnpm -C portal test` 26 passed (8 new in `notes.test.ts`),
  `tsc --noEmit` and `vite build` green; and a browser run against a live node
  (`drypt serve` on 8791, built app on 4181): imported a 1,000-drop note,
  balance showed 1,000, sent 400 to the same address at height 3, the spent
  note was removed, the 600-drop change was stored and reopened, and after a
  fresh page load the note showed locked then reopened to 600 on unlock.
- No `.git` in this workspace, so nothing was committed.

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
