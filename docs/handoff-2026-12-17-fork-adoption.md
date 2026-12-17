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
- The ledger refuses a block that would empty the validator set (`82558b1`):
  an empty set is the node's "open network" mode (no producer check, no
  finality), so one producer's block could otherwise have disabled the
  chain's authority. `cargo test -p drypt-ledger`, 11 passed.

## Verified

- `cargo test -p drypt-cli` 36 passed, 0 failed.
- `cargo clippy -p drypt-cli --all-targets -- -D warnings` clean.
- `cargo test -p drypt-research` 27 passed; `cargo clippy -p drypt-research
  --all-targets -- -D warnings` clean.
- Earlier in the same branch: `cargo test --workspace`, workspace clippy,
  desktop 27 passed, portal typecheck + 161 tests, `scripts/repro-check.sh`,
  audit snapshot 11/11.

## Next, in dependency order

1. ~~Certificate propagation.~~ Done in `4b8f267`: the node keeps the
   certificate behind its finalized head, `Request::Certificate` exposes it
   (API level 7), and a link relays its attestations once, so the peer
   re-verifies and forms the quorum itself.
2. ~~Onward attestation gossip.~~ Done: one bounded, deduplicated relay is
   shared by every link (`Relay` in `crates/drypt-cli/src/p2p.rs`), each link
   forwards what it has not sent, and the receiver verifies every attestation.
3. **G0: I3 non-inclusion for light clients** on top of
   `crates/drypt-research/src/noninclusion.rs`, against the 1 MiB per-block
   budget (ADR 0002). This is the gate that decides testnet grade.
4. **Who may change the validator set.** The empty-set hole is closed, but a
   single producer can still rewrite the set. Decide the authorisation rule in
   an ADR first: finalization-gated activation (a change takes effect only once
   the declaring block is finalized by the old set) versus a governance
   registry (ADR 0014). Then **validator set from chain state**, stake
   accounting and 5% equivocation slashing, then the PQ VRF for stake-weighted
   PoS.
5. **Tor-first pluggable transport**, then the mobile light client.

## Open

- `HANDOFF.md` has uncommitted changes from the loop checkpoint machinery;
  leave it to `dabba`.
- Nothing is pushed: this sandbox cannot push. From your shell:

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git push origin feat/molecular-network
```
