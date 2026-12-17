# ADR 0020: Who may change the validator set (delayed activation)

- Status: decided and implemented in the ledger; the node's production
  authority and attestation set follow the chain, pausing finality when it
  lacks a validator's key.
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

A declared change is **committed** at once but becomes **effective**
`VALIDATOR_DELAY` blocks later:

- The header's `validators_root` keeps committing to the set the block
  produces, exactly as today. The *effective* set for block `h` is the
  committed set after block `h - VALIDATOR_DELAY`.
- The ledger keeps a window of the last `VALIDATOR_DELAY` committed sets
  (a bounded queue, rebuilt by replay) and exposes `active_validators()`.
  Every authority read (the node's producer check, the attestation set)
  switches to it, so one source decides who may act.
- Nothing extra is persisted: the window is a function of the block log.

**Correction made while implementing:** an earlier draft of this ADR had the
header commit to the *active* set. That is unsound: the header is what the
block id covers, so a body whose declared changes were stripped would still
verify. Committing to the produced set and delaying only its *effect* keeps
the existing commitment intact and has no stripping hole.

The delay is chosen so a declaring block is finalized well inside it; an
attested, finalized change is what becomes effective. Genesis is the one
exception: the genesis block establishes the base set **immediately** (its
set is the initial condition, not a change to a running network, so there
is no earlier authority to protect), and the delay starts after it. Without
that rule a node-produced chain would have no authority for its first
`VALIDATOR_DELAY` blocks.

**Rejected while implementing:** seeding the ledger's set before block 0
(`with_genesis`, or a `seed_genesis` setter) instead of letting block 0
declare it. A node learns its validators after opening its directory, and a
seeded set leaves no trace in the block log: `open_with_chain` replays from
an empty ledger and would fail `ValidatorsRoot` on block 0, so the data
directory could never be reopened. `with_genesis` remains for a ceremony
that fixes the set before any block, but a node-produced chain must carry
its set in the log.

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
- `drypt-node` production authority (`turn`, the tip producer check and
  `verify_producers`) and the attestation quorum read the ledger's active
  set. The quorum can only use keys this node holds: when the active set
  names a validator whose key it does not have, finality pauses
  (`active_validator_set` returns `None`) instead of trusting a smaller
  set. Distributing keys across a rotation still needs a chain-side key
  registry.
- The testnet genesis ceremony publishes the initial set and the delay.

## Implementation plan

1. Done: `Ledger`: a bounded `VecDeque<BTreeSet<Node>>` window of committed
   sets; `active_validators()` returning the oldest entry (the set after
   block `h - VALIDATOR_DELAY`) or the genesis set while the window fills;
   the genesis block establishes that base set; `with_genesis(hasher,
   chain_id, validators)` for a ceremony that fixes it before block 0.
2. Partly done: `crates/drypt-node/src/lib.rs` (producer checks, turn and
   `verify_producers`) reads `active_validators()`. Remaining: the
   attestation set, and `crates/drypt-consensus` sequencing where it reads
   the committed set for genesis changes.
3. Tests: done for a change committed after genesis (not effective before
   the delay, effective exactly at it) and for the genesis base. Also done:
   a stripped change is refused (`a_stripped_validator_change_is_refused`);
   replay reproduces the effective set (`replay_reproduces_the_effective_set`);
   the attestation quorum follows a rotation while its keys are held and
   pauses when they are not
   (`the_attestation_set_follows_the_chain_and_pauses_without_keys`).
