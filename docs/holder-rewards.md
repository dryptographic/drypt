# Staking, rewards and where the pool fee goes

Status: design and implementation plan, no consensus change yet.
Audience: whoever implements it. Every claim about the current code cites the
tree it was read from.

## The questions

1. How do holders of a minted coin stake it and earn rewards?
2. Does a pool transaction need a fee or slippage, and can the earnings go to
   holders or stakers instead of a company?

## What the code does today

- A swap charges 0.3% (`SWAP_FEE`, `crates/drypt-amm/src/lib.rs:22`). The fee
  is not transferred anywhere: `fill` takes it out of the input amount and
  leaves it in the input reserve (`crates/drypt-amm/src/lib.rs:263`), so the
  pool's reserves grow and each LP share is worth more.
- In the sandbox pools that is exactly right: LP shares exist, and
  `remove_liquidity` redeems a proportional slice of the grown reserves
  (`crates/drypt-amm/src/lib.rs:228`).
- Minted pools are different. Their reserves are program-owned notes and they
  deliberately have no LP shares (`crates/drypt-amm/src/custody.rs:297`), so
  the fee has no owner to accrue to. It only deepens liquidity.
- There is no company in the path. Nothing rakes the fee today.
- Slippage is not revenue. It is the trader's own bound (`min_out`, or
  `tolerance_bps` which the node turns into a stricter one), and a sandwich is
  limited by it. The price impact a trade causes stays in the pool. There is no
  "slippage rake" to redistribute: the fee is the only rake that exists.
- The asset registry tracks minted amounts, never circulating supply, because
  shielded notes hide amounts (`crates/drypt-asset/src/lib.rs:14`). A holder
  set is not knowable from the ledger.
- The stable engine's stability pool is the one reward primitive already in
  the tree. A deposit is a `PoolShare` (`crates/drypt-stable/src/lib.rs:178`);
  it earns the collateral seized at liquidation, pro rata, and claiming is
  per owner (`crates/drypt-stable/src/lib.rs:418`). Note that
  `deposit_stability` moves no coins: it is pure accounting
  (`crates/drypt-stable/src/lib.rs:369`).

## The hard constraint: holders cannot be enumerated

"Split the earnings equally among all holders" is not implementable while notes
are shielded. The protocol sees commitments and nullifiers, not owners, so it
cannot count holders or pay them.

It would also be gameable even if it could: an equal share per wallet rewards
splitting one holding into many notes. Any per-holder dividend turns into a
Sybil contest.

The honest form of the idea is pro rata to stakers. A holder who wants a share
opts in by locking a note; rewards are divided by stake, not by identity.

## Staking design

### The stake

A stake is a sealed note locked to the staking program with an unlock height,
identified by a public stake id (a commitment over the note and the height).
The amount is public, the owner is not. Staking and unstaking are authorized by
the note's own spend key, exactly like a spend, and rewards are claimed to a
fresh note so a claim does not link back to the stake. Because the amount and
the index are public, anyone can compute accrued rewards: staking is a
privacy-reducing opt-in, and the design should say so in the wallet.

Unbonding is measured in blocks, not seconds. A block header carries no
timestamp (`drypt-ledger` `Header`), and `observed_at` is node metadata, so
wall-clock time is not a consensus input. A stake created at height `h` can be
withdrawn at `h + UNBOND_BLOCKS` at the earliest. That delays the principal,
not the reward: a stake still earns while it waits to withdraw, so
anti-dilution needs its own rule (a minimum stake age, see the open
decisions).

### The reward account

One reward account per asset:

    RewardPool {
        total_staked: u128,
        reward_per_share: u128,   // WAD, monotone
        remainder: u128,          // rounding dust, never paid twice
    }

A stake records the `reward_per_share` at the block it was created. A claim is
`amount * (now - snapshot) / WAD` minus what was already claimed. Deposits do
`reward_per_share += fee * WAD / total_staked` with floor division, and the
remainder stays in the account. Rounding always favors the pool, never the
claimer, so the sum of claims can never exceed deposits.

If `total_staked` is zero, a fee deposit stays in the account for the first
staker. That is a choice, not an accident: the alternative is to return it to
the LPs.

### What earns

Fees only. There is no treasury and no token sale, so an emission would be
inflation of an existing asset, and that is a governance decision, not a
default. Fees are small (0.3% of volume), so the first version should be
honest about the yield being small.

## The fee split

Today's 0.3% has one destination. Give it two, explicitly:

    fee = lp_bps + reward_bps          // e.g. 25 + 5 = 30 bps

- LP pools: the LP part stays in the reserve, the reward part leaves it and is
  credited to the input asset's reward account. LPs must not also earn the
  reward part through share value, or the same fee is paid twice.
- Minted pools (no LP shares): the LP part has no owner, so the whole fee can
  go to the reward account, or a slice can stay as protocol-owned liquidity.
  This is strictly better than stranding it.

