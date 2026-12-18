//! Private constant-product exchange.
//!
//! The exchange is ownerless accounting: shielded notes wrap deposits and
//! withdrawals, so the pools never see an identity. Liquidity providers hold
//! shares; swaps charge a fee that stays with them and enforce a
//! caller-supplied minimum output, so no swap can be sandwiched beyond what
//! its owner accepted. Pools are keyed by a canonical asset pair and a venue,
//! so `(A, B)` and `(B, A)` name the same reserves and one pair can trade at
//! several pools at once. Amounts are WAD integers and every product goes
//! through exact 256-bit math.

#![forbid(unsafe_code)]

/// Program-owned note custody for a minted pool.
pub mod custody;
pub mod state;

pub use state::{AmmState, Effect, PoolOp, StateError};

use std::collections::BTreeMap;

use drypt_asset::AssetId;
use drypt_stable::{WAD, full_mul, mul_div, mul_wad};
use thiserror::Error;

/// Basis points of a swap's fee that stay with liquidity providers.
pub const LP_FEE_BPS: u16 = 25;

/// Basis points of a swap's fee that fund the staking reward account.
pub const REWARD_BPS: u16 = 5;

/// Total swap fee in basis points: the sum of the two destinations.
pub const FEE_BPS: u16 = LP_FEE_BPS + REWARD_BPS;

/// Fee charged on every swap, in WAD (0.3%).
pub const SWAP_FEE: u128 = WAD / 10_000 * FEE_BPS as u128;

/// One side of a swap. `A` is the pair's first (smaller-id) asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

/// A pool key: two distinct assets in canonical order, smaller id first.
///
/// Canonical ordering means a pair has exactly one reserve set no matter
/// which asset the caller names first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pair {
    first: AssetId,
    second: AssetId,
}

impl Pair {
    /// The canonical pair of two distinct assets.
    pub fn new(a: AssetId, b: AssetId) -> Result<Self, Error> {
        if a == b {
            return Err(Error::SameAsset);
        }
        Ok(if a < b {
            Self { first: a, second: b }
        } else {
            Self { first: b, second: a }
        })
    }

    pub fn first(&self) -> AssetId {
        self.first
    }

    pub fn second(&self) -> AssetId {
        self.second
    }

    /// Which side `asset` is, or `None` when it is not in this pair.
    pub fn side(&self, asset: &AssetId) -> Option<Side> {
        if *asset == self.first {
            Some(Side::A)
        } else if *asset == self.second {
            Some(Side::B)
        } else {
            None
        }
    }
}

/// A pool key: the canonical pair and the venue holding its reserves.
///
/// The same pair can trade at several venues, each with its own reserves, so no
/// single pool is the only source of liquidity for an asset. Venue zero is the
/// pair's original pool; any other 32-byte namespace opens another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PoolKey {
    pair: Pair,
    venue: AssetId,
}

impl PoolKey {
    /// The venue of a pair's original pool.
    pub const DEFAULT_VENUE: AssetId = [0u8; 32];

    pub fn new(pair: Pair, venue: AssetId) -> Self {
        Self { pair, venue }
    }

    /// The pair's original pool.
    pub fn sole(pair: Pair) -> Self {
        Self::new(pair, Self::DEFAULT_VENUE)
    }

    pub fn pair(&self) -> Pair {
        self.pair
    }

    pub fn venue(&self) -> AssetId {
        self.venue
    }
}

/// A read-only swap preview: what the pool would return right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    pub amount_in: u128,
    pub amount_out: u128,
    pub fee: u128,
    /// The part of `fee` that stays with liquidity providers.
    pub lp_fee: u128,
    /// The part of `fee` that funds stakers of the input asset.
    pub reward_fee: u128,
    /// Fraction of the spot price moved by this trade, in WAD (0..=WAD).
    pub price_impact: u128,
}

