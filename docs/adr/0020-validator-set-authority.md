# ADR 0020: Who may change the validator set (delayed activation)

- Status: decided; not implemented
- Gate: none claimed
- Related: ADR 0004 (consensus), ADR 0014 (parameter governance),
  ADR 0015 (the commons invariants, O3), `crates/drypt-ledger/src/lib.rs`
  (`ValidatorChange`, `apply_changes`), `crates/drypt-consensus/src/finality.rs`

## Context

A block may declare `ValidatorChange`s, and the header commits to the set
they produce (`validators_root`). The ledger applies them immediately: the
set after block N is the set after N-1 plus N's changes. Two consequences
were found in the code:

- A block could remove every validator. The node reads an empty set as "no
  producer authority" and accepts any block, with finality disabled, so one
  producer's block could have turned the chain open. Closed by refusing an
  emptying change (`LedgerError::ValidatorSetEmpty`).
- A single producer can still rewrite the set in one block: add itself,
  remove everyone else. Nothing asks the current set whether it agrees.

The attestation layer does not read the ledger's set: `Finality` verifies
against a `ValidatorSet` built from configured keys, so a set change is not
yet felt where finality is decided. Authorising a change means making those
two views agree, which is why this is a decision, not a patch.

## Decision

A declared change is **pending** for a fixed delay and then activates:

- `VALIDATOR_DELAY` blocks after the block that declared it (constant,
  documented in the ledger), the change enters the active set.
- The header's `validators_root` always commits to the **active** set at
  that height, never to the pending one, so every block states the authority
  that produced it.
- Producer rotation, the attestation set and the quorum rule all read the
  active set from the same source (the ledger's per-height set), so a
  change cannot be in force for one check and not another.
- Pending changes are part of the replayed state, so a restart recomputes
  them from the block log: no extra persistence.

The delay is chosen so a declaring block is finalized well inside it; an
attested, finalized change is what activates.

## Why delay and not "activate when finalized"

Activation that reads finality makes replay depend on finality state, which
is restored only after replay. A delayed activation is a pure function of
the block log: deterministic, restart-safe, and simple enough to test
exactly. The finality condition is then a *property* of choosing the delay,
not a branch in the code.

## Alternatives rejected

- **Immediate activation (status quo)**: one producer rewrites authority.
- **A certificate embedded in the block**: the strongest rule, but it changes
  the block format and couples block production to attestation collection.
- **Governance registry only (ADR 0014)**: the registry has no chain
  section and no activation at a consensus height (`docs/plan-state.md`
  row 29), so it cannot be the only path yet.

## Consequences

- The ledger gains a pending queue (rebuilt by replay) and `draft`/`apply`
  share one `next_validators` function.
- `drypt-node` must derive its `ValidatorSet` from the ledger's active set
  instead of configured keys; until it does, the attestation layer still
  trusts configuration.
- The testnet genesis ceremony publishes the initial set and the delay.

## Implementation plan

1. `Ledger`: `pending: Vec<(u64 activation, Vec<ValidatorChange>)>`;
   `next_validators(active, pending, height, changes)`; `draft_with` and
   `apply` both use it; `validators_root` commits to the active set.
2. Tests: a change is not active before the delay; it activates exactly at
   it; the header must commit to the active set; replay after restart
   reproduces the same set; the set can never be emptied.
3. `drypt-node`: build `ValidatorSet` from the ledger's active set at each
   height, so attestation quorum follows the same authority.