The fee is charged in the input asset and credited to that asset's reward
account. No oracle and no conversion are needed.

Adding liquidity charges no fee today (`crates/drypt-amm/src/lib.rs:186`), and
it should stay that way: a deposit is provision, not trade. If an entry fee is
ever wanted, it belongs in the same split, not as a separate rake.

## Implementation plan

### Phase 0: fee accounting, no behavior change
- Extend the swap receipt to carry the split (`lp_fee`, `reward_fee`) next to
  the existing `fee` (`crates/drypt-amm/src/lib.rs:113`).
- Journal it in the node's sandbox log beside the swap.
- Tests: the split sums to `fee`; reserves move exactly as before.

Landed.

### Phase 1: the reward ledger
- A `RewardPool` type with `deposit(fee)`, `stake(amount)`, `unstake`,
  `claim(index)` and `accrue()`.
- Tests: monotone index; a late staker earns nothing for the past; rounding
  never mints; deposits equal claims plus remainder.

Landed, with `accrued` and `claim_up_to` added in Phase 2 so a claim can be
bounded.

### Phase 2: stake custody
- Stake notes are program-owned, with an unlock height, in the custody module
  (`crates/drypt-amm/src/custody.rs`) or a sibling `drypt-staking` crate.
- The wasm wallet builds stake, unstake and claim proofs; the node validates.
- Tests: a stake cannot be withdrawn early; a note cannot be staked twice; a
  claim cannot exceed the accrued amount.

The custody and its tests landed in `crates/drypt-staking/src/custody.rs`.
The wasm stake builders and the node validator wait for the routing: the node
has no staking program to validate against yet.

### Phase 3: route the fee
- Replace `SWAP_FEE` with `LP_FEE_BPS + REWARD_BPS` (versioned with the pool
  program rule, `crates/drypt-amm/src/custody.rs:47`).
- Minted pools: reward account first, protocol liquidity second.
- Tests: value conservation across swap, deposit and claim; k is monotone; no
  path leaves the reward part in a reserve.

Landed. The pool program rule is version 1: `SwapNotes.reward` carries the fee
out of the reserve (`Amm::settle`), and a node replays it exactly. The whole fee
is routed for a minted pool (there are no LPs), and the tests hold value
conservation, monotone k and the deposit-to-claim path against a real
`RewardPool`.

### Phase 4: the portal
- A stake card on the asset surface: stake, unlock height, accrued, claim.
- The swap quote shows the breakdown: "0.3% fee: 0.25 to the pool, 0.05 to
  stakers of A".
- Tests: the strict decoders mirror the new receipt fields.

Landed. The quote breakdown and the stake card are in
`portal/src/screens/trade.ts`, backed by the `/staking` sandbox `drypt serve`
serves (`StakeCustody` in `crates/drypt-cli`), and the strict decoders mirror
`lp_fee`, `reward_fee` and the whole staking state. The sandbox advances block
height by hand; a node follows the chain.

### Phase 5: the gate
- ADR for the split and the unbonding constant.
- Fuzz the stake and claim codecs, then re-run the workspace suite.

The ADR landed as `docs/adr/0008-stake-fee-split.md`; there is no stake codec
to fuzz yet.
- Invariants to check in every fuzz case:
  - deposits = claimed + unclaimed + remainder
  - no claim without a stake, and none for blocks before it existed
  - withdraw height >= stake height + UNBOND_BLOCKS
  - the sum of stakes equals `total_staked`

## Decisions

Settled for v1 (2026-12-15):

- **Fee split.** LP pools keep 25 bps and send 5 bps to stakers. Minted pools
  have no LP who could redeem, so all 30 bps go to the reward account.
- **Lockup.** `UNBOND_BLOCKS = 720`, and a stake must age 32 blocks before it
  earns. Both are constants to tune after the first devnet.
- **What stakes.** Coin notes only; LP shares are not stakeable in v1.
- **Empty reward account.** A fee that arrives while `total_staked` is zero is
  parked in an explicit field and handed to the first staker.
- **Which account.** A swap credits the input asset's account only. No oracle,
  no conversion: a fee paid in an asset rewards that asset's stakers.
- **Claim linkage.** v1 references the public stake id; a blinded claim is v2.
- **Vocabulary.** Staking is freezing: a note freezes into a stake, and a
  withdrawal is a thaw. The portal and the docs say freeze/thaw; the code keeps
  `stake`, `unstake` and `claim`.
- **First pass.** Phases 0 and 1 land first: the fee split on the receipt and
  the `drypt-staking` reward ledger. Custody, routing and the portal follow.

Still open: fixed denominations for stakes (Phase 2, to blunt the amount leak).

## What this buys

A holder of a minted coin gets a real, auditable claim on the fees their coin's
market generates, without the protocol ever learning who they are. The pool
keeps its liquidity. Nothing is minted to pay for it.
