//! USD-first stable unit engine.
//!
//! A collateralized debt position (CDP) system: owners lock collateral and
//! mint `DRIP` debt against it, always keeping the vault at or above the
//! minimum collateral ratio. Liquidations repay debt from the stability pool
//! in exchange for discounted collateral; redemptions let holders exit at the
//! peg against the riskiest vaults.
//!
//! All amounts are integers in WAD (1e18). Prices are supplied by the caller:
//! an oracle is an external dependency and is deliberately not trusted here.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use drypt_governance::{Governance, parameter_id};
use thiserror::Error;

/// Fixed-point scale: one unit is 1e18.
pub const WAD: u128 = 1_000_000_000_000_000_000;

/// `a * b / WAD`, rounded down.
pub fn mul_wad(a: u128, b: u128) -> Option<u128> {
    mul_div(a, b, WAD)
}

/// `a * WAD / b`, rounded down.
pub fn div_wad(a: u128, b: u128) -> Option<u128> {
    mul_div(a, WAD, b)
}

/// `a * b / d`, computed exactly over a 256-bit intermediate.
///
/// Returns `None` when `d` is zero or the result does not fit in `u128`.
pub fn mul_div(a: u128, b: u128, d: u128) -> Option<u128> {
    let (hi, lo) = full_mul(a, b);
    div_rem_256(hi, lo, d).map(|(quotient, _)| quotient)
}

/// `(a * b / d, a * b % d)`, computed exactly over a 256-bit intermediate.
///
/// Returns `None` when `d` is zero or the quotient does not fit in `u128`.
/// The remainder is the one the caller needs to carry a fraction forward
/// without ever rounding it in their own favor.
pub fn mul_div_rem(a: u128, b: u128, d: u128) -> Option<(u128, u128)> {
    let (hi, lo) = full_mul(a, b);
    div_rem_256(hi, lo, d)
}

/// The full 256-bit product of two 128-bit integers, as `(high, low)`.
pub fn full_mul(a: u128, b: u128) -> (u128, u128) {
    const MASK: u128 = u64::MAX as u128;
    let (a0, a1) = (a & MASK, a >> 64);
    let (b0, b1) = (b & MASK, b >> 64);

    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;

    let mid = (p00 >> 64) + (p01 & MASK) + (p10 & MASK);
    let lo = (p00 & MASK) | (mid << 64);
    let hi = p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64);
    (hi, lo)
}

/// `(hi << 128 | lo) / d`, returning `(quotient, remainder)`.
///
/// Fails when `d` is zero or the quotient does not fit in 128 bits.
fn div_rem_256(hi: u128, lo: u128, d: u128) -> Option<(u128, u128)> {
    if d == 0 || hi >= d {
        return None;
    }
    let mut rem = 0u128;
    let mut quotient = 0u128;
    for i in (0..256usize).rev() {
        let bit = if i >= 128 {
            (hi >> (i - 128)) & 1
        } else {
            (lo >> i) & 1
        };
        let carry = rem >> 127;
        let doubled = (rem << 1) | bit;
        let (next, subtract) = if carry == 1 {
            (doubled.wrapping_sub(d), true)
        } else if doubled >= d {
            (doubled - d, true)
        } else {
            (doubled, false)
        };
        rem = next;
        if subtract {
            if i >= 128 {
                return None;
            }
            quotient |= 1 << i;
        }
    }
    Some((quotient, rem))
}

/// Risk parameters for the engine, all in WAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Initial margin: ratio a vault must keep after minting or withdrawing.
    pub min_collateral_ratio: u128,
    /// Maintenance margin: ratio below which a vault may be liquidated.
    pub liquidation_ratio: u128,
    /// Discount the pool earns when absorbing a liquidation.
    pub liquidation_penalty: u128,
    /// Fee kept by the system on peg redemptions.
    pub redemption_fee: u128,
    /// Highest price the engine accepts, in WAD. `u128::MAX` means no bound;
    /// an operator tightens it to match the oracle's policy.
    pub max_price: u128,
}

/// The governed names of the engine's risk parameters, one per field of
/// [`Params`], in the order [`Params::entries`] returns them.
pub const RISK_PARAMETERS: [&str; 5] = [
    "stable.min_collateral_ratio",
    "stable.liquidation_ratio",
    "stable.liquidation_penalty",
    "stable.redemption_fee",
    "stable.max_price",
];

impl Default for Params {
    fn default() -> Self {
        Self {
            min_collateral_ratio: 1_500_000_000_000_000_000,
            liquidation_ratio: 1_200_000_000_000_000_000,
            liquidation_penalty: 100_000_000_000_000_000,
            redemption_fee: 5_000_000_000_000_000,
            max_price: u128::MAX,
        }
    }
}

impl Params {
    /// The risk parameters as `(governed name, value)` pairs, in the order of
    /// [`RISK_PARAMETERS`].
    ///
    /// A caller seeding a registry walks this list: register
    /// `parameter_id(name)` under the engine's policy with `value` as the
    /// initial setting, and the registry starts from what the engine runs.
    pub fn entries(&self) -> [(&'static str, u128); 5] {
        [
            (RISK_PARAMETERS[0], self.min_collateral_ratio),
            (RISK_PARAMETERS[1], self.liquidation_ratio),
            (RISK_PARAMETERS[2], self.liquidation_penalty),
            (RISK_PARAMETERS[3], self.redemption_fee),
            (RISK_PARAMETERS[4], self.max_price),
        ]
    }

    /// Reads every risk parameter from `governance` and validates the result.
    ///
    /// A registry that does not govern all five is refused by name, and the
    /// set is validated exactly as a hand-built one is: governance may change
    /// a number, never the invariants that make it safe.
    pub fn from_governance(governance: &Governance) -> Result<Self, Error> {
        let mut values = [0u128; RISK_PARAMETERS.len()];
        for (value, name) in values.iter_mut().zip(RISK_PARAMETERS) {
            *value = governance
                .value(&parameter_id(name))
                .ok_or(Error::UngovernedParameter(name))?;
        }
        let params = Self {
            min_collateral_ratio: values[0],
            liquidation_ratio: values[1],
            liquidation_penalty: values[2],
            redemption_fee: values[3],
            max_price: values[4],
        };
        params.validate()?;
        Ok(params)
    }

    /// Rejects parameter sets that would make the system unsafe.
    pub fn validate(&self) -> Result<(), Error> {
        if self.liquidation_ratio == 0
            || self.liquidation_ratio >= self.min_collateral_ratio
            || self.min_collateral_ratio <= WAD
            || self.liquidation_penalty >= WAD
            || self.redemption_fee >= WAD
            || self.max_price == 0
        {
            return Err(Error::InvalidParams);
        }
        Ok(())
    }
}

/// One owner's collateral and debt, in WAD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vault {
    pub collateral: u128,
    pub debt: u128,
}

