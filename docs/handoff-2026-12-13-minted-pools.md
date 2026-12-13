# Handoff · minted pools, finality and live dialing (2026-12-13)

## State

Everything below is implemented, tested and committed locally (`drypt` has no
remote by decision, so nothing was pushed). The full gate is green:

- `cargo test --workspace` - every binary, 0 failures
- `cargo clippy --workspace --all-targets -- -D warnings` - clean
- `pnpm -C portal test` - 99 tests, 0 failures
- `pnpm -C portal typecheck` and `pnpm -C portal build` - green
- `dist/Drypt.dmg` rebuilt and `codesign --verify --strict` clean. The visual
  review in the packaged shell was **not** done: `open` is not permitted in
  this sandbox.

Run pnpm with `HOME=$PWD/.pnpm-home`, and cargo with
`RUSTUP_HOME=$PWD/.rustup-home CARGO_HOME=$PWD/.cargo-home PATH=$PWD/.cargo-home/bin:$PATH`.

## What is done

- **Minted pools** - `docs/adr/0006-minted-pools.md` is the design, and
  `crates/drypt-amm/src/custody.rs` is the executable model. A minted pool is a
  program-owned note holder: the owner tag and nullifier key derive from
  `(pair, rule)`, so no secret owns the pool and the rule authorises a spend.
  The genesis split is a `Mint` whose commitment is the pool's first note,
  followed by a renounce, so the whole supply is held by no one. Reserves are
  many `u64` notes (a WAD reserve is a `u128`), swaps carry spent notes with
  their nullifiers and created notes, and `MintedPool::replay` re-derives a
  witness from the prior state. No LP shares: a minted pool grows by fees and
  donations only.
- **Attestation finality (consensus core)** -
  `crates/drypt-consensus/src/finality.rs`: ML-DSA attestations over
  `chain_id ‖ block`, strict >2/3 quorum certificates, a forward-only bounded
  tracker. `Chain` keeps a finalized checkpoint: `insert` refuses any block
  that does not descend from it, `finalize` cannot move sideways or backward,
  and finality overrides fork choice by replaying the tip onto the finalized
  branch.
- **Live peer dialing** - `crates/drypt-cli/src/p2p.rs`: links report learned
  addresses to one supervisor, which persists each once and spawns a dialer for
  new ones while running. The peer book is capped at `MAX_PEERS`.
- **Desktop** - the DMG was rebuilt from the current tree.

## What remains, in priority order

1. **Finality, node half.** The running node is still a linear ledger
   (`crates/drypt-node/src/lib.rs`) that never reorgs. It needs: `Node` over
   `Chain` (the block log replays branches, the commitment index rebuilds on a
   reorg, and the asset registry separates chain-issued entries from sandbox
   ones), then common-ancestor sync (the sync is height-based today, so a
   follower cannot switch branches), then the attestation wire message and the
   `drypt serve` plumbing that calls `Chain::finalize`.
2. **Shielded AMM, the rest.** The AMM as chain state (a block section and
   root like the mints), the genesis split wired into mint/renounce, and the
   swap circuit under G0. The invariant in ADR 0006 is the statement to prove.
3. **Open validator set.** Joining, leaving and note-backed stake accounting;
   then stake-weighted quorums in finality instead of one-validator-one-vote.

## Copy/paste prompt for a fresh session

> Continue drypt in god mode. Repo root: this workspace. Read TODO.md, then
> docs/handoff-2026-12-13-minted-pools.md, docs/network.md and AGENT.md.
> State: minted-pool custody (ADR 0006 + crates/drypt-amm/src/custody.rs),
> consensus attestation finality (crates/drypt-consensus/src/finality.rs plus
> a finalized checkpoint in Chain) and live peer dialing are landed; the DMG
> was rebuilt. No remote: commit locally, never push.
> Next, in order: (1) make the node fork-aware over Chain, then
> common-ancestor sync, then the attestation wire/plumbing so a follower
> refuses to leave a finalized branch; (2) the AMM as chain state and the
> genesis split; (3) the open validator set with note-backed stake.
> Keep the gate green: cargo test --workspace, clippy -D warnings, and
> HOME=$PWD/.pnpm-home pnpm -C portal test/typecheck/build; rebuild wasm only
> when crates/drypt-wasm changes. Controls: HANDOFF.md has a pre-existing
> uncommitted edit that is not part of the work.
