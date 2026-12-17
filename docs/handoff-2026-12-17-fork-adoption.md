# Handoff: fork adoption in the link (2026-12-17)

Pick up in a fresh session from `ac545e5` on `feat/molecular-network`.
Read `docs/plan-state.md` for the loop state; nothing here is pushed.

## Landed this session

- `Node::reorg` wired into peer sync: on a refused block the link fetches
  the peer's whole chain by height (`GetBlocks { from }` starting at 1) and
  hands it to `Node::reorg`, which re-checks every block and refuses to
  orphan the finalized head (`crates/drypt-cli/src/p2p.rs`).
- End-to-end test over a real TCP link: `a_follower_adopts_a_longer_branch`
  (two nodes, conflicting height-1 blocks, the longer branch wins).
- `docs/network.md` fork-choice section and milestones updated; row 31 in
  `docs/plan-state.md`.
- G0 progress: `SortedSet` in `crates/drypt-research/src/noninclusion.rs`
  owns the sorted, deduplicated, sentinel-bracketed, power-of-two invariant
  the prototype previously trusted callers with, plus an across-shapes test
  (`cargo test -p drypt-research`, 27 passed).

## Verified

- `cargo test -p drypt-cli` 36 passed, 0 failed.
- `cargo clippy -p drypt-cli --all-targets -- -D warnings` clean.
- `cargo test -p drypt-research` 27 passed; `cargo clippy -p drypt-research
  --all-targets -- -D warnings` clean.
- Earlier in the same branch: `cargo test --workspace`, workspace clippy,
  desktop 27 passed, portal typecheck + 161 tests, `scripts/repro-check.sh`,
  audit snapshot 11/11.

## Next, in dependency order

1. **Certificate and finalized-head propagation to peers.** A `Message`
   variant carrying the finalized `(id, height)` (and the certificate), sent
   on links after adoption, so a validator behind a seed learns the result
   instead of finalizing alone. Extend `crates/drypt-consensus/src/wire.rs`,
   `peer.rs`, `sync.rs`, then the link in `crates/drypt-cli/src/p2p.rs`.
2. **Onward attestation gossip.** Today a received attestation goes to the
   node and is not re-broadcast to other links. A bounded relay (dedupe by
   encoded bytes, cap the cache) closes it.
3. **G0: I3 non-inclusion for light clients** on top of
   `crates/drypt-research/src/noninclusion.rs`, against the 1 MiB per-block
   budget (ADR 0002). This is the gate that decides testnet grade.
4. **Validator set from chain state**, then stake accounting and 5%
   equivocation slashing, then the PQ VRF for stake-weighted PoS.
5. **Tor-first pluggable transport**, then the mobile light client.

## Open

- `HANDOFF.md` has uncommitted changes from the loop checkpoint machinery;
  leave it to `dabba`.
- Nothing is pushed: this sandbox cannot push. From your shell:

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git push origin feat/molecular-network
```
