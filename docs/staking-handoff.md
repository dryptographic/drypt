# Handoff: staking and fee split

Paste this into a fresh session.

## State

- Workspace: `/Volumes/stalphXO/2026/thaypley-workspaces/drypt` (the repo moved; the old `/Users/thaywer/...` path is gone).
- Branch `main` at `64389f5`, three local commits not yet pushed (`60ab592` portal fixes, `c3362c2` dash cleanup, `64389f5` the staking design doc). Push first: `git push origin main` (the sandbox had no git credential; a real shell or a token is needed).
- Working tree also has `M HANDOFF.md` (auto-ledger header) and untracked `assets/assets/`. Do not commit them by accident.
- Design and plan: `docs/holder-rewards.md`. Read it before anything else.

## Ground rules from the design

- Staking is pro-rata, not equal dividends: holders cannot be enumerated (notes are shielded), and per-wallet dividends are Sybil-trivial.
- Fees are the only rake. Slippage is the trader's bound, not revenue.
- Rounding always favors the pool. The invariant is `deposits = claimed + unclaimed + remainder`.
- Never mint to pay rewards. No treasury, no emission.

## Code to read first

- `crates/drypt-amm/src/lib.rs`: `SWAP_FEE` (line 22, 0.3% WAD), `Swap` receipt (line 113), `add_liquidity` (186), `remove_liquidity` (228), `fill` (263, the fee stays in the input reserve today).
- `crates/drypt-amm/src/custody.rs`: `Program::RULE` (47, version the fee rule here), `MintedPool` (no LP shares, line 297).
- `crates/drypt-stable/src/lib.rs`: `PoolShare` (178), `deposit_stability` (369, moves no coins, do not copy that shortcut), `claim_collateral` (418), the rounding-remainder distribution (474).
- `crates/drypt-ledger/src/lib.rs`: `Header.height` is `u64` (222), so unbonding is measured in `u64` blocks.
- `portal/src/sandbox.ts`: the swap receipt decoders at lines 40, 81, 323. Any receipt change must update these in the same commit.

## Decisions to settle at the start (recommendation in parentheses)

1. Fee split for LP pools (25 LP / 5 reward bps).
2. Fee split for minted pools (5 reserve / 25 reward, since no LP can redeem).
3. Unbonding length (`UNBOND_BLOCKS = 720` as a first constant, tune after).
4. Minimum stake age before a stake earns (small constant, e.g. 32 blocks; without it a whale can dilute others right before a large swap lands).
5. Can LP shares stake? (No in v1, coin notes only.)
6. `total_staked == 0`: park the fee and hand it to the first staker, or return it to LPs? (Park it, with an explicit `parked` field.)
7. Credit only the input asset's reward account, or split between both assets? (Input only: no oracle needed.)
8. Claim linkage: v1 references the public stake id; a blinded claim is v2.

## Phases

### Phase 0: fee accounting, no behavior change
- Extend `Swap` with `lp_fee` and `reward_fee` beside `fee`.
- Update `portal/src/sandbox.ts` decoders (40, 81, 323) and the sandbox log.
- Test: the split sums to `fee`, reserves move exactly as before.

### Phase 1: the reward ledger
- New crate `crates/drypt-staking` (`RewardPool::{deposit, stake, unstake, claim}`, a WAD `reward_per_share`, a `remainder`).
- Claim is `floor(amount * rps / WAD) - debt`, and `debt` is reset to the exact new floor after every claim, top-up and unstake. Never re-derive `debt` from a new snapshot.
- Prove no overpayment: `sum floor(a_i * d_rps / WAD) <= floor(T * d_rps / WAD) <= d`, by subadditivity of floor and `d_rps = floor(d * WAD / T)`.
- Tests: monotone index, a late staker earns nothing for the past, no rounding mints value, deposits equal claims plus remainder.

### Phase 2: stake custody
- Stake notes are program-owned, with an unlock height (`u64`) and a public stake id; amounts are public, owners are not.
- A consumed-nullifier set so a note cannot be staked twice.
- Wallet and CLI support in `crates/drypt-wallet` and `crates/drypt-cli`.
- Tests: no early withdrawal, no double stake, a claim cannot exceed the accrued amount.

### Phase 3: route the fee
- Split in the swap path (`fill`, line 263): the reward part leaves the reserve as an output to the staking custody and is credited to the input asset's reward account.
- Bump `Program::RULE` from 0 to 1 (`custody.rs:47`) and reject the old version explicitly.
- Tests: value conservation across swap, deposit and claim; `k` monotone; no path leaves the reward part in a reserve.

### Phase 4: the portal
- A stake card on the asset surface (stake, unlock height, accrued, claim).
- The swap quote shows the breakdown: "0.3% fee: 0.25 to the pool, 0.05 to stakers of A".
- Keep the strict decoders in sync.

### Phase 5: the gate
- ADR `docs/adr/0008-staking-and-fee-split.md`.
- Fuzz the stake and claim codecs, then run the workspace suite.
- Invariants in every fuzz case:
  - `deposits = claimed + unclaimed + remainder`
  - no claim without a stake, none for blocks before it existed
  - `withdraw_height >= stake_height + UNBOND_BLOCKS`
  - the sum of stakes equals `total_staked`

## Gates

```
cargo test --workspace
cd portal && pnpm typecheck && pnpm test && pnpm build
```

## Style

Repo prose uses `: ; ,` instead of a floating ` - ` between words (the pass landed in `c3362c2`). Hyphens only in real compounds and code. Do not reintroduce the dash style.
