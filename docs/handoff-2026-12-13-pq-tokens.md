# Handoff · identity, fixed-supply coins and the network (2026-12-13)

## State

Everything this session planned is implemented, tested and committed locally
(`drypt` has no remote by decision, so nothing was pushed). The full gate is
green:

- `cargo test --workspace` - 38 test binaries, 0 failures
- `cargo clippy --workspace --all-targets -- -D warnings` - clean
- `pnpm -C portal test` - 99 tests, 0 failures
- `pnpm -C portal typecheck` and `pnpm -C portal build` - green
- `pnpm -C portal wasm` + `wasm:check` - the bundle was rebuilt and its smoke
  test covers a spend, a mint, a handle claim, a mark, a receive card and a watch
- A live browser run against `scripts/dev.sh` walked the whole identity flow
  (see TODO.md for the exact steps).

Run pnpm with `HOME=$PWD/.pnpm-home`, and the wasm/node toolchains with
`RUSTUP_HOME=$PWD/.rustup-home CARGO_HOME=$PWD/.cargo-home PATH=$PWD/.cargo-home/bin:$PATH`.

## What is done

- Mandatory identity: vault schema marker + hard reset for pre-identity vaults,
  identity gate with phrase creation/restore, @handle claim in custody, conflict
  handling, directory hardening.
- Genesis mint: issuer-signed `Renounce`, block field, node rule, wasm signing,
  portal flow, issuer seed destroyed, top-up console replaced by a finish-only
  recovery card.
- Network: chain id in every header, producer authentication with round-robin
  turns, P2P handshake/batched sync/peer book/DNS seeds, deploy artifacts and
  `docs/network.md`.

## What remains

1. **Shielded AMM and the genesis split** - the end state where nobody owns a
   minted coin's supply and only pieces are purchasable. The pool is accounting
   only today (`crates/drypt-amm/src/lib.rs`); it holds no notes, and an
   ownerless pool needs a circuit proving swaps preserve the invariant. The
   genesis mint is the sound half already shipped: the creator holds the opening
   supply and the mint authority is burned, so the supply can never grow.
2. **Attestation finality and reorg** - fork choice is longest-chain with no
   finality (`crates/drypt-consensus/src/chain.rs`), and the node never reorgs.
   A quorum-signed block, refused on switch-away, is the next step.
3. **Open validator set** - joining, leaving and stake accounting beyond the
   fixed PoA set.
4. **Live peer discovery** - exchanged addresses are persisted and dialed on the
   next start; dialing them while running needs a queue in `p2p::spawn`.
5. **Desktop app** - `dist/Drypt.dmg` was not rebuilt this session; run
   `./desktop/bundle-macos.sh` after reviewing the new gates in the packaged shell.

## Copy/paste prompt for a fresh session

> Continue drypt in god mode from docs/handoff-2026-12-13-pq-tokens.md.
> Read TODO.md's 2026-12-13 entry first: identity is mandatory, minted supply is
> fixed at genesis, and the network has chain ids, producer seals and P2P sync.
> The next work is the shielded AMM and the genesis split - design note custody
> for an ownerless pool and the proof that swaps preserve the invariant, or
> pick finality/reorg instead. Keep the gate green: cargo test --workspace,
> cargo clippy --workspace --all-targets -- -D warnings, and
> HOME=$PWD/.pnpm-home pnpm -C portal test/typecheck/build. Commit locally;
> drypt has no remote.
