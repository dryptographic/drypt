# ADR 0004: Consensus

- Status: accepted (2026-12-17): the committed PoA validator set now;
  stake-weighted only after a reviewed post-quantum VRF construction
  (`docs/adr/0018-final-decisions.md`: PoA for devnet, the beacon is
  hardened next, equivocation is slashed 5% once stake exists)
- Gate: G1 in `docs/dryptographi-manifest.md`

## Context

The devnet sequencer is the only block producer (`crates/drypt-consensus/src/lib.rs`).
There is fork choice, a peer book, and an unused commit-reveal beacon, but no
validator set, no stake, no authenticated peer identity, and no chain id in
the header. Peers are not bound to keys, so a validator set would have no
cryptographic meaning yet.

The long-term direction is proof of stake, post-quantum, with note-backed
stake. Two facts constrain the path:

- ML-DSA-65 signatures are 3,309 bytes with no BLS-style aggregation
  (`docs/adr/0001-primitives.md`), so per-vote bandwidth is a real cost.
- A post-quantum VRF is an open research question; the existing commit-reveal
  beacon has known weaknesses (no enforced phases, withhold-forever,
  unsalted commitments).

## Decision

Proposed, in order:

1. Authenticate peers: a signed handshake binding a peer id to an ML-DSA key,
   and a chain id in the block header.
2. A proof-of-authority testnet: a small fixed validator set with ML-DSA
   keys, deterministic round-robin, and the existing FIFO mempool.
3. Stake-weighted proof of stake only after (a) a post-quantum VRF decision
   (made: `docs/adr/0018-final-decisions.md`, wait for a reviewed construction)
   and (b) note-backed stake: stake must be notes with the same proof
   obligations as money, or PoS is a table the ledger cannot prove.

Until step 1 lands, keep the single sequencer and call it one.

## Consequences

- Chain id and peer authentication are format changes; they need a version
  bump and a fixture update (`crates/drypt-rpc/tests/fixtures/wire.json`).
- The beacon stays unused until a PQ construction is chosen; a fixed
  validator set is the honest interim.
- No consensus upgrade fixes G0: validators cannot verify conservation if the
  ledger cannot.

## Alternatives considered

- **Jump straight to PoS.** Rejected: unauthenticated peers and unprovable
  stake make it theatre.
- **Keep the single sequencer.** Honest for devnet, but it cannot pass G1 and
  is a single point of failure.
- **PoW.** Post-quantum-plausible, but it imports an energy cost and a
  hardware race that a sovereign substrate does not need.
