# 0019: The molecule is a node capability

Status: accepted, 2026-12-17. Deciders: the stewards.

## Context

The molecular language is a narrative layer, never a rename (ADR 0010). But a
metaphor that never becomes mechanism is branding. The node's own HUD shows
only phase, height and chain (`portal/src/node-status.ts:22-34`), and the
protocol has no notion of what a node contributes. Meanwhile the token
question is settled: there is no tradable token, ever, and the native fee unit
is drypto.

## Decision

1. A molecule is a node that can verify its own money. The metaphor's unit is
   capability, not node count.
2. Roles are capabilities, not names: verify (a light client), store (a
   follower), relay (a seed), attest (a validator). One node may hold several.
3. The measure is the fraction of the ledger a node must hold to verify one
   payment. Today a light client cannot verify unspentness
   (`docs/dryptographi-manifest.md:168-175`), so the measure is 1; I3 is
   required for v1 and moves it.
4. The network is a phase, not a polymer: peer links are hydrogen bonds that
   form and break, the chain is the water that stays. A covalent backbone would
   describe a fixed topology, which this network is not.
5. No metaphor without a mechanism: a molecular feature ships only when it
   changes a number in the HUD or a rule in the protocol.

## Consequences

- "More molecules" is a resilience metric (availability, mirrors, censorship
  resistance), never a security weight: an ocean of followers can still be
  finalized by one producer set.
- Node count alone is not progress; the light-client fraction and verification
  cost are.
- The node HUD must eventually show peers, finalized height, and what this
  node can verify, not just phase and height.

## References

- `docs/adr/0010-molecular-language-and-staking-lanes.md`
- `portal/src/molecules.ts`
- `docs/dryptographi-manifest.md:168-175`
- `docs/run-a-node.md`
- `docs/node-roles.md`
