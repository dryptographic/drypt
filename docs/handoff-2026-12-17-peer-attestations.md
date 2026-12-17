# Handoff · 2026-12-17 · peer-wire attestations

Branch `feat/molecular-network`, latest commit `8f02cb6` (consensus: relay
attestations over the peer wire). Nothing is pushed: this sandbox cannot push.

## Landed this loop

Attestation exchange end to end:

- `Message::Attestation` on the consensus wire, with a canonical codec in
  `crates/drypt-consensus/src/wire.rs`.
- `SyncAction::Attest` (`crates/drypt-consensus/src/sync.rs`): the sync brain
  relays the attestation and never trusts it; the node verifies the signature
  and quorum.
- Link side (`crates/drypt-cli/src/p2p.rs`): a received attestation is
  forwarded into `Request::Attest`, and the node's own witness is originated
  after applying a block.
- Node side: witness tracking plus `Request::Witness` / `Response::Witness`
  in the contract (API level 6, `crates/drypt-rpc/src/lib.rs`); the portal
  mirror follows in `portal/src/wire.ts`.

Verified: `cargo test` for consensus (68), node (23), rpc (35) and cli (7),
all 0 failed; workspace clippy `-D warnings` clean; portal typecheck green.

## Next loop, in order

1. **Reorg support.** The block log is append-only (`crates/drypt-node/src/store.rs`)
   and the MMR ledger is rebuilt by replay, so a reorg needs a log rewrite to
   the fork point plus a ledger rebuild from there, refused below the
   finalized head. Add the store primitive first, then the node path, then a
   fork/reorg/refuse test.
2. **G0.** I3 light-client proofs (`crates/drypt-research/src/noninclusion.rs`
   is the prototype) and the I1/I2 bounds, against the 1 MiB per-block budget.
3. **Validator set from chain state**, then stake and slashing, then the PQ
   VRF before stake-weighted PoS.
4. **Tor-first pluggable transport.**
5. **Mobile light client**, after I3.

Each of these is its own session-sized project; the proof spine (G0) is the
one that decides whether the testnet is real.

## Push from your own shell

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git push origin feat/molecular-network
gh pr create --repo dryptographic/drypt --head feat/molecular-network --fill
```
