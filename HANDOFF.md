# HANDOFF

> dabba perpetual ledger — 38/325 tasks open · updated 2026-12-21T22:30:27.974Z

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
- [x] Audit package current: citations re-grounded to the post-asset-registry tree, snapshot re-pinned, gates re-run (crypto 14 + 4 KATs + 2 fuzz, stable 23, clippy clean). Workspace launch gate: `cargo test --workspace` exit 0 (32 targets, 0 failures), workspace clippy `-D warnings` exit 0.
- [~] External audit of `drypt-crypto` and the stable-unit math before any launch decision (blocked: an outside auditor must be engaged and no in-workspace work can close it; the package is current: snapshot 12/12 OK and the 43-test + clippy gate re-run 2026-12-11, re-verified by loop session 17).
- [x] Trading surface in the portal over the real AMM (`/amm` sandbox).
- [x] Repository README (the root had none).
- [x] Portal test runner (Node's built-in runner, zero new dependencies).
- [x] Wallet spend/send flow in the portal and strict sandbox decoders.
- [x] Wire-contract parity between `drypt-rpc` and the portal's TS mirror.
- [x] Durable node state so a wallet's funds survive a restart.
- [x] Wallet note custody in the portal: import, hold, spend, keep the change.
- [x] Trading desk: pools per asset pair, quotes and slippage (product spec roadmap 4).
- [x] drypt-amm: canonical Pair, Pools registry, quote + slippage helper, tests (13 passed)
- [x] drypt-cli /amm sandbox: pair-addressed pools, quote action, tolerance slippage, tests (13 passed)
- [x] Portal: sandbox decoders, Trade screen (pair picker, live quote, slippage), tests (27 passed)
- [x] Verify: cargo tests + clippy, portal tests/typecheck/build, live headless-Chrome run
- [x] Update HANDOFF.md ledger and commit in focused slices (6e4f7c7, 572d2be)
- [x] Init git baseline + write docs/product-spec.md from locked decisions (`main` carries the baseline history; `docs/product-spec.md` is the live plan).
- [x] Audit asset/value representation across note, ledger, rpc, wasm, portal (`docs/asset-representation-audit.md`: representation consistent; A1 journaling fix landed).
- [x] Fix A2 from the asset audit: a restart can resurrect a failed mint (`drypt-cli` replay applies the registry increment). A mint is journaled only after the node accepts it; `a_failed_mint_is_never_replayed` fails on the old code (100 vs 0).
- [x] Implement fungible asset registry in the protocol crates (`drypt-asset`; `Note.asset` bound into the commitment; the node now owns the registry).
- [x] Expose assets through RPC, wasm and the portal wire mirror (`assets`/`asset` methods + `AssetView`, wasm facade test, portal mirror + regenerated fixture, Assets screen reads over RPC).
- [x] Portal Assets surface + squared design system (Assets screen mounted in `portal/src/main.ts`; every border radius is 0 in `portal/src/styles.css`).
- [x] Desktop shell: blank window, devtools, squared window (dark boot shell in `index.html`, Tauri `devtools` feature + `open_devtools`, `decorations: false` + drag-region titlebar).
- [x] Remote: local-only by decision (2026-12-12), drypt has no GitHub remote and no push is planned; revisit only if publishing is asked. (Earlier blocker, verified 2026-12-11: no usable credentials in the sandbox, `gh` config and `~/.ssh` unreadable, no token in the environment.)
- [x] Indexer contract: `drypt-rpc` gained `block {height}`, `blocks {from,count}` (capped at `MAX_BLOCK_WINDOW`) and `nullifier {nullifier}` with `BlockView` / `BlockHead` / `BlockWindow` / `NullifierView`; round-trip tests and the golden fixture regenerated.
- [x] Indexer in the node: `drypt-node` keeps every applied block in order (rebuilt from the durable log on open) and serves the three queries; 15 tests pass, including a reopen test that reads block 2 back from disk.
- [x] Indexer in the portal: `wire.ts` mirrors and strictly decodes the new variants; the Cloud screen is a chain browser (window, block detail, commitment and nullifier lookups); portal 30 tests, typecheck, build, and a live headless-Chrome run against a 3-block node.
- [x] `BlockView.encoded`: a block view carries the canonical block encoding so a node relays what it indexed without reimplementing the ledger codec (node test decodes it back to the same id).
- [x] Multi-node devnet: `drypt serve --peer http://host:port` (repeatable) follows a peer's chain: a dependency-free HTTP client, linear sync over the RPC contract, each block applied exactly as a submitted one, errors reported only when they change. Live 2-node check: follower tracked the sequencer 2 -> 3 blocks with the same tip and persisted them.
- [x] drypt-rpc: block/blocks/nullifier request+response types, docs, round-trip tests (`drypt_rpc` 4 tests + `wire_fixture` 1 pass at HEAD).
- [x] drypt-node: keep applied blocks, serve block/window/nullifier queries + tests (`drypt_node` 15 tests pass, including the reopen test that reads block 2 back from disk).
- [x] Regenerate the golden wire fixture (`wire_fixture` renders it from the real types and passes; the portal mirror decodes it).
- [x] Portal: mirror the contract in wire.ts, add rpc calls, extend the Cloud screen (portal 30 tests, typecheck and build green at HEAD).
- [x] Verify: cargo tests, clippy, portal tests/typecheck/build, live browser check (loop 18 re-ran all of it at HEAD: 18 binaries / 204 tests 0 failures, workspace clippy `-D warnings` exit 0, portal 30 tests + typecheck + build; the live headless-Chrome run was loop 17's seeded 3-block node).
- [x] HANDOFF.md: re-scope the two blocked tasks, check off the indexer tasks, journal (loop 18 reconciled this list; the two `[~]` tasks above remain externally blocked).
- [x] Fuzz hardening (roadmap 6): seeded mutation fuzzing for the canonical block codec (`crates/drypt-ledger/tests/fuzz_block_codec.rs`), the node's JSON facade (`crates/drypt-node/tests/fuzz_handle_json.rs`) and the peer wire codec (`crates/drypt-consensus/tests/fuzz_wire.rs`): 9 tests; decode never panics, accepted input is canonical (re-encoding reproduces it), hostile length prefixes fail without allocating, and a mutated block never advances the chain.
- [x] HTTP head cap: `drypt serve` enforces its 16 KiB head budget while reading (`read_head_line`), so a client streaming an unterminated line can no longer grow memory past it; regression test sends exactly the budget and expects 431 (`crates/drypt-cli/src/main.rs`).
- [x] Reproducible builds (roadmap 6): `scripts/repro-check.sh` rebuilds an artifact twice (incremental off, both target dirs remapped to one prefix) and compares the bytes. Full `drypt-cli` run passes: `reproducible: drypt-cli debug/drypt 9e691ee3…`; the `drypt-ledger` rlib reproduces too (`90d13a33…`). macOS normalization happens on copies (strip -S drops the linker's OSO debug map, codesign removes the ad-hoc signature, the random LC_UUID is zeroed) because stripping at link time kills build scripts on arm64 (the kernel refuses unsigned binaries and dyld requires LC_UUID); the real artifacts stay signed and runnable.
- [x] Run scripts/repro-check.sh for drypt-cli and confirm byte-identical rebuild
- [x] Check off the reproducible-builds task in HANDOFF.md with evidence (or record the diff)
- [x] Re-verify remaining [~] tasks are still externally blocked
- [x] Commit work and write session handoff
- [x] Fuzz the remaining decoders (roadmap 6): seeded mutation fuzzing for the portal's strict JSON decoders (`portal/tests/fuzz-decoders.test.ts`): every wire response variant and the vault/pool/asset sandbox shapes, mutated by a splitmix64 PRNG (the seed reproduces a failure); a decoder either rejects with its own `Malformed` error or accepts a canonical value (decodes to itself), missing/unknown fields are always rejected, and the run must stay non-vacuous. Found and fixed a hardening bug while reading: `decodeResponse` picked its variant with `tag in envelope`, which sees a polluted `Object.prototype`; it now uses `Object.hasOwn` (`portal/src/wire.ts:264`) with a regression test. Portal 33 tests, typecheck and build green.
- [x] Consensus-enforced issuance in `drypt-asset`: a descriptor commits to an issuer (BLAKE3 of an ML-DSA-65 verifying key); a self-contained `Mint` record (descriptor + key + signature over asset/amount/commitment) is verified by `Registry::apply_mint`; one authorisation mints once; the faucet path is issuer-gated (14 tests).
- [x] `drypt-ledger`: `Block.mints` (opaque records) committed by a new `Header.issuance_root`, in the canonical codec, `draft` and `apply`; block-codec fuzz sample extended (9 + 3 fuzz tests).
- [x] `drypt-node`: the issuance rule runs at the single mutation point (draft, submit and open/replay), the registry is rebuilt from the block log on open, `reset_assets` cannot un-mint, and the contract exposes `Draft.mints` + `AssetView.issuer` (19 tests + 3 fuzz).
- [x] `drypt-cli` `/asset`: issuer registration, signed mint records for issued assets (chain state, not journaled), native faucet kept journaled, `reset` returns to chain state (18 tests).
- [x] Note counter across JSON: the node's mint draws a 32-bit counter and `drypt-wasm` refuses a counter above 2^53-1 (found live: a full u64 counter arrived rounded and the mint receipt would not decode).
- [x] Portal issuer custody: wasm `issuer_commitment`, `Assets` screen registration generates and stores the issuer seed, mint reuses it; wire mirror, sandbox decoders and fuzz corpus updated (33 tests, typecheck, build); live headless-Chrome run: register, mint 40, open the receipt, restart the node and still see 40.
- [x] drypt-asset: issuer commitment in Descriptor, signed Mint record, Registry::apply_mint + tests (duplicate of the shipped entry above; `drypt-asset` 14 tests pass at HEAD)
- [x] drypt-ledger: Block.mints + Header.issuance_root, codec, draft/apply, fuzz samples (duplicate; `drypt_ledger` + `fuzz_block_codec` pass at HEAD)
- [x] drypt-node: enforce issuance on submit/replay, registry rebuild from blocks, RPC Draft.mints + AssetView.issuer (duplicate; `drypt_node` 19 + 3 fuzz pass at HEAD)
- [x] drypt-cli: /asset register issuer + mint signing, native faucet stays journaled, reset keeps chain assets (duplicate; `drypt-cli` 18 tests pass at HEAD)
- [x] Consensus/CLI/demo call sites for the new draft signature (duplicate; every workspace binary builds and passes at HEAD)
- [x] drypt-wasm: issuer_commitment helper; portal: wire mirror, Assets screen custody, sandbox decoder (duplicate; wasm facade tests + portal 33 tests pass at HEAD)
- [x] Regenerate wire fixture; portal tests/typecheck/build; full workspace gates (duplicate; `wire_fixture` passes, portal typecheck + build green, workspace 21 binaries / 228 tests 0 failures, re-run by loop session 22)
- [x] Docs (AGENT.md, product-spec, TODO, HANDOFF) + commits (duplicate; shipped in session 23's commits e6ada58, 9fa6d41)
- [x] Client-side mint signing: wasm `sign_mint` builds the signed `Mint` record in the page, the Assets screen seals the note and submits through `draft`/`submit`, so an issuer seed never reaches the node. Verified: `drypt-wasm` 9 tests + clippy clean, `pnpm wasm:check` signs a mint on the rebuilt artifact, portal 33 tests + typecheck + build, live headless-Chrome register → mint 40 → wallet opened the receipt → node registry still 40 after a restart.
- [x] `drypt-cli` lib target + sandbox-decoder fuzzing: the command now lives in `src/lib.rs` behind `run()`, `src/main.rs` is a thin wrapper, and the `/vault` `/amm` `/asset` JSON handlers are public. New `crates/drypt-cli/tests/fuzz_sandbox_json.rs` mutates a request corpus with a seeded splitmix64 PRNG and asserts every answer is JSON that describes the engines truthfully and that a refused action never moves them (plus minted totals only shrink on `reset`, and hostile shapes are answered not fatal). Teeth proven both ways: a lying `total_debt` and a refused mint that still minted each fail the suite. Verified: `drypt-cli` 18 unit + 3 fuzz tests, workspace 232 tests 0 failures, workspace clippy `-D warnings` clean.
- [x] Split drypt-cli into lib.rs + thin main.rs, expose the sandbox handlers (`ea93621`: `drypt_cli::run` in `src/lib.rs`, `ServeState::in_memory` + read-only accessors, `handle_vault`/`handle_amm`/`handle_asset` public).
- [x] Verify the split: `cargo test -p drypt-cli` (18 unit) and `cargo clippy -p drypt-cli --all-targets -- -D warnings` exit 0, re-run at HEAD by loop session 24.
- [x] Write seeded-mutation fuzz suite for /vault /amm /asset JSON handlers (`crates/drypt-cli/tests/fuzz_sandbox_json.rs`, 3 tests: faithful state answers, a refused action never moves the engines, hostile shapes answered not fatal).
- [x] Prove the fuzz has teeth (inject a bug, watch it fail): a `total_debt + 1` lie at `src/lib.rs:761` failed `mutated_sandbox_requests_never_panic_and_keep_the_state_faithful` (left "1", right "0"), re-run by loop session 24; the file was restored.
- [x] Run workspace gates and update HANDOFF.md, commit in slices: workspace 38 targets / 232 tests 0 failures, workspace clippy `-D warnings` clean, portal 37 tests + typecheck + build, audit snapshot 11/11 OK at HEAD (loop session 24).
- [x] Re-verify the two blocked tasks against the live environment
- [x] Run workspace + portal gates at HEAD
- [x] Update HANDOFF.md with the final session state and commit
- [x] Close the loop with the handoff summary
- [x] P0 · runtime calm: `portal/src/screens/cloud.ts:60` self-schedules with `setTimeout`, no fixed interval
- [x] P0 · transport truth: `portal/src/rpc.ts:151` `fetchHealth`, `portal/src/rpc.ts:107` `NodeError`
- [x] P0 · node status surface: `portal/src/node-status.ts:24` `mountNodeStatus`, styles at `portal/src/styles.css:984`
- [x] P0 · non-blocking sidecar: `desktop/src/main.rs:242` spawns it, `desktop/src/main.rs:209` reaps it with `try_wait`
- [x] P0 · status command: `desktop/src/main.rs:409` `node_status`, mirror at `portal/src/desktop.ts:68`
- [x] P0 · Home screen: `portal/src/screens/home.ts`
- [x] P0 · honest errors: `portal/src/ui.ts:91` `nodeProblem`
- [x] P1 · mark: `portal/src/mark.ts` droplet SVG
- [x] P1 · header + .mark styles: `portal/src/styles.css:104`
- [x] P1 · favicon: `portal/index.html:8`
- [x] P1 · onboarding + tests: `portal/src/onboarding.ts`, `portal/tests/onboarding.test.ts`
- [x] P1 · glossary + Help menu: `portal/src/glossary.ts`, `portal/src/help.ts:15`
- [x] P1 · screen ledes: `screenHead` in all six screens
- [x] P2 · keychain vault: `desktop/src/keychain.rs` + `desktop/src/vault.rs`
- [x] P2 · wasm vault primitives: `crates/drypt-wasm/src/lib.rs:248`
- [x] P2 · encrypted custody: `portal/src/custody.ts`
- [x] P2 · vault gate: `portal/src/vault-gate.ts`
- [x] P2 · auto-lock: `portal/src/lock.ts`
- [x] P2 · CSP + config test: `desktop/tauri.conf.json:25`, test at `desktop/src/main.rs:660`
- [x] P2 · origin allowlist: `crates/drypt-cli/src/lib.rs:710`
- [x] Wire STALPH font into portal (@font-face + display stack)
- [x] Redesign palette from aquamarine to thaypley blue (thay/jot vibe)
- [x] Audit dev-console errors in the running app and fix them
- [x] Write tomorrow's plan to first fully functional state (`docs/functional-state-plan.md`)
- [x] Verify: portal 51 tests, typecheck, production build; workspace 237 tests, clippy `-D warnings`
- [x] Commit locally; no remote by decision (drypt stays local-only, 2026-12-12)
- [x] Write docs/dryptographi-manifest.md and link it from README.md + AGENT.md
- [x] UI P0: vault-gate.ts focus trap, inert app, announced copy swap
- [x] UI P0: node-status.ts accessible summary + aria-live
- [x] UI P0: styles.css focus-visible summary, small-screen tabs, node panel
- [x] UI P1: droplet.ts real counts or illustrative labelling
- [x] UI P1: vault.ts/trade.ts action hierarchy + destructive confirmations
- [x] UI P2: wallet.ts merge Tracked and Notes into one commitment list
- [x] Typography: ship real STALPH weights or stop requesting them
- [x] Proof-system ADR (docs/adr/0002)
- [x] Value-conservation ADR + drypt-research spike (docs/adr/0003)
- [x] Consensus ADR (docs/adr/0004)
- [x] USD-rail ADR (docs/adr/0005)
- [x] Governance docs: GOVERNANCE, SECURITY, CONTRIBUTING, CODE_OF_CONDUCT, TRADEMARK
- [x] Identity: no org/remote by decision (drypt stays local-only, 2026-12-12); org creation is not planned
- [x] Run all gates: cargo test, clippy, portal test/typecheck/build, audit pin
- [x] Commit slices and update TODO.md with the pickup
- [x] Desktop: detect incompatible node and start own sidecar; fix titlebar double-click
- [x] Node: signed @handle directory (/directory) with persistence
- [x] Node: issuer-signed, asset-sealed mint marks on /asset
- [x] Wasm: handle claim signing + mark sealing helpers
- [x] Portal: shared wallet session across screens
- [x] Portal: Wallet redesign as a portfolio, not a lookup ledge
- [x] Portal: guided mint wizard with file picker, mark, QR
- [x] Portal: searchable Market registry with stats and guided pool/swap
- [x] Portal: @handle registration, search on Trade, send to handle
- [x] Copy pass: plain-language clarity without losing precision
- [x] Verify: Rust workspace, clippy, portal tests/typecheck/build, live E2E
- [x] Commit locally and write the handoff
- [x] Map the app: portal UI, screens, styles, routing (`portal/src/main.ts:218` hash router with alias table, seven screens in `portal/src/screens/`, `portal/src/styles.css`)
- [x] Read product docs: spec, functional-state plan, TODO, handoff
- [x] Audit backend wiring: RPC, node, wallet, sandbox, custody
- [x] Audit privacy/security posture
- [x] Inventory stubs / incomplete features with evidence
- [x] Write the full audit + Keep/Improve/Kill/Add + 90-day roadmap
- [x] Phase 1: custody flush on lock, custody-error banner, RPC timeout, token-safe retry, delete arming, send review, real ve
- [x] Phase 2: grouped rail, route/label unification, Cmd-K palette, receive card (QR), empty/error states, onboarding focus/i
- [x] Phase 2 remainder: address book and transaction history
- [x] Phase 3: web CSP, dev origin out of release allowlist, audit-scope extension, Market dead-end spinners, sandbox labels
- [x] Phase 3 remainder: watch-only mode, issuer studio, multi-profile custody, signed receive cards
- [x] Final verification: portal typecheck + 61 tests + production build; cargo test --workspace exit 0
- [x] Baseline: git status, commit prior slice if uncommitted, prove wasm build
- [x] drypt-rpc: DOMAIN_RECEIVE_CARD + receive_card_message + ambiguity test
- [x] drypt-wallet: view_key, WatchWallet, sign_receive + tests
- [x] drypt-wasm: view_key, DryptWatch, sign_receive, verify_receive + tests
- [x] Portal wasm glue (wasm.ts)
- [x] Portal session modes (session.ts + assets.ts narrowing)
- [x] Watch-only UI + custody slot
- [x] Signed receive card UI
- [x] Portal tests (receive-card, watch, custody)
- [x] Wasm check script additions
- [x] Ledger reconciliation (HANDOFF.md, TODO.md)
- [x] Gates: cargo test/clippy, portal test/typecheck/build, wasm:check, E2E
- [x] Audit the portal UI, shell, gates and data surfaces
- [x] Ask pivotal design questions and record decisions
- [x] Build activity.ts helpers for Home's ledger + tests
- [x] Recompose Home: identity header, seal, activity, index, trust
- [x] Refine the shell in main.ts (rail index, footer, skip link)
- [x] Execute the Obsidian-vault design system in styles.css
- [x] Style the unlock gates as vault doors
- [x] Append the work item + results to the handoff doc
- [x] Run the full gate (tests, typecheck, build) and fix failures
- [x] Commit the finished work locally (drypt has no remote by decision)
- [x] Official mark everywhere: `portal/src/mark.ts` draws the official two-tone droplet (used by identity-gate, onboarding, droplet, vault-gate); `portal/public/favicon.svg` is linked from `portal/index.html:18`; `desktop/icons/Drypt.icns` + `icon.png` regenerate pixel-identical from the SVG (AE 0); no stale mark reference remains in `portal/src`
- [x] Create flow: lowercase tickers enforced (`portal/src/screens/assets.ts:295`), drypt suggested as the name, decimals explained inline (`:158`), a duplicate-descriptor guard (`:944`), a watch guard (`:462`), and a custody-loss warning when a minted note cannot be saved (`:831`)
- [x] QR payloads: plain text every camera can display: `@handle` on receive (`portal/src/screens/wallet.ts:763`) and `drypt asset <id>` on a mint mark (`portal/src/mint-mark.ts:37`), both captioned
- [x] Public README + metadata + doc hygiene: README walkthroughs and package metadata; no personal paths in the tracked docs; the audit pin verifies 11/11 (`shasum -a 256 -c docs/audit-snapshot.sha256`)
- [x] Verify: portal typecheck exit 0, 120 tests, production build; `drypt-wasm` 17 tests; icon render pixel-identical (AE 0, RMSE 0: the byte diff is encoder metadata, so the committed binaries were kept)
- [x] Commit locally; the remote items are decided (no remote), the external audit stays blocked
- [x] Survey workspace: brand assets (drip.svg, stalph.ttf), portal architecture, node docs (loop 2: assets/ holds STALPH.ttf + icons/ and no drip.svg, the mark is portal/src/mark.ts over icons/drypt_transparent_background_icon.svg; portal architecture from portal/src/main.ts's route table; node docs docs/network.md + docs/launch-readiness.md).
- [x] Read portal onboarding/identity/custody code to ground the wallet-migration answer
- [x] Read node/README docs to ground the always-on laptop node steps
- [x] Design the water-lifecycle narrative + motion spec for the landing
- [x] Build the premium animated infographic landing in the portal
- [x] Verify: typecheck, tests, build; fix failures
- [x] Desktop: add node_stop command, Start/Stop UI in the node chip and Settings, tests
- [x] CLI: add detached `drypt node start|stop|status|logs` supervisor with pid/log files and tests
- [x] Portal: browsable @handle directory with filter-as-you-type, wired into the app, tested
- [x] Docs: web portal deployment answer + node headless usage + walkthrough index
- [x] Screenshots: capture all 8 screens + node panel with seeded demo data, commit PNGs
- [~] Verify: cargo test, clippy, portal test/typecheck/build, then commit and push (loop 2: exec is confined to `assets/`, so cargo and pnpm cannot see the repo, and the sandbox holds no push credential; run from the user's shell)
- [x] Map the repo: conventions, handoff state, test/build commands (loop 2: AGENT.md conventions and gate commands, docs/launch-readiness.md:39-48 the full gate list, HANDOFF state reconciled against the tree).
- [x] Item 1: scan for floating " - " dash prose and replace with : ; , (loop 3: every markdown prose file read end to end: 62 files (root 9, docs 32, docs/adr 19, deploy 2); zero in-prose occurrences, every " - " match is a code span, table, list marker or rule, so no edit was needed)
- [x] Item 2: welcome page "the well" text fits inside its boxes (loop 3: "the well" is the node card on the Learn page, learn.ts:452-525, eyebrow "the well", mounted beside the move card at learn.ts:652. Measured in an isolated render of the real card (real markup, learn.css, STALPH, served locally and measured in headless Chrome): at a 900px content width the command boxes needed 62px and 20px of horizontal scroll, and at a 284px width the card hung 16px off the page. Fixed in learn.css: .wl-code code wraps at the box instead of only under a 760px media query, and the notes grid track is min(300px, 100%). Re-measured 260-1040px: zero scroll, zero overflow.)
- [x] Item 3: staking & rewards design for minted coin holders
- [x] Item 4: pool fees/slippage distributed to holders instead of company
- [x] Item 5: mint decimals explained in app for new users
- [x] Item 6: thoughts + implementation plan; verify, commit, hand off
- [x] Phase 0: fee split fields on Quote/Swap, constants 25/5, CLI quote JSON, portal decoders, tests (loop 5: verified at source. The rendered CLI quote carries "fee": "3000000000000000" split into "lp_fee": "2500000000000000" + "reward_fee": "500000000000000", `crates/drypt-cli/tests/fixtures/sandbox.json:55-62`, and `portal/src/sandbox.ts:43-52,146-153` requires both fields strictly while `portal/tests/sandbox.test.ts` decodes the same fixture. The AMM constants and Quote/Swap split were verified in loop 2. Running the tests is out of reach here: exec is confined to assets/.)
- [x] Phase 1: new drypt-staking crate with exact-carry RewardPool (deposit/stake/unstake/claim, parked, remainder) + tests
- [x] Record the settled decisions in docs/holder-rewards.md
- [x] Gate: cargo test --workspace
- [x] Gate: portal pnpm typecheck + test + build
- [x] Inventory and rename live-surface dryptographi/dryptographi refs to dryptographi (manifest filename + links)
- [x] Prepare README for launch: about section, video embed, SubQ Savant section
- [x] Compress and commit the 720p loop + poster from the animation masters
- [x] Repo metadata/hygiene for public launch (topics, docs, gitignore of masters)
- [x] Reconcile TODO/HANDOFF open items against HEAD and record what remains
- [x] Run the full gate set (cargo test/clippy, portal test/typecheck/build, audit snapshot)
- [~] Commit and push to origin (loop 2: the sandbox has no git credential and exec cannot reach the repo; commits and the push run from the user's shell)
- [x] Map staking: engine, payout pool, portal surface, welcome copy, README
- [x] Write staking breakdown into welcome screen (app) and README
- [x] Remove the Borrow drypt tab (drypt is not loans)
- [x] Replace header Roles section with a proper account swap
- [ ] Premium visual pass: header, welcome, staking card, empty/loading/error states (loop 2: needs a running portal; unreachable this session)
- [x] Verify: cargo test, portal typecheck/test/build
- [x] Commit locally and write handoff (push pending: this sandbox has no git credential)
- [x] Probe mark geometry; find and fix the hard V line at the drop base
- [x] Restructure the timeline (NF 432→576) and update gates.mjs constants
- [x] Rework the water cycle: vapour → liquid → frozen solid → melt under the pink sun
- [x] Add bubbles, whitecap spray, a breaking wave inside the drop, and screen-wide spray
- [x] Mysterious-glory intro
- [x] Infographic blossom: dryptographi / drypto / drypt
- [x] Wordmark built from falling droplets splashing into STALPH letters
- [x] Zero-dep render script; render frames; encode mp4s and poster
- [x] Run the gates, verify, commit
- [x] Lowercase native asset name/symbol and every displayed Drypt/DRYPT occurrence
- [x] Remove the decorative account avatar
- [x] Label accounts by @handle only; auto-name new accounts internally
- [x] Retime the animation: instant centered drop, faster early tide
- [x] Verify: cargo tests, portal typecheck + tests
- [x] Re-render animation artifacts and check gates
- [x] Commit the finished work locally
- [x] Directory journal: journal only accepted mutations, distinct internal record type, regression test
- [x] Desktop hardening: secret name allow-list, devtools debug-only, typed bridge over withGlobalTauri
- [x] node-status: surface RPC failures instead of swallowing them
- [x] rpc.ts: typed RpcFailure with code; branch on known-miss codes
- [x] Settings token out of plaintext localStorage + test probes /rpc
- [x] Settings: profile-deletion guard + export, per-section save
- [x] Assets: opening-holding unit conversion, markPublished preserved on catch
- [x] Trade: allSettled slices, per-card feedback, disarm on pair change
- [x] Watch: clearWatchAccount + wallet watch-mode lifecycle
- [x] Wallet: reorder, no magic defaults, Max control, key wrapping
- [x] Navigation: drop Welcome route + numeric prefixes, Home default
- [x] Design system: STALPH display-only, contrast fix
- [x] Web CSP aligned with desktop
- [x] Sandbox fixtures rendered from Rust and decoded in portal tests
- [x] Creator Coin Page (#/asset/<id>) (loop 2: portal/src/screens/coin.ts, routed at portal/src/main.ts:244 and mounted :277-279; docs/plan-state.md:23 records it done).
- [x] Write looping handoff prompt file (loop 2: docs/plan-loop.md:7-46 is the looping prompt; docs/plan-state.md:24 marks the plan loop done).
- [~] Verify: cargo test --workspace, pnpm typecheck, pnpm test (loop 2: exec is confined to `assets/`, so no cargo or pnpm gate can run in this session)
- [x] Fix ADR 0009 numbering collision + inbound references
- [x] Write ADRs 0011-0015 (issuance, pools, prices, governance, commons invariants) (loop 2: docs/adr/0011-collective-issuance.md, 0012-plural-pools.md, 0013-quorum-prices.md, 0014-parameter-governance.md, 0015-the-commons-invariants.md all exist; 0016-0019 followed).
- [x] drypt-asset: Policy quorum, Descriptor cap/rule, mint signature vector, apply_mint/apply_renounce
- [x] drypt-cli / drypt-wasm / drypt-rpc / drypt-node: mint policy plumbing (loop 3: verified at source, no stub in any of the four: the wire carries AssetView.policy/threshold/cap/remaining/mint_limit and Draft.mints/renounces (crates/drypt-rpc/src/lib.rs:132-137,268-288); the node builds AssetView from the registry and applies mints on draft, submit and replay (crates/drypt-node/src/lib.rs:90-116,145,683-696,796-802); /asset registers a policy/threshold/cap/mint_limit and submits signed mints (crates/drypt-cli/src/lib.rs:2164-2210,2282-2419); sign_mint seals the record in the page (crates/drypt-wasm/src/lib.rs:576-604)).
- [x] Portal: assets/coin screens show policy, cap, signers; wire.ts mirror (loop 2: wire.ts:334-364 mirrors policy/threshold/cap/remaining/mint_limit with strict decoders; the coin screen renders them at portal/src/screens/coin.ts:96-105; the Create wizard reads the same fields to sign with policy members and shows the cap line at portal/src/screens/assets.ts:107-132)
- [x] drypt-amm: PoolKey { pair, venue } + program derives venue + virtual reserves (loop 2: crates/drypt-amm/src/lib.rs:91 PoolKey, :262 open_with_virtual, :285 virtual_reserves, :398 payout capped at the real reserve; venue-keyed program custody documented AGENT.md:113-116).
- [x] Portal sandbox/trade: venue decode + fixtures (loop 2: portal/src/sandbox.ts:32-41 AmmPoolView carries venue and virtual, both enforced by the strict field list at :145; the fixture is rendered from Rust and decoded in portal tests per docs/plan-state.md:22)
- [x] New drypt-oracle crate: Quote, Quorum, median, freshness (loop 2: crates/drypt-oracle/src/lib.rs:41 Quote, :135 Quorum, :210 lower median, :193-198 freshness window; ADR 0013).
- [x] drypt-stable: PriceProof instead of raw price (loop 2: superseded by ADR 0013 Decision 3: the accounting engine stays price-agnostic and the PriceProof is verified where the price enters, /vault; crates/drypt-oracle/src/lib.rs:121 defines it).
- [x] Portal prices.ts + docs/prices.md (loop 2: portal/src/prices.ts strict feed decoder + quote waterlines, docs/prices.md the feed format and trust model).
- [x] Ledger: validators_root in header + validator_changes in block (loop 5: complete in `drypt-ledger`. `Header.validators_root` is committed by every header (`src/lib.rs:236-240`, `HEADER_LEN = 8 + 32*7` at :217); `Block.validator_changes` is in the canonical codec (:290,441-449,473-477,498); `ValidatorChange { Add, Remove }` has a canonical 33-byte encoding (:694-730); `draft_with` derives the next root from the next set (:864-904); `apply` folds the changes, refuses a double add or unknown remove, and checks the header root (:960-967; `LedgerError::ValidatorsRoot/ValidatorExists/ValidatorUnknown` :584-588). What remains is not the ledger: there is no authorisation rule for who may change the set, no wire surface (`Draft` carries no validator_changes) and no portal view.)
- [x] Consensus: Certificate validators_root + equivocation evidence + wire messages (loop 5: `finality.rs:54-104` `ValidatorSet` carries its root, `Certificate.validators_root` is set and re-checked (:249-250,309), equivocation evidence is kept (:21-22,331-338); `Message::Attestation` is a real wire message (`crates/drypt-consensus/src/wire.rs:26,111-117`) and `crates/drypt-cli/src/p2p.rs:223-228` sends the node's attestation on the serving link while :242-247 hands a peer's to the node. Remaining: onward gossip and certificate/finalized-head propagation; `docs/network.md` now says exactly that.)
- [x] Sequencer gets Finality; node refuses finalized-branch reorg (loop 2: crates/drypt-consensus/src/finality.rs:1-22 Attestation/Certificate/Finality, :50 validators_root; docs/network.md:70-74: the node attests what it applies, persists finalized.log and refuses a block at or below it).
- [~] Governance record type + settings view (loop 5: the record type is shipped and tested in `drypt-governance` (`Value` :64, `Proposal` :71 with `approvals_valid` :92, `Governance` :122 with register/propose/activate :134-229) and the stable-engine bridge is ADR 0014. The portal settings view has no served surface: `drypt-rpc` has no governance method, `drypt-node` has no `drypt-governance` dependency and holds no registry. Assessment recorded in `docs/plan-state.md` row 29; the view waits on a chain/served section.)
- [~] Verification pass: cargo test, clippy, portal test/typecheck/build (loop 2: same sandbox limit; nothing was verified by running this session)
- [~] Audit snapshot + README + manifest update (loop 2: the pin needs shasum over the tree, out of reach here; README and manifest were last updated 2026-12-17T19:39. Loop 3: README's screen inventory corrected against portal/src/main.ts:41-52,241-247: Home is the landing, Learn sits beside Settings, and a coin has its own page at #/asset/<id>; the pin still needs shasum.)
- [x] Read AGENT.md conventions and current plan state
- [x] Typography: STALPH as the default app voice
- [x] Responsive system: width hook, container queries, breakpoints, Tauri min size
- [x] Pink app icon: desktop icns/png, DMG, favicon, docs
- [x] Cinematic 18s landing lifecycle animation + reduced-motion still
- [x] Chemistry of the money: molecule art, animated primer, caustic backdrop
- [x] Dreamlike material refresh across every screen
- [x] Verify: typecheck, portal tests, vite build; fix failures
- [x] Local commits per workstream + push handoff
- [x] Launch film: `assets designed by savant/launch/` (`drypt-launch.html`: one canvas, no libraries, STALPH inlined, both icon paths verbatim; 8 shots / 480 frames / 20 s over the manifest's precipitation cycle, one waterline as the through-line and the cut), `verify-launch.mjs` (shot-list gate) and `README.md` (shot list, colour script, feature map). Verified: 8/8 shots distinct and inked, mark geometry IoU 0.9959 (aspect error 0.32%), 480 frames encoded h264 1920x1080 24 fps 20 s. Uncommitted: this sandbox is confined to `assets/`, so `.git` is unreachable.
- [x] `animation/render.mjs`: pull a full-frame PNG over CDP in 1 MiB slices (a single `Runtime.evaluate` result above ~4.17 MB never arrives) and render+capture atomically so the page's live loop cannot repaint between round trips; verified by rendering all 480 launch frames.
- [x] Read loop helpers (measureMark/applyMark) + palette conventions
- [x] Write launch/drypt-launch.html: canvas launch film, verbatim icon paths, shot list, waterline through-line
- [x] Inline STALPH font into the launch page (self-contained)
- [x] Write launch/README.md: shot list, color script, precipitation feature map
- [x] Verify: render shot posters + frames over CDP, inspect, fix; geometry gate on the mark
- [x] Encode the launch film to mp4 and re-check
- [x] Update HANDOFF.md ledger + commit if the sandbox permits; otherwise report exactly what remains
- [x] Re-read plan-state, handoff, RPC contract, node status, TODO, testnet README (loop 5: read docs/plan-state.md, HANDOFF.md, crates/drypt-rpc/src/lib.rs, portal/src/node-status.ts, TODO.md and deploy/testnet/README.md end to end.)
- [x] Add RPC `attest` method (or verify it exists) and `peers` on status (loop 5: attest exists: `Request::Attest`/`Response::Attested`/`Request::Witness` at `crates/drypt-rpc/src/lib.rs:142-148,163-172`, API level 5 at :102, node handlers at `crates/drypt-node/src/lib.rs:511-512`. `peers` is dropped by decision, not missing: the peer book lives in `drypt-cli/src/p2p.rs` and threading it through `ServeState` for a cosmetic count was rejected, `docs/plan-state.md` row 28.)
- [x] Add crates/drypt-node/tests/finality.rs integration test (loop 4: already shipped at HEAD; three tests in `crates/drypt-node/tests/finality.rs`: a relayed attestation completes the quorum and the finalized head survives a restart, a malformed attestation is -32602, an unknown block is never finalized; the cargo gate cannot run in this sandbox)
- [~] Close O0: --genesis-digest check in node + publish digest in deploy/testnet/README.md (loop 5: the code and runbook halves are shipped: `genesis_digest` commits the chain id and validator set, `drypt serve --genesis-digest`/`DRYPT_GENESIS_DIGEST` refuses a mismatch and the banner prints it (`docs/plan-state.md` row 26), and `deploy/testnet/README.md:38-49` documents the pin and the ceremony. Publishing the actual digest needs the founding validator set, so it is a ceremony act, not an in-workspace edit.)
- [x] Update TODO.md / handoff docs for the finished state (loop 5: TODO.md is current at 2026-12-17, `docs/plan-state.md` reconciled (row 29 added, row 28 confirmed), `docs/network.md` corrected, HANDOFF updated.)
- [ ] Run full gates: cargo test --workspace, clippy, portal, desktop, repro-check, audit snapshot
- [ ] Commit the session's slices locally and hand off the push
- [x] Mint policy plumbing across drypt-asset/rpc/node/cli/wasm: read sources, confirm or fix, check off with file:line evidence (duplicate of the shipped entry above; loop 3 audited all four crates at source and found no stub.)
- [x] Governance record type + portal settings view: assess what exists and what is implementable (loop 5: the record type exists and is tested (`drypt-governance`); the portal view is not implementable yet because there is no served governance surface: no RPC method, no node registry, no chain section (ADR 0014). Recorded in `docs/plan-state.md` row 29.)
- [x] Ledger validators_root / validator_changes: establish exact remaining scope from source (loop 5: the ledger half is complete (`Header.validators_root`, `Block.validator_changes`, codec, `draft_with`, `apply` root check, `crates/drypt-ledger/src/lib.rs:236-240,290,694-764,864-904,960-967`). Remaining scope: an authorisation rule for set changes (today a producer's submitted block can change the set), a wire surface (`Draft` carries none; `submit` takes an encoded block), a portal view, and attestation gossip/certificate propagation (see the Consensus line).)
- [x] Item 1: repo-wide floating-dash prose cleanup (scan via read, edit via write) (duplicate of loop 3's completed sweep: 62 markdown prose files read end to end, zero in-prose occurrences; loop 5's docs reads (AGENT.md, docs/network.md, ADR 0014/0018, plan-state, both READMEs) found none either.)
- [x] Item 2: welcome 'the well' text fit (render check if file:// works in browse) (loop 5: verified at source: `portal/src/screens/learn.css:706-709` wraps runbook lines at the box and :634-641 clamps the notes track to `min(300px, 100%)`, exactly loop 3's measured fix.)
- [x] Update HANDOFF.md (tasks, State, Resume, Log) and report
- [~] Replace mark geometry with the new smoothed dryplet (mark.ts + favicon + savant canvases)
- [ ] Recreate the jagged-layer reveal animations with the smoothed two-layer dryplet
- [ ] Retune the home droplet animation to the new dryplet + design language
- [ ] Edit the screen recording into a promo cut with no sensitive info
- [ ] Verify: typecheck green, tests, renders
- [ ] Commit locally (no remote push; repo is local-only)
- [x] Linux .deb pipeline: bundle-linux.sh + dist dispatcher + desktop entry/icon/metainfo (packed and inspected with the real
- [x] Linux keyring backend: Secret Service + crypto-rust, resolved in desktop/Cargo.lock; macOS 27 tests still green
- [x] Runnable Cargo examples (note round trip, pool lifecycle) + examples/README recipes
- [x] CONTRIBUTING: fmt gate dropped, formatting policy stated
- [x] Public repo hygiene: CI workflow, issue/PR templates
- [x] GitHub org profile + About text prepared in deploy/github/ (metadata write refused by the gh lane; owner applies)
- [x] Final audit: all gates green, five commits, main fast-forwarded; push handed off (403 from this sandbox)
- [~] Shielded AMM as chain state: block section + root, node state, registry
- [ ] Genesis split wired into mint/renounce
- [ ] Attestation finality node half: fork-aware Node over Chain
- [ ] Attestation wire message + drypt serve plumbing
- [ ] Open validator set: joining, leaving, stake accounting
- [ ] Full gate (cargo test, clippy, portal, wasm) and commit
- [x] Wallet: mount activitySlot + locked-state hide + masking + lazy directory (+ test)
- [x] Reset pool: scope client + server guard (+ test)
- [x] Add /staking to Vite proxy, Caddy, README, serve banner
- [x] Sync API levels to 8 (rpc.ts, desktop main.rs, wire fixture, test)
- [x] Desktop REQUIRED_API=8 + protocol probe check + test
- [~] Desktop launch token/endpoint precedence in main.ts boot
- [ ] Server: reject foreign Origin / non-JSON POST; tests
- [ ] Server: remove journal/apply race + lock-across-fsync; tests
- [ ] Server: validate vault price before mutating; tests
- [ ] Settings: remove plaintext export; add restore kit + change passphrase
- [ ] Market: honest Stake card + tabs/disclosure + CSS
- [ ] Network/Settings/copy: move dev tools behind disclosure; fix copy
- [ ] History: record mint activity (appendHistory) + tests
- [ ] Surface chain pools (fetchPools) on coin page/Market
- [ ] RPC: honest HTTP error bodies; health protocol check; holdings onChain; wasm selection
- [ ] Rust: strip exactly one @ in handle normalization; tests
- [ ] Palette: real actions (+ test)
- [ ] CSS/design-system cleanup (dream layer, weights, dup .shell, radius, .copy, unstyled classes, learn lowercase)
- [ ] Ledger: incremental nullifier root + accurate MMR comment + tests
- [ ] Run all verification gates and fix failures

## State

- Session 31 (2026-12-17, loop 5/25): the sandbox is confined to `assets/` again (exec cannot reach the repo), so no cargo/pnpm gate ran and nothing was committed; work went through the read/write tools at source level. Closed: Phase 0's fee split (the rendered CLI quote carries fee 3e15 = lp_fee 2.5e15 + reward_fee 0.5e15, `crates/drypt-cli/tests/fixtures/sandbox.json:55-62`, and `portal/src/sandbox.ts:146-153` requires both), the ledger's validator support (`Header.validators_root`, `Block.validator_changes`, the `ValidatorChange` codec, `draft_with`, and `apply`'s root check: `crates/drypt-ledger/src/lib.rs:236-240,290,694-764,864-904,960-967`), the consensus attestation wire (`Message::Attestation` at `crates/drypt-consensus/src/wire.rs:26,111-117`, relayed one hop by `crates/drypt-cli/src/p2p.rs:223-247`, certificate root at `finality.rs:249-250,309`), the attest/peers line (attest shipped as API level 5; `peers` deliberately dropped, `docs/plan-state.md` row 28), the mint-policy plumbing duplicate, and both Item duplicates (the well CSS is `portal/src/screens/learn.css:706-709,634-641`). Assessments: the governance record type is shipped but a portal settings view has no served surface (`drypt-rpc` has no governance method and `drypt-node` does not depend on `drypt-governance`; plan-state row 29), and validator-set changes are complete in the ledger but lack an authorisation rule, a wire surface and a portal view. Remaining: every task that needs a gate run, a commit/push, a running portal, or an outside auditor.
- Session 30 (2026-12-17, loop 3/25): the sandbox is again confined to `assets/` (exec cannot reach the repo), so no cargo/pnpm gate ran and nothing was committed. In-reach work, each verified at source: checked off the mint-policy plumbing after a four-crate audit (rpc contract, node AssetView/apply_mints at draft/submit/replay, CLI /asset register and signing, wasm sign_mint; no stub); swept every markdown prose file for a floating " - " (62 files read end to end, zero in prose); and fixed the well card on the Learn page, verified by an isolated render measured in headless Chrome (real markup, learn.css and STALPH served locally): `.wl-code code` now wraps at the box instead of only under a 760px media query, and the notes grid track is `min(300px, 100%)`, so at 260-1040px nothing scrolls or overflows (before: a 62px hidden command tail at a 900px content width, a card 16px off the page at 284px). README's screen inventory was corrected against main.ts. Remaining: every task that needs a gate run, a push, or an outside auditor; the render probe was scratch and removed.
- Session 29 (2026-12-17, loop 2/25): the sandbox is confined to `assets/` again (exec cannot read the repo), so no cargo/pnpm gate ran and nothing was committed. Reconciled the stale task list against HEAD by reading the tree: 12 items were already shipped (Creator Coin Page, the plan-loop prompt, ADRs 0011-0015, AMM PoolKey+venue+virtual reserves, drypt-oracle, the prices surface, finality in sequencer+node) and are checked off with file:line evidence; the PriceProof item is superseded by ADR 0013 Decision 3 (the engine stays price-agnostic, /vault verifies). Kept open with notes: validator_changes, attestation exchange over the peer wire, the governance settings view, and every task that needs a gate run or a push.
- Session 28 (2026-12-17): this session's sandbox is confined to `assets/` (exec cannot read outside it), so the repo-root gates and any commit are out of reach. Took the launch film the last think sessions specced: `assets designed by savant/launch/` now holds `drypt-launch.html`, `verify-launch.mjs` and the README. Along the way `animation/render.mjs` was fixed twice over: a CDP result above ~4.17 MB never arrives (now pulled in 1 MiB slices) and render+capture had to become atomic (the page's live loop was repainting the canvas between round trips). Verified: 8/8 shots distinct and inked, mark geometry IoU 0.9959, full 480-frame encode. Remaining: commit from the user's shell; the root verify tasks stay open.
- Session 27 (2026-12-11, loop 25/25: final iteration): both remaining
  tasks re-verified externally blocked at HEAD c1b08f6: no git remote, no
  token in the environment, `~/.ssh` and the gh config are unreadable, and
  the twigpine mesh has no configured remote; the external audit still needs
  a human auditor. The launch gate was re-run green: `cargo test --workspace`
  exit 0, workspace clippy `-D warnings` exit 0, audit snapshot 11/11 OK,
  portal 37 tests + typecheck + production build. No code changed; 2/70 tasks
  remain open, both blocked outside this workspace.
- Session 26 (2026-12-11, loop 24/25): reconciled the last stale
  sub-checklist: the CLI lib split and its sandbox-handler fuzz suite were
  already shipped and committed (ea93621, 1d193dd) but still sat open in the
  task list. Re-verified at HEAD: `drypt-cli` 18 unit + 3 fuzz tests and clippy
  clean, and the teeth proof re-run live (a `total_debt + 1` lie fails the
  faithfulness test; the file was restored). Workspace gates: 38 targets / 232
  tests 0 failures, clippy `-D warnings` clean, portal 37 tests + typecheck +
  build, audit snapshot 11/11 OK. 2/70 tasks remain open, both externally
  blocked, so nothing in-workspace is left.
- Session 25 (2026-12-11, loop 23/25): the two `[~]` tasks were
  re-confirmed externally blocked (no git remote, `~/.ssh` unreadable; the
  audit needs a human auditor), so the session took the last recorded
  in-workspace item: fuzzing the CLI's sandbox JSON handlers, which needed a
  lib target first. `drypt-cli` is now a library (`src/lib.rs`, `pub fn run`)
  plus a thin `src/main.rs`; `ServeState` gets `in_memory()` and read-only
  accessors, and `handle_vault`/`handle_amm`/`handle_asset` are public. The
  new `tests/fuzz_sandbox_json.rs` drives all three with seeded mutations of
  an action corpus (including a real keypair address for the mint path) and
  checks four properties: answers always parse as the JSON state and match
  the engines field for field; a refused action leaves the stable engine, the
  pools and the asset registry untouched; minted totals only shrink on a
  `reset`; hostile shapes (100k nesting, 1 MiB strings, lone surrogates,
  duplicate keys, non-objects) are answered, never fatal. Both directions
  were proven to have teeth: a `total_debt` that lied by one and a refused
  mint that still minted each fail the suite. Verified: `drypt-cli` 18 unit +
  3 fuzz tests, workspace 232 tests 0 failures (38 targets), workspace
  clippy `-D warnings` clean, portal untouched.
- Session 24 (2026-12-11, loop 22/25): reconciled the stale issuance
  sub-checklist (eight duplicate `[ ]` entries were already shipped; each is
  checked off with HEAD evidence) and closed the spec's client-side mint
  signing question. `drypt-wasm` gained `sign_mint`: it takes the issuer seed,
  the descriptor, the amount and the note commitment, checks the seed is the
  descriptor's issuer, and returns the canonical signed `Mint` record. The
  Assets screen now seals the note itself (`WasmWallet.seal_note`), signs in
  the page, and calls `draft`/`submit`: the node never sees the seed. The
  wasm-answer decoders shared by the Wallet and Assets screens moved to
  `portal/src/sealing.ts`. Verified: `drypt-wasm` 9 tests + clippy clean,
  `pnpm wasm:check` signs a mint on the rebuilt bundle, portal 33 tests +
  typecheck + build, live headless-Chrome register → mint 40 → receipt opened
  by the wallet → registry still 40 after a node restart. A follow-on slice
  put minted notes into the wallet's custody store so they are spendable
  (live-verified), and the shared decoders gained four tests with a proven
  failure direction. Portal is 37 tests now. The two `[~]` tasks remain
  externally blocked (auditor; push credentials).
- Session 23 (2026-12-11, loop 21/25): took the spec's next protocol gate,
  consensus-enforced issuance, instead of re-verifying the two externally
  blocked tasks (they were re-checked once more: no remote, unreadable
  `~/.ssh`/gh config, no token, and the audit needs a human auditor). A
  descriptor now commits to an issuer (BLAKE3 of an ML-DSA-65 verifying key)
  and a mint is a self-contained signed record in a block: the node verifies
  it on draft, submit and replay, and the registry is rebuilt from the block
  log, so issuance is chain state rather than sandbox state. The portal
  generates the issuer seed in the page, keeps it in local storage and hands
  it to the sandbox only to sign. The live browser run exposed a pre-existing
  precision bug: `envelope.counter` is a u64 crossing JSON as a JavaScript
  number: now fixed at both ends. Verified: workspace 21 binaries / 228 tests
  0 failures, clippy `-D warnings` workspace-clean, portal 33 tests +
  typecheck + build, `pnpm wasm:check`, audit snapshot re-pinned 12/12, and the
  live Chrome run above. Remaining issuance limits are recorded in
  `docs/product-spec.md` (range proof binding, client-side signing).
- Session 22 (2026-12-11, loop 20/25): closed roadmap 6's remaining
  decoder fuzzing. Both `[~]` tasks were re-verified as still externally
  blocked (no git remote, `~/.ssh` unreadable, no token in the environment;
  the audit needs a human auditor), so the session took the last unfuzzed
  untrusted boundary: the portal's strict JSON decoders. New
  `portal/tests/fuzz-decoders.test.ts` runs seeded splitmix64 mutations over
  every wire response variant and the vault/pool/asset sandbox shapes: a
  decoder either rejects with its own `Malformed` error (never a crash) or
  accepts a value that is canonical (it decodes to itself), a shape missing
  or carrying an unknown field is always rejected, and the run is asserted
  non-vacuous (rejections outnumber acceptances). Teeth proven by dropping
  `exact` from `decodeStatus` (the fuzz fails) and restoring the old `in`
  lookup (the pollution test fails). Reading the decoder found one real
  hardening bug: `decodeResponse` selected its variant with
  `tag in envelope`, which also sees a polluted `Object.prototype` and would
  reject a valid answer as ambiguous; it now uses `Object.hasOwn`
  (`portal/src/wire.ts:264`) with a regression test. Verified: portal 33
  tests, typecheck and build green. Remaining decoder candidate: the
  `/vault` `/amm` `/asset` JSON handlers in `drypt-cli`; they live in
  `main.rs` with no lib target and are bearer-gated devnet surfaces, so
  fuzzing them needs a crate restructure first.
- Session 21 (2026-12-11, loop 19/25): closed roadmap 6's reproducible
  builds. `scripts/repro-check.sh` passes end to end:
  `reproducible: drypt-cli debug/drypt 9e691ee3…`, and the `drypt-ledger`
  rlib reproduces too (`90d13a33…`). The old recipe was broken on arm64
  macOS: `-Wl,-no_uuid -Wl,-no_adhoc_codesign` in RUSTFLAGS also reaches
  build scripts and proc macros, which then cannot execute (the kernel
  kills unsigned binaries; dyld also rejects a missing LC_UUID), so the
  build died with SIGKILL at proc-macro2. The script now builds normally
  and normalizes copies for the comparison: strip -S (the linker's N_OSO
  debug-map entries embed object paths that path remapping cannot
  rewrite), codesign --remove-signature, and zeroing the random LC_UUID.
  The real artifacts stay signed and runnable. Also re-verified this
  session: portal typecheck green, and both remaining tasks are still
  externally blocked (no remote, `~/.ssh` and gh config unreadable, no
  token in the environment; the audit needs a human auditor).
- Session 20 (2026-12-11, loop 18/25): reconciled the stale indexer
  sub-checklist at HEAD (it was a duplicate of already-shipped work; all six
  entries checked off with this session's gate output) and took roadmap 6's
  fuzzing item. New seeded mutation fuzz suites: the canonical block codec
  (`drypt-ledger`), the node's JSON facade (`drypt-node`: every answer must
  decode as a contract response, a mutated block never advances the chain,
  hostile nesting/size/escape/duplicate-key shapes are answered not fatal) and
  the peer wire codec (`drypt-consensus`: oversized length prefixes are
  rejected before allocating). Also closed a real DoS gap in `drypt serve`: the
  16 KiB request-head budget is now enforced while reading
  (`read_head_line`), so an unterminated line cannot grow memory without
  bound; the regression test sends exactly the budget and expects 431.
  Verified at the new HEAD: workspace 21 test binaries / 214 tests 0
  failures, clippy `-D warnings` clean on every touched crate, portal 30
  tests + typecheck + build, audit snapshot 12/12 OK. The two `[~]` tasks
  remain externally blocked (auditor; remote/credentials). The session then
  took roadmap 6's reproducible builds: path-independent builds are out of
  reach (rustc's codegen hashes embed the source path), so the check is
  same-path determinism: a clean rebuild must byte-match. Findings: rlibs
  reproduce byte-identically once both target dirs are remapped (macOS
  canonicalizes /var to /private/var, so both forms must be remapped), and
  Mach-O links differ only by the random linker UUID and the ad-hoc signature
  that hashes it, which `-Wl,-no_uuid -Wl,-no_adhoc_codesign` removes (the
  shipped app is signed at packaging time). The script carries all of that;
  its full `drypt-cli` run is the remaining verification.
- Session 19 (2026-12-11, loop 17/25): the two open tasks were re-verified
  as honestly blocked (the external audit needs a human auditor; a push needs
  credentials that this sandbox does not have: `gh` config and `~/.ssh` are
  unreadable, no token is in the environment, and twigpine is a public mesh),
  so the session took roadmap item 5: the indexer. `drypt-rpc` now has
  `block {height}`, `blocks {from,count}` and `nullifier {nullifier}` with
  typed views (`BlockView` carries the header fields plus the commitments and
  nullifiers a block introduced; `BlockWindow` pages the chain; `NullifierView`
  answers spent/unspent without linking a nullifier to a commitment).
  `drypt-node` keeps every applied block in order: rebuilt from the durable
  log on open; and serves the queries. The portal mirror decodes all of it
  strictly and the Cloud screen became a chain browser: the last 10 blocks
  (newest first), a block inspector, and commitment/nullifier lookups. The
  faucet half of roadmap 5 already shipped as the Assets screen's "Mint to my
  address" panel. Verified: workspace 18 test binaries 0 failures, clippy
  `-D warnings` clean on `drypt-rpc` + `drypt-node`, portal 30 tests +
  typecheck + build, audit snapshot 12/12 OK, and a live headless-Chrome run
  against a seeded 3-block node (chain rows, block #2 detail, note leaf index
  2, nullifier spent). The session also closed roadmap 5's network half with a
  follower-sync devnet: `drypt serve --peer URL` pulls blocks above its tip
  from a peer over the same RPC contract and applies them exactly as
  submitted blocks (a live A/B run synced 2 then 1 blocks to the same tip,
  durably). This is linear sync, not fork choice: `drypt-consensus` remains
  the fork-aware sequencer and is not yet wired into `serve`.
- Session 18 (2026-12-11, loop 16/25): both remaining tasks are still
  externally blocked (auditor, push), so the session re-verified the launch gate
  at HEAD (`a6c9b11`) and re-read the in-scope audit code adversarially.
  Verified: all 16 workspace test binaries pass (183 tests) plus the 2
  mutation-fuzz tests, `clippy -D warnings` clean on `drypt-crypto` +
  `drypt-stable`, portal typecheck green, and
  `shasum -a 256 -c docs/audit-snapshot.sha256` 12/12 OK. The re-read found no
  new issue; it recorded one honesty nuance as N1 in `docs/audit-scope.md`: the
  payload-nonce RNG failure is returned, but KEM encapsulation still panics if
  the OS RNG fails (the RustCrypto API takes an infallible RNG). No code
  changed, so the snapshot pin is unchanged. Next product milestone if the
  ledger is re-scoped: roadmap item 5 in `docs/product-spec.md` (multi-node
  testnet, faucet, indexer).
- Session 17 (2026-12-11, loop): the audit package had gone stale again and is
  now current at HEAD. `Cargo.lock` drifted after the asset-RPC commit
  (f7f9b2c added the `drypt-asset` dependency to `drypt-node`), so
  `shasum -a 256 -c docs/audit-snapshot.sha256` failed on that one file.
  Regenerated the pin with the documented command (12/12 OK) and re-ran the
  audit gates: crypto 14 + 4 KATs + 2 fuzz, stable 23 (43 total), clippy
  `-D warnings` clean on both crates, and portal typecheck green. Nothing else
  is in reach: the external review still needs an outside auditor and the push
  still needs a remote/credentials.
- Session 16 (2026-12-11, loop): the asset surface is closed end to end and
the wallet's asset bug is fixed. A2: `/asset` mints are journaled only after
the node accepts the note, so a restart can no longer resurrect a mint that
failed; `a_failed_mint_is_never_replayed` proves it (it fails on the old code
with `left: 100, right: 0`). A3: the node owns the `drypt-asset` registry (the
`/asset` sandbox mutates that same registry), `drypt-rpc` gained `assets` and
`asset` requests with an `AssetView` response (`minted` is a decimal string,
it is a `u128`), the wasm facade serves them through its JSON entry point,
`portal/src/wire.ts` mirrors them with strict decoders, the golden fixture was
regenerated, and the Assets screen reads the registry over RPC. A4 turned out
to be a real asset-loss bug: the Wallet screen still spoke the pre-rename
`policy` field and sealed every spend output as native, so sending a
non-native note would have destroyed its asset; it now reads `asset`, shows
per-asset holdings, and seals both outputs with the spent note's asset.
Verified: workspace gate 18 test binaries all passed (`cargo test --workspace
--no-run` then each binary), clippy `-D warnings` clean on the five touched
crates, portal 30 tests + typecheck + build, and the wasm bundle was rebuilt
from source and `pnpm wasm:check` passed with a non-native asset round trip.
The desktop pass from the concurrent session was already in the tree (dark
boot shell, devtools, borderless squared window). Remaining: the external
audit and a push (no remote in this sandbox).
- Session 15 (2026-12-11): the audit package was stale and is now current. The
  SHA-256 pin no longer matched the tree (Cargo.lock, Cargo.toml, seal.rs and
  vectors.rs changed after session 8), and the document still claimed the
  workspace had no `.git` and cited pre-asset-registry line numbers. Re-grounded
  every drifted citation against the tree (stable-unit call sites, the redeem
  plan/apply ranges, the seal plaintext now amount+rho+asset), corrected the
  clippy claim to the two in-scope crates, re-pinned
  `docs/audit-snapshot.sha256`, and verified: `shasum -a 256 -c` all OK,
  crypto 14 + 4 KATs + 2 fuzz, stable 23, clippy `-D warnings` clean, portal
  typecheck green. Added `crates/drypt-crypto/tests/fuzz_decoders.rs`: seeded
  multi-byte mutation fuzzing over the note decoders (the audit's C8 sweep only
  flipped single bytes); proven to have teeth by dropping `spend_ct` from the
  AAD and watching it fail at seed 2. Re-ran the launch gate: `cargo test
  --workspace` exit 0 (32 targets, 0 failures), workspace clippy `-D warnings`
  exit 0. The external audit itself remains blocked on engaging an outside
  auditor, so the task is split: the package is done, the review is `[~]`.
  Also audited asset/value representation end to end
  (`docs/asset-representation-audit.md`): the 32-byte id, native zero id,
  lowercase hex and u64 -> u128 widening agree on every surface; fixed A1
  (read-only `status` polls were journaled on every screen refresh, now
  `record_if_mutating` with a regression test), and filed A2 (replay can
  resurrect a failed mint), A3 (no asset method in `drypt-rpc`) and A4 (the
  Wallet screen hides a note's asset).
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
  `crates/drypt-research`: a prototype STARK (Goldilocks field, NTT/LDE,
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

/daloop continue the HANDOFF.md ledger in this repo — 38/325 tasks still open; current focus: External audit of `drypt-crypto` and the stable-unit math before any launch decision (blocked: an outside auditor must be engaged and no in-wor…

## Log

### 2026-12-21T22:30:27.974Z — session close (write)
- closed by: done · tasks 287/325 done
- Executed every item of the 19-item plan; all gates green (workspace 420 passed/0 failed over 46 suites, clippy -D warnings clean, desktop 28/28 stable across 8 runs, portal typecheck exit 0, portal 19

### 2026-12-21T20:02:06.090Z — session close (think)
- closed by: prose · tasks 282/305 done
- - **portal/src/screens/wallet.ts — mount the wallet activity list.** In `walletCards()` return array (lines 1498-1506) insert `activitySlot` between `activityCard` and `sendCard`: `return [sessionSlot

### 2026-12-21T16:44:32.765Z — session close (write)
- closed by: done · tasks 282/305 done
- Committed and pushed the session's work to GitHub. `security/hardening` is at `fb86288` (13 files, +617/−180): the continuous crest-to-spiral intro sampler, the coalesced ResizeObserver measure that f

### 2026-12-21T16:36:53.814Z — session close (write)
- closed by: done · tasks 282/305 done
- Executed the approved plan and the responsive audit on security/hardening, then stopped the dev server and node. - The crest-to-spiral sampler in portal/src/droplet.ts was rebuilt: one point-sampled s

### 2026-12-18T21:58:40.252Z — session close (think)
- closed by: prose · tasks 282/305 done
- `origin/main` is an ancestor of local `main`, so this is a plain fast-forward — no force needed. If you'd rather have a PR record, push the feature branch and open the PR from `feat/molecular-network 

### 2026-12-18T20:51:34.985Z — session close (write)
- closed by: done · tasks 282/305 done
- Push remains blocked in this sandbox: re-attempting `git push origin feat/molecular-network` returned 403 "Write access to repository not granted", and the lane's account switch (`dabba gh use`) can't

### 2026-12-18T20:51:04.781Z — session close (write)
- closed by: pause · tasks 282/305 done
- paused after 7 iterations

### 2026-12-18T20:46:21.031Z — session close (write)
- closed by: prose · tasks 282/305 done
- Still open on that TODO item, recorded in `TODO.md`: splitting the asset registry into chain-issued vs sandbox entries (a reorg still drops sandbox registrations), and making the store hold every bran

### 2026-12-18T20:26:57.012Z — session close (write)
- closed by: prose · tasks 282/305 done
- Short version of what I said above: explain drypt as **cash, not an account** (the unit is the note, there's no user table), then three pieces in plain words — the network sees a sealed envelope with 

### 2026-12-18T20:26:55.387Z — session close (write)
- closed by: prose · tasks 282/305 done
- > drypt, branch feat/molecular-network, commit 5633bda: the AMM is consensus state (block `amm` section + `amm_root`, `drypt-amm::state` with `AmmState`/`PoolOp`, node apply/replay/reorg, `pools` RPC 

### 2026-12-18T20:21:26.310Z — session close (think)
- closed by: prose · tasks 282/299 done
- A post shape that fits: hook on "run your own node" → one sentence on what drypt is → the notes-not-accounts idea → post-quantum primitives named → the honest "devnet, unaudited" line → link to the re

### 2026-12-18T19:58:00.424Z — session close (write)
- closed by: prose · tasks 282/299 done
- So for the contest entry: push from your shell, flip the repo, paste About/topics, and it's public-ready as an honest devnet. The AMM-as-chain-state and attestation-node items are the next implementat

### 2026-12-18T19:56:42.643Z — session close (write)
- closed by: prose · tasks 282/299 done
- - **Screenshots, read:** glossary as an undifferentiated text wall; the 3-column chemistry primer with one-liners only; the Review box with fields squeezed into slivers; and the Control step's two pag

### 2026-12-18T19:29:38.646Z — session close (write)
- closed by: prose · tasks 282/299 done
- - The X post can't be made from here. - The pool side of the mint is the node's devnet sandbox (as is Market/Stable); program-owned pool notes remain ADR 0006's remaining work, and the receipt copy sa

### 2026-12-18T17:06:38.944Z — session close (write)
- closed by: prose · tasks 282/299 done
- Next session's first move: push, then confirm `pnpm dist` builds on Linux and the installed app launches with a Secret Service provider running. The ledger's remaining design items (smoothed-dryplet r

### 2026-12-18T11:15:13.527Z — session close (write)
- closed by: done · tasks 275/292 done
- The dryplet is rebuilt from the new smoothed icon and every animation re-rendered and verified. - mark.ts: smoothed MARK_BLADE from drypt_background_icon.svg, official paint order (blade then ring), M

### 2026-12-18T10:20:12.983Z — session close (think)
- closed by: pause · tasks 275/286 done
- paused after 15 iterations

### 2026-12-18T02:08:49.544Z — session close (write)
- closed by: prose · tasks 275/286 done
- git push origin feat/molecular-network

### 2026-12-18T02:00:04.476Z — session close (write)
- closed by: done · tasks 275/286 done
- The intro is re-cut around one continuous body of water: molecules gather from vapour, bond into the mark, the drop falls as a lens, the splash sends real ripple trains, and those rings shear into the

### 2026-12-18T01:19:50.150Z — session close (think)
- closed by: prose · tasks 275/286 done
- - Add the Act II state machine to `droplet.ts`: six molecule records with target points on the mark's belly-to-point axis, stagger table, and bond-closure ordering. - Implement the goo mask (`blur(8px

### 2026-12-17T23:31:36.260Z — session close (write)
- closed by: done · tasks 275/286 done
- Resumed the in-flight ADR 0021 option-B work (validator verifying keys on chain), finished the missing tests, and committed it in three slices on `feat/molecular-network`. - **Code** — `6c10b20` `vali

### 2026-12-17T23:03:03.169Z — session close (write)
- closed by: prose · tasks 275/286 done
- - **State found** — `47ec341` is the handoff commit, but the tree carries uncommitted option-B work (validator verifying keys on chain) in ledger/node/consensus, written 17:09–17:19 after ADR 0021 was

### 2026-12-17T22:46:46.693Z — session close (write)
- closed by: pause · tasks 275/286 done
- paused after 3 iterations

### 2026-12-17T22:19:25.925Z — session close (write)
- closed by: prose · tasks 275/286 done
- - **Ledger** (`crates/drypt-ledger/src/lib.rs`) — `ValidatorChange::Add` now carries the verifying key (length-prefixed in the block codec), the commitment is derived from it, and the ledger tracks th

### 2026-12-17T21:54:20.035Z — session close (write)
- closed by: prose · tasks 275/286 done
- - **RPC ↔ portal** — consistent: API levels both 7, all 13 request methods and every response variant mirrored (`crates/drypt-rpc/src/lib.rs:104`; `portal/src/rpc.ts:243`; `portal/src/wire.ts:127-160`

### 2026-12-17T21:32:26.237Z — session close (write)
- closed by: prose · tasks 275/286 done
- - **ADR 0020 corrected** (`fbe184d`) — an earlier draft had the header commit to the *active* set; that is unsound, because the header is what the block id covers, so a stripped change would still ver

### 2026-12-17T21:17:58.796Z — session close (write)
- closed by: done · tasks 275/286 done
- Complete cinematic launch pack for drypt in `assets designed by savant/launch/`: a 20-second, 480-frame canvas film rendered at 4K where the drypt drop is a water vessel across eight shots, with all o

### 2026-12-17T21:15:46.562Z — session close (write)
- closed by: done · tasks 275/286 done
- Delivered the full cinematic visual set for drypt inside `assets designed by savant/launch/`, all rendered and verified this session. - The piece: a 20-second, 480-frame launch film where the drypt dr

### 2026-12-17T20:59:19.142Z — session close (write)
- closed by: pause · tasks 275/286 done
- paused after 1 iterations

### 2026-12-17T20:59:06.889Z — loop session 7 (write)
- closed by: pause · tasks 275/286 done
- paused after 5 iterations

### 2026-12-17T20:58:35.187Z — loop session 6 (write)
- closed by: pause · tasks 275/286 done
- paused after 32 iterations

### 2026-12-17T20:55:35.240Z — session close (write)
- closed by: prose · tasks 275/286 done
- Want me to start the next loop item (G0's I3 prototype is the deciding gate), or write the reorg into `docs/network.md` and the testnet runbook first?

### 2026-12-17T20:53:52.508Z — loop session 5 (write)
- closed by: done · tasks 275/286 done
- Loop session 5 reconciled the HANDOFF ledger at source level; the sandbox was confined to `assets/`, so no cargo/pnpm gate or git commit could run, and nothing was pushed (drypt is local-only by decis

### 2026-12-17T20:51:23.000Z — loop session 5 (write)
- closed by: prose · tasks 275/286 done
- Loop session 5 (drypt) reconciled the ledger at source; the sandbox was confined to `assets/`, so no cargo/pnpm gate or commit ran. Closed at source: the Phase 0 fee split, the ledger's validator support, the consensus attestation wire, the attest/peers line (attest shipped, peers dropped by decision), the mint-policy duplicate, and the Item 1/Item 2 duplicates. Assessments: the governance record type is shipped but its portal view has no served surface (plan-state row 29); validator-set changes are complete in the ledger and lack an authorisation rule plus wire/portal surfaces. Docs: `docs/network.md` corrected (attestation relay is wired one hop; gossip and certificate propagation are not), plan-state reconciled, HANDOFF updated.

### 2026-12-17T20:45:59.836Z — session close (write)
- closed by: prose · tasks 263/286 done
- Want me to start the reorg loop next, or fold the new witness capability into the testnet runbook and claims ledger first?

### 2026-12-17T20:44:11.258Z — loop session 4 (write)
- closed by: prose · tasks 263/286 done

### 2026-12-17T20:38:59.639Z — loop session 3 (write)
- closed by: done · tasks 262/286 done
- Loop session 3 closed what this sandbox could actually verify. exec is confined to assets/, so no cargo/pnpm gate or commit ran; work went through the read/write tools on the repo at source level. - T

### 2026-12-17T20:35:21.262Z — session close (write)
- closed by: prose · tasks 261/280 done
- Want me to start on Loop 1, or write this sequencing into `docs/plan-state.md` first?

### 2026-12-17T20:16:51.670Z — session close (write)
- closed by: done · tasks 259/280 done
- Implemented the full post-questionnaire plan for drypt and committed it locally on feat/molecular-network (4 commits, tree clean). - Code: the attest RPC method (API level 5) wired through the node wi

### 2026-12-17T19:49:59.371Z — loop session 2 (write)
- closed by: done · tasks 259/273 done
- Loop session 2 (drypt): reconciled the stale HANDOFF.md ledger against HEAD. - The sandbox was confined to assets/ (no cargo/pnpm gates, no git), so verification was done by reading source and docs. -

### 2026-12-17T19:44:35.934Z — session close (write)
- closed by: prose · tasks 247/273 done
- gh pr create --repo dryptographic/drypt --head feat/molecular-network --fill

### 2026-12-17T19:39:11.816Z — loop session 1 (write)
- closed by: done · tasks 247/273 done
- Shipped the launch film that recent think sessions specced, in `assets designed by savant/launch/`, and fixed two latent bugs in the shared renderer. Verified by the launch's own gate, the mark-geomet

### 2026-12-17T19:13:16.955Z — session close (think)
- closed by: prose · tasks 238/264 done
- - Record the questionnaire answers (defaults: `1c 2b 3a 4b 5b 6b 7a 8b 9b 10b 11b 12a 13a 14d 15a 16c 17a 18a 19b 20a 21a 22a 23c 24c 25a 26b`) at the top of `docs/plan-state.md`, then execute the res

### 2026-12-17T19:00:45.353Z — session close (think)
- closed by: prose · tasks 238/264 done
- - Create `assets designed by savant/launch/` and write `drypt-launch.html`: one canvas file, no libraries, embedding both path strings from `icons/drypt_transparent_background_icon.svg` verbatim. - Im
