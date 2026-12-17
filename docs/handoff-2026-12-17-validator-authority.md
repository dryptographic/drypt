# Handoff: validator-set authority (ADR 0020)

State as of the last loop, branch `feat/molecular-network`.

## Landed

- The ledger keeps a bounded window of committed sets and exposes
  `active_validators()`; the genesis block establishes the base set
  immediately, so a node-produced chain has authority from block 0.
  A genesis-seeding constructor was rejected: a set absent from the log
  cannot be replayed (`open_with_chain` would fail `ValidatorsRoot`).
- The node's production authority (turn, tip check, `verify_producers`)
  and the attestation quorum read the active set. The quorum pauses
  finality (`active_validator_set` returns `None`) when the active set
  names a validator whose key the node does not hold.
- Commits: `c10e09e` (ledger + node authority), `3b22d50` (attestation set).
  Gates at the time: `cargo test --workspace` 387 passed, 0 failed; workspace
  clippy `-D warnings` clean.

## Next, in order

1. Key distribution across a rotation: the node can only attest with keys it
   was configured with. Decide (ADR) whether keys live in a chain section, a
   registry outside the block, or operator configuration with a pause.
2. `drypt-consensus` sequencing: `lib.rs:226` still reads the committed set
   for genesis changes. Confirm it is correct under the genesis-base rule
   (it should be: block 0 declares the set) and pin it with a test.
3. G0: I3 light-client proofs and the I1/I2 bounds against the 1 MiB
   per-block budget (`docs/adr/0002-proof-system.md`).
4. Open validator set from chain state, then stake and 5% slashing, then the
   PQ VRF (`docs/plan-state.md` rows).
5. Tor-first transport, mobile light client.

## Verify

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
git push origin feat/molecular-network   # from a shell that can push
```
