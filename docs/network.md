# The drypt network

How a drypt node knows which chain it is on, who may extend it, and how it
catches up with peers. Everything here is implemented in this tree; the limits
are listed at the end rather than implied.

## Identity: one chain id per network

`Header.chain_id` (`crates/drypt-ledger/src/lib.rs`) is committed by every block
id, and a block is only applied when its chain id matches the node's
(`Ledger::apply`). Two networks that both start from an empty genesis therefore
reject each other's blocks instead of silently merging.

The id is derived from a name, never configured as a raw number:

```rust
pub fn network_id<H: NodeHasher>(hasher: &H, name: &str) -> Node
```

so `--chain-id testnet` means the same 32 bytes on every node, and the name is
the only thing an operator has to agree on. `/health` and the `status` RPC both
report it, and the portal's node chip shows it short-hex.

## Production: who may extend the chain

A block header commits to its producer (`Header.producer`, the hash of the
producer's ML-DSA-65 verifying key), and the block carries that key and a seal:
the producer's signature over `chain_id ‖ block id` (`Header::seal_message`).
The seal names the chain id, so a signature can never be replayed on another
network or another block.

The ledger only commits; the node enforces (`crates/drypt-node/src/lib.rs`):

- a network with no validator set is the **open devnet**: blocks carry no
  producer fields at all, and anyone may extend it;
- a network with a validator set accepts a block only from a member, with the
  key matching the header and the seal verifying;
- turns **rotate** through the sorted validator set by height, so two
  validators never race for the same height.

The cost of a strict rotation is liveness: an offline validator stalls the chain
at its height until it returns or the set changes. That is the honest limit of a
fixed-set PoA whose header has no time in it.

## Transport: how peers meet and catch up

`drypt serve --p2p ADDR` listens on the consensus wire
(`crates/drypt-consensus/src/wire.rs`, `crates/drypt-cli/src/p2p.rs`):

1. Both sides send `Hello { chain_id, head }`; a different chain id drops the
   link before any block is exchanged.
2. A follower that is behind asks for `GetBlocks { from }`, and the peer answers
   with up to 64 blocks in chain order (`MAX_SYNC_BATCH`). The follower applies
   them one by one and asks for the next range.
3. Every block goes through the node's own `Submit`, so the chain id, the
   producer seal and the issuance rule are checked exactly as for a block that
   arrived over HTTP. A peer is never trusted.
4. An idle link announces its tip every ten seconds, so a peer that fell behind
   notices and catches up.
5. Peers exchange the addresses they know; the book is persisted beside the
   chain (`peers.txt`) and dialed on the next start. Seeds are plain
   `host:port` names resolved through DNS at every start.

## Fork choice and what it does not do

Fork choice is longest chain with a smaller-id tie-break
(`crates/drypt-consensus/src/chain.rs`). A node adopts a peer's branch when it
is longer: on a refused block the link fetches the peer's whole chain and hands
it to `Node::reorg` (`crates/drypt-node/src/lib.rs`), which keeps the shared
prefix, re-checks every branch block and rewrites the block log atomically
(`crates/drypt-cli/src/p2p.rs`). Finality outranks fork choice: a branch that
would orphan the finalized head is refused, so a reorg can never undo an
attested block.

Attestation finality exists in `drypt-consensus` (`finality.rs`, `chain.rs`) and
the node tracks it locally: a validator attests the block it applies, the
finalized head is persisted beside the block log (`finalized.log`), and a block
at or below it is refused. Attestations do cross the peer wire
(`Message::Attestation`, `crates/drypt-consensus/src/wire.rs`): a node sends
its own on the link that served it a block, and a received one is handed to the
node, which verifies it like any other (`crates/drypt-cli/src/p2p.rs`). A
node that reaches a quorum also announces it: once per link it sends the
attestations of the certificate behind its finalized head, and the peer
re-verifies every signature and forms the quorum itself instead of trusting
the sender (`Request::Certificate`). What is **not wired** is onward gossip of
arbitrary attestations to a node's other links, so a quorum still forms only
where attestations meet, though a finalized result now travels one hop
further than the quorum did. A well-resourced peer could still serve a
competing branch of equal length; that is why a public deployment is a
testnet.

## Milestones

- **Now**: chain id, producer authentication, batched peer sync, peer book,
  DNS seeds, PoA rotation, one-hop attestation relay, testnet deployment
  artifacts.
- **Next**: onward attestation gossip across a node's links, an authorisation
  rule for validator-set changes (the ledger applies a change a producer's
  block declares), and peer discovery refresh while running.
- **Later**: an open validator set (joining, leaving, stake accounting) and the
  shielded AMM that lets minted supply be traded as notes rather than
  accounting entries.
