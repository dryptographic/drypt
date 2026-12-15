//! Pro-rata fee rewards for staked notes.
//!
//! One [`RewardPool`] is the reward account of one asset. Fees are deposited
//! into it, and stakers of that asset share them in proportion to their stake
//! through a monotone WAD index, [`RewardPool::reward_per_share`].
//!
//! Notes are shielded, so holders cannot be enumerated and per-wallet
//! dividends would be Sybil-trivial. A holder opts in by locking a note; the
//! pool divides by stake, never by identity.
//!
//! # Why the baseline is exact, not just a floor
//!
//! The obvious claim is `floor(amount * index / WAD) - debt`, with `debt` the
//! same floor at the last settlement. That can round in the claimer's favor:
//! a stake of 3 settled at an index of `WAD / 3` has debt 0 and fraction
//! `WAD - 1`; one more deposit of 1 moves the index to `2 * WAD / 3`, where
//! `floor(3 * index / WAD)` is 1 while the exact increase is `WAD - 1` over
//! `WAD`, less than one unit. A second stake in the same position would round
//! up too, and the two together can claim more than the deposit.
//!
//! This module therefore keeps the full baseline `(debt, debt_frac)` and pays
//! only the floor of the exact difference since it, discarding the fraction to
//! the pool's remainder. Rounding always favors the pool, and the sum of
//! claims can never exceed the deposits.
//!
//! # The books
//!
//! Every reward unit is in exactly one place:
//!
//! ```text
//! deposited = claimed + parked + remainder + dust / WAD
//!           + sum over stakes of (pending + exact entitlement)
//! ```
//!
//! `parked` is a deposit that arrived while nobody was staked; the first
//! staker receives it. `remainder` and `dust` are the rounding the pool keeps,
//! never paid twice. The unit tests audit this identity after every step of a
//! scripted sequence.

#![forbid(unsafe_code)]

pub mod custody;

use std::collections::BTreeMap;

use drypt_stable::{WAD, mul_div, mul_div_rem};
use thiserror::Error;

/// Failures a reward pool can report.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("amount must be greater than zero")]
    ZeroAmount,
    #[error("arithmetic overflow")]
    Overflow,
    #[error("no stake with that id")]
    UnknownStake,
    #[error("this note is already staked")]
    AlreadyStaked,
    #[error("stake is locked until height {unlock}, now {height}")]
    Locked { unlock: u64, height: u64 },
    #[error("claim of {wanted} exceeds the {accrued} accrued")]
    OverClaim { accrued: u128, wanted: u128 },
    #[error("stake serial exhausted")]
    SerialExhausted,
}

/// One staker's position.
///
/// `debt` and `debt_frac` are the exact entitlement already settled:
/// `debt + debt_frac / WAD`. Keeping the fraction is what stops a later claim
/// from rounding up. `pending` is settled reward waiting to be paid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stake {
    amount: u128,
    debt: u128,
    debt_frac: u128,
    pending: u128,
    claimed: u128,
}

impl Stake {
    /// The staked amount.
    pub fn amount(&self) -> u128 {
        self.amount
    }

    /// Settled reward not yet paid.
    pub fn pending(&self) -> u128 {
        self.pending
    }

    /// Reward already paid out of this stake.
    pub fn claimed(&self) -> u128 {
        self.claimed
    }
}

/// The reward account of one asset.
#[derive(Clone, Debug, Default)]
pub struct RewardPool {
    total_staked: u128,
    reward_per_share: u128,
    deposited: u128,
    claimed: u128,
    parked: u128,
    remainder: u128,
    dust: u128,
    stakes: BTreeMap<u64, Stake>,
}

impl RewardPool {
    /// An empty reward account.
    pub fn new() -> Self {
        Self::default()
    }

    /// Total amount staked.
    pub fn total_staked(&self) -> u128 {
        self.total_staked
    }

