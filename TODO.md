# drypt · work list

_Updated 2026-12-12._

## Done and verified

- **Worklist: address book, activity history, custody profiles (2026-12-13)**
  - Address book (`portal/src/address-book.ts`): saved recipients live in custody beside notes, strictly decoded and capped at 200; a saved contact fills the Send form.
  - Activity history (`portal/src/history.ts`): every send and import appends one entry (asset, amount, counterparty, block, height) to custody, newest first and capped at 100, listed under Activity.
  - Multi-profile custody (`portal/src/custody.ts`): the sealed document carries named profiles; `slots` stays the active profile so every call site is unchanged, an older vault decodes as "Main", and Settings creates, switches and deletes profiles.
  - Verified: portal 81 tests 0 failures (format, notes, wire, sandbox, custody, address book, history), typecheck and build green.
  - Still open: watch-only mode and signed receive cards both need new wasm exports (the wasm32 target is blocked in this environment); the issuer studio's mint console already ships as "Coins you can mint" on Create.

- **Market, marks and handles (2026-12-12, power session)**
  - `POST /directory`: a signed @handle directory. A claim signs the canonical handle and the receiving address with a key derived from the wallet's spend seed (`drypt-rpc::handle_claim_message`, `drypt-wallet::sign_handle`, wasm `WasmWallet.handle_claim`); the node verifies it and enforces one owner per handle. Journaled beside the sandbox engines, no consensus change.
  - Mint marks: `POST /asset {"action":"mark"}` stores an image sealed to the asset id (AES-GCM, `portal/src/mint-mark.ts`) and signed by the issuer over the asset id and the sealed hash (`drypt-asset::mark_message`, wasm `sign_mark`). The state carries `mark` per asset; the portal renders a QR at error correction H with the logo in its center, encoding `drypt://asset/<id>`.
  - Market screen: searchable minted registry, per-asset stats, mark/detail view, guided pool creation, exact-math quote/swap, liquidity, and @handle lookup. `#/trade` remains an alias for `#/market`.
  - Create screen: a four-step mint wizard (name, control, review, mark) with a local file picker; issuer custody and the mark are published without the node ever seeing a seed.
  - Wallet: one session unlock shared by every screen, a portfolio with holdings by asset, receive/send, @handle claim, and the existing spend/change custody.
  - Desktop: a node already on the configured port is reused only when it advertises the current API level and answers tokenless; otherwise the bundled sidecar starts on the next free port for that launch. The titlebar double-click is left to Tauri's drag-region handler (a second handler toggled it straight back).
  - Verified: workspace 249 Rust tests 0 failures, `clippy -D warnings` clean, desktop 23 tests, portal 59 tests + typecheck + build, `pnpm wasm:check` (spend, mint, handle claim, mark signature), QR decoded by Chrome/macOS BarcodeDetector with and without the center logo, and a live headless-Chrome E2E: vault, handle claim, coin mint with mark, Market detail, pool open, quote, swap, Stable open/deposit/borrow and a six-screen sweep with zero console errors.

