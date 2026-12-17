# Handoff 2026-12-17: finality into the node

Status: the session's work is committed locally on `feat/molecular-network`.
Nothing is pushed: this sandbox cannot push (see below).

## What landed

**Code**

- `drypt-consensus`: `Attestation::encode`/`decode` (canonical, length-prefixed
  signature, `AttestationError`) and `Finality::restore` for a persisted head.
- `drypt-node`: the node now owns a `ValidatorSet`, a `Finality` tracker and a
  `FinalizedHead` checkpoint (`finalized.log`, atomic rewrite). A validator
  attests the block it applies; the head is persisted when a quorum advances it;
  a block at or below the finalized height is refused. `status` reports
  `finalized_height` and `finalized_block`.
- `drypt-node`: replay no longer enforces the producer policy before it is
  configured (`check_seal` keeps the set-independent checks, `verify_producers`
  does membership). This fixes reopening any data directory with sealed blocks.
- `drypt-rpc`: `Status` gained the finalized head; `API_LEVEL` is 4. The golden
  fixture was regenerated and the portal mirror (`portal/src/wire.ts`) plus the
  node chip (`portal/src/node-status.ts`) follow it.

**Docs**

- `docs/positioning.md`, `docs/claims.md`, `docs/node-roles.md`,
  `docs/premortem-2026-12-17.md`, `docs/adr/0019-the-molecule-is-a-node-capability.md`.
- The 25 decisions are recorded in `docs/plan-state.md`.
- Finality is now described the same way in `docs/network.md`,
  `docs/launch-readiness.md` and ADR 0015.

## Verified this session

- `cargo test --workspace`: every suite reports 0 failed.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --manifest-path desktop/Cargo.toml`: 27 passed.
- `pnpm -C portal typecheck` and `pnpm -C portal test`: 161 passed.
- Not run: `scripts/repro-check.sh`, the audit snapshot check, the wasm build.

## Remaining, in order

1. **Attestation exchange over the peer wire** (`crates/drypt-cli/src/p2p.rs`).
   The node verifies, tracks and persists attestations, but validators cannot
   share them, so a multi-validator network cannot reach quorum on its own
   (a single-validator network finalizes on submit).
2. **Reorg support in the running node.** The block tree in `drypt-consensus`
   has finality-aware fork choice; the node is linear and applies tip
   extensions only.
3. **O0, genesis identity.** A genesis ceremony at testnet plus a
   `--genesis-digest` check in the node: a chain id alone does not identify a
   chain.
4. **G0.** I3 light-client non-inclusion, and the 1 MiB per-block proof budget
   enforced in the ledger path.
5. **Open validator set** from chain state, then slashing after stake.
6. **Attestation keys resolved from chain state** (they are configured today).
7. **External audit of the money path** after G1 (two engagements: crypto now,
   money path later).

## Copy/paste (your shell)

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git log --oneline -3
git push origin feat/molecular-network
```

Then, if the branch should land on `main`:

```bash
gh pr create --repo dryptographic/drypt --head feat/molecular-network --fill
```
