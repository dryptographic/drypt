# ADR 0021: Distributing validator keys across a rotation

- Status: implemented (option B); the owner's sign-off on the open questions
  below is the remaining decision
- Gate: none claimed
- Related: ADR 0020 (validator-set authority), ADR 0004 (consensus),
  ADR 0014 (parameter governance), `crates/drypt-consensus/src/finality.rs`,
  `crates/drypt-node/src/lib.rs` (`set_producers`, `active_validator_set`)

## Context

ADR 0020 makes the chain's effective validator set decide production and
attestation. The ledger holds *commitments* (`[u8; 32]`, the hash of a
verifying key); attestation verification needs the *key itself*, because an
`Attestation` names a commitment and carries a signature that must be checked
against that validator's public key.

Today keys reach a node only through configuration: `Node::set_producers`
takes verifying keys and builds both the producer commitments and the
`ValidatorSet` used by `Finality` and by `genesis_digest`. The consequences:

- A node can attest only for validators whose keys it was configured with.
- When a rotation makes the effective set name a validator whose key the node
  lacks, `active_validator_set` returns `None` and finality pauses (fail
  closed, never a smaller quorum). That is safe but it means a rotation can
  stall finality on every node that was not reconfigured in advance.
- The genesis digest, which identifies a network, is over configured keys,
  so two operators with the same chain id but different key files disagree
  about the network's identity even when the chain is the same.

Keys are public data: a verifying key is meant to be published. Nothing here
is a secret; only the signing seed is, and it never leaves its holder.

## Options

**A. Configuration only, with a pause (status quo).**
Operators keep keys in configuration; a rotation pauses finality until every
node is updated. Smallest change, no format change, but a rotation is an
operational outage and the genesis digest stays configuration-dependent.

**B. Carry the verifying key in the change.**
`ValidatorChange::Add` carries the verifying key, not only its commitment.
The ledger can then build the full `ValidatorSet` from chain state alone, so
finality follows a rotation without any out-of-band step, replay is
self-contained, and the genesis digest can be computed from the chain. Cost:
a block-format change (the section grows by the key size, 1,952 bytes for
ML-DSA-65, only in blocks that add a validator) and a wire version bump.

**C. An out-of-band registry signed by the current set.**
A file or service maps commitments to keys, authenticated by the current
validator set's signatures. No block-format change, but it is a second
source of truth that can disagree with the chain, it must itself be
distributed, and replay would depend on it.

**D. Hybrid: the change carries the key, the registry is optional discovery.**
As B, plus a signed registry for peers to find keys before they sync the
block that added them.

## Recommendation

**B**, with ADR 0020's delayed activation unchanged. It is the only option
where the chain is the single source of truth: a node that has the blocks can
verify attestations and recompute the genesis digest with no configuration
beyond its own signing seed. A and C leave a permanent gap between the
chain's set and what a node can verify.

B also simplifies the node: `producers`, `validators` and `self.ledger`'s
window would stop being three views of the same thing. The `producers`
fallback for an open devnet remains, since an empty set means no authority.

## Consequences if B is chosen

- A block-format and wire-version change; every surface that decodes a block
  (portal `wire.ts`, the wasm bindings, the fuzz targets) is updated together.
- `ValidatorChange::Add` grows; `validators_root` still commits to the
  commitments, so the header format is unchanged.
- The node's configured key list becomes only "keys this node holds for
  signing", not authority.
- Tests: a rotation's attestations verify from the chain alone; a node with
  no configured keys for the new set still follows it; the genesis digest is
  identical across two nodes with different key files but the same chain.
- The pause in `active_validator_set` becomes reachable only when a node
  holds no signing key for the effective set, not when it lacks knowledge.

## Scoping notes (read from the code, before implementation)

- `ValidatorChange` is `Add(Node) | Remove(Node)`, `Copy`, encoded as a
  fixed 33 bytes (tag + commitment) with no length prefix
  (`crates/drypt-ledger/src/lib.rs:698-734`). Carrying a verifying key makes
  `Add` variable-length: it needs a length prefix inside the block codec,
  and the enum stops being `Copy`, which ripples to every by-value use
  (`draft_with`, tests, the node's genesis changes).
- The block codec is canonical and rejects trailing data
  (`Block::decode`, `crates/drypt-ledger/src/lib.rs:459-502`), so this is a
  wire version bump: the portal mirror (`portal/src/wire.ts`), the wasm
  bindings and the fuzz targets change in the same commit.
- `validators_root` folds only commitments
  (`crates/drypt-ledger/src/lib.rs:738-744`): header format, producer
  commitments and the genesis digest's shape stay unchanged.
- The invariant stated at `crates/drypt-ledger/src/lib.rs:696-697` ("the
  ledger never handles a verifying key") is the one option B retires; the
  ADR must say so explicitly rather than leaving the comment stale.
- A `Remove` needs no key: it names a commitment that is already on chain.

## Implementation plan (if B is chosen)

1. **Ledger** (`crates/drypt-ledger/src/lib.rs`): `ValidatorChange::Add`
   carries the verifying key (length-prefixed); the commitment is derived
   where the hasher is available and checked for consistency on apply, so a
   key that does not hash to its commitment is refused. `Remove` stays a
   bare commitment.
2. **Ledger**: track the genesis validator *keys* (not only commitments)
   and expose the active set as keys, rebuilt by replay, so `Finality` can
   verify from chain state alone.
3. **Node** (`crates/drypt-node/src/lib.rs`): `set_producers` becomes "the
   signing keys this node holds"; authority (`turn`, producer checks,
   attestation quorum) reads the chain. `active_validator_set` no longer
   filters configured keys; the pause remains only for a node with no
   signing key for the effective set.
4. **Identity**: `genesis_digest` is computed from the genesis set on chain,
   so two nodes with different key files but the same chain agree.
5. **Wire**: bump the block version; update the portal mirror
   (`portal/src/wire.ts`), the wasm bindings and the fuzz targets together.
6. **Tests**: a rotation's attestations verify from the chain alone; two
   nodes with different key files produce the same genesis digest; replay
   after restart reproduces the keys; a change whose key does not match its
   commitment is refused; a node holding no key for the effective set pauses
   finality (the existing test, now reachable only that way).

## Open questions for the owner

1. B or A? (B is recommended; A if the block format must stay frozen.)
2. If B: is the key part of the `ValidatorChange` encoding, or a separate
   section of the block keyed by commitment?
3. If A: how are rotations announced so operators update before finality
   pauses?