/// Pool reserves and the outstanding LP shares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pool {
    pub reserve_a: u128,
    pub reserve_b: u128,
    pub shares: u128,
}

/// Receipt for adding liquidity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddLiquidity {
    pub shares_minted: u128,
    pub amount_a: u128,
    pub amount_b: u128,
}

/// Receipt for removing liquidity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoveLiquidity {
    pub amount_a: u128,
    pub amount_b: u128,
}

/// Receipt for a swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swap {
    pub amount_in: u128,
    pub amount_out: u128,
    pub fee: u128,
    /// The part of `fee` that stays with liquidity providers.
    pub lp_fee: u128,
    /// The part of `fee` that funds stakers of the input asset.
    pub reward_fee: u128,
}

/// What [`Amm::fill`] derived: the output and the fee split.
///
/// `lp_fee + reward_fee == fee`, and the reward part is the floor of the
/// reward share, so rounding always favors the pool.
struct Filled {
    amount_out: u128,
    fee: u128,
    lp_fee: u128,
    reward_fee: u128,
}

/// Failures the pool can report.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("amount must be greater than zero")]
    ZeroAmount,
    #[error("arithmetic overflow")]
    Overflow,
    #[error("pool has no liquidity")]
    EmptyPool,
    #[error("output is below the caller's minimum")]
    SlippageExceeded,
    #[error("not enough shares")]
    InsufficientShares,
    #[error("swap would drain one side")]
    InsufficientLiquidity,
    #[error("a pool needs two different assets")]
    SameAsset,
    #[error("no pool for this pair")]
    UnknownPair,
    #[error("a pool with virtual reserves has no shares")]
    VirtualPool,
    #[error("a pool for this pair already exists")]
    PoolExists,
}

/// The smallest acceptable output for `amount` at `tolerance_bps` slippage,
/// rounding down. `None` when the tolerance is above 100%.
pub fn min_out(amount: u128, tolerance_bps: u16) -> Option<u128> {
    if tolerance_bps > 10_000 {
        return None;
    }
    mul_div(amount, u128::from(10_000 - tolerance_bps), 10_000)
}

/// Largest `r` with `r * r <= n`.
pub fn isqrt(n: u128) -> u128 {
    isqrt_wide(0, n)
}