    /// The cumulative reward per staked unit, in WAD. Monotone.
    pub fn reward_per_share(&self) -> u128 {
        self.reward_per_share
    }

    /// Every reward unit ever deposited.
    pub fn deposited(&self) -> u128 {
        self.deposited
    }

    /// Every reward unit ever paid out.
    pub fn claimed(&self) -> u128 {
        self.claimed
    }

    /// Fees held for the first staker because nobody was staked.
    pub fn parked(&self) -> u128 {
        self.parked
    }

    /// Rounding the pool kept, in whole units.
    pub fn remainder(&self) -> u128 {
        self.remainder
    }

    /// Rounding the pool kept, as a fraction of a unit in WAD.
    pub fn dust(&self) -> u128 {
        self.dust
    }

    /// The stake with `id`, if any.
    pub fn stake_of(&self, id: u64) -> Option<&Stake> {
        self.stakes.get(&id)
    }

    /// How many stakes are open.
    pub fn stake_count(&self) -> usize {
        self.stakes.len()
    }

    /// Credits a fee to the account.
    ///
    /// With no stake the fee is parked for the first staker: there is nobody
    /// whose share it is, and returning it to LPs would be a different rule.
    pub fn deposit(&mut self, amount: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let deposited = self.deposited.checked_add(amount).ok_or(Error::Overflow)?;
        if self.total_staked == 0 {
            let parked = self.parked.checked_add(amount).ok_or(Error::Overflow)?;
            self.parked = parked;
            self.deposited = deposited;
            return Ok(());
        }
        let delta = mul_div(amount, WAD, self.total_staked).ok_or(Error::Overflow)?;
        let index = self
            .reward_per_share
            .checked_add(delta)
            .ok_or(Error::Overflow)?;
        // What the index cannot represent as a whole unit stays in the pool.
        let index_dust = mul_div_rem(amount, WAD, self.total_staked)
            .ok_or(Error::Overflow)?
            .1;
        // `add_dust` commits its own two fields or neither; assign the rest
        // only after it succeeds.
        self.add_dust(index_dust)?;
        self.reward_per_share = index;
        self.deposited = deposited;
        Ok(())
    }

    /// Stakes `amount` under `id`, or tops up an existing stake.
    ///
    /// A top-up first settles the old amount, so its reward is kept, then the
    /// whole position starts from the current index.
    pub fn stake(&mut self, id: u64, amount: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let mut stake = self.stakes.get(&id).copied().unwrap_or_default();
        let is_new = stake.amount == 0;
        if !is_new {
            self.settle(&mut stake)?;
        }
        let was_empty = self.total_staked == 0;
        let staked = stake.amount.checked_add(amount).ok_or(Error::Overflow)?;
        let total = self.total_staked.checked_add(amount).ok_or(Error::Overflow)?;
        // Nobody could earn parked fees; the first staker is their owner.
        let handover = if is_new && was_empty { self.parked } else { 0 };
        let pending = stake.pending.checked_add(handover).ok_or(Error::Overflow)?;
        let (debt, debt_frac) =
            mul_div_rem(staked, self.reward_per_share, WAD).ok_or(Error::Overflow)?;

        self.parked -= handover;
        stake.amount = staked;
        stake.pending = pending;
        stake.debt = debt;
        stake.debt_frac = debt_frac;
        self.total_staked = total;
        self.stakes.insert(id, stake);
        Ok(())
    }

    /// Reward the stake has earned and not yet been paid, including what the
    /// index has accrued since its last settlement.
    ///
    /// This is the same number [`Self::claim`] would pay, read without
    /// touching the books.
    pub fn accrued(&self, id: u64) -> Result<u128, Error> {
        let stake = self.stakes.get(&id).ok_or(Error::UnknownStake)?;
        let (units, frac) = mul_div_rem(stake.amount, self.reward_per_share, WAD)
            .ok_or(Error::Overflow)?;
        let rounded_up = u128::from(frac < stake.debt_frac);
        let owed = units.saturating_sub(stake.debt).saturating_sub(rounded_up);
        stake.pending.checked_add(owed).ok_or(Error::Overflow)
    }

