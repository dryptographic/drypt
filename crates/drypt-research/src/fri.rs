//! A FRI low-degree proof over BLAKE3 Merkle commitments.
//!
//! FRI folds a committed function in half `d` times with a Fiat-Shamir
//! challenge per round, then checks that the final layer is the constant
//! polynomial: with a rate-`1/8` domain, a function far from the degree bound
//! survives the fold-and-query checks with probability that decays
//! exponentially in the query count. This is a prototype - it has no
//! zero-knowledge masking and its parameters are for measurement, not launch.

use drypt_crypto::hash_parts;
use drypt_ledger::Node;

use crate::field::F;
use crate::merkle::{self, MerkleTree};

const DOMAIN_TRANSCRIPT: &[u8] = b"drypt/research/fri/transcript/v0";

/// The evaluation of one layer at a folding pair `(x, -x)`, authenticated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerOpening {
    pub a: F,
    pub b: F,
    pub path_a: Vec<Node>,
    pub path_b: Vec<Node>,
}

/// A FRI proof for one committed function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriProof {
    /// Merkle roots of layers `1..d` (the final layer is sent in the clear).
    pub roots: Vec<Node>,
    /// One opening per query per folded layer.
    pub queries: Vec<Vec<LayerOpening>>,
    /// The last layer; it must be constant for the proof to be sound.
    pub final_layer: Vec<F>,
}

fn field_leaf(value: F) -> Node {
    merkle::leaf(&[&value.value().to_le_bytes()])
}

fn commit(values: &[F]) -> MerkleTree {
    MerkleTree::new(values.iter().map(|&v| field_leaf(v)).collect())
}

fn challenge(transcript: Node, label: &[u8], round: usize) -> Node {
    hash_parts(
        DOMAIN_TRANSCRIPT,
        &[&transcript, label, &(round as u64).to_le_bytes()],
    )
}

fn challenge_field(transcript: Node, round: usize) -> F {
    let digest = challenge(transcript, b"alpha", round);
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    F::new(u64::from_le_bytes(bytes))
}

fn challenge_index(transcript: Node, query: usize, size: usize) -> usize {
    let digest = challenge(transcript, b"query", query);
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    (u64::from_le_bytes(bytes) as usize) & (size - 1)
}

/// Folds `evals` (on a subgroup of size `n`) into evaluations on the
/// half-size subgroup: `f'(y) = even(y) + alpha * odd(y)` for `y = x^2`.
fn fold(evals: &[F], alpha: F) -> Vec<F> {
    let n = evals.len();
    let half = n / 2;
    let w = F::root_of_unity(n.trailing_zeros());
    let two_inv = F::new(2).inv();
    (0..half)
        .map(|i| {
            let x = w.pow(i as u64);
            let even = evals[i].add(evals[i + half]).mul(two_inv);
            let odd = evals[i].sub(evals[i + half]).mul(x.mul(F::new(2)).inv());
            even.add(alpha.mul(odd))
        })
        .collect()
}

/// Proves that `evals` is close to a polynomial of degree `< evals.len() /
/// final_size * something` - see the module docs. Returns the layer-0 root.
pub fn prove(evals: &[F], final_size: usize, queries: usize) -> (Node, FriProof) {
    let size = evals.len();
    assert!(size.is_power_of_two() && final_size.is_power_of_two());
    assert!(final_size < size, "nothing to fold");
    let rounds = (size / final_size).trailing_zeros() as usize;

    let mut layers: Vec<Vec<F>> = vec![evals.to_vec()];
    let mut trees: Vec<MerkleTree> = vec![commit(evals)];
    let mut alphas = Vec::with_capacity(rounds);
    let mut transcript = trees[0].root();
    for round in 0..rounds {
        let alpha = challenge_field(transcript, round);
        alphas.push(alpha);
        let folded = fold(layers.last().expect("non-empty"), alpha);
        if round + 1 < rounds {
            let tree = commit(&folded);
            transcript = tree.root();
            trees.push(tree);
        }
        layers.push(folded);
    }
    let final_layer = layers.last().expect("non-empty").clone();
    assert_eq!(final_layer.len(), final_size);

    let indices: Vec<usize> = (0..queries)
        .map(|q| challenge_index(transcript, q, size))
        .collect();
    let queries: Vec<Vec<LayerOpening>> = indices
        .iter()
        .map(|&start| {
            (0..rounds)
                .map(|round| {
                    let n = size >> round;
                    let i = start % (n / 2);
                    LayerOpening {
                        a: layers[round][i],
                        b: layers[round][i + n / 2],
                        path_a: trees[round].open(i),
                        path_b: trees[round].open(i + n / 2),
                    }
                })
                .collect()
        })
        .collect();

    (
        trees[0].root(),
        FriProof {
            roots: trees[1..].iter().map(MerkleTree::root).collect(),
            queries,
            final_layer,
        },
    )
}