- `drypt-crypto` - BLAKE3 domain-separated hashing, ML-KEM-768, ML-DSA-65, sealed notes.
- `drypt-note` - view/spend split, commitments, nullifiers.
- `drypt-wallet` - the client side: phrase-expanded view/spend seeds, note opening and view-only scan, output sealing, and the commitment/nullifier pair that spending reveals. Secrets are zeroized and `Debug` is redacted.
- `drypt-ledger` - append-only MMR, inclusion proofs, block apply, wire codec.
- `drypt-rpc` - the JSON contract shared by every surface; `draft` assembles the next block from notes and nullifiers without applying it, so a wallet never reimplements the MMR.
- `drypt-node` - RPC handler over the ledger with a commitment index; `handle_json` is the one string facade every surface shares.
- `drypt-stable` - USD-first CDP engine: exact WAD math over 256-bit intermediates, pool liquidations with a price-crash cap, peg redemptions.
- `drypt-amm` - ownerless constant-product pool, exact 256-bit geometric-mean seeding, slippage bounds.
- `drypt-connectors` - connector ABI: signed claims, salted profile keys, per-epoch nullifiers, no user table.
- `drypt-agent` - BYOK runtime: capabilities capped at read/simulate/draft, keychain-held secrets, consent gate, redaction.
- `drypt-consensus` - fork-aware devnet sequencer: FIFO mempool, deterministic rounds, block tree with fork choice and reorgs, peer bookkeeping, orphan pooling and a framed TCP transport.
- `drypt-wasm` - JSON facade over the node; wasm bindings gated to `wasm32`.
- `drypt-cli` - `drypt demo` walks the protocol end to end (identity, notes, ledger, spend, stable unit, AMM, connectors, agent); `drypt serve` is the node contract plus the vault sandbox over HTTP.
- `portal` - Vite + TypeScript portal (wallet, vault, trade, cloud) speaking `drypt-rpc` over HTTP, with stable-unit and AMM sandboxes backed by the real engines. The Wallet screen spends notes end to end (unlock from a phrase, open the input, check it on chain, seal the recipient output plus change, draft, submit) over the in-page wasm wallet; the vault and pool sandbox shapes are strictly decoded in `portal/src/sandbox.ts` instead of cast.
- `README.md` - root orientation: what drypt is, quick start, served routes, layout, unaudited status.
- **Durable node state** - `drypt-node` keeps a crash-safe block log (`<data-dir>/blocks.log`): replay rebuilds the chain and commitment index, a torn tail is truncated, real corruption is reported, and `submit` persists before committing. The vault and pool sandboxes replay a write-ahead journal (`<data-dir>/sandbox.jsonl`). `drypt serve --data-dir PATH` (or `DRYPT_DATA_DIR`), and the desktop sidecar uses the shell's app-local data dir, so funds, vault positions and pool reserves survive restarts and relaunches. Workspace 183 tests across 16 binaries, desktop 12, portal 18, clippy clean.
- **Portal auth** - the portal sends the `drypt serve` bearer token (`VITE_DRYPT_TOKEN` at build time, `setAuthToken` at runtime), so `DRYPT_SERVE_TOKEN` deployments work from the UI. Verified in headless Chrome: status loaded from a protected node, and the same request without the header got 401.
- **Wallet note custody** - `portal/src/notes.ts` keeps sealed notes in this browser (strict decoding, deduped by commitment); the Wallet screen imports the note a sender hands over, shows amounts and a balance, spends from the selected note, keeps the change and reopens custody after a reload. Portal 26 tests, typecheck and build green, and verified end to end in headless Chrome against a live node (import 1,000, send 400, keep 600).
- **Trading desk** - `drypt-amm` keeps one constant-product pool per canonical asset pair (`Pair`/`Pools`) with read-only `quote` and a rounded-down `min_out` slippage helper; `POST /amm` is pair-addressed, previews swaps and accepts `tolerance_bps`; the Trade screen picks a pair from the asset registry, shows its reserves/price/shares and a live quote with the slippage floor. Verified: `drypt-amm` 13 tests, `drypt-cli` 13 tests, clippy clean, portal 27 tests + typecheck + build, live headless-Chrome run.
- `desktop` - Tauri 2 macOS shell embedding `portal/dist`, launching `drypt serve` as a sidecar (reuses a running node, reaps its own on exit), with a persisted settings store (node endpoint, window placement) and OS-keychain secrets exposed as commands; `desktop/bundle-macos.sh` assembles, ad-hoc signs and packs `dist/Drypt.dmg`.
- `docs/research-spikes.md` - open research questions (threshold signatures, VRFs, shielded staking, lattice SNARKs) with options and exit criteria.
- `docs/thaypley-connector.md` - the connector integration contract.

- **The constitution** - `docs/dryptographic-manifest.md` states what drypt is, what it claims and the gates (G0-G5) it has not passed; it is linked from `README.md` and `AGENT.md`.
- **Portal accessibility (P0)** - the vault gate is truly modal (`#app` inert, Tab trapped), the node chip announces phase changes and carries height in its summary text, `summary` has a focus ring, the tabs scroll on narrow screens, and the node panel is an inline disclosure there.
- **Action hierarchy** - Vault and Trade group actions by intent, mark one primary, outline the destructive ones, and require a second click (guarded by input validation) for liquidation, sandbox reset, liquidity removal and pool reset (`arm()` in `portal/src/ui.ts`).
- **One commitment list** - the Wallet's tracked commitments and stored notes render as one row per commitment with explicit states; the separate Tracked card is gone.
- **Display typography** - STALPH ships one 400 cut, so headings request 400 with `font-synthesis: none` rather than a synthesized 500.
- **Non-inclusion prototype (I3)** - `crates/drypt-research/src/noninclusion.rs`: sorted-set non-inclusion from Merkle adjacency plus two bounded-gap range proofs, 6 tests. I1 is not prototyped: it needs a hash gate the prototype does not have.
- **Decision records** - ADRs 0002 (proof system: Plonky3 proposed; KZG rejected; Halo2-IPA rejected as discrete-log based), 0003 (value conservation), 0004 (consensus), 0005 (USD rail) - all proposed.
- **Governance** - `GOVERNANCE.md`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `TRADEMARK.md`; MIT, no single owner, quorum for invariant changes.

