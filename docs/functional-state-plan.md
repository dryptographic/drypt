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
- **No git remote**: the tree is committed locally (`90bad5f`), nothing is pushed. The external audit stays externally blocked.

## Definition of done

A new user, on a fresh machine, can create a vault, finish the tour, import a note, spend it, mint an asset, trade on the AMM and browse the chain against a current node - with **zero console errors** - and every gate is green.

## Tomorrow, in order

- [~] **0. Refresh the dev node (30 min).** Done 2026-12-12: the fresh binary runs on 8788, Vite proxies to it via `DRYPT_NODE`, and the six-screen CDP audit is console-clean. Still to do: fold this into `scripts/dev.sh` so it is one command.
- [ ] **1. Live E2E per screen (2 h).** Against the fresh node: Wallet import -> spend -> change; Assets register issuer -> mint -> receipt; Trade add liquidity -> quote -> swap; Vault deposit -> withdraw; Cloud block/window/nullifier lookups. Fix every real failure at its cause; re-run the audit after each screen.
- [ ] **2. Reconcile the ledgers (1 h).** Walk HANDOFF.md's P0/P1/P2 list item by item against the tree; check off what ships with file:line evidence, delete duplicates, keep only genuinely open work.
- [~] **3. Gates (1 h).** Re-run 2026-12-12: workspace 237 tests / 38 targets 0 failures, workspace `clippy -D warnings` clean, portal 51 tests + typecheck + build green. Open: `docs/audit-snapshot.sha256` has 2 drifted entries (`Cargo.toml`, `Cargo.lock`) - decide whether to re-pin after reconciling the ledger.
- [ ] **4. Remote (1 h, needs the decision below).** The GitHub MCP is available in this environment; create the private repo if the decision is GitHub, then push the local history. Otherwise record the exact command for a credentialed machine.
- [ ] **5. Handoff (30 min).** Update HANDOFF.md/TODO.md, commit in focused slices, write the fresh-session pickup.

## Decisions

| Decision | Options | Recommended |
| --- | --- | --- |
| Where the code lives | private GitHub `thaypley/drypt` · twigpine mesh · stay local | GitHub private - the MCP tools can create and push it from here |
| The 8787 node | leave it · restart it on the fresh binary | leave it; run 8788 in parallel |
| External audit | engage now · after the functional state | after - it gates a launch decision, not functionality |

## Not in scope for tomorrow

- The external audit (`docs/audit-scope.md` is ready; it needs a human auditor).
- Mainnet parameters, or any "quantum-safe" claim beyond the documented ML-KEM-768 / ML-DSA-65 / SLH-DSA assumptions.
