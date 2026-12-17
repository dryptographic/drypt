# ADR 0014: Parameter governance (a proposal, a timelock, an activation height)

- Status: accepted for the registry, the quorum, the activation rule and the
  stable engine's risk parameters; proposed for the chain section and the
  portal view
- Gate: none claimed; the registry is a tested library, and no running engine
  reads it yet
- Related: ADR 0011 (the policy quorum), `GOVERNANCE.md`,
  `docs/dryptographi-manifest.md` Article 14

## Context

`GOVERNANCE.md` and the manifest promise that "no single maintainer can change
an invariant alone", but nothing on chain recorded who changed what, when, or
under whose keys. Parameters (the stable engine's fee and price bound, the
consensus constants, a validator set) lived in code and in command-line flags.

## Decision 1: a parameter is a commitment with a policy

    parameter_id = H("drypt/governance/parameter/v0" || name)

The registry never parses a string: a parameter is a 32-byte id, and each one
has a `Policy` (ADR 0011's: the same key set and two-thirds floor). The policy
is configured with the parameter, not carried in the proposal, exactly as an
asset's policy lives in its descriptor.

    Governance { policies, active: {id: Value {value, since}}, pending }

`register(id, policy, initial)` is the only way in, and it is refused twice for
the same id.

## Decision 2: a proposal is signed, timelocked, and superseded

    Proposal { parameter, value, activate_height, approvals }

The signed message is
`"drypt/governance/proposal/v0" || parameter || value(16 LE) || activate_height(8 LE)`.
`propose` refuses a proposal that:

- names an unregistered parameter;
- would activate at or before the current height (nothing activates in the
  block it was proposed);
- sets the value already in force;
- lacks a quorum of distinct, valid policy approvals.

A new proposal for the same parameter replaces the pending one. A stale
change cannot land after a newer decision, and there is at most one pending
proposal per parameter to reason about.

`activate(height)` applies every proposal due at that height and returns what
changed; each new value's `since` is the activation height, never the height
the proposal was made at.

## Decision 3: the rule that governs is not itself governed

`drypt-consensus`'s `quorum(size) = 2*size/3 + 1` is a compile-time constant,
and it stays one. Letting a quorum change the quorum function is circular: the
threshold that decides the question would be the thing being decided. The same
holds for the consensus constants and the block format: changing them is a
protocol version, reviewed as code, not a governed value. What governance
covers is the parameters *below* that line: the stable engine's risk numbers
(`drypt-stable::RISK_PARAMETERS`), and later the validator set and the price
policy.

## Decision 4: invariants are not ordinary parameters

The manifest's invariants (Article 14) are not tuned: a policy for them should
use `Policy::with_threshold` at unanimity or near it, and the activation
window should be long. The registry allows this because the threshold is a
property of the policy, not of the registry; the choice of policy is the
serious part.

## What the engine does with a registry

`Params::from_governance(&Governance)` reads all five risk parameters by name
and refuses a registry that governs only some of them
(`Error::UngovernedParameter`), then validates the set: a governed number is
still held to the invariants (`liquidation_ratio < min_collateral_ratio`, fees
below one, a non-zero price bound). `StableEngine::from_governance` builds from
it, and `StableEngine::govern(&mut self, params)` applies an activated set to a
live engine without touching a vault.

That last method is the seam, and it is deliberately caller-driven: the
engine does not consult the registry on every call. Governance decides *when* a
value is in force (its activation height); the engine decides *whether* it is
safe, and keeps the old set if it is not. Who calls `govern` at which height is
a consensus question, not a library one.

## What is not done, and why

- **No chain section.** A proposal is not in a block: `drypt-ledger` has no
  governance records and no root for them. Issuance records travel as opaque
  bytes with their own root; governance needs the same treatment plus a
  registry the ledger can replay.
- **No activation at a consensus height.** Nothing calls `govern` from the
  node: the registry is not replicated state, so a parameter change today is a
  local act on a local engine.
- **No portal view.** `portal/src/screens/settings.ts` shows settings; a
  proposals view needs a served surface first.

Each is a separate decision with its own risks; the registry and the engine
bridge are the pieces that are right today.

## Consequences

- A parameter change has a canonical, signed, auditable record type with a
  timelock, and the code that accepts one is tested (quorum, duplicates,
  forgery, supersession, activation).
- The stable engine can now be built from, and changed by, the registry, and a
  governed value that would break an invariant is refused like any other
  (`crates/drypt-stable/src/lib.rs` tests).
- Until the chain section exists, "no single admin" is a property of the
  design, of the issuance policy and of the engine bridge, not of a replicated
  parameter history. The commons table
  (`docs/adr/0015-the-commons-invariants.md`, O5) says exactly that.