`cargo test --workspace` runs the whole workspace: 243 tests, 0 failures (verified 2026-12-12); the umbrella command can still hang during orchestration in some sandboxes (see below), in which case run `cargo test --workspace --no-run` and execute the printed binaries. `cargo test` in `desktop/`: 11 passed. `pnpm build` in `portal/` typechecks and bundles, and the wasm transport is smoke-tested by `pnpm wasm:check`.

## Blocked in this environment

- **wasm32 target** - the real rustup home is read-only here, so `rustup target add wasm32-unknown-unknown` fails against it. Workaround used: install into a workspace-local `RUSTUP_HOME=.rustup-home` and build with `.wasm-sysroot` / `CARGO_TARGET_DIR=target/wasm-build` (see HANDOFF.md). On a normal machine the plain target is enough.
- **pnpm global config** - in restricted sandboxes pnpm cannot read its global config or store; run it with `HOME=$PWD/.pnpm-home` (see AGENT.md).
- **disk images and signals** - sandboxes that deny `/dev` writes cannot `hdiutil attach`/`create`, so `bundle-macos.sh` falls back to `hdiutil makehybrid`; signal delivery is also denied, so exit cleanup is covered by the shell's unit test rather than a live quit.
- **cargo/pnpm orchestration** - `cargo test --workspace` and some `pnpm` runs can hang in this sandbox even when the underlying work passes; run `cargo test --workspace --no-run` and execute the printed test binaries instead (see HANDOFF.md).

## Next

