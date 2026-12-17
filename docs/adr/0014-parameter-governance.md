# ADR 0014: Parameter governance (a proposal, a timelock, an activation height)

- Status: accepted for the registry, the quorum and the activation rule;
  proposed for the chain section, the engine's live parameters and the portal
  view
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

## Decision 3: invariants are not ordinary parameters

The manifest's invariants (Article 14) are not tuned: a policy for them should
use `Policy::with_threshold` at unanimity or near it, and the activation
window should be long. The registry allows this because the threshold is a
property of the policy, not of the registry; the choice of policy is the
serious part.

## What is not done, and why

- **No chain section.** A proposal is not in a block: `drypt-ledger` has no
  governance records and no root for them. Issuance records travel as opaque
  bytes with their own root; governance needs the same treatment plus a
  registry the ledger can replay.
- **No engine reads it.** `drypt-stable::StableEngine` takes `Params` at
  construction and its accounting state depends on them; changing a parameter
  under a live vault is a consensus problem (which height, which state, what
  happens to open positions), not a UI one. The registry is the record, not
  yet the switch.
- **No portal view.** `portal/src/screens/settings.ts` shows settings; a
  proposals view needs a served surface first.

The registry is deliberately independent of all three: it is the piece that is
right today, and wiring it is a separate decision with its own risks.

## Consequences

- A parameter change has a canonical, signed, auditable record type with a
  timelock, and the code that accepts one is tested (quorum, duplicates,
  forgery, supersession, activation).
- Until it is wired, "no single admin" is a property of the design and of the
  issuance policy, not of the running parameter values. The commons table
  (`docs/adr/0015-the-commons-invariants.md`, O5) says exactly that.