    /// Pays the stake's settled reward and keeps it open.
    pub fn claim(&mut self, id: u64) -> Result<u128, Error> {
        self.claim_up_to(id, u128::MAX)
    }

    /// Pays up to `amount` of the stake's reward and keeps the rest pending.
    pub fn claim_up_to(&mut self, id: u64, amount: u128) -> Result<u128, Error> {
        let mut stake = *self.stakes.get(&id).ok_or(Error::UnknownStake)?;
        self.settle(&mut stake)?;
        let paid = stake.pending.min(amount);
        stake.pending -= paid;
        let stake_claimed = stake.claimed.checked_add(paid).ok_or(Error::Overflow)?;
        let claimed = self.claimed.checked_add(paid).ok_or(Error::Overflow)?;
        stake.claimed = stake_claimed;
        self.claimed = claimed;
        self.stakes.insert(id, stake);
        Ok(paid)
    }

    /// Closes the stake, pays its reward and returns the staked amount.
    ///
    /// The unbonding height and the note custody are the staking program's
    /// rule, not this ledger's: this returns the principal to its caller.
    pub fn unstake(&mut self, id: u64) -> Result<u128, Error> {
        let mut stake = *self.stakes.get(&id).ok_or(Error::UnknownStake)?;
        self.settle(&mut stake)?;
        let paid = stake.pending;
        let claimed = self.claimed.checked_add(paid).ok_or(Error::Overflow)?;
        let total = self
            .total_staked
            .checked_sub(stake.amount)
            .ok_or(Error::Overflow)?;
        self.claimed = claimed;
        self.total_staked = total;
        self.stakes.remove(&id);
        Ok(paid)
    }

    /// Settles a stake against the current index and resets its baseline to
    /// the exact new position. The discarded fraction is the pool's.
    fn settle(&mut self, stake: &mut Stake) -> Result<(), Error> {
        let (units, frac) =
            mul_div_rem(stake.amount, self.reward_per_share, WAD).ok_or(Error::Overflow)?;
        let rounded_up = u128::from(frac < stake.debt_frac);
        let owed = units
            .saturating_sub(stake.debt)
            .saturating_sub(rounded_up);
        stake.pending = stake.pending.checked_add(owed).ok_or(Error::Overflow)?;
        let discarded = frac + if rounded_up == 1 { WAD } else { 0 } - stake.debt_frac;
        self.add_dust(discarded)?;
        stake.debt = units;
        stake.debt_frac = frac;
        Ok(())
    }