- [x] OS keychain and local storage wiring inside the desktop shell.
- [x] wasm transport for the portal (`pnpm wasm` + `VITE_DRYPT_TRANSPORT=wasm`).
- [x] thaypley connector verifier behind a feature flag (see `docs/thaypley-connector.md`).
- [x] Peer networking and fork choice for the sequencer.
- [x] Research spikes 1-3: written decisions with verified sources and measurements (threshold signatures → policy multisig now; randomness → commit-reveal beacon shipped; staking → stage-1 transparent bonds). See `docs/research-spikes.md`.
- [x] Research spike 4: prototype range + conservation circuit in `crates/drypt-research` (93 KiB proof, 18.9 ms prove, 1.22 ms verify, release); adoption gated on the external audit.
- [x] Stability-pool share accounting (F4) - owner-keyed stakes, pro-rata liquidation burns and gains, collateral claim; `Pool` stays the exact aggregate. `drypt-stable` was 21 tests then (23 now).
- [x] Internal-audit follow-ups - F5 (overflow paths are atomic), N1 (typed RNG error), N2 (redacted `Debug`), N3 (documented), N4 (ML-DSA context string), N5 (`Params::max_price`), and a workspace that is clippy-clean under `-D warnings`.
- [x] Trading surface in the portal - `POST /amm` sandbox in `drypt serve` over the real `drypt-amm`, and the Trade screen (`portal/src/screens/trade.ts`). Verified: `drypt-cli` 8 tests, clippy clean, portal typecheck + build green, live pool rendered in headless Chrome.
- [x] Trading desk - pools per asset pair, a read-only quote (expected out, fee, price impact) and slippage as a first-class bound: `drypt-amm` gained `Pair`/`Pools`/`Quote`/`min_out`, the `/amm` sandbox is pair-addressed with a `quote` action and `tolerance_bps`, and the Trade screen previews each swap live. Verified: `drypt-amm` 13 tests, `drypt-cli` 13, clippy clean, portal 27 tests + typecheck + build, and a headless-Chrome add/quote/swap run against a live node.
- [x] Portal tests - `portal/tests/format.test.ts` on Node's built-in runner (no new dependencies): WAD parse/format boundaries, round-trip, percentages, shortHex. `pnpm -C portal test`: 6 passed.
- [x] Wire-contract parity gate - `crates/drypt-rpc` renders `tests/fixtures/wire.json` from the real types; `portal/src/wire.ts` mirrors the contract with strict decoders and `portal/tests/wire.test.ts` pins it. Verified: drypt-rpc 5 tests, clippy clean, portal 11 tests, typecheck + build green, both drift directions proven red.
- [x] Durable node state - a crash-safe block log in `drypt-node`, a write-ahead sandbox journal in `drypt serve`, `--data-dir` on `drypt serve`, and the desktop sidecar wired to the app-local data dir. Verified: node 13 tests, cli 12, desktop 12, workspace 183 across 16 binaries, plus a live submit/kill/restart that kept height 1.
- [x] Wallet note custody - import, hold, spend and keep change in the portal (`portal/src/notes.ts`, `portal/tests/notes.test.ts`, the Wallet screen). Verified: portal 26 tests, typecheck + build green, headless-Chrome run against a live node.
- [x] Fuzz hardening (roadmap 6) - seeded mutation fuzzing for the canonical block codec (`drypt-ledger`), the node's JSON facade (`drypt-node`) and the peer wire codec (`drypt-consensus`), 9 tests: decode never panics, accepted input is canonical, hostile length prefixes fail without allocating, a mutated block never advances the chain. Verified: workspace 21 binaries / 214 tests, clippy `-D warnings` clean.
- [x] HTTP head cap - `drypt serve` enforces its 16 KiB request-head budget while reading, so an unterminated line cannot grow memory without bound; regression test expects 431 at exactly the budget.
- [x] Reproducible builds (roadmap 6) - `scripts/repro-check.sh` rebuilds an artifact twice and compares the bytes (incremental off, target dirs remapped, macOS linker UUID/signature stripped). Full `drypt-cli` run: `reproducible: drypt-cli debug/drypt 9e691ee3…`; the `drypt-ledger` rlib reproduces too (`90d13a33…`).
- [~] External audit of `drypt-crypto` and the stable-unit math before any launch decision. _Blocked externally: needs an outside auditor; nothing in this workspace can close it._
- [x] Asset registry in the node contract - `assets`/`asset` RPC methods over the node's registry, `AssetView` mirrored in `portal/src/wire.ts`, wasm facade covered, and the Assets screen reads it over RPC. Verified: workspace gate green, portal 30 tests + typecheck + build.
- [x] A2 - a mint is journaled only after the node accepts it, so a restart cannot resurrect a failed mint. `a_failed_mint_is_never_replayed` fails on the old code (100 vs 0).
- [x] A4 - the Wallet screen reads a note's asset, shows per-asset holdings, and preserves the asset in both spend outputs. `pnpm wasm:check` round-trips a non-native asset on the rebuilt bundle.
- [x] Consensus-enforced issuance - a descriptor commits to an issuer (BLAKE3 of an ML-DSA-65 verifying key); a self-contained signed `Mint` record rides in a block behind a new `issuance_root`, the node verifies it on draft, submit and replay, and the registry is rebuilt from the block log. `drypt-asset` 14 tests, `drypt-node` 19 + 3 fuzz, `drypt-cli` 18, `drypt-wasm` 8; workspace 228 tests, clippy `-D warnings` clean.
- [x] Note-counter JSON boundary - a full random u64 counter could not survive a JavaScript number, so the node's mint now draws a 32-bit counter and `drypt-wasm` refuses any counter above 2^53-1 (found in a live browser mint, where the receipt failed to decode).
- [x] Assets screen issuer custody - registration generates a seed in the page (wasm `issuer_commitment`), stores it in local storage keyed by the issuer commitment, shows it once for backup, and the mint reuses the held seed. Verified live in headless Chrome against a real node: register `SOLR` (issued), mint 40, receipt opened and matched by the wallet, total still 40 after a node restart.
- [x] Client-side mint signing - the Assets screen seals the mint note and signs the mint record in the page (`sign_mint` in the wasm wallet), then calls `draft`/`submit` itself, so the issuer seed never reaches the node. Verified: `drypt-wasm` 9 tests + clippy clean, the rebuilt wasm artifact signs a mint in `pnpm wasm:check`, portal 33 tests + typecheck + build, and a live headless-Chrome run (register `SOLR`, mint 40 signed in the page, wallet opened the receipt, node registry still 40 after a restart).
- [x] Sandbox-decoder fuzzing - `drypt-cli` is now a library (`src/lib.rs`, thin `src/main.rs`) so `tests/fuzz_sandbox_json.rs` can fuzz the `/vault` `/amm` `/asset` JSON handlers: every answer is faithful JSON state, a refused action never moves the engines, minted totals only shrink on `reset`, hostile shapes are answered not fatal. Teeth proven by a lying `total_debt` and a refused mint that still minted. `drypt-cli` 18 + 3 tests, workspace 232 tests 0 failures, clippy `-D warnings` clean.
  _Package ready and pinned: `docs/audit-scope.md` (scope, invariants, findings, open questions) + `docs/audit-snapshot.sha256`. All citations and cited tests verified (session 7); F1-F5 fixed, N1-N10 documented. Session 8 added the last in-crate evidence (differential 256-bit math test, 2,000-step randomized state-machine test) and fixed the N2 redaction assertion. Workspace 164 tests, clippy clean. Needs an outside auditor._
