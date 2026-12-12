# Handoff - 2026-12-12 - the manifest pass

Branch `main`, local-only: no remote exists in `.git/config`. The decisions
below came from this session; the work is committed in slices after this file.

## Decisions

- **Sovereignty**: drypt is not a rollup of Base or anyone. Keep its own
  consensus and bridges.
- **Identity**: a dedicated `drypt` GitHub org, full MIT openness now.
  thaypley stays a connector, never a parent.
- **Audit**: start the external audit now.
- **UI**: fix the P0 accessibility defects, then a structured redesign.
- **Proofs**: decide by ADR. The recommendation is Plonky3 with a PQ hash;
  KZG is rejected, Halo2-IPA is rejected as discrete-log based.
- **Signatures**: keep ML-DSA/ML-KEM for v1, add SLH-DSA or Falcon after the
  audit.
- **Consensus**: proofs first, then authenticated peers, then PoA testnet,
  then stake-weighted PoS.
- **USD**: no fiat ramp inside drypt. USDC as an imported asset through the
  connector ABI; DRIP stays USD-denominated credit.

## Shipped

- `docs/dryptographic-manifest.md` - the constitution, Articles 1-15, linked
  from `README.md` and `AGENT.md`.
- Portal P0 accessibility: the vault gate now makes `#app` inert and traps
  Tab; the node chip's summary carries its full text, with only the phase in
  a live region; `summary` has a focus ring; the tabs scroll on narrow
  screens; the node panel becomes an inline disclosure instead of an
  absolutely anchored popover that can fall off-screen.
- The droplet is labelled as a schematic, not a live tally.
- Action hierarchy in Vault and Trade: intent groups, one filled primary, an
  outlined danger variant, and two-click confirmation (with a guard so an
  invalid input never arms) for liquidation, sandbox reset, liquidity removal
  and pool reset. `arm()` lives in `portal/src/ui.ts`.
- Wallet: one commitment list. Tracked-only commitments and stored notes
  share a row per commitment with explicit states; the separate "Tracked"
  card is gone.
- Typography: STALPH is one 400 cut, so display headings request 400 with
  `font-synthesis: none` instead of asking the browser for a fake 500.
- `crates/drypt-research/src/noninclusion.rs` - an I3 prototype: sorted-set
  non-inclusion from Merkle adjacency plus two bounded-gap range proofs.
  Six tests. I1 (spend authorisation) is **not** prototyped: it needs a hash
  gate in the circuit, which this prototype does not have. Do not fake it.
- ADRs 0002 (proof system), 0003 (value conservation), 0004 (consensus),
  0005 (USD rail) - all `proposed`.
- Governance: `GOVERNANCE.md`, `SECURITY.md`, `CONTRIBUTING.md`,
  `CODE_OF_CONDUCT.md`, `TRADEMARK.md`.

## Verified

- `cargo test --workspace`: 243 passed, 0 failed (6 new).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `pnpm -C portal test`: 51 passed.
- `pnpm -C portal typecheck`: green. `pnpm -C portal build`: green.
- `shasum -a 256 -c docs/audit-snapshot.sha256`: all 11 files OK.

## Not done, on purpose

- **The GitHub org**: creating a `drypt` org is a GitHub UI step; the
  available API cannot create an org, and `get_teams` shows no drypt org on
  this account. Once it exists:

      git remote add origin git@github.com:drypt/drypt.git
      git push -u origin main

- **The structured UI redesign**: the P0s and the action grammar are done;
  the screen-level redesign (each screen's object as the protagonist) is the
  next design pass.
- **I1/I2 in the ledger**: the ADRs are written; no ledger change was made.
  No consensus change before G0.
- **USD**: deliberately nothing. No rail before conservation and audit.
- **External audit**: the package is ready (`docs/audit-scope.md`,
  `docs/audit-snapshot.sha256`); it needs an outside auditor.

The working tree still carries uncommitted changes from an earlier session
(`HANDOFF.md`, `desktop/Info.plist`, `desktop/bundle-macos.sh`,
`package.json`, `desktop/`, and `SESSION-LOG-2026-12-12.md`). They were left
untouched.