/// Largest `r` with `r * r <= hi << 128 | lo`.
pub fn isqrt_wide(hi: u128, lo: u128) -> u128 {
    let mut low = 0u128;
    let mut high = u128::MAX;
    while low < high {
        let diff = high - low;
        let mid = low + diff / 2 + diff % 2;
        if full_mul(mid, mid) <= (hi, lo) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

/// Ownerless two-asset constant-product pool.
///
/// A pool may price against virtual depth: reserves that the curve counts but
/// no note backs. A minted pool bootstraps that way, so its first buy already
/// has a finite price without a patron choosing one (ADR 0006 Decision 2).
/// Only the real reserves are custody; virtual depth is never paid out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Amm {
    pool: Pool,
    virtual_a: u128,
    virtual_b: u128,
}

impl Amm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pool(&self) -> Pool {
        self.pool
    }

    /// Opens a pool with the given real reserves and virtual depth.
    ///
    /// The real reserves are what the notes back; the virtual depth only
    /// prices trades. No shares are minted, because a pool with virtual depth
    /// has no liquidity provider who could redeem them, so
    /// [`Amm::add_liquidity`] and [`Amm::remove_liquidity`] refuse it. At
    /// least one side of the effective reserves must be non-zero.
    pub fn open_with_virtual(
        amount_a: u128,
        amount_b: u128,
        virtual_a: u128,
        virtual_b: u128,
    ) -> Result<Self, Error> {
        let effective_a = amount_a.checked_add(virtual_a).ok_or(Error::Overflow)?;
        let effective_b = amount_b.checked_add(virtual_b).ok_or(Error::Overflow)?;
        if effective_a == 0 || effective_b == 0 {
            return Err(Error::ZeroAmount);
        }
        Ok(Self {
            pool: Pool {
                reserve_a: amount_a,
                reserve_b: amount_b,
                shares: 0,
            },
            virtual_a,
            virtual_b,
        })
    }

    /// The virtual depth of each side.
    pub fn virtual_reserves(&self) -> (u128, u128) {
        (self.virtual_a, self.virtual_b)
    }

    /// Whether this pool prices against virtual depth.
    pub fn has_virtual(&self) -> bool {
        self.virtual_a != 0 || self.virtual_b != 0
    }

    /// Adds liquidity. The first deposit sets the price at the geometric
    /// mean of the two amounts; later deposits mint shares against the
    /// smaller of the two proportional contributions and only those
    /// amounts are taken.
    pub fn add_liquidity(&mut self, amount_a: u128, amount_b: u128) -> Result<AddLiquidity, Error> {
        if self.has_virtual() {
            return Err(Error::VirtualPool);
        }
        if amount_a == 0 || amount_b == 0 {
            return Err(Error::ZeroAmount);
        }
        if self.pool.shares == 0 {
            let (hi, lo) = full_mul(amount_a, amount_b);
            let shares = isqrt_wide(hi, lo);
            if shares == 0 {
                return Err(Error::ZeroAmount);
            }
            self.pool.reserve_a = amount_a;
            self.pool.reserve_b = amount_b;
            self.pool.shares = shares;
            return Ok(AddLiquidity {
                shares_minted: shares,
                amount_a,
                amount_b,
            });
        }

        let by_a =
            mul_div(amount_a, self.pool.shares, self.pool.reserve_a).ok_or(Error::Overflow)?;
        let by_b =
            mul_div(amount_b, self.pool.shares, self.pool.reserve_b).ok_or(Error::Overflow)?;
        let shares = by_a.min(by_b);
        if shares == 0 {
            return Err(Error::ZeroAmount);
        }
        let used_a =
            mul_div(shares, self.pool.reserve_a, self.pool.shares).ok_or(Error::Overflow)?;
        let used_b =
            mul_div(shares, self.pool.reserve_b, self.pool.shares).ok_or(Error::Overflow)?;
        self.pool.reserve_a += used_a;
        self.pool.reserve_b += used_b;
        self.pool.shares += shares;
        Ok(AddLiquidity {
            shares_minted: shares,
            amount_a: used_a,
            amount_b: used_b,
        })
    }

    /// Burns shares for a proportional slice of both reserves.
    pub fn remove_liquidity(&mut self, shares: u128) -> Result<RemoveLiquidity, Error> {
        if self.has_virtual() {
            return Err(Error::VirtualPool);
        }
        if shares == 0 {
            return Err(Error::ZeroAmount);
        }
        if shares > self.pool.shares {
            return Err(Error::InsufficientShares);
        }
        let amount_a =
            mul_div(self.pool.reserve_a, shares, self.pool.shares).ok_or(Error::Overflow)?;
        let amount_b =
            mul_div(self.pool.reserve_b, shares, self.pool.shares).ok_or(Error::Overflow)?;
        self.pool.reserve_a -= amount_a;
        self.pool.reserve_b -= amount_b;
        self.pool.shares -= shares;
        Ok(RemoveLiquidity { amount_a, amount_b })
    }

    /// The reserves on the input and output side of a swap, virtual depth
    /// included: it is what the curve prices against.
    fn sides(&self, side: Side) -> Result<(u128, u128), Error> {
        let a = self
            .pool
            .reserve_a
            .checked_add(self.virtual_a)
            .ok_or(Error::Overflow)?;
        let b = self
            .pool
            .reserve_b
            .checked_add(self.virtual_b)
            .ok_or(Error::Overflow)?;
        Ok(match side {
            Side::A => (a, b),
            Side::B => (b, a),
        })
    }

    /// The real reserve a swap of `side` pays out of.
    fn real_out(&self, side: Side) -> u128 {
        match side {
            Side::A => self.pool.reserve_b,
            Side::B => self.pool.reserve_a,
        }
    }

    /// The fill for `amount_in`, capped so a virtual pool never pays out more
    /// than it really holds.
    ///
    /// Without virtual depth the curve already refuses to drain a side. With
    /// it, the curve prices against depth that no note backs, so a seller
    /// could be owed phantom B. The cap is the real reserve: a seller can take
    /// what the pool has, never more (ADR 0006 Decision 2).
    fn filled(&self, side: Side, amount_in: u128) -> Result<Filled, Error> {
        let (reserve_in, reserve_out) = self.sides(side)?;
        let mut filled = Self::fill(reserve_in, reserve_out, amount_in)?;
        if self.has_virtual() {
            let real = self.real_out(side);
            if real == 0 {
                return Err(Error::InsufficientLiquidity);
            }
            filled.amount_out = filled.amount_out.min(real);
        }
        Ok(filled)
    }

    /// The constant-product fill shared by [`Amm::swap`] and [`Amm::quote`]:
    /// the output and the fee split for `amount_in` against a reserve pair.
    fn fill(
        reserve_in: u128,
        reserve_out: u128,
        amount_in: u128,
    ) -> Result<Filled, Error> {
        if amount_in == 0 {
            return Err(Error::ZeroAmount);
        }
        if reserve_in == 0 || reserve_out == 0 {
            return Err(Error::EmptyPool);
        }
        let after_fee = mul_wad(amount_in, WAD - SWAP_FEE).ok_or(Error::Overflow)?;
        let fee = amount_in - after_fee;
        let denominator = reserve_in.checked_add(after_fee).ok_or(Error::Overflow)?;
        let amount_out = mul_div(reserve_out, after_fee, denominator).ok_or(Error::Overflow)?;
        if amount_out == 0 || amount_out >= reserve_out {
            return Err(Error::InsufficientLiquidity);
        }
        let reward_fee = mul_div(fee, u128::from(REWARD_BPS), u128::from(FEE_BPS))
            .ok_or(Error::Overflow)?;
        Ok(Filled {
            amount_out,
            fee,
            lp_fee: fee - reward_fee,
            reward_fee,
        })
    }

    /// Previews a swap without touching the reserves.
    pub fn quote(&self, side: Side, amount_in: u128) -> Result<Quote, Error> {
        let (reserve_in, reserve_out) = self.sides(side)?;
        let filled = self.filled(side, amount_in)?;
        let spot = mul_div(reserve_out, WAD, reserve_in).ok_or(Error::Overflow)?;
        let execution = mul_div(filled.amount_out, WAD, amount_in).ok_or(Error::Overflow)?;
        let price_impact = if spot == 0 {
            WAD
        } else {
            WAD.saturating_sub(mul_div(execution, WAD, spot).ok_or(Error::Overflow)?)
        };
        Ok(Quote {
            amount_in,
            amount_out: filled.amount_out,
            fee: filled.fee,
            lp_fee: filled.lp_fee,
            reward_fee: filled.reward_fee,
            price_impact,
        })
    }

    /// Removes `amount` from the input side of a swap after it was filled.
    ///
    /// The reward part of the fee does not belong to the pool, so custody
    /// takes it out of the reserve it was charged into. Only custody calls
    /// this: an LP pool keeps its whole fee in the reserve, and the note
    /// totals are the source of truth a node replays against.
    pub(crate) fn settle(&mut self, side: Side, amount: u128) -> Result<(), Error> {
        let reserve = match side {
            Side::A => &mut self.pool.reserve_a,
            Side::B => &mut self.pool.reserve_b,
        };
        *reserve = reserve.checked_sub(amount).ok_or(Error::Overflow)?;
        Ok(())
    }

    /// Swaps `amount_in` of `side`, requiring at least `min_out` back.
    pub fn swap(&mut self, side: Side, amount_in: u128, min_out: u128) -> Result<Swap, Error> {
        let filled = self.filled(side, amount_in)?;
        if filled.amount_out < min_out {
            return Err(Error::SlippageExceeded);
        }
        match side {
            Side::A => {
                self.pool.reserve_a = self
                    .pool
                    .reserve_a
                    .checked_add(amount_in)
                    .ok_or(Error::Overflow)?;
                self.pool.reserve_b = self
                    .pool
                    .reserve_b
                    .checked_sub(filled.amount_out)
                    .ok_or(Error::InsufficientLiquidity)?;
            }
            Side::B => {
                self.pool.reserve_b = self
                    .pool
                    .reserve_b
                    .checked_add(amount_in)
                    .ok_or(Error::Overflow)?;
                self.pool.reserve_a = self
                    .pool
                    .reserve_a
                    .checked_sub(filled.amount_out)
                    .ok_or(Error::InsufficientLiquidity)?;
            }
        }
        Ok(Swap {
            amount_in,
            amount_out: filled.amount_out,
            fee: filled.fee,
            lp_fee: filled.lp_fee,
            reward_fee: filled.reward_fee,
        })
    }
}