impl Vault {
    /// Collateral value over debt, in WAD; `u128::MAX` when debtless.
    pub fn collateral_ratio(&self, price: u128) -> Option<u128> {
        if self.debt == 0 {
            return Some(u128::MAX);
        }
        div_wad(mul_wad(self.collateral, price)?, self.debt)
    }
}

/// Where a vault stands against the engine's two margin thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Margin {
    /// At or above initial margin: may mint and withdraw.
    Healthy,
    /// Below initial but at or above maintenance: no new risk, not yet
    /// liquidatable.
    Warning,
    /// Below maintenance margin: may be liquidated.
    Liquidatable,
}

/// Outcome of absorbing one vault into the stability pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Liquidation {
    pub debt_repaid: u128,
    pub collateral_seized: u128,
}

/// Outcome of a peg redemption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Redemption {
    pub stable_burned: u128,
    pub collateral_out: u128,
}

/// The stability pool's aggregate holdings, always the sum over depositors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pool {
    pub stable: u128,
    pub collateral: u128,
}

/// One depositor's stake in the stability pool.
///
/// `stable` is still at risk: a liquidation burns it pro-rata. `collateral`
/// is what those burns earned, and only its owner can claim it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolShare {
    pub stable: u128,
    pub collateral: u128,
}

/// Failures the engine can report.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("invalid parameters")]
    InvalidParams,
    #[error("risk parameter {0} is not governed")]
    UngovernedParameter(&'static str),
    #[error("vault already exists")]
    VaultExists,
    #[error("vault does not exist")]
    UnknownVault,
    #[error("amount must be greater than zero")]
    ZeroAmount,
    #[error("arithmetic overflow")]
    Overflow,
    #[error("price must be greater than zero")]
    InvalidPrice,
    #[error("vault would be undercollateralized")]
    Undercollateralized,
    #[error("not enough collateral in the vault")]
    InsufficientCollateral,
    #[error("outstanding debt must be repaid first")]
    DebtOutstanding,
    #[error("stability pool has no stable to absorb debt")]
    InsufficientPool,
    #[error("vault is not liquidatable")]
    NotLiquidatable,
    #[error("no vault has debt to redeem against")]
    NothingToRedeem,
    #[error("no stability-pool deposit for this owner")]
    UnknownDepositor,
    #[error("no collateral to claim")]
    NothingToClaim,
}

/// CDP state machine behind the stable unit.
#[derive(Clone, Debug)]
pub struct StableEngine {
    params: Params,
    vaults: BTreeMap<u64, Vault>,
    pool: Pool,
    /// Per-owner stakes; `pool` is always the sum of this map.
    depositors: BTreeMap<u64, PoolShare>,
    total_debt: u128,
    total_collateral: u128,
}

impl StableEngine {
    /// Builds an engine from the parameters in force in `governance`.
    ///
    /// See [`Params::from_governance`] for what the registry must contain.
    pub fn from_governance(governance: &Governance) -> Result<Self, Error> {
        Self::new(Params::from_governance(governance)?)
    }

    pub fn new(params: Params) -> Result<Self, Error> {
        params.validate()?;
        Ok(Self {
            params,
            vaults: BTreeMap::new(),
            pool: Pool::default(),
            depositors: BTreeMap::new(),
            total_debt: 0,
            total_collateral: 0,
        })
    }

    /// Applies an activated parameter set, keeping every vault.
    ///
    /// Governance decides *when* a change is in force; the engine still
    /// decides *whether* it is safe, by the same validation construction
    /// uses, and leaves the old set in place when it is not.
    pub fn govern(&mut self, params: Params) -> Result<(), Error> {
        params.validate()?;
        self.params = params;
        Ok(())
    }

    pub fn params(&self) -> Params {
        self.params
    }

    pub fn vault(&self, owner: u64) -> Option<Vault> {
        self.vaults.get(&owner).copied()
    }

    /// One vault's collateral ratio at `price` and where it stands against
    /// the two margin thresholds.
    ///
    /// Read-only: it reports, it never changes a vault. The ratio is the same
    /// `collateral * price / debt` the engine enforces, so a caller showing it
    /// cannot display a healthier number than the engine acts on.
    pub fn margin_ratio(&self, owner: u64, price: u128) -> Result<(u128, Margin), Error> {
        self.check_price(price)?;
        let vault = *self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        let ratio = vault.collateral_ratio(price).ok_or(Error::Overflow)?;
        let margin = if ratio >= self.params.min_collateral_ratio {
            Margin::Healthy
        } else if ratio >= self.params.liquidation_ratio {
            Margin::Warning
        } else {
            Margin::Liquidatable
        };
        Ok((ratio, margin))
    }

    pub fn pool(&self) -> Pool {
        self.pool
    }

    /// One owner's stability-pool stake, if any.
    pub fn pool_share(&self, owner: u64) -> Option<PoolShare> {
        self.depositors.get(&owner).copied()
    }

    pub fn total_debt(&self) -> u128 {
        self.total_debt
    }

    pub fn total_collateral(&self) -> u128 {
        self.total_collateral
    }

    /// Creates an empty vault for `owner`.
    pub fn open(&mut self, owner: u64) -> Result<(), Error> {
        if self.vaults.contains_key(&owner) {
            return Err(Error::VaultExists);
        }
        self.vaults.insert(owner, Vault::default());
        Ok(())
    }

    /// Adds collateral to an existing vault.
    pub fn deposit(&mut self, owner: u64, amount: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let vault = *self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        // Every fallible computation runs before the first mutation, so an
        // error leaves the engine unchanged (the same rule as `redeem`).
        let collateral = vault
            .collateral
            .checked_add(amount)
            .ok_or(Error::Overflow)?;
        let total = self
            .total_collateral
            .checked_add(amount)
            .ok_or(Error::Overflow)?;
        self.vaults.insert(
            owner,
            Vault {
                collateral,
                ..vault
            },
        );
        self.total_collateral = total;
        Ok(())
    }

