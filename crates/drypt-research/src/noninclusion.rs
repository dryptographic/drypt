//! Non-inclusion for a sorted commitment set (invariant I3).
//!
//! The statement: `target` is not in the committed set. For a sorted set it
//! suffices to show two *adjacent* leaves `low < target < high` - the
//! verifier checks the two Merkle paths at consecutive indices, and the
//! arithmetic that both gaps are non-negative is delegated to
//! [`crate::range`], which proves each gap is a bounded integer.
//!
//! Values live in `[0, BOUND]`. Every value is below `2^32`, far under the
//! Goldilocks modulus, so field equality and integer equality agree. The set
//! must be committed *in sorted order* and should carry the sentinels `0` and
//! `BOUND`, so every absent target has a bracket; sortedness is a property of
//! how the set is built, not something two paths can prove. This is a
//! prototype: no zero-knowledge masking, fixed parameters, not audited.

use drypt_ledger::Node;

use crate::field::F;
use crate::merkle::{self, MerkleTree};
use crate::range::{self, RangeProof};

/// One past the largest representable value, and the upper sentinel.
pub const BOUND: u64 = 1 << 32;

/// Bits per gap: `2^32 - 1` is the largest gap, so 32 bits always suffice and
/// every coefficient sum stays far below the modulus.
const WIDTH: usize = 32;

/// A proof that `target` is absent from the committed sorted set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonInclusionProof {
    /// The leaf immediately below the target.
    pub low: u64,
    /// The leaf immediately above the target.
    pub high: u64,
    /// The index of `low`; `high` must be at `low_index + 1`.
    pub low_index: usize,
    pub low_path: Vec<Node>,
    pub high_path: Vec<Node>,
    /// `target - low - 1`, proven to be a 32-bit non-negative integer.
    pub low_gap: RangeProof,
    /// `high - target - 1`, proven to be a 32-bit non-negative integer.
    pub high_gap: RangeProof,
}

fn value_leaf(value: u64) -> Node {
    merkle::leaf(&[&value.to_le_bytes()])
}

fn gap_statement(gap: u64) -> range::Statement {
    range::Statement {
        coefficients: (0..WIDTH).map(|i| F::new(1 << i)).collect(),
        total: F::new(gap),
    }
}

fn gap_witness(gap: u64) -> range::Witness {
    range::Witness {
        bits: (0..WIDTH).map(|i| (gap >> i) & 1 == 1).collect(),
    }
}

fn gap_proof(gap: u64) -> RangeProof {
    range::prove(&gap_statement(gap), &gap_witness(gap))
}

/// Proves that `target` is absent from `sorted`, returning the set root and
/// the proof. `None` when the target is present or has no bracket (the set
/// should carry the `0` and `BOUND` sentinels).
///
/// Panics if `sorted` is not strictly increasing, not within `[0, BOUND]`, or
/// not a power-of-two length (the Merkle tree's shape).
pub fn prove(sorted: &[u64], target: u64) -> Option<(Node, NonInclusionProof)> {
    assert!(
        sorted.windows(2).all(|pair| pair[0] < pair[1]),
        "the set must be strictly increasing"
    );
    assert!(
        sorted.iter().all(|&value| value <= BOUND),
        "values live in [0, BOUND]"
    );
    assert!(sorted.len().is_power_of_two(), "power-of-two leaf count");
    let position = sorted.iter().position(|&value| value == target);
    if position.is_some() {
        return None;
    }
    let low_index = sorted.iter().take_while(|&&value| value < target).count();
    if low_index == 0 || low_index == sorted.len() {
        return None;
    }
    let low = sorted[low_index - 1];
    let high = sorted[low_index];
    // The bracket is strict by construction; the gaps are below 2^32.
    let low_gap = target - low - 1;
    let high_gap = high - target - 1;

    let tree = MerkleTree::new(sorted.iter().map(|&value| value_leaf(value)).collect());
    Some((
        tree.root(),
        NonInclusionProof {
            low,
            high,
            low_index: low_index - 1,
            low_path: tree.open(low_index - 1),
            high_path: tree.open(low_index),
            low_gap: gap_proof(low_gap),
            high_gap: gap_proof(high_gap),
        },
    ))
}

/// Checks the proof against the committed set root and the target.
///
/// This checks bracketing arithmetic and adjacency; it trusts that the
/// committed list is sorted, which is how the set is built.
pub fn verify(root: Node, target: u64, proof: &NonInclusionProof) -> bool {
    if target == 0 || target >= BOUND {
        return false;
    }
    if !(proof.low < target && target < proof.high && proof.high <= BOUND) {
        return false;
    }
    if !merkle::verify(root, proof.low_index, value_leaf(proof.low), &proof.low_path) {
        return false;
    }
    if !merkle::verify(
        root,
        proof.low_index + 1,
        value_leaf(proof.high),
        &proof.high_path,
    ) {
        return false;
    }
    range::verify(&gap_statement(target - proof.low - 1), &proof.low_gap)
        && range::verify(&gap_statement(proof.high - target - 1), &proof.high_gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight sorted leaves with both sentinels.
    fn set() -> Vec<u64> {
        vec![0, 10, 20, 40, 100, 500, 1_000, BOUND]
    }

    #[test]
    fn an_absent_value_verifies() {
        let (root, proof) = prove(&set(), 55).expect("55 is bracketed by 40 and 100");
        assert_eq!(proof.low, 40);
        assert_eq!(proof.high, 100);
        assert!(verify(root, 55, &proof));
    }

    #[test]
    fn sentinels_bracket_the_edges() {
        let (root, proof) = prove(&set(), 1).expect("1 is bracketed by the sentinels");
        assert_eq!((proof.low, proof.high), (0, 10));
        assert!(verify(root, 1, &proof));

        let (root, proof) = prove(&set(), BOUND - 1).expect("just under the upper sentinel");
        assert_eq!((proof.low, proof.high), (1_000, BOUND));
        assert!(verify(root, BOUND - 1, &proof));
    }

    #[test]
    fn a_present_value_has_no_proof() {
        for value in set() {
            assert!(prove(&set(), value).is_none(), "{value} is in the set");
        }
    }

    #[test]
    fn an_out_of_range_target_has_no_proof() {
        assert!(prove(&set(), 0).is_none());
        assert!(prove(&set(), BOUND).is_none());
        assert!(prove(&set(), BOUND + 5).is_none());
    }

    #[test]
    fn a_different_target_does_not_verify() {
        let (root, proof) = prove(&set(), 55).expect("bracketed");
        // 56 still lies in the bracket but the low-gap statement changes.
        assert!(!verify(root, 56, &proof));
        // 39 falls outside the bracket.
        assert!(!verify(root, 39, &proof));
    }

    #[test]
    fn a_forged_neighbor_is_rejected() {
        let (root, mut proof) = prove(&set(), 55).expect("bracketed");
        proof.low = 41;
        assert!(!verify(root, 55, &proof));
        // Restore, then move the adjacency off by one.
        let (root, mut proof) = prove(&set(), 55).expect("bracketed");
        proof.low_index += 1;
        assert!(!verify(root, 55, &proof));
        // Restore, then tamper with the range proof itself.
        let (root, mut proof) = prove(&set(), 55).expect("bracketed");
        proof.low_gap = gap_proof(0);
        assert!(!verify(root, 55, &proof));
    }
}
