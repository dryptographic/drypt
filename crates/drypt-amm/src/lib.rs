//! Private constant-product exchange.
//!
//! The pool is ownerless accounting: shielded notes wrap deposits and
//! withdrawals, so the pool itself never sees an identity. Liquidity
//! providers hold shares; swaps charge a fee that stays with them and
//! enforce a caller-supplied minimum output, so no swap can be sandwiched
//! beyond what its owner accepted. Amounts are WAD integers and every
//! product goes through exact 256-bit math.

#![forbid(unsafe_code)]

use drypt_stable::{WAD, full_mul, mul_div, mul_wad};
use thiserror::Error;

/// Fee charged on every swap, in WAD (0.3%).
pub const SWAP_FEE: u128 = 3_000_000_000_000_000;

/// One side of a swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    A,
    B,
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
#[derive(Clone, Debug, Default)]
pub struct Amm {
    pool: Pool,
}

impl Amm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pool(&self) -> Pool {
        self.pool
    }

    /// Adds liquidity. The first deposit sets the price at the geometric
    /// mean of the two amounts; later deposits mint shares against the
    /// smaller of the two proportional contributions and only those
    /// amounts are taken.
    pub fn add_liquidity(&mut self, amount_a: u128, amount_b: u128) -> Result<AddLiquidity, Error> {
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

    /// Swaps `amount_in` of `side`, requiring at least `min_out` back.
    pub fn swap(&mut self, side: Side, amount_in: u128, min_out: u128) -> Result<Swap, Error> {
        if amount_in == 0 {
            return Err(Error::ZeroAmount);
        }
        if self.pool.reserve_a == 0 || self.pool.reserve_b == 0 {
            return Err(Error::EmptyPool);
        }
        let (reserve_in, reserve_out) = match side {
            Side::A => (self.pool.reserve_a, self.pool.reserve_b),
            Side::B => (self.pool.reserve_b, self.pool.reserve_a),
        };
        let after_fee = mul_wad(amount_in, WAD - SWAP_FEE).ok_or(Error::Overflow)?;
        let fee = amount_in - after_fee;
        let denominator = reserve_in.checked_add(after_fee).ok_or(Error::Overflow)?;
        let amount_out = mul_div(reserve_out, after_fee, denominator).ok_or(Error::Overflow)?;
        if amount_out == 0 || amount_out >= reserve_out {
            return Err(Error::InsufficientLiquidity);
        }
        if amount_out < min_out {
            return Err(Error::SlippageExceeded);
        }
        match side {
            Side::A => {
                self.pool.reserve_a += amount_in;
                self.pool.reserve_b -= amount_out;
            }
            Side::B => {
                self.pool.reserve_b += amount_in;
                self.pool.reserve_a -= amount_out;
            }
        }
        Ok(Swap {
            amount_in,
            amount_out,
            fee,
        })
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
    }
}
