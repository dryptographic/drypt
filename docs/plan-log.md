# Plan log

Append-only. One entry per session of the [plan loop](plan-loop.md).

## 2026-12-16 · main · session 1

Done:
- 1 directory-journal: journaled only `register`; removed the replay-only reset arm; regression test covers both new and pre-existing journals.
- 2 desktop-hardening: `vault.` namespace reserved at the command boundary, `vault_forget` added, devtools feature removed; desktop 26 tests and a release check pass.
- 3 node-chip-degraded · 4 typed-rpc-failure · 5 node-token-storage · 6 settings-sections · 7 create-units · 8 market-slices · 9 watch-lifecycle · 10 wallet-order · 11 navigation · 12 type-contrast: typecheck, portal tests (135) and the production build pass.
- 14 sandbox-fixture: Rust renders `crates/drypt-cli/tests/fixtures/sandbox.json`; the portal decodes it.
- 15 coin-page: `#/asset/<id>` routed and linked.
- 16 plan-loop: this loop, the state file and this log.

Dropped:
- 13 web-csp: evidence at `portal/src/wasm.ts:147-149` (blob module import) and the split-origin deploy keep both directives necessary; `frame-ancestors` is already an HTTP header in Caddy.

Next:
- 17 typed Tauri bridge: decide the dependency tradeoff.
- 18 rebuild the macOS bundle with `pnpm dist` and confirm devtools is gone in the shipped app.
- 19 screen-level tests for the DOM changes.

## 2026-12-16 · main · session 2

Done:
- 17 typed Tauri bridge: `desktopInvoke()` in `portal/src/desktop.ts` is the one typed wrapper over `__TAURI_INTERNALS__.invoke` (the primitive the official bundle wraps; injected regardless of the global, verified at `tauri-2.12.7/src/manager/webview.rs:174`). `titlebar.ts` reuses it; `withGlobalTauri` is false and `the_tauri_global_is_not_injected` pins the config. No runtime dependency added.
- 19 screen-level tests: `portal/tests/dom.ts` (happy-dom + per-route fetch stubs), `tests/{coin-page,market-slices,wallet-watch}.test.ts` (5 tests) and a test-only resolve hook (`tests/loader.mjs`, registered by `tests/register.mjs`) so Node can import the portal's extensionless modules. `rpc.ts`/`wasm.ts` now read `import.meta.env?.` so a non-Vite runtime can import them.
- 18 macOS bundle: rebuilt `dist/Drypt.dmg` twice (the second time after catching an unhandled rejection on the release `⌘⌥I` shortcut); the shipped app is signed and embeds the final portal.
- Also: `desktopInvoke` replaced the duplicate bridge in `titlebar.ts`; desktop tests are 27 now.

Verified:
- `pnpm -C portal typecheck`, `pnpm -C portal test` (140 pass), `pnpm -C portal build`, `cargo test --manifest-path desktop/Cargo.toml` (27 pass), `pnpm dist`.

Next:
- 18's interactive check: launch `dist/Drypt.dmg` and press `⌘⌥I`; no devtools window should open. A human has to do this.

## 2026-12-16 · feat/molecular-network · session 3

Done:
- 20 the network view is the water cycle and never closes: `portal/src/droplet.ts` draws one drop through vapour, precipitation, seep, the aquifer and the spring, condensing H2O triplets onto the registry rings while mist rises back. No toggler, no hint, no hidden state; `drypt:block` starts an extra drop; the canvas caps DPR at 2, pauses when hidden, and a labelled static SVG stands in under reduced motion. The onboarding hero keeps the calm mark via `{ expandable: false }`.
- 21 the molecular language and the Learn page: `portal/src/molecules.ts` maps each image to a product term; the old welcome page is `screens/learn.ts` at `#/learn` (alias `#/welcome`), listed in the System group beside Settings and linked from Help and Settings. It carries the primer, the cycle, the three-pool comparison, the payout math, a first sip, the node and custody guides, and the whole shared glossary, with an in-page index.
- 22 staking is per asset: `StakeSandbox` is now lanes keyed by `AssetId`, each with its own custody; requests name their lane with `asset`, and the sandbox refuses a note already frozen in any lane. Market has an asset search and a note picker fed by the wallet's published holdings; a staked note is frozen in the `stakes` custody slot and never offered to Send. The card says the node does not move the note yet.
- 23 navigation remembers: `portal/src/navigation.ts` keeps capped in-memory stacks; a link opens at the top, back and forward restore scroll, and the browser's own button is treated as the move it is. `portal/src/swipe-nav.ts` ports the gesture (axis accumulation, commit threshold, cooldown, scroll trap, edge drag) and `swipe-indicator.ts` draws the 2px sliver. ⌘[ / ⌘] and Alt+Left/Right do the same move.
- 24 liquid details: backgrounds only in `portal/src/styles.css` (a waterline on the screen, a meniscus and condensation beads on cards, a capillary bead line in the rail gutter, a tide line over the footer). No layout, no pointer, no motion.

Verified:
- `cargo test -p drypt-cli` (39 pass, including the new lane test), `pnpm -C portal typecheck`, `pnpm -C portal test` (158 pass), `pnpm -C portal build`.

Next:
- 25 protocol-level staking: it needs the spend-authorisation and conservation proofs, a ledger stake section with replay and finality, and wasm stake builders (ADR 0009).
- A visual pass of the new network view in a browser is still owed: the portal's vault gate needs a real unlock, so the screenshots were not taken here.
