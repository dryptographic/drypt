# ADR 0003: Value conservation and spend authorisation

- Status: accepted (2026-12-17)
- Gate: G0 in `docs/dryptographi-manifest.md`

## Context

A commitment without a range proof and a conservation proof is a promise,
not money. Today, when a block applies, the ledger inserts every submitted
nullifier into the spent set without proving that the spender owns the note,
and it appends outputs without proving that their value equals the inputs
(`crates/drypt-ledger/src/lib.rs`). The commitment binds the amount
(`crates/drypt-note/src/lib.rs`), but binding is not proving: nothing stops a
negative or out-of-range amount, and nothing stops a nullifier that belongs
to nobody.

Three missing invariants, named in the manifest:

- **I1 spend authorisation**: a nullifier must prove it belongs to a note.
- **I2 value conservation and range**: outputs equal inputs per asset, and
  every amount is in range.
- **I3 non-inclusion**: a light client must be able to verify unspentness;
  the nullifier set is a linear set today (`crates/drypt-ledger/src/lib.rs`).

## Decision

Proposed:

1. The ledger accepts a block only with one proof per spend, verified against
   the block's public inputs: the pre-block notes root, the post-block
   nullifier root, and the per-asset value commitments. A nullifier is
   inserted only after its proof verifies.
2. The circuit proves, per input: membership of the note commitment in the
   notes MMR; knowledge of the note opening; `nullifier = H(nk, rho)`; and the
   amount is a 64-bit value. Per asset: the sum of inputs equals the sum of
   outputs plus the fee.
3. I3 is a separate circuit for light clients: a sorted-commitment or sparse
   Merkle non-inclusion proof over the nullifier set, so a client can check
   unspentness without the full set.
4. The spike lands in `crates/drypt-research` first, against the existing FRI
   prototype, before any ledger change.

## Consequences

- Block size grows by one proof per spend (93 KiB in the prototype, see
  `docs/research-spikes.md`). The block budget must be re-measured.
- The ledger's apply path gains a verification step; the devnet sequencer
  cannot bypass it, or the invariant is theatre.
- The stable engine's caller-supplied price
  (`crates/drypt-stable/src/lib.rs`) remains an oracle gap, not a proof gap:
  conservation says value is conserved, not that the price is true.
- The audit scope must grow to include `drypt-note` and `drypt-ledger`
  (`docs/audit-scope.md`).

## Alternatives considered

- **Ship the ledger as-is and rely on the sequencer.** Rejected: it makes the
  proof of ownership a trust assumption in a single machine.
- **Range proofs only.** Cheap, but it closes one of three holes and leaves
  conservation unproven.
- **Account-based balances with a signature per spend.** Simpler, but it
  abandons the note model's privacy (the node would learn owners), which is
  Article 2 of the manifest.