    /// Carries a WAD numerator into the pool's remainder.
    fn add_dust(&mut self, numerator: u128) -> Result<(), Error> {
        let total = self.dust.checked_add(numerator).ok_or(Error::Overflow)?;
        self.remainder = self
            .remainder
            .checked_add(total / WAD)
            .ok_or(Error::Overflow)?;
        self.dust = total % WAD;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audits `deposited == every liability` in exact WAD units.
    fn audit(pool: &RewardPool) {
        let mut units = pool
            .claimed
            .checked_add(pool.parked)
            .and_then(|n| n.checked_add(pool.remainder))
            .expect("units");
        let mut frac = pool.dust;
        for stake in pool.stakes.values() {
            units = units.checked_add(stake.pending).expect("pending");
            // The same exact split `settle` uses: `amount * index` is a
            // 256-bit product, so a naive `u128` multiply would overflow.
            let (whole, mut part) = mul_div_rem(stake.amount, pool.reward_per_share, WAD)
                .expect("entitlement");
            let mut entitled = whole.checked_sub(stake.debt).expect("entitlement");
            if part >= stake.debt_frac {
                part -= stake.debt_frac;
            } else {
                part += WAD - stake.debt_frac;
                entitled -= 1;
            }
            units = units.checked_add(entitled).expect("units");
            frac += part;
        }
        units += frac / WAD;
        frac %= WAD;
        assert_eq!(frac, 0, "a fraction went missing");
        assert_eq!(units, pool.deposited, "the books do not balance");
    }

    #[test]
    fn the_index_is_monotone_and_a_deposit_with_no_stake_parks() {
        let mut pool = RewardPool::new();
        pool.deposit(7).unwrap();
        assert_eq!(pool.parked(), 7);
        assert_eq!(pool.reward_per_share(), 0);

        pool.stake(1, WAD).unwrap();
        let start = pool.reward_per_share();
        pool.deposit(WAD).unwrap();
        assert!(pool.reward_per_share() > start);
        for amount in [1, WAD, 3 * WAD] {
            let before = pool.reward_per_share();
            pool.deposit(amount).unwrap();
            assert!(pool.reward_per_share() >= before);
        }
        audit(&pool);
    }

    #[test]
    fn a_late_staker_earns_nothing_for_the_past() {
        let mut pool = RewardPool::new();
        pool.stake(1, WAD).unwrap();
        pool.deposit(WAD).unwrap();
        pool.stake(2, WAD).unwrap();
        assert_eq!(pool.claim(2).unwrap(), 0);
        assert_eq!(pool.claim(1).unwrap(), WAD);

        pool.deposit(WAD).unwrap();
        assert_eq!(pool.claim(1).unwrap(), WAD / 2);
        assert_eq!(pool.claim(2).unwrap(), WAD / 2);
        audit(&pool);
    }

    #[test]
    fn a_settled_fraction_never_rounds_up() {
        let mut pool = RewardPool::new();
        pool.stake(1, 3).unwrap();
        pool.deposit(1).unwrap();
        // Settle at index WAD/3: debt 0, fraction WAD - 1.
        assert_eq!(pool.claim(1).unwrap(), 0);
        pool.deposit(1).unwrap();
        // floor(3 * index / WAD) is now 1, but the exact increase since the
        // settlement is less than one unit. A floor-only debt would pay 1.
        assert_eq!(pool.claim(1).unwrap(), 0);
        assert!(pool.remainder() + u128::from(pool.dust() > 0) > 0);
        audit(&pool);
    }

    #[test]
    fn the_first_staker_takes_the_parked_fee() {
        let mut pool = RewardPool::new();
        pool.deposit(7).unwrap();
        pool.stake(1, WAD).unwrap();
        assert_eq!(pool.parked(), 0);
        assert_eq!(pool.claim(1).unwrap(), 7);
        audit(&pool);
    }

    #[test]
    fn a_top_up_keeps_the_settled_reward() {
        let mut pool = RewardPool::new();
        pool.stake(1, WAD).unwrap();
        pool.deposit(WAD).unwrap();
        pool.stake(1, WAD).unwrap();
        assert_eq!(pool.stake_of(1).unwrap().amount(), 2 * WAD);
        assert_eq!(pool.claim(1).unwrap(), WAD);

        pool.deposit(WAD).unwrap();
        assert_eq!(pool.claim(1).unwrap(), WAD);
        audit(&pool);
    }

    #[test]
    fn unstake_pays_and_closes() {
        let mut pool = RewardPool::new();
        pool.stake(1, 3 * WAD).unwrap();
        pool.deposit(2 * WAD).unwrap();
        let paid = pool.unstake(1).unwrap();
        // 3 staked against a deposit of 2: the exact share is 2 WAD minus
        // the index dust, and the dust stays in the pool.
        assert_eq!(paid, 2 * WAD - 2);
        assert_eq!(pool.remainder(), 2);
        assert_eq!(pool.dust(), 0);
        assert_eq!(pool.total_staked(), 0);
        assert_eq!(pool.stake_count(), 0);
        assert_eq!(pool.claim(1), Err(Error::UnknownStake));
        assert_eq!(pool.unstake(1), Err(Error::UnknownStake));
        // The next deposit has nobody to pay, so it parks.
        pool.deposit(5).unwrap();
        assert_eq!(pool.parked(), 5);
        audit(&pool);
    }

    #[test]
    fn zero_amounts_and_unknown_stakes_are_rejected() {
        let mut pool = RewardPool::new();
        assert_eq!(pool.deposit(0), Err(Error::ZeroAmount));
        assert_eq!(pool.stake(1, 0), Err(Error::ZeroAmount));
        assert_eq!(pool.claim(9), Err(Error::UnknownStake));
        assert_eq!(pool.unstake(9), Err(Error::UnknownStake));
    }

    #[test]
    fn a_scripted_sequence_always_balances() {
        let mut pool = RewardPool::new();
        pool.deposit(3 * WAD).unwrap();
        audit(&pool);
        pool.stake(1, 2 * WAD).unwrap();
        audit(&pool);
        pool.deposit(WAD).unwrap();
        audit(&pool);
        pool.stake(2, 3 * WAD).unwrap();
        audit(&pool);
        pool.deposit(2 * WAD).unwrap();
        audit(&pool);
        pool.claim(1).unwrap();
        audit(&pool);
        pool.stake(1, WAD).unwrap();
        audit(&pool);
        pool.deposit(WAD).unwrap();
        audit(&pool);
        pool.claim(2).unwrap();
        audit(&pool);
        pool.unstake(1).unwrap();
        audit(&pool);
        pool.deposit(5 * WAD).unwrap();
        audit(&pool);
        pool.unstake(2).unwrap();
        audit(&pool);
        pool.deposit(7).unwrap();
        audit(&pool);
        assert_eq!(pool.stake_count(), 0);
        assert_eq!(pool.parked(), 7);
    }

    /// Deterministic pseudo-random source: the test must not depend on the
    /// machine's RNG.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    #[test]
    fn a_random_sequence_never_breaks_the_books() {
        let mut rng = Lcg(29);
        let mut pool = RewardPool::new();
        let mut amounts: BTreeMap<u64, u128> = BTreeMap::new();
        let mut index = 0u128;
        let mut claimed = 0u128;

        for _ in 0..2_000 {
            match rng.below(11) {
                0..=3 => {
                    let amount = u128::from(rng.below(10 * WAD as u64)) + 1;
                    pool.deposit(amount).expect("deposit");
                }
                4..=6 => {
                    let id = rng.below(6);
                    let amount = u128::from(rng.below(5 * WAD as u64)) + 1;
                    pool.stake(id, amount).expect("stake");
                    *amounts.entry(id).or_default() += amount;
                }
                7..=8 => {
                    let id = rng.below(6);
                    let before = pool.claimed();
                    if let Ok(paid) = pool.claim(id) {
                        assert_eq!(pool.claimed(), before + paid);
                    }
                }
                9 => {
                    let id = rng.below(6);
                    let amount = u128::from(rng.below(10 * WAD as u64)) + 1;
                    let before = pool.claimed();
                    if let Ok(paid) = pool.claim_up_to(id, amount) {
                        assert!(paid <= amount, "a bounded claim paid more than its bound");
                        assert_eq!(pool.claimed(), before + paid);
                    }
                }
                _ => {
                    let id = rng.below(6);
                    if let Ok(paid) = pool.unstake(id) {
                        amounts.remove(&id);
                        let _ = paid;
                    }
                }
            }

            audit(&pool);
            let total: u128 = amounts.values().sum();
            assert_eq!(pool.total_staked(), total, "stake liabilities drifted");
            assert!(pool.reward_per_share() >= index, "the index went backwards");
            assert!(pool.claimed() >= claimed, "claims went backwards");
            assert!(pool.claimed() <= pool.deposited(), "paid more than was deposited");
            index = pool.reward_per_share();
            claimed = pool.claimed();
        }
    }
}
