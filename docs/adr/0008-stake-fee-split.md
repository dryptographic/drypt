# ADR 0008: The swap fee split, staking and the unbonding constant

- Status: accepted for the split, the reward ledger and stake custody;
  proposed for the fee routing and the portal card
- Gate: none claimed; the reward account is accounting, not a proof
- Related: ADR 0003 (value conservation), ADR 0006 (minted pools),
  `docs/holder-rewards.md`

## Context

A swap charges 0.3% and leaves it in the input reserve
(`crates/drypt-amm/src/lib.rs`), which is right for an LP pool: the shares
redeem the grown reserves. A minted pool has no LP shares, so that fee has no
owner and only deepens liquidity. Meanwhile a minted coin's holders cannot be
enumerated: notes are shielded and the registry tracks minted amounts, never
circulating supply, so no per-holder dividend is implementable. It would also
be Sybil-trivial: one holder splitting into many notes would take many shares.

The honest form of the idea is pro rata to stakers, who opt in by locking a
note. This ADR records the choices that settles.

## Decision 1: the fee has an explicit split

    fee = LP_FEE_BPS + REWARD_BPS = 25 + 5 = 30 bps

`SWAP_FEE` is now derived from the two, and `Quote` and `Swap` carry `lp_fee`
and `reward_fee` beside the unchanged total. Reserves and outputs do not move
until routing lands: the split is a receipt, not yet a payment.

- LP pools keep the 25 in the reserve and send the 5 to the input asset's
  reward account. LPs must not also earn the 5 through share value.
- Minted pools have no LP who could redeem, so all 30 go to the reward
  account, or a slice stays as protocol-owned liquidity.

The fee is charged in the input asset and credited to that asset's account.
No oracle, no conversion: a fee paid in an asset rewards that asset's
stakers.

## Decision 2: the reward account is an index, kept exactly

One `RewardPool` per asset: a monotone WAD `reward_per_share`, a
`total_staked`, and an explicit `parked` and `remainder`/`dust`.

A stake's baseline is the exact pair `(debt, debt_frac)`, not a bare floor.
The floor-only claim can round in the claimer's favor: a stake of 3 settled
at an index of `WAD / 3` has debt 0 and fraction `WAD - 1`, and one more
deposit moves the index to `2 * WAD / 3`, where `floor(3 * index / WAD)` is 1
while the exact increase is less than one unit; two such stakes together
could claim more than was deposited. Keeping the fraction means rounding
always favors the pool, and the books are audited as

    deposited = claimed + parked + remainder + dust / WAD
              + sum over stakes of (pending + exact entitlement)

A fee that arrives while nobody is staked is parked and handed to the first
staker: there is nobody whose share it is, and returning it to LPs would be a
different rule.

## Decision 3: a stake is custody with two heights

A stake is a note frozen under a public id, `H(domain || commitment ||
height)`. The note's nullifier is recorded for good, so a note freezes once.
Two heights bound it:

- `MIN_STAKE_AGE_BLOCKS = 32`: a stake earns only after it ages, so a stake
  cannot be created just before a fee and dilute the stakers who earned it.
  Young stakes are kept out of the reward account until `advance(height)`
  enters them; a node advances once per block, so every due stake enters at
  the same height and the split is exact.
- `UNBOND_BLOCKS = 720`: the principal thaws only after it. This delays the
  principal, not the reward: a stake still earns while it waits, which is why
  the age rule is separate.

Blocks, not seconds: a block header carries no timestamp, and `observed_at`
is node metadata, so wall-clock time is not a consensus input.

## Decision 4: what stakes, and what a claim reveals

Coin notes only; LP shares are not stakeable in v1. A claim references the
public stake id in v1: the amount and the index are public anyway, so staking
is a privacy-reducing opt-in and the wallet says so. A blinded claim is v2.

The vocabulary is freezing: a note freezes into a stake and a withdrawal is a
thaw. The portal and the docs say freeze/thaw; the code keeps `stake`,
`unstake` and `claim`.

## Consequences

- A holder of a minted coin gets an auditable claim on the fees its market
  generates, without the protocol learning who they are, and nothing is
  minted to pay for it.
- The yield is small (0.3% of volume) and the first version says so.
- Still open: fixed denominations for stakes, to blunt the amount leak; the
  fee routing out of the reserves; the portal card; the constants are to be
  tuned after the first devnet.
