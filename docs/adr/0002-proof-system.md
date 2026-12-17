# ADR 0002: The proof system

- Status: accepted (2026-12-17): Plonky3 with post-quantum FRI; the
  `drypt-research` prototype stays the executable spec
- Gate: G0 in `docs/dryptographi-manifest.md`

## Context

The ledger stores note commitments and spends nullifiers, but it does not
check that a nullifier belongs to a note the spender owns, that the amounts
balance, or that an output is in range: block application inserts every
submitted nullifier into the spent set and then appends the notes
(`crates/drypt-ledger/src/lib.rs`).

The note commitment already binds `(amount, owner, rho, asset)`
(`crates/drypt-note/src/lib.rs`), so the data a proof would speak about is
committed. What is missing is the proof.

Two constraints shape the choice:

1. **Post-quantum.** A proof system whose soundness rests on discrete
   logarithms or pairings is broken by a quantum adversary, which defeats the
   purpose of the substrate (`docs/adr/0001-primitives.md`).
2. **Transparent setup.** A trusted setup is a secret that can forge proofs.
   The manifest's audit posture (`docs/audit-scope.md`) does not allow one.

`crates/drypt-research` already prototypes a range and conservation proof
over the Goldilocks field with FRI (no zero-knowledge masking, fixed
parameters). The measured numbers are 93 KiB proofs, 18.9 ms to prove and
1.2 ms to verify (`TODO.md`, `docs/research-spikes.md`).

## Decision

Proposed: adopt **Plonky3** for the production circuit, keep the existing FRI
prototype as the specification and a differential test, and require a
post-quantum hash in the FRI configuration.

Rejected outright: KZG commitments (pairing-based, trusted setup).

Rejected on post-quantum grounds: Halo2 with the IPA commitment. IPA is
transparent, but it is discrete-log based, so it fails constraint 1; not for
maturity or performance reasons.

Held open: no ZK in v1 is honest only as long as the manifest's devnet
language stays in place; it cannot pass G0.

## Consequences

- The circuit's public inputs are the notes root, the nullifier root, and the
  per-asset commitments; the ledger verifies a proof before it inserts a
  nullifier (`crates/drypt-ledger/src/lib.rs`).
- Proving happens on the client (portal or CLI), so proving time is a UX
  budget, not a node budget. 18.9 ms is acceptable; a 93 KiB proof is well
  inside a block.
- We own the circuit, not the proving system. That is the audit trade: Plonky3
  is younger than Halo2, but a PQ-viable Halo2 configuration does not exist.
- The prototype stays in the repository as an executable spec: if the two
  disagree on a test vector, one of them is wrong.

## Alternatives considered

- **Extend the `drypt-research` FRI prototype to production.** Most tailored
  and already measured, but it makes the team the maintainer of a bespoke
  proving system and moves the entire audit burden onto us.
- **Halo2 (IPA).** Mature ecosystem, but discrete-log soundness; not
  post-quantum.
- **No ZK in v1.** Fastest to ship, but it leaves I1-I3 open and cannot pass
  G0.
