# Handoff 2026-12-16 · the molecular pass

Branch `feat/molecular-network`, commit `44f2daa` (on top of the baseline
`7e2f55b` on `main`). The push has to run from your own shell: this sandbox
has no git credentials and the gh config is sealed.

```bash
git push -u origin feat/molecular-network
gh pr create --fill --repo dryptographic/drypt
```

## Where things stand

Done and verified (items 20-24 in `docs/plan-state.md`): the always-open water
cycle network view, the molecular language and the Learn page beside Settings,
staking per asset with a held-note picker and frozen notes, back/forward
navigation with scroll restore and swipe, and the barely-there liquid details.
Decisions and their reasons are in `docs/adr/0009-molecular-language-and-staking-lanes.md`.

Open:
- Item 25, protocol-level staking. It needs the spend-authorisation and
  conservation proofs, a ledger stake section with replay and finality, and
  wasm stake builders. The sandbox lane is honest accounting, not a stake of
  record; the Market card says so.
- The visual pass. The portal's vault gate needs a real unlock, so no
  screenshots of the new network view were taken here.

## Copy/paste prompt for a fresh session

```
Continue drypt's molecular pass in /Volumes/stalphXO/2026/thaypley-workspaces/drypt on
branch feat/molecular-network (commit 44f2daa). Read docs/plan-state.md, the last entry of
docs/plan-log.md and docs/adr/0009-molecular-language-and-staking-lanes.md first.
Two things remain: (1) a visual pass of the always-open water-cycle network view on Home,
the Learn page, the Market stake picker and the swipe sliver -- the vault gate needs a real
unlock, so find or set up a test vault profile before taking screenshots at 1280x800 and
375x812, plus one reduced-motion capture; (2) item 25, protocol-level staking, which is gated
on the spend-authorisation and conservation proofs, a ledger stake section with replay and
finality, and wasm stake builders -- do not fake it in the UI. Keep the gates green:
cargo test --workspace, pnpm -C portal typecheck, pnpm -C portal test, pnpm -C portal build.
```
