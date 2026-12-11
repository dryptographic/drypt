//! Radix-2 FFT over the Goldilocks field.
//!
//! Evaluations are always in natural (index) order on the subgroup generated
//! by [`F::root_of_unity`] of the matching order; the transform does the
//! bit-reversal permutation internally.

use crate::field::F;

/// In-place NTT of a power-of-two length slice.
pub fn ntt(values: &mut [F], inverse: bool) {
    let n = values.len();
    assert!(n.is_power_of_two(), "FFT length must be a power of two");
    if n == 1 {
        return;
    }
    let k = n.trailing_zeros();
    let root = if inverse {
        F::root_of_unity(k).inv()
    } else {
        F::root_of_unity(k)
    };

    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - k);
        if i < j {
            values.swap(i, j);
        }
    }

    let mut len = 2;
    while len <= n {
        let step = root.pow((n / len) as u64);
        for start in (0..n).step_by(len) {
            let mut twiddle = F::ONE;
            for j in 0..len / 2 {
                let even = values[start + j];
                let odd = values[start + j + len / 2].mul(twiddle);
                values[start + j] = even.add(odd);
                values[start + j + len / 2] = even.sub(odd);
                twiddle = twiddle.mul(step);
            }
        }
        len <<= 1;
    }

    if inverse {
        let n_inv = F::new(n as u64).inv();
        for value in values.iter_mut() {
            *value = value.mul(n_inv);
        }
    }
}

/// Low-degree extension: interpret `evals` as a polynomial of degree
/// `< evals.len()` and evaluate it on the subgroup of `size` points.
pub fn lde(evals: &[F], size: usize) -> Vec<F> {
    lde_coset(evals, size, F::ONE)
}

/// Low-degree extension onto the coset `coset * <size-th root of unity>`.
///
/// A coset keeps the evaluation points off the trace domain, which is what
/// lets a STARK divide by the vanishing polynomial without hitting 0/0.
pub fn lde_coset(evals: &[F], size: usize, coset: F) -> Vec<F> {
    let n = evals.len();
    assert!(n.is_power_of_two(), "trace length must be a power of two");
    assert!(
        size.is_power_of_two() && size >= n,
        "extension must be a larger power of two"
    );
    let mut coefficients = evals.to_vec();
    ntt(&mut coefficients, true);
    let mut shift = F::ONE;
    for coefficient in coefficients.iter_mut() {
        *coefficient = coefficient.mul(shift);
        shift = shift.mul(coset);
    }
    coefficients.resize(size, F::ZERO);
    ntt(&mut coefficients, false);
    coefficients
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for n in [1, 2, 16, 256] {
            let values: Vec<F> = (0..n).map(|i| F::new(i as u64 * 7 + 3)).collect();
            let mut transformed = values.clone();
            ntt(&mut transformed, false);
            ntt(&mut transformed, true);
            assert_eq!(transformed, values);
        }
    }

    #[test]
    fn evaluates_a_known_polynomial() {
        // p(x) = 1 + 2x + 3x^2, given by its evaluations on 4 points, must
        // agree with direct evaluation on the 16-point extension.
        let n = 4;
        let w = F::root_of_unity(2);
        let coefficients = [F::new(1), F::new(2), F::new(3), F::ZERO];
        let evals: Vec<F> = (0..n)
            .map(|i| {
                let x = w.pow(i as u64);
                coefficients[0]
                    .add(coefficients[1].mul(x))
                    .add(coefficients[2].mul(x).mul(x))
            })
            .collect();
        let extended = lde(&evals, 16);
        let big = F::root_of_unity(4);
        for (i, value) in extended.iter().enumerate() {
            let x = big.pow(i as u64);
            let expected = coefficients[0]
                .add(coefficients[1].mul(x))
                .add(coefficients[2].mul(x).mul(x));
            assert_eq!(*value, expected);
        }
    }
}
