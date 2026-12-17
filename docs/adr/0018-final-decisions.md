# ADR 0018: The final open decisions, locked

- Status: decided (2026-12-17): O0, O3, O4, O5 and the two G0 approvals
  below; each recommendation was accepted as written
- Gate: none directly; it unblocks G0, G1 and the O-invariants in
  `docs/dryptographi-manifest.md`

## Context

`docs/adr/0017-locked-decisions.md` closed the ADR walk. What was left were
the roadmap items in `docs/adr/0015-the-commons-invariants.md` that were
still only partly holding, plus the two G0 approvals the manifest's gate
needs: which prover, and what a block may carry. Each question was put in
order (O0, O3, O4, O5, then G0's dependency and budget) and answered in one
sitting.

## Decision

1. **O0 genesis: a signed manifest, reproduced independently.** Publish a
   genesis manifest (chain id + genesis block hash) signed by every founding
   validator, and require a second operator to reproduce the digest
   independently before anyone joins. Genesis stops being one node's private
   act.
2. **O3 randomness: PoA for devnet, the beacon hardened next.** Keep the
   fixed validator set and round-robin production, and fix the existing
   commit-reveal beacon's three known weaknesses (no enforced phases,
   withhold-forever, unsalted commitments) with enforced phases, salted
   commitments and timeout penalties. Stake-weighting waits for a reviewed
   post-quantum VRF construction; `docs/adr/0004-consensus.md` step 3 stays
   the gate.
3. **O4 slashing: a fixed fraction, verified first.** Slash 5% of stake on
   verified equivocation evidence (`Equivocation` in `drypt-consensus`), and
   a feeder that misquotes loses its oracle slot, escalating on repeat.
   Slashing is inert until stake exists, so this is policy now and mechanism
   with O3.
4. **O5 governance: off chain now, on chain with G0.** `drypt-governance` is
   the signed registry; proposals move into a ledger section when G0's
   format change lands. No separate governance format change before that.
5. **G0 dependency: Plonky3 approved.** Adopt Plonky3 with a post-quantum
   FRI hash; the `drypt-research` prototype stays the differential spec
   (`docs/adr/0002-proof-system.md`). This approves the dependency and the
   `Cargo.toml`/`Cargo.lock` change that follows, not the circuit.
6. **G0 block budget: 64 spends per block.** At the prototype's 93 KiB per
   proof that is about 6 MiB per block; re-measure after Plonky3 and adjust
   once, with the number written back here.

## Consequences

- O0 and G0 can proceed in parallel: genesis touches node bootstrap, G0
  touches the ledger's spend path.
- O3 must precede O4's mechanism: a 5% slash of nothing is nothing. The
  evidence path already exists and is tested.
- The beacon hardening is a consensus-visible change; it bumps the protocol
  version like any other.
- The 64-spend cap is a mempool and block-assembly rule that must be
  enforced where blocks are built, not only documented.

## Alternatives considered

- Each decision's alternatives were weighed in the questionnaire and are
  preserved in the session record; the rejected shapes (trust-on-first-use
  genesis, an unreviewed lattice VRF, full-stake slashing, an on-chain
  governance section before G0, extending the bespoke prover, and an
  uncapped block) are deliberately not restated here.
