//! The Goldilocks field: `p = 2^64 - 2^32 + 1`.
//!
//! One 64-bit prime with 32 bits of two-adicity, so FFTs up to `2^32` points
//! fit in a `u64` and every product fits in a `u128`. This module is a
//! prototype: canonical values, correctness over speed.

use core::fmt;

/// The field modulus.
pub const P: u64 = 0xFFFF_FFFF_0000_0001;
/// A multiplicative generator of the field.
pub const GENERATOR: u64 = 7;

/// An element of the Goldilocks field, always reduced into `[0, P)`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct F(u64);

// Field arithmetic stays explicit (`a.mul(b)`, never `a * b`): in cryptographic
// code an overloaded operator hides reduction and cost.
#[allow(clippy::should_implement_trait)]
impl F {
    pub const ZERO: F = F(0);
    pub const ONE: F = F(1);

    pub const fn new(value: u64) -> Self {
        F(value % P)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    /// The largest power of two dividing `P - 1`.
    pub const TWO_ADICITY: u32 = 32;

    pub fn add(self, other: Self) -> Self {
        F(((self.0 as u128 + other.0 as u128) % P as u128) as u64)
    }

    pub fn sub(self, other: Self) -> Self {
        F(((self.0 as u128 + P as u128 - other.0 as u128) % P as u128) as u64)
    }

    pub fn mul(self, other: Self) -> Self {
        F(((self.0 as u128 * other.0 as u128) % P as u128) as u64)
    }

    pub fn neg(self) -> Self {
        F((P - self.0) % P)
    }

    pub fn pow(self, mut exponent: u64) -> Self {
        let mut base = self;
        let mut out = F::ONE;
        while exponent > 0 {
            if exponent & 1 == 1 {
                out = out.mul(base);
            }
            base = base.mul(base);
            exponent >>= 1;
        }
        out
    }

    pub fn inv(self) -> Self {
        assert!(self.0 != 0, "zero has no inverse");
        self.pow(P - 2)
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// A primitive `2^k`-th root of unity.
    pub fn root_of_unity(k: u32) -> Self {
        assert!(k <= Self::TWO_ADICITY, "no root of that order");
        F::new(GENERATOR).pow((P - 1) >> k)
    }
}

impl fmt::Debug for F {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "F({})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_is_canonical() {
        let a = F::new(P - 1);
        assert_eq!(a.add(F::ONE), F::ZERO);
        assert_eq!(F::ZERO.sub(F::ONE), a);
        assert_eq!(a.mul(a), F::ONE); // (-1)^2
        assert_eq!(F::new(2).mul(F::new(3)), F::new(6));
        assert_eq!(F::new(7).inv().mul(F::new(7)), F::ONE);
    }

    #[test]
    fn roots_of_unity_have_exact_order() {
        for k in 1..=12 {
            let root = F::root_of_unity(k);
            assert_eq!(root.pow(1 << k), F::ONE, "order divides 2^{k}");
            assert_ne!(root.pow(1 << (k - 1)), F::ONE, "order is not smaller");
        }
    }

    #[test]
    fn powers_sum_to_zero() {
        // 1 + w + ... + w^{n-1} = 0 for a primitive n-th root w, n > 1.
        let n = 16u64;
        let w = F::root_of_unity(4);
        let mut sum = F::ZERO;
        let mut term = F::ONE;
        for _ in 0..n {
            sum = sum.add(term);
            term = term.mul(w);
        }
        assert_eq!(sum, F::ZERO);
    }
}