    /// Removes collateral while keeping the vault solvent at `price`.
    pub fn withdraw(&mut self, owner: u64, amount: u128, price: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        self.check_price(price)?;
        let vault = *self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        if amount > vault.collateral {
            return Err(Error::InsufficientCollateral);
        }
        let remaining = Vault {
            collateral: vault.collateral - amount,
            debt: vault.debt,
        };
        self.check_ratio(&remaining, price)?;
        let total = self
            .total_collateral
            .checked_sub(amount)
            .ok_or(Error::Overflow)?;
        self.vaults.insert(owner, remaining);
        self.total_collateral = total;
        Ok(())
    }

    /// Mints `DRIP` debt against the vault's collateral.
    pub fn mint(&mut self, owner: u64, amount: u128, price: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        self.check_price(price)?;
        let vault = *self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        let updated = Vault {
            collateral: vault.collateral,
            debt: vault.debt.checked_add(amount).ok_or(Error::Overflow)?,
        };
        self.check_ratio(&updated, price)?;
        let total = self.total_debt.checked_add(amount).ok_or(Error::Overflow)?;
        self.vaults.insert(owner, updated);
        self.total_debt = total;
        Ok(())
    }

    /// Burns `DRIP` debt, capped at the vault's debt. Returns the amount repaid.
    pub fn repay(&mut self, owner: u64, amount: u128) -> Result<u128, Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let vault = self.vaults.get_mut(&owner).ok_or(Error::UnknownVault)?;
        let repaid = amount.min(vault.debt);
        vault.debt -= repaid;
        self.total_debt -= repaid;
        Ok(repaid)
    }

    /// Removes a debtless vault and returns its collateral.
    pub fn close(&mut self, owner: u64) -> Result<u128, Error> {
        let vault = self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        if vault.debt != 0 {
            return Err(Error::DebtOutstanding);
        }
        let collateral = vault.collateral;
        self.vaults.remove(&owner);
        self.total_collateral -= collateral;
        Ok(collateral)
    }

    /// Deposits `DRIP` into the stability pool on `owner`'s behalf.
    pub fn deposit_stability(&mut self, owner: u64, amount: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let share = self.depositors.get(&owner).copied().unwrap_or_default();
        let stable = share.stable.checked_add(amount).ok_or(Error::Overflow)?;
        let pool = self
            .pool
            .stable
            .checked_add(amount)
            .ok_or(Error::Overflow)?;
        self.depositors.insert(
            owner,
            PoolShare {
                stable,
                collateral: share.collateral,
            },
        );
        self.pool.stable = pool;
        Ok(())
    }

    /// Withdraws `DRIP` from `owner`'s stability-pool deposit.
    pub fn withdraw_stability(&mut self, owner: u64, amount: u128) -> Result<(), Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let share = self
            .depositors
            .get(&owner)
            .copied()
            .ok_or(Error::UnknownDepositor)?;
        if amount > share.stable {
            return Err(Error::InsufficientPool);
        }
        self.pool.stable -= amount;
        let remaining = PoolShare {
            stable: share.stable - amount,
            collateral: share.collateral,
        };
        if remaining.stable == 0 && remaining.collateral == 0 {
            self.depositors.remove(&owner);
        } else {
            self.depositors.insert(owner, remaining);
        }
        Ok(())
    }

    /// Claims `owner`'s collateral earned from absorbed liquidations.
    pub fn claim_collateral(&mut self, owner: u64) -> Result<u128, Error> {
        let share = self
            .depositors
            .get(&owner)
            .copied()
            .ok_or(Error::UnknownDepositor)?;
        if share.collateral == 0 {
            return Err(Error::NothingToClaim);
        }
        self.pool.collateral -= share.collateral;
        if share.stable == 0 {
            self.depositors.remove(&owner);
        } else {
            self.depositors.insert(
                owner,
                PoolShare {
                    stable: share.stable,
                    collateral: 0,
                },
            );
        }
        Ok(share.collateral)
    }

    /// Absorbs an unsafe vault into the stability pool.
    ///
    /// The pool burns its stable to repay the vault's debt and receives the
    /// matching collateral plus the liquidation penalty. If the price crashed
    /// far below the debt, repayment is capped so the pool never pays more
    /// than the collateral is worth.
    pub fn liquidate(&mut self, owner: u64, price: u128) -> Result<Liquidation, Error> {
        self.check_price(price)?;
        let vault = *self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        let ratio = vault.collateral_ratio(price).ok_or(Error::Overflow)?;
        if ratio >= self.params.liquidation_ratio {
            return Err(Error::NotLiquidatable);
        }
        if self.pool.stable == 0 {
            return Err(Error::InsufficientPool);
        }

        let value = mul_wad(vault.collateral, price).ok_or(Error::Overflow)?;
        let max_repay =
            div_wad(value, WAD + self.params.liquidation_penalty).ok_or(Error::Overflow)?;
        let repayment = self.pool.stable.min(vault.debt).min(max_repay);
        if repayment == 0 {
            return Err(Error::InsufficientPool);
        }

        let seized = mul_div(repayment, WAD + self.params.liquidation_penalty, price)
            .ok_or(Error::Overflow)?
            .min(vault.collateral);

        // Plan the pool distribution and the new aggregate before mutating:
        // each holder's stable is burned pro-rata and its collateral credited
        // by the same fraction. Floors are distributed in BTreeMap order and
        // the last holder with a stake takes the rounding remainder, so the
        // sums are exact and the order is deterministic.
        let mut plan: Vec<(u64, u128, u128)> = Vec::new();
        let mut remaining_stable = self.pool.stable;
        let mut remaining_repay = repayment;
        let mut remaining_seized = seized;
        for (holder, share) in &self.depositors {
            if share.stable == 0 {
                continue;
            }
            let (burn, gain) = if share.stable == remaining_stable {
                (remaining_repay, remaining_seized)
            } else {
                (
                    mul_div(remaining_repay, share.stable, remaining_stable)
                        .ok_or(Error::Overflow)?,
                    mul_div(remaining_seized, share.stable, remaining_stable)
                        .ok_or(Error::Overflow)?,
                )
            };
            plan.push((*holder, burn, gain));
            remaining_stable -= share.stable;
            remaining_repay -= burn;
            remaining_seized -= gain;
        }
        debug_assert_eq!(
            (remaining_stable, remaining_repay, remaining_seized),
            (0, 0, 0)
        );
        let pool_collateral = self
            .pool
            .collateral
            .checked_add(seized)
            .ok_or(Error::Overflow)?;

        let remaining = Vault {
            collateral: vault.collateral - seized,
            debt: vault.debt - repayment,
        };
        if remaining.collateral == 0 && remaining.debt == 0 {
            self.vaults.remove(&owner);
        } else {
            self.vaults.insert(owner, remaining);
        }
        self.pool.stable -= repayment;
        self.pool.collateral = pool_collateral;
        self.total_debt -= repayment;
        self.total_collateral -= seized;

        for (holder, burn, gain) in plan {
            if let Some(mut share) = self.depositors.get(&holder).copied() {
                share.stable -= burn;
                // The distribution sums exactly to the new pool collateral,
                // which fit in u128, so this add cannot overflow.
                share.collateral += gain;
                if share.stable == 0 && share.collateral == 0 {
                    self.depositors.remove(&holder);
                } else {
                    self.depositors.insert(holder, share);
                }
            }
        }

        Ok(Liquidation {
            debt_repaid: repayment,
            collateral_seized: seized,
        })
    }

    /// Burns stable against the riskiest vaults, returning collateral minus fee.
    ///
    /// Each vault pays out at most what its collateral is worth, so a
    /// redemption never burns more stable than it returns. The operation is
    /// planned before it is applied: an error changes nothing.
    pub fn redeem(&mut self, amount: u128, price: u128) -> Result<Redemption, Error> {
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        self.check_price(price)?;
        let mut risky: Vec<(u128, u64)> = self
            .vaults
            .iter()
            .filter(|(_, vault)| vault.debt > 0)
            .map(|(owner, vault)| {
                let ratio = vault.collateral_ratio(price).unwrap_or(u128::MAX);
                (ratio, *owner)
            })
            .collect();
        risky.sort_unstable();
        if risky.is_empty() {
            return Err(Error::NothingToRedeem);
        }

        // Plan first: every fallible computation happens before any mutation,
        // so a failed redemption leaves the engine exactly as it was.
        let net = WAD - self.params.redemption_fee;
        let mut plan: Vec<(u64, u128, u128)> = Vec::new();
        let mut remaining = amount;
        for (_, owner) in risky {
            if remaining == 0 {
                break;
            }
            let vault = self.vaults[&owner];
            // The most debt this vault's collateral can pay for. A quotient
            // above u128::MAX simply means it can afford any u128 debt.
            let affordable = mul_div(vault.collateral, price, net).unwrap_or(u128::MAX);
            let take = remaining.min(vault.debt).min(affordable);
            if take == 0 {
                continue;
            }
            let collateral = mul_div(take, net, price).ok_or(Error::Overflow)?;
            if collateral == 0 {
                continue;
            }
            plan.push((owner, take, collateral));
            remaining -= take;
        }
        if plan.is_empty() {
            return Err(Error::NothingToRedeem);
        }

        let mut burned = 0u128;
        let mut out = 0u128;
        for (owner, take, collateral) in plan {
            let vault = self.vaults[&owner];
            let updated = Vault {
                collateral: vault.collateral - collateral,
                debt: vault.debt - take,
            };
            if updated.collateral == 0 && updated.debt == 0 {
                self.vaults.remove(&owner);
            } else {
                self.vaults.insert(owner, updated);
            }
            self.total_debt -= take;
            self.total_collateral -= collateral;
            burned += take;
            out += collateral;
        }
        Ok(Redemption {
            stable_burned: burned,
            collateral_out: out,
        })
    }

    /// The vault's collateral ratio at `price`, or `u128::MAX` if debtless.
    pub fn health(&self, owner: u64, price: u128) -> Result<u128, Error> {
        self.check_price(price)?;
        let vault = self.vaults.get(&owner).ok_or(Error::UnknownVault)?;
        vault.collateral_ratio(price).ok_or(Error::Overflow)
    }

    /// Rejects the zero price and anything above the configured oracle bound.
    fn check_price(&self, price: u128) -> Result<(), Error> {
        if price == 0 || price > self.params.max_price {
            return Err(Error::InvalidPrice);
        }
        Ok(())
    }

    fn check_ratio(&self, vault: &Vault, price: u128) -> Result<(), Error> {
        if vault.debt == 0 {
            return Ok(());
        }
        if price == 0 {
            return Err(Error::InvalidPrice);
        }
        let ratio = vault.collateral_ratio(price).ok_or(Error::Overflow)?;
        if ratio < self.params.min_collateral_ratio {
            return Err(Error::Undercollateralized);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: u128 = WAD;

    fn engine() -> StableEngine {
        StableEngine::new(Params::default()).expect("params")
    }

    fn assert_accounting(engine: &StableEngine) {
        let (collateral, debt) = engine
            .vaults
            .values()
            .fold((0u128, 0u128), |(c, d), v| (c + v.collateral, d + v.debt));
        assert_eq!(collateral, engine.total_collateral);
        assert_eq!(debt, engine.total_debt);
    }

    #[test]
    fn wad_math_is_exact() {
        assert_eq!(mul_wad(2 * WAD, 3 * WAD), Some(6 * WAD));
        assert_eq!(div_wad(6 * WAD, 3 * WAD), Some(2 * WAD));
        assert_eq!(mul_wad(WAD, WAD), Some(WAD));
        assert_eq!(div_wad(1, 0), None);
    }

    #[test]
    fn mul_div_handles_extremes() {
        for a in [u128::MAX, u128::MAX - 1, 1 << 127, 3, 0] {
            assert_eq!(mul_div(a, 2, 2), Some(a));
            assert_eq!(mul_div(a, 1, 1), Some(a));
            if a > 0 {
                assert_eq!(mul_div(a, a, a), Some(a));
            }
        }
        assert_eq!(mul_div(u128::MAX, u128::MAX, 1), None);
        assert_eq!(mul_div(1, 1, 0), None);
    }

    #[test]
    fn mul_div_rem_keeps_the_remainder() {
        assert_eq!(mul_div_rem(7, 5, 3), Some((11, 2)));
        assert_eq!(mul_div_rem(0, u128::MAX, 7), Some((0, 0)));
        assert_eq!(mul_div_rem(u128::MAX, 2, 2), Some((u128::MAX, 0)));
        assert_eq!(mul_div_rem(1, 1, 0), None);
        assert_eq!(mul_div_rem(u128::MAX, u128::MAX, 1), None);
        for a in [1u128, 2, 3, 17, WAD, u128::MAX / 3] {
            for b in [1u128, 5, WAD, u128::MAX / 7] {
                if let (Some((q, r)), Some(product)) = (mul_div_rem(a, b, WAD), a.checked_mul(b)) {
                    assert_eq!(q, mul_div(a, b, WAD).unwrap());
                    assert_eq!(q * WAD + r, product);
                }
            }
        }
    }

    #[test]
    fn mint_respects_min_ratio() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 133 * WAD, 2 * WAD).unwrap();
        assert_eq!(e.mint(1, WAD, 2 * WAD), Err(Error::Undercollateralized));
        assert_eq!(e.mint(1, WAD, 0), Err(Error::InvalidPrice));
        assert_accounting(&e);
    }

    #[test]
    fn withdraw_cannot_break_ratio() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 50 * WAD, P).unwrap();
        assert_eq!(e.withdraw(1, 30 * WAD, P), Err(Error::Undercollateralized));
        e.withdraw(1, 20 * WAD, P).unwrap();
        assert_eq!(
            e.withdraw(1, 81 * WAD, P),
            Err(Error::InsufficientCollateral)
        );
        assert_accounting(&e);
    }

    #[test]
    fn margin_ratio_reports_the_two_thresholds() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 50 * WAD, P).unwrap();

        // 200%: comfortably above initial margin.
        assert_eq!(e.margin_ratio(1, P), Ok((2 * WAD, Margin::Healthy)));
        // 150% exactly is still healthy: initial margin is inclusive.
        assert_eq!(
            e.margin_ratio(1, 3 * P / 4),
            Ok((1_500_000_000_000_000_000, Margin::Healthy))
        );
        // 120% exactly is a warning, not liquidatable: maintenance is inclusive.
        assert_eq!(
            e.margin_ratio(1, 3 * P / 5),
            Ok((1_200_000_000_000_000_000, Margin::Warning))
        );
        // Below maintenance.
        assert_eq!(e.margin_ratio(1, P / 2), Ok((WAD, Margin::Liquidatable)));
        // The view is consistent with the engine: at this price liquidate agrees.
        assert!(e.margin_ratio(1, P / 2).unwrap().1 == Margin::Liquidatable);
        assert_ne!(e.liquidate(1, P / 2), Err(Error::NotLiquidatable));
        e.deposit_stability(2, 50 * WAD).unwrap();
        e.liquidate(1, P / 2).unwrap();

        // Errors are the engine's own.
        assert_eq!(e.margin_ratio(9, P), Err(Error::UnknownVault));
        assert_eq!(e.margin_ratio(1, 0), Err(Error::InvalidPrice));
    }

    #[test]
    fn repay_then_close_returns_collateral() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 10 * WAD).unwrap();
        e.mint(1, 5 * WAD, P).unwrap();
        assert_eq!(e.close(1), Err(Error::DebtOutstanding));
        assert_eq!(e.repay(1, 9 * WAD).unwrap(), 5 * WAD);
        assert_eq!(e.total_debt(), 0);
        assert_eq!(e.close(1).unwrap(), 10 * WAD);
        assert_eq!(e.vault(1), None);
    }

    #[test]
    fn liquidation_moves_debt_into_the_pool() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 60 * WAD, P).unwrap();
        assert_eq!(e.liquidate(1, P), Err(Error::NotLiquidatable));
        e.deposit_stability(1, 60 * WAD).unwrap();
        let liq = e.liquidate(1, 7 * WAD / 10).unwrap();
        assert_eq!(liq.debt_repaid, 60 * WAD);
        assert_eq!(e.total_debt(), 0);
        assert_eq!(e.pool().stable, 0);
        assert_eq!(e.pool().collateral, liq.collateral_seized);
        assert_eq!(e.vault(1).unwrap().debt, 0);
        assert_accounting(&e);
    }

    #[test]
    fn liquidation_is_partial_when_the_pool_is_small() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 60 * WAD, P).unwrap();
        e.deposit_stability(1, 30 * WAD).unwrap();
        let liq = e.liquidate(1, 7 * WAD / 10).unwrap();
        assert_eq!(liq.debt_repaid, 30 * WAD);
        assert_eq!(e.vault(1).unwrap().debt, 30 * WAD);
        assert_eq!(e.pool().stable, 0);
        assert_accounting(&e);
    }

    #[test]
    fn price_crash_caps_the_pool_payout() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 10 * WAD).unwrap();
        e.mint(1, 6 * WAD, P).unwrap();
        e.deposit_stability(1, 100 * WAD).unwrap();
        let liq = e.liquidate(1, WAD / 10).unwrap();
        assert!(liq.debt_repaid < 6 * WAD);
        assert!(liq.collateral_seized <= 10 * WAD);
        assert!(10 * WAD - liq.collateral_seized < 1_000);
        assert_accounting(&e);
    }

    #[test]
    fn redemption_takes_from_the_riskiest_vault_first() {
        let mut e = engine();
        e.open(1).unwrap();
        e.open(2).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 50 * WAD, P).unwrap();
        e.deposit(2, 100 * WAD).unwrap();
        e.mint(2, 60 * WAD, P).unwrap();
        let price = 8 * WAD / 10;
        let r = e.redeem(30 * WAD, price).unwrap();
        assert_eq!(r.stable_burned, 30 * WAD);
        assert_eq!(e.vault(2).unwrap().debt, 30 * WAD);
        assert_eq!(e.vault(1).unwrap().debt, 50 * WAD);
        let expected = mul_div(30 * WAD, WAD - Params::default().redemption_fee, price).unwrap();
        assert_eq!(r.collateral_out, expected);
        assert_accounting(&e);
    }

    #[test]
    fn redemption_without_debt_is_an_error() {
        let mut e = engine();
        assert_eq!(e.redeem(WAD, P), Err(Error::NothingToRedeem));
    }

    #[test]
    fn redemption_never_burns_more_than_the_collateral_is_worth() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 10 * WAD).unwrap();
        e.mint(1, 6 * WAD, P).unwrap();

        // A 90% crash leaves 10 collateral worth 1 DRIP against 6 DRIP of debt.
        let price = WAD / 10;
        let r = e.redeem(6 * WAD, price).unwrap();
        assert!(r.collateral_out > 9 * WAD);
        assert!(r.stable_burned < 2 * WAD, "burned {}", r.stable_burned);
        // Everything but dust is paid out; the debt that the crash left
        // unbacked stays on the vault.
        assert_eq!(r.collateral_out + e.vault(1).unwrap().collateral, 10 * WAD);
        assert!(e.vault(1).unwrap().collateral < 1_000);
        assert!(e.vault(1).unwrap().debt > 0);
        assert_accounting(&e);
    }

    #[test]
    fn redemption_handles_collateral_that_overflows_the_quotient() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 3 * WAD).unwrap();
        e.mint(1, 2 * WAD, P).unwrap();
        e.open(2).unwrap();
        // Nearly the whole u128 range: the affordability quotient overflows,
        // yet the vault can obviously cover any u128 debt.
        e.deposit(2, u128::MAX - 3 * WAD).unwrap();
        e.mint(2, WAD, P).unwrap();

        let r = e.redeem(3 * WAD, P).unwrap();
        assert_eq!(r.stable_burned, 3 * WAD);
        assert_eq!(e.total_debt(), 0);
        assert_accounting(&e);
    }

    #[test]
    fn full_mul_matches_known_products() {
        assert_eq!(full_mul(u128::MAX, u128::MAX), (u128::MAX - 1, 1));
        assert_eq!(full_mul(1 << 127, 1 << 127), (1 << 126, 0));
        assert_eq!(full_mul(3, 5), (0, 15));
    }

    fn assert_pool_accounting(engine: &StableEngine) {
        let (stable, collateral) = engine
            .depositors
            .values()
            .fold((0u128, 0u128), |(stable, collateral), share| {
                (stable + share.stable, collateral + share.collateral)
            });
        assert_eq!(stable, engine.pool.stable);
        assert_eq!(collateral, engine.pool.collateral);
    }

    #[test]
    fn pool_shares_track_deposits_and_withdrawals() {
        let mut e = engine();
        e.deposit_stability(1, 100 * WAD).unwrap();
        e.deposit_stability(2, 50 * WAD).unwrap();
        assert_eq!(e.pool_share(1).unwrap().stable, 100 * WAD);
        assert_eq!(e.pool().stable, 150 * WAD);

        e.withdraw_stability(1, 40 * WAD).unwrap();
        assert_eq!(e.pool_share(1).unwrap().stable, 60 * WAD);
        assert_eq!(e.pool().stable, 110 * WAD);
        assert_eq!(
            e.withdraw_stability(1, 61 * WAD),
            Err(Error::InsufficientPool)
        );
        assert_eq!(e.withdraw_stability(3, WAD), Err(Error::UnknownDepositor));
        assert_eq!(e.withdraw_stability(2, 50 * WAD), Ok(()));
        assert_eq!(e.pool_share(2), None);
        assert_pool_accounting(&e);
    }

    #[test]
    fn liquidation_burns_and_credits_depositors_pro_rata() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 60 * WAD, P).unwrap();
        e.deposit_stability(10, 90 * WAD).unwrap();
        e.deposit_stability(20, 10 * WAD).unwrap();

        let liq = e.liquidate(1, 7 * WAD / 10).unwrap();
        assert_pool_accounting(&e);
        let a = e.pool_share(10).unwrap();
        let b = e.pool_share(20).unwrap();
        assert_eq!(a.stable + b.stable, 40 * WAD);

        // The first holder in BTreeMap order takes the floor, the last the rest.
        let first_burn = mul_div(liq.debt_repaid, 90 * WAD, 100 * WAD).unwrap();
        assert_eq!(90 * WAD - a.stable, first_burn);
        assert_eq!(10 * WAD - b.stable, liq.debt_repaid - first_burn);
        assert_eq!(a.collateral + b.collateral, liq.collateral_seized);
    }

    #[test]
    fn liquidation_rounding_is_exact_for_dust_stakes() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 60 * WAD, P).unwrap();
        e.deposit_stability(1, 1).unwrap();
        e.deposit_stability(2, 1).unwrap();
        e.deposit_stability(3, 100).unwrap();

        let liq = e.liquidate(1, 7 * WAD / 10).unwrap();
        // The tiny pool is fully burned: 102 wei of debt for 160 wei of
        // collateral, which is what the price makes it worth.
        assert_eq!((liq.debt_repaid, liq.collateral_seized), (102, 160));
        assert_pool_accounting(&e);
        // Floors go to the first holders in BTreeMap order; the last holder
        // with a stake absorbs every remainder wei.
        assert_eq!(
            e.pool_share(1).unwrap(),
            PoolShare {
                stable: 0,
                collateral: 1
            }
        );
        assert_eq!(
            e.pool_share(2).unwrap(),
            PoolShare {
                stable: 0,
                collateral: 1
            }
        );
        assert_eq!(
            e.pool_share(3).unwrap(),
            PoolShare {
                stable: 0,
                collateral: 158
            }
        );
        assert_eq!(
            e.pool(),
            Pool {
                stable: 0,
                collateral: 160
            }
        );
    }

    #[test]
    fn pool_collateral_can_be_claimed() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        e.mint(1, 60 * WAD, P).unwrap();
        e.deposit_stability(10, 30 * WAD).unwrap();
        e.deposit_stability(20, 30 * WAD).unwrap();
        assert_eq!(e.claim_collateral(10), Err(Error::NothingToClaim));

        e.liquidate(1, 7 * WAD / 10).unwrap();
        let a = e.pool_share(10).unwrap();
        let b = e.pool_share(20).unwrap();
        assert_eq!(e.claim_collateral(10), Ok(a.collateral));
        assert_eq!(e.pool().collateral, b.collateral);
        assert_eq!(e.pool_share(10), None);
        assert_pool_accounting(&e);
    }

    #[test]
    fn deposit_overflow_leaves_state_unchanged() {
        let mut e = engine();
        e.open(1).unwrap();
        e.open(2).unwrap();
        e.deposit(1, u128::MAX - 10).unwrap();
        e.deposit(2, 10).unwrap();
        let before = e.vault(2).unwrap();
        assert_eq!(e.deposit(2, 1), Err(Error::Overflow));
        assert_eq!(e.vault(2).unwrap(), before);
        assert_accounting(&e);
    }

    #[test]
    fn mint_overflow_leaves_state_unchanged() {
        let mut e = engine();
        e.open(1).unwrap();
        e.open(2).unwrap();
        let half = u128::MAX / 2;
        let price = 2 * WAD;
        e.deposit(1, half).unwrap();
        e.mint(1, half, price).unwrap();
        e.deposit(2, half).unwrap();
        let before = e.vault(2).unwrap();
        assert_eq!(e.mint(2, half + 2, price), Err(Error::Overflow));
        assert_eq!(e.vault(2).unwrap(), before);
        assert_accounting(&e);
    }

    #[test]
    fn liquidation_overflow_leaves_state_unchanged() {
        let mut e = engine();
        e.open(1).unwrap();
        e.deposit(1, 10 * WAD).unwrap();
        e.mint(1, 6 * WAD, P).unwrap();
        e.deposit_stability(1, 100 * WAD).unwrap();
        // White-box setup: only a near-full aggregate can overflow.
        e.pool.collateral = u128::MAX - 1;
        e.depositors.get_mut(&1).unwrap().collateral = u128::MAX - 1;

        let before = e.vault(1).unwrap();
        assert_eq!(e.liquidate(1, WAD / 10), Err(Error::Overflow));
        assert_eq!(e.vault(1).unwrap(), before);
        assert_eq!(e.pool().stable, 100 * WAD);
        assert_eq!(e.pool().collateral, u128::MAX - 1);
        assert_accounting(&e);
    }

    use drypt_asset::{Approval, Policy};
    use drypt_governance::Proposal;

    const GOVERNING_SEEDS: [[u8; 32]; 4] = [[1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]];

    fn governing_policy() -> Policy {
        Policy::new(
            GOVERNING_SEEDS
                .map(|seed| drypt_asset::issuer_key(&drypt_crypto::dsa_verifying_key(&seed))),
        )
        .expect("policy")
    }

    /// A registry governing every risk parameter, seeded from the defaults.
    fn governed() -> Governance {
        let mut governance = Governance::new();
        for (name, value) in Params::default().entries() {
            governance
                .register(parameter_id(name), governing_policy(), value)
                .expect("register");
        }
        governance
    }

    /// A proposal to set `name` to `value` at `activate`, signed by a quorum.
    fn governed_change(name: &str, value: u128, activate: u64) -> Proposal {
        let parameter = parameter_id(name);
        let message = Proposal::message(&parameter, value, activate);
        let mut approvals: Vec<Approval> = GOVERNING_SEEDS[..3]
            .iter()
            .map(|seed| Approval::sign(seed, &message))
            .collect();
        approvals.sort_by_key(Approval::commitment);
        Proposal {
            parameter,
            value,
            activate_height: activate,
            approvals,
        }
    }

    #[test]
    fn a_governed_change_reaches_the_engine_only_when_activated() {
        let mut governance = governed();
        let mut engine = StableEngine::from_governance(&governance).expect("engine");
        assert_eq!(engine.params(), Params::default());

        let value = 10 * WAD;
        let activate = 20;
        governance
            .propose(governed_change("stable.max_price", value, activate), 1)
            .expect("proposal");
        // Proposed is not in force: the registry still yields the old bound.
        assert_eq!(
            Params::from_governance(&governance).expect("params").max_price,
            u128::MAX
        );

        assert_eq!(
            governance.activate(activate),
            vec![(parameter_id("stable.max_price"), value)]
        );
        engine
            .govern(Params::from_governance(&governance).expect("params"))
            .expect("govern");
        assert_eq!(engine.params().max_price, value);
    }

    #[test]
    fn a_registry_that_does_not_govern_every_parameter_is_refused() {
        let mut governance = Governance::new();
        governance
            .register(parameter_id("stable.max_price"), governing_policy(), 1)
            .expect("register");
        assert_eq!(
            Params::from_governance(&governance),
            Err(Error::UngovernedParameter("stable.min_collateral_ratio"))
        );
    }

    #[test]
    fn governance_cannot_make_the_parameters_unsafe() {
        let mut governance = governed();
        let min = Params::default().min_collateral_ratio;
        governance
            .propose(governed_change("stable.liquidation_ratio", min, 10), 1)
            .expect("proposal");
        governance.activate(10);
        assert_eq!(
            Params::from_governance(&governance),
            Err(Error::InvalidParams)
        );
    }

    #[test]
    fn an_engine_keeps_its_parameters_when_a_governed_set_is_unsafe() {
        let mut engine = StableEngine::new(Params::default()).expect("engine");
        let unsafe_params = Params {
            liquidation_ratio: Params::default().min_collateral_ratio,
            ..Params::default()
        };
        assert_eq!(engine.govern(unsafe_params), Err(Error::InvalidParams));
        assert_eq!(engine.params(), Params::default());
    }

    #[test]
    fn params_reject_a_price_above_the_bound() {
        let params = Params {
            max_price: 2 * WAD,
            ..Params::default()
        };
        let mut e = StableEngine::new(params).unwrap();
        e.open(1).unwrap();
        e.deposit(1, 100 * WAD).unwrap();
        assert_eq!(e.mint(1, WAD, 3 * WAD), Err(Error::InvalidPrice));
        assert_eq!(e.health(1, 3 * WAD), Err(Error::InvalidPrice));
        e.mint(1, WAD, 2 * WAD).unwrap();

        assert_eq!(
            StableEngine::new(Params {
                max_price: 0,
                ..Params::default()
            })
            .unwrap_err(),
            Error::InvalidParams
        );
    }

    /// Deterministic xorshift: no dependency, and any failure is reproducible
    /// from the seed.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }

        fn u128(&mut self) -> u128 {
            ((self.next() as u128) << 64) | self.next() as u128
        }
    }

    /// Schoolbook 128x128 -> 256-bit product over 32-bit limbs: an
    /// implementation-independent reference for `full_mul`.
    fn reference_full_mul(a: u128, b: u128) -> (u128, u128) {
        const LIMB: u64 = u32::MAX as u64;
        let mut limbs = [0u64; 8];
        for i in 0..4 {
            let ai = ((a >> (32 * i)) & LIMB as u128) as u64;
            for j in 0..4 {
                let bj = ((b >> (32 * j)) & LIMB as u128) as u64;
                let mut k = i + j;
                let mut carry = ai * bj;
                while carry != 0 {
                    assert!(k < limbs.len(), "product does not fit in 256 bits");
                    let sum = limbs[k] + (carry & LIMB);
                    limbs[k] = sum & LIMB;
                    carry = (carry >> 32) + (sum >> 32);
                    k += 1;
                }
            }
        }
        let word = |i: usize| limbs[i] as u128;
        (
            word(4) | word(5) << 32 | word(6) << 64 | word(7) << 96,
            word(0) | word(1) << 32 | word(2) << 64 | word(3) << 96,
        )
    }

    #[test]
    fn mul_div_matches_a_limb_reference() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut values = vec![
            0,
            1,
            2,
            3,
            u128::from(u64::MAX),
            1 << 64,
            (1 << 64) + 1,
            1 << 127,
            WAD,
            u128::MAX - 1,
            u128::MAX,
        ];
        for _ in 0..48 {
            values.push(rng.u128());
        }

        for &a in &values {
            for &b in &values {
                assert_eq!(full_mul(a, b), reference_full_mul(a, b), "{a} * {b}");
            }
        }

        // `div_rem_256` is checked against the definition of division using
        // the (independently verified) product: q * d + r == a * b, r < d.
        for &a in &values {
            for &b in &values {
                let (hi, lo) = full_mul(a, b);
                for &d in &values {
                    match div_rem_256(hi, lo, d) {
                        Some((q, r)) => {
                            assert!(d != 0);
                            assert!(r < d);
                            assert_eq!(Some(q), mul_div(a, b, d));
                            let (qh, ql) = full_mul(q, d);
                            let (sum, carry) = ql.overflowing_add(r);
                            assert_eq!((qh + carry as u128, sum), (hi, lo));
                        }
                        // The quotient is at least 2^128 exactly when the
                        // high word reaches the divisor.
                        None => assert!(d == 0 || hi >= d, "{a} * {b} / {d}"),
                    }
                    if d != 0 && hi < d {
                        assert!(div_rem_256(hi, lo, d).is_some());
                    }
                }
            }
        }
    }

    type Snapshot = (
        BTreeMap<u64, Vault>,
        Pool,
        BTreeMap<u64, PoolShare>,
        u128,
        u128,
    );

    fn snapshot(engine: &StableEngine) -> Snapshot {
        (
            engine.vaults.clone(),
            engine.pool,
            engine.depositors.clone(),
            engine.total_debt,
            engine.total_collateral,
        )
    }

    fn random_amount(rng: &mut Rng) -> u128 {
        match rng.below(4) {
            0 => rng.below(1_000) as u128,
            1 => rng.below(1_000) as u128 * WAD,
            2 => rng.below(100) as u128 * WAD / 3,
            _ => {
                let shift = rng.below(128) as u32;
                rng.u128() >> shift
            }
        }
    }

    fn random_price(rng: &mut Rng) -> u128 {
        match rng.below(8) {
            0 => 0,
            1 => 1,
            2 => WAD / 10,
            3 => 7 * WAD / 10,
            4 => WAD,
            5 => 13 * WAD / 10,
            6 => 5 * WAD,
            _ => u128::MAX,
        }
    }

    #[test]
    fn random_operations_preserve_invariants_and_failure_is_atomic() {
        let mut e = engine();
        let mut rng = Rng(0xDEAD_BEEF_CAFE_F00D);
        for step in 0..2_000 {
            let owner = rng.below(4);
            let amount = random_amount(&mut rng);
            let price = random_price(&mut rng);
            let op = rng.below(11);
            let before = snapshot(&e);
            let result: Result<u128, Error> = match op {
                0 => e.open(owner).map(|()| 0),
                1 => e.deposit(owner, amount).map(|()| 0),
                2 => e.withdraw(owner, amount, price).map(|()| 0),
                3 => e.mint(owner, amount, price).map(|()| 0),
                4 => e.repay(owner, amount),
                5 => e.close(owner),
                6 => e.deposit_stability(owner, amount).map(|()| 0),
                7 => e.withdraw_stability(owner, amount).map(|()| 0),
                8 => e.claim_collateral(owner),
                9 => {
                    let outcome = e.liquidate(owner, price);
                    if let Ok(liq) = outcome {
                        let vault = before.0.get(&owner).copied().unwrap_or_default();
                        // S4/S5: never more than the vault had, and the pool
                        // moves by exactly the repayment and the seizure.
                        assert!(liq.debt_repaid <= vault.debt);
                        assert!(liq.collateral_seized <= vault.collateral);
                        assert_eq!(e.pool().stable, before.1.stable - liq.debt_repaid);
                        assert_eq!(
                            e.pool().collateral,
                            before.1.collateral + liq.collateral_seized
                        );
                    }
                    outcome.map(|liq| liq.debt_repaid)
                }
                _ => {
                    let outcome = e.redeem(amount, price);
                    if let Ok(redemption) = outcome {
                        // S6: the collateral paid out is worth at most the
                        // stable burned; the fee stays with the system.
                        let value = mul_wad(redemption.collateral_out, price)
                            .expect("a redemption's collateral value fits");
                        assert!(value <= redemption.stable_burned);
                    }
                    outcome.map(|r| r.stable_burned)
                }
            };
            // S1 and S5: the aggregates are always exactly the sums, and the
            // pool is always the sum of its shares.
            assert_accounting(&e);
            assert_pool_accounting(&e);
            // F5 in general: a failed operation leaves the engine untouched.
            if result.is_err() {
                assert_eq!(
                    snapshot(&e),
                    before,
                    "step {step} (op {op}) mutated state on error"
                );
            }
            // S3: a successful mint or withdraw leaves a debt-holding vault at
            // or above the minimum ratio.
            if result.is_ok()
                && (op == 2 || op == 3)
                && e.vault(owner).is_some_and(|vault| vault.debt > 0)
            {
                assert!(
                    e.health(owner, price).unwrap() >= e.params().min_collateral_ratio,
                    "step {step} (op {op}) left the vault unhealthy"
                );
            }
        }
    }
}