/// Checks the proof that the function committed at `root` over `size` points
/// is close to a polynomial of degree `< size / final_size`.
// The round index drives three parallel arrays (roots, queries, alphas), so an
// indexed loop is clearer here than zipped iterators.
#[allow(clippy::needless_range_loop)]
pub fn verify(
    root: Node,
    size: usize,
    final_size: usize,
    queries: usize,
    proof: &FriProof,
) -> bool {
    if !size.is_power_of_two() || !final_size.is_power_of_two() || final_size >= size {
        return false;
    }
    let rounds = (size / final_size).trailing_zeros() as usize;
    if proof.roots.len() != rounds - 1
        || proof.final_layer.len() != final_size
        || proof.queries.len() != queries
    {
        return false;
    }
    // The final layer must be the constant polynomial.
    if proof.final_layer.iter().any(|&v| v != proof.final_layer[0]) {
        return false;
    }

    let mut transcript = root;
    let mut alphas = Vec::with_capacity(rounds);
    for round in 0..rounds {
        alphas.push(challenge_field(transcript, round));
        if round + 1 < rounds {
            transcript = proof.roots[round];
        }
    }

    for query in 0..queries {
        let start = challenge_index(transcript, query, size);
        // The folded value from the previous round, with its index in the
        // layer being checked. The opening pair is (i, i + n/2), so the
        // expected index is either `i` (the `a` value) or `i + n/2` (`b`).
        let mut expected: Option<(usize, F)> = None;
        for round in 0..rounds {
            let n = size >> round;
            let layer_root = if round == 0 {
                root
            } else {
                proof.roots[round - 1]
            };
            let opening = &proof.queries[query][round];
            let i = start % (n / 2);
            if !merkle::verify(layer_root, i, field_leaf(opening.a), &opening.path_a)
                || !merkle::verify(
                    layer_root,
                    i + n / 2,
                    field_leaf(opening.b),
                    &opening.path_b,
                )
            {
                return false;
            }
            if let Some((index, value)) = expected {
                let opened = if index == i {
                    opening.a
                } else if index == i + n / 2 {
                    opening.b
                } else {
                    return false;
                };
                if value != opened {
                    return false;
                }
            }
            let x = F::root_of_unity(n.trailing_zeros()).pow(i as u64);
            let even = opening.a.add(opening.b).mul(F::new(2).inv());
            let odd = opening.a.sub(opening.b).mul(x.mul(F::new(2)).inv());
            expected = Some((i, even.add(alphas[round].mul(odd))));
        }
        match expected {
            Some((index, value)) if value == proof.final_layer[index] => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polynomial_evals(size: usize) -> Vec<F> {
        // p(x) = 3x^2 + 2x + 1 on the size-point domain.
        let w = F::root_of_unity(size.trailing_zeros());
        (0..size)
            .map(|i| {
                let x = w.pow(i as u64);
                F::new(3).mul(x).mul(x).add(F::new(2).mul(x)).add(F::ONE)
            })
            .collect()
    }

    #[test]
    fn honest_low_degree_polynomial_verifies() {
        let evals = polynomial_evals(64);
        let (root, proof) = prove(&evals, 8, 12);
        assert!(verify(root, 64, 8, 12, &proof));
    }

    #[test]
    fn honest_proof_verifies_at_stark_sizes() {
        for size in [64usize, 512, 2048] {
            let w = F::root_of_unity(size.trailing_zeros());
            // A degree-3 polynomial: far below the `size / 8` bound.
            let evals: Vec<F> = (0..size)
                .map(|i| {
                    let x = w.pow(i as u64);
                    x.mul(x).mul(x).add(F::new(5).mul(x)).add(F::ONE)
                })
                .collect();
            let (root, proof) = prove(&evals, 8, 16);
            assert!(verify(root, size, 8, 16, &proof), "size {size} must verify");
        }
    }

    #[test]
    fn wrong_final_value_is_rejected() {
        let evals = polynomial_evals(64);
        let (root, mut proof) = prove(&evals, 8, 12);
        proof.final_layer[0] = proof.final_layer[0].add(F::ONE);
        assert!(!verify(root, 64, 8, 12, &proof));
    }

    #[test]
    fn tampered_opening_is_rejected() {
        let evals = polynomial_evals(64);
        let (root, mut proof) = prove(&evals, 8, 12);
        proof.queries[0][0].a = proof.queries[0][0].a.add(F::ONE);
        assert!(!verify(root, 64, 8, 12, &proof));
    }

    #[test]
    fn short_proof_is_rejected() {
        let evals = polynomial_evals(64);
        let (root, mut proof) = prove(&evals, 8, 12);
        proof.queries.pop();
        assert!(!verify(root, 64, 8, 12, &proof));
    }

    #[test]
    fn non_low_degree_function_is_rejected_with_high_probability() {
        // A function that is not a low-degree polynomial: alternating values
        // are degree `size - 1`-ish, far from degree < 8.
        let size = 64;
        let evals: Vec<F> = (0..size)
            .map(|i| if i % 2 == 0 { F::ONE } else { F::ZERO })
            .collect();
        assert_ne!(evals[0], evals[1]);
        let (root, proof) = prove(&evals, 8, 12);
        // Alternating values are the degree-32 polynomial (1 + x^32)/2, so the
        // fold is non-constant at the final layer and the verifier must reject.
        assert!(!verify(root, size, 8, 12, &proof));
    }
}
