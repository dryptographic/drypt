# drypt · plan to the first fully functional state

_Evidence gathered 2026-12-12. Everything below was verified in this workspace, not remembered._

## Where it stands

- **Portal gates green**: `pnpm -C portal test` 51 passed, `tsc --noEmit` clean, `pnpm build` bundles (87 kB JS / 26 kB gzip).
- **Identity landed this session**: the aquamarine palette is replaced with the thaypley blue vibe (`--accent #6581b8`, `--accent-bright #9baad1`, space `#0a0814`) and STALPH is the display face (`portal/public/fonts/stalph.ttf`, `@font-face` in `portal/src/styles.css`).
- **Dev console is clean** after two fixes:
  - `/wasm/drypt_wasm.js?import` 500 — Vite refuses to import a `public/` file; dev now takes the blob-module path directly (`portal/src/wasm.ts:68`).
  - Password-form heuristics — hidden username in the vault gate (`portal/src/vault-gate.ts`), phrase inputs wrapped in real forms (`portal/src/screens/wallet.ts`, `assets.ts`).
- **The live error was environmental and is now worked around**: the node on `127.0.0.1:8787` is an older `drypt serve` build without the `/amm`/`/asset` sandbox routes. A fresh binary on 8788 (`drypt serve 127.0.0.1:8788 --data-dir /tmp/drypt-devnet-8788`) answers both (200), and the portal proxied to it re-walked all six screens with zero console errors.
- **The HANDOFF P0/P1/P2 checklist is stale**: node status, mark, glossary, help, onboarding, auto-lock, encrypted custody, vault gate, CSP and the origin allowlist all exist in the tree (`portal/src/node-status.ts`, `mark.ts`, `glossary.ts`, `onboarding.ts`, `lock.ts`, `custody.ts`, `vault-gate.ts`; `desktop/tauri.conf.json`; `crates/drypt-cli/src/lib.rs:710`). `cloud.ts` already self-schedules its refresh.
- **Remote is live**: `origin` is `https://github.com/dryptographic/drypt.git` and reads (`git ls-remote`, `gh api`) work from this sandbox. Pushing from the sandbox lane is still refused (403 `Permission ... denied to thetabbicat`, even though the account reports admin/push on the repo), so `git push` must run from a credentialed shell. The external audit stays externally blocked.

## Definition of done

A new user, on a fresh machine, can create a vault, finish the tour, import a note, spend it, mint an asset, trade on the AMM and browse the chain against a current node, with **zero console errors**, and every gate is green.

## Tomorrow, in order

- [x] **0. Refresh the dev node (30 min).** `scripts/dev.sh` is now the one command: it builds the CLI, refuses an occupied port (never touching the stale 8787 node), waits for `/health`, runs Vite in the foreground with `DRYPT_NODE` and the token forwarded, and stops its own node on exit. Verified on 8792/8793: node health, portal 200, `/health` and a POST `/rpc` through the proxy.
- [x] **1. Live E2E per screen (2 h).** Against a fresh node: Assets registered SOLR (issuer seed shown) and minted both the native faucet (1000 DRYPT) and a signed issued mint (50 SOLR, block submitted); Wallet unlocked, spent 400 of the 1000 note (block at height 3, change 600 in custody), removed the change note and re-imported its sealed JSON; Trade opened the DRYPT/SOLR pool (100/100), quoted 1 DRYPT -> 0.9871 SOLR and swapped (reserves 101/99.0128); Vault opened, deposited 100, minted 50 DRIP (200% ratio), pool-deposited 20 and withdrew 20; Network answered a commitment lookup (leaf index 3), a spent nullifier (from block #3) and an unspent one. Six-screen console sweep after all of it: zero errors.
- [x] **2. Reconcile the ledgers (1 h).** All 20 P0/P1/P2 items verified in the tree with file:line evidence and checked off in HANDOFF.md. That file is left uncommitted on purpose; it already carried the previous session's uncommitted ledger edits.
- [x] **3. Gates (1 h).** Re-run 2026-12-12: workspace 237 tests / 38 targets 0 failures, workspace `clippy -D warnings` clean, portal 51 tests + typecheck + build green, audit snapshot re-pinned and 11/11 OK.
- [x] **4. Remote.** The private GitHub repo `dryptographic/drypt` exists and `origin` points at it. Remaining: push the local history from a credentialed shell (`git push -u origin main`); this sandbox lane's push credential is refused (403), while fetch/read works.
- [ ] **5. Handoff (30 min).** Update HANDOFF.md/TODO.md, commit in focused slices, write the fresh-session pickup.

## Decisions

| Decision | Options | Recommended |
| --- | --- | --- |
| Where the code lives | private GitHub `dryptographic/drypt` · twigpine mesh · stay local | GitHub private (decided): the repo exists; push from a credentialed shell |
| The 8787 node | leave it · restart it on the fresh binary | leave it; run 8788 in parallel |
| External audit | engage now · after the functional state | after; it gates a launch decision, not functionality |

## Not in scope for tomorrow

- The external audit (`docs/audit-scope.md` is ready; it needs a human auditor).
- Mainnet parameters, or any "quantum-safe" claim beyond the documented ML-KEM-768 / ML-DSA-65 / SLH-DSA assumptions.