/// Every pool on the exchange, keyed by pair and venue.
#[derive(Clone, Debug, Default)]
pub struct Pools {
    pools: BTreeMap<PoolKey, Amm>,
}

impl Pools {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &PoolKey) -> Option<&Amm> {
        self.pools.get(key)
    }

    /// Every pool in key order: pair first, then venue.
    pub fn list(&self) -> impl Iterator<Item = (&PoolKey, &Amm)> {
        self.pools.iter()
    }

    pub fn len(&self) -> usize {
        self.pools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pools.is_empty()
    }

    /// Opens a venue's pool with virtual depth, when it has no pool yet.
    ///
    /// The pool has no shares, so [`Pools::add_liquidity`] refuses it later:
    /// its reserves are priced by the curve, not set by depositors.
    pub fn bootstrap(
        &mut self,
        key: PoolKey,
        amount_a: u128,
        amount_b: u128,
        virtual_a: u128,
        virtual_b: u128,
    ) -> Result<(), Error> {
        if self.pools.contains_key(&key) {
            return Err(Error::PoolExists);
        }
        let amm = Amm::open_with_virtual(amount_a, amount_b, virtual_a, virtual_b)?;
        self.pools.insert(key, amm);
        Ok(())
    }

    /// Adds liquidity, opening the pool when it is the venue's first deposit.
    pub fn add_liquidity(
        &mut self,
        key: PoolKey,
        amount_a: u128,
        amount_b: u128,
    ) -> Result<AddLiquidity, Error> {
        self.pools
            .entry(key)
            .or_default()
            .add_liquidity(amount_a, amount_b)
    }

    pub fn remove_liquidity(
        &mut self,
        key: &PoolKey,
        shares: u128,
    ) -> Result<RemoveLiquidity, Error> {
        self.pools
            .get_mut(key)
            .ok_or(Error::UnknownPair)?
            .remove_liquidity(shares)
    }

    pub fn swap(
        &mut self,
        key: &PoolKey,
        side: Side,
        amount_in: u128,
        min_out: u128,
    ) -> Result<Swap, Error> {
        self.pools
            .get_mut(key)
            .ok_or(Error::UnknownPair)?
            .swap(side, amount_in, min_out)
    }

    pub fn quote(&self, key: &PoolKey, side: Side, amount_in: u128) -> Result<Quote, Error> {
        self.pools
            .get(key)
            .ok_or(Error::UnknownPair)?
            .quote(side, amount_in)
    }

    /// Drops one pool, returning whether it existed.
    pub fn remove(&mut self, key: &PoolKey) -> bool {
        self.pools.remove(key).is_some()
    }

    pub fn clear(&mut self) {
        self.pools.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isqrt_is_exact() {
        assert_eq!(isqrt(0), 0);
        assert_eq!(isqrt(1), 1);
        assert_eq!(isqrt(15), 3);
        assert_eq!(isqrt(16), 4);
        assert_eq!(isqrt(u128::MAX), u64::MAX as u128);
    }

    #[test]
    fn seeding_sets_shares_to_geometric_mean() {
        let mut amm = Amm::new();
        let receipt = amm.add_liquidity(4 * WAD, 9 * WAD).unwrap();
        assert_eq!(receipt.shares_minted, 6 * WAD);
        assert_eq!(
            amm.pool(),
            Pool {
                reserve_a: 4 * WAD,
                reserve_b: 9 * WAD,
                shares: 6 * WAD
            }
        );
    }

    #[test]
    fn second_deposit_takes_proportional_amounts() {
        let mut amm = Amm::new();
        amm.add_liquidity(100 * WAD, 100 * WAD).unwrap();
        let receipt = amm.add_liquidity(10 * WAD, 20 * WAD).unwrap();
        assert_eq!(receipt.amount_a, 10 * WAD);
        assert_eq!(receipt.amount_b, 10 * WAD);
        assert_eq!(receipt.shares_minted, 10 * WAD);
        assert_eq!(amm.pool().reserve_b, 110 * WAD);
    }

    #[test]
    fn swap_grows_k_and_charges_fee() {
        let mut amm = Amm::new();
        amm.add_liquidity(10 * WAD, 10 * WAD).unwrap();
        let before = amm.pool();
        let receipt = amm.swap(Side::A, WAD, 0).unwrap();
        let after = amm.pool();
        assert!(receipt.amount_out > 0);
        assert_eq!(receipt.fee, mul_wad(WAD, SWAP_FEE).unwrap());
        let k_before = before.reserve_a.checked_mul(before.reserve_b).unwrap();
        let k_after = after.reserve_a.checked_mul(after.reserve_b).unwrap();
        assert!(k_after >= k_before);
        assert_eq!(after.reserve_a, before.reserve_a + WAD);
    }

    #[test]
    fn the_fee_splits_between_lps_and_stakers() {
        // The basis-point constants are the single source of the WAD fee.
        assert_eq!(FEE_BPS, 30);
        assert_eq!(LP_FEE_BPS + REWARD_BPS, FEE_BPS);
        assert_eq!(SWAP_FEE, WAD / 10_000 * 30);

        let mut amm = Amm::new();
        amm.add_liquidity(10 * WAD, 10 * WAD).unwrap();
        let before = amm.pool();
        let quote = amm.quote(Side::A, WAD).unwrap();
        let receipt = amm.swap(Side::A, WAD, quote.amount_out).unwrap();

        // The split is accounting only: the same fee, the same reserves.
        assert_eq!(receipt.fee, quote.fee);
        assert_eq!(receipt.lp_fee + receipt.reward_fee, receipt.fee);
        assert_eq!(receipt.reward_fee, mul_div(receipt.fee, 5, 30).unwrap());
        assert_eq!(receipt.lp_fee, receipt.fee - receipt.reward_fee);
        assert_eq!(amm.pool().reserve_a, before.reserve_a + WAD);
        assert_eq!(amm.pool().reserve_b, before.reserve_b - receipt.amount_out);
    }

    #[test]
    fn slippage_bound_reverts_without_state_change() {
        let mut amm = Amm::new();
        amm.add_liquidity(100 * WAD, 100 * WAD).unwrap();
        let before = amm.pool();
        assert_eq!(
            amm.swap(Side::A, 10 * WAD, 10 * WAD),
            Err(Error::SlippageExceeded)
        );
        assert_eq!(amm.pool(), before);
    }

    #[test]
    fn remove_liquidity_is_proportional() {
        let mut amm = Amm::new();
        amm.add_liquidity(100 * WAD, 400 * WAD).unwrap();
        let shares = amm.pool().shares;
        let receipt = amm.remove_liquidity(shares / 2).unwrap();
        assert_eq!(receipt.amount_a, 50 * WAD);
        assert_eq!(receipt.amount_b, 200 * WAD);
        assert_eq!(amm.pool().shares, shares - shares / 2);
    }

    #[test]
    fn empty_pool_rejects_swaps() {
        let mut amm = Amm::new();
        assert_eq!(amm.swap(Side::A, WAD, 0), Err(Error::EmptyPool));
        assert_eq!(amm.remove_liquidity(WAD), Err(Error::InsufficientShares));
        assert_eq!(amm.quote(Side::A, WAD), Err(Error::EmptyPool));
    }

    fn pair() -> Pair {
        Pair::new([1u8; 32], [2u8; 32]).expect("pair")
    }

    #[test]
    fn pairs_are_canonical_and_reject_one_asset() {
        let ab = Pair::new([1u8; 32], [2u8; 32]).expect("pair");
        let ba = Pair::new([2u8; 32], [1u8; 32]).expect("pair");
        assert_eq!(ab, ba);
        assert_eq!(ab.first(), [1u8; 32]);
        assert_eq!(ab.second(), [2u8; 32]);
        assert_eq!(ab.side(&[1u8; 32]), Some(Side::A));
        assert_eq!(ab.side(&[2u8; 32]), Some(Side::B));
        assert_eq!(ab.side(&[3u8; 32]), None);
        assert_eq!(Pair::new([7u8; 32], [7u8; 32]), Err(Error::SameAsset));
    }

    #[test]
    fn quote_matches_the_swap_and_leaves_the_pool_untouched() {
        let mut amm = Amm::new();
        amm.add_liquidity(10 * WAD, 20 * WAD).unwrap();
        let before = amm.pool();
        let quote = amm.quote(Side::A, WAD).unwrap();
        assert_eq!(amm.pool(), before);
        assert_eq!(quote.amount_in, WAD);
        assert!(quote.price_impact < WAD);
        let receipt = amm.swap(Side::A, WAD, quote.amount_out).unwrap();
        assert_eq!(receipt.amount_out, quote.amount_out);
        assert_eq!(receipt.fee, quote.fee);
    }

    #[test]
    fn price_impact_grows_with_size() {
        let mut amm = Amm::new();
        amm.add_liquidity(100 * WAD, 100 * WAD).unwrap();
        let small = amm.quote(Side::A, WAD).unwrap();
        let large = amm.quote(Side::A, 50 * WAD).unwrap();
        assert!(small.price_impact < large.price_impact);
        assert!(large.price_impact < WAD);
    }

    #[test]
    fn min_out_rounds_down_and_rejects_over_100_percent() {
        assert_eq!(min_out(WAD, 0), Some(WAD));
        assert_eq!(min_out(WAD, 100), Some(WAD - WAD / 100));
        assert_eq!(min_out(WAD, 10_000), Some(0));
        assert_eq!(min_out(WAD, 10_001), None);
    }

    #[test]
    fn pools_are_isolated_per_pair() {
        let mut pools = Pools::new();
        let ab = Pair::new([1u8; 32], [2u8; 32]).unwrap();
        let ac = Pair::new([1u8; 32], [3u8; 32]).unwrap();
        pools.add_liquidity(PoolKey::sole(ab), 10 * WAD, 10 * WAD).unwrap();
        pools.add_liquidity(PoolKey::sole(ac), 5 * WAD, 20 * WAD).unwrap();
        assert_eq!(pools.len(), 2);
        assert_eq!(
            pools.get(&PoolKey::sole(ab)).expect("pool").pool().reserve_b,
            10 * WAD
        );
        assert_eq!(
            pools.get(&PoolKey::sole(ac)).expect("pool").pool().reserve_b,
            20 * WAD
        );
        assert_eq!(
            pools.quote(&PoolKey::sole(ac), Side::A, WAD).unwrap().amount_in,
            WAD
        );
    }

    #[test]
    fn the_same_pair_can_trade_at_two_venues() {
        let mut pools = Pools::new();
        let pair = pair();
        let first = PoolKey::sole(pair);
        let second = PoolKey::new(pair, [9u8; 32]);
        pools.add_liquidity(first, 10 * WAD, 10 * WAD).unwrap();
        pools.add_liquidity(second, 3 * WAD, 30 * WAD).unwrap();
        assert_eq!(pools.len(), 2);
        assert_eq!(pools.get(&first).expect("pool").pool().reserve_a, 10 * WAD);
        assert_eq!(pools.get(&second).expect("pool").pool().reserve_a, 3 * WAD);
        // Swapping at one venue leaves the other exactly where it was.
        let before = pools.get(&second).expect("pool").pool();
        pools.swap(&first, Side::A, WAD, 0).unwrap();
        assert_eq!(pools.get(&second).expect("pool").pool(), before);
    }

    #[test]
    fn unknown_pairs_are_rejected_and_reset_is_scoped() {
        let mut pools = Pools::new();
        let key = PoolKey::sole(pair());
        assert_eq!(pools.remove_liquidity(&key, WAD), Err(Error::UnknownPair));
        assert_eq!(pools.swap(&key, Side::A, WAD, 0), Err(Error::UnknownPair));
        assert_eq!(pools.quote(&key, Side::A, WAD), Err(Error::UnknownPair));
        pools.add_liquidity(key, 10 * WAD, 10 * WAD).unwrap();
        assert!(pools.remove(&key));
        assert!(!pools.remove(&key));
        assert!(pools.is_empty());
        pools.add_liquidity(key, 10 * WAD, 10 * WAD).unwrap();
        pools.clear();
        assert!(pools.is_empty());
    }

    #[test]
    fn virtual_depth_prices_a_first_buy_without_a_donation() {
        // No B at all, only virtual depth: the first buy still has a price,
        // and no patron chose it.
        let mut amm = Amm::open_with_virtual(1_000 * WAD, 0, 0, 100 * WAD).unwrap();
        assert_eq!(amm.virtual_reserves(), (0, 100 * WAD));
        assert!(amm.has_virtual());
        assert_eq!(amm.pool().reserve_b, 0);
        let quote = amm.quote(Side::B, WAD).expect("a finite price");
        assert!(quote.amount_out > 0);
        let swap = amm.swap(Side::B, WAD, 0).unwrap();
        assert_eq!(swap.amount_out, quote.amount_out);
        assert_eq!(amm.pool().reserve_b, WAD);
    }

    #[test]
    fn a_virtual_pool_never_pays_phantom_b() {
        let mut amm = Amm::open_with_virtual(1_000 * WAD, 0, 0, 100 * WAD).unwrap();
        amm.swap(Side::B, 10 * WAD, 0).unwrap();
        let real_b = amm.pool().reserve_b;
        assert_eq!(real_b, 10 * WAD);
        // Selling A back can take at most the B that really exists.
        let quote = amm.quote(Side::A, 100_000 * WAD).unwrap();
        assert_eq!(quote.amount_out, real_b);
        let swap = amm.swap(Side::A, 100_000 * WAD, 0).unwrap();
        assert_eq!(swap.amount_out, real_b);
        assert_eq!(amm.pool().reserve_b, 0);
    }

    #[test]
    fn a_virtual_pool_has_no_shares() {
        let mut amm = Amm::open_with_virtual(100 * WAD, 0, 0, 100 * WAD).unwrap();
        assert_eq!(amm.add_liquidity(WAD, WAD), Err(Error::VirtualPool));
        assert_eq!(amm.remove_liquidity(1), Err(Error::VirtualPool));
        assert_eq!(amm.pool().shares, 0);
    }
}
