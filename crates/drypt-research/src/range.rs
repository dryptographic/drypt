//! Range proof plus amount conservation for a shielded transfer.
//!
//! The statement: given public coefficients `a` and a public total `P`, prove
//! knowledge of bits `b` with `sum(a_i * b_i) = P`. For a transfer the inputs
//! contribute their amount bits with `+` coefficients and the outputs with
//! `-`, and `P = sum(C_in) - sum(C_out) - (sum(r_in) - sum(r_out))` where
//! `C = sum(a_i b_i) + r` is a linearly homomorphic (Ajtai-style) commitment to
//! the amount bits with blinding `r`. The blinding difference is revealed by
//! the spender; it is uniform and independent of the amounts.
//!
//! Since each amount is a non-negative integer and every sum stays far below
//! the modulus, `sum(a_i b_i) = P` over the field implies conservation over the
//! integers - provided every `b_i` really is a bit, which is what the circuit
//! enforces.
//!
//! The proof is a STARK: an execution trace of `N` rows holds the bits and a
//! running accumulator, the constraints are quotiented by the vanishing
//! polynomials, and [`crate::fri`] proves the quotient is low degree. This is
//! a prototype: no zero-knowledge masking, fixed parameters, not audited.

use drypt_crypto::hash_parts;
use drypt_ledger::Node;

use crate::fft::lde_coset;
use crate::field::F;
use crate::fri::{self, FriProof};
use crate::merkle::{self, MerkleTree};

const DOMAIN_CHALLENGE: &[u8] = b"drypt/research/range/challenge/v0";
/// The coset the trace is extended onto, so evaluation never lands on the
/// trace domain where the vanishing polynomial is zero.
const COSET: u64 = 7;
/// Rows of the evaluation domain per trace row (blowup factor).
const BLOWUP: usize = 8;
/// Queries for the trace openings and, independently, for FRI.
const QUERIES: usize = 16;

/// The public statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// One coefficient per witnessed bit: positive for inputs, negative for
    /// outputs.
    pub coefficients: Vec<F>,
    /// The public total the bits must sum to.
    pub total: F,
}

impl Statement {
    pub fn rows(&self) -> usize {
        self.coefficients.len()
    }

    /// The trace length: the smallest power of two strictly greater than the
    /// number of bits (the accumulator needs one row past the last bit).
    pub fn trace_len(&self) -> usize {
        (self.rows() + 1).next_power_of_two()
    }

    pub fn domain_len(&self) -> usize {
        self.trace_len() * BLOWUP
    }
}

/// The private witness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    /// One bit per coefficient.
    pub bits: Vec<bool>,
}

/// The trace openings at one queried position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceOpening {
    pub bit: F,
    pub acc: F,
    pub bit_next: F,
    pub acc_next: F,
    pub path: Vec<Node>,
    pub path_next: Vec<Node>,
}

/// A STARK proof of the statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeProof {
    pub trace_root: Node,
    pub comp_root: Node,
    pub trace: Vec<TraceOpening>,
    pub comp: Vec<(F, Vec<Node>)>,
    pub fri: FriProof,
}

fn field_leaf(bit: F, acc: F) -> Node {
    merkle::leaf(&[&bit.value().to_le_bytes(), &acc.value().to_le_bytes()])
}

fn commit_trace(bits: &[F], accs: &[F]) -> MerkleTree {
    MerkleTree::new(
        bits.iter()
            .zip(accs)
            .map(|(&bit, &acc)| field_leaf(bit, acc))
            .collect(),
    )
}

fn challenge(transcript: Node, label: &[u8], round: usize) -> Node {
    hash_parts(
        DOMAIN_CHALLENGE,
        &[&transcript, label, &(round as u64).to_le_bytes()],
    )
}

fn challenge_field(transcript: Node, label: &[u8], round: usize) -> F {
    let digest = challenge(transcript, label, round);
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    F::new(u64::from_le_bytes(bytes))
}

fn challenge_index(transcript: Node, round: usize, size: usize) -> usize {
    let digest = challenge(transcript, b"query", round);
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    (u64::from_le_bytes(bytes) as usize) & (size - 1)
}

/// The four constraint weights, derived from the trace commitment.
fn weights(trace_root: Node) -> [F; 4] {
    [
        challenge_field(trace_root, b"lambda", 0),
        challenge_field(trace_root, b"lambda", 1),
        challenge_field(trace_root, b"lambda", 2),
        challenge_field(trace_root, b"lambda", 3),
    ]
}

/// Evaluates the composed quotient at one point `x` of the extension domain.
#[allow(clippy::too_many_arguments)]
fn composed(
    weights: &[F; 4],
    bit: F,
    acc: F,
    acc_next: F,
    coefficient: F,
    x: F,
    rows: usize,
    total: F,
) -> F {
    let n = rows as u64;
    let last = F::root_of_unity(n.trailing_zeros()).pow(n - 1);
    let vanishing = x.pow(n).sub(F::ONE);
    let bit_constraint = bit.mul(bit.sub(F::ONE));
    // The transition holds on every row but the last: the accumulator wraps
    // there, so it is multiplied by (x - last) before dividing.
    let transition = acc_next.sub(acc).sub(coefficient.mul(bit)).mul(x.sub(last));
    let first = weights[0]
        .mul(bit_constraint)
        .add(weights[1].mul(transition))
        .mul(vanishing.inv());
    let boundary_start = weights[2].mul(acc).mul(x.sub(F::ONE).inv());
    let boundary_end = weights[3].mul(acc.sub(total)).mul(x.sub(last).inv());
    first.add(boundary_start).add(boundary_end)
}

/// The wire size of the proof in bytes.
pub fn encoded_len(proof: &RangeProof) -> usize {
    let mut bytes = 32 + 32;
    for opening in &proof.trace {
        bytes += 4 * 8 + 32 * (opening.path.len() + opening.path_next.len());
    }
    for (_, path) in &proof.comp {
        bytes += 8 + 32 * path.len();
    }
    bytes += 32 * proof.fri.roots.len();
    bytes += 8 * proof.fri.final_layer.len();
    for query in &proof.fri.queries {
        for opening in query {
            bytes += 2 * 8 + 32 * (opening.path_a.len() + opening.path_b.len());
        }
    }
    bytes
}

/// Proves the statement for the witness.
pub fn prove(statement: &Statement, witness: &Witness) -> RangeProof {
    let rows = statement.rows();
    let n = statement.trace_len();
    let l = statement.domain_len();
    assert_eq!(witness.bits.len(), rows, "one bit per coefficient");
    assert!(
        statement
            .coefficients
            .iter()
            .zip(&witness.bits)
            .fold(F::ZERO, |sum, (&a, &b)| sum.add(a.mul(F::new(b as u64))))
            == statement.total,
        "the witness does not satisfy the statement"
    );

    // Execution trace: bits, running accumulator, public coefficients.
    let mut bits = vec![F::ZERO; n];
    let mut accs = vec![F::ZERO; n];
    let mut coefficients = vec![F::ZERO; n];
    let mut running = F::ZERO;
    for row in 0..n {
        bits[row] = if row < rows {
            F::new(witness.bits[row] as u64)
        } else {
            F::ZERO
        };
        coefficients[row] = if row < rows {
            statement.coefficients[row]
        } else {
            F::ZERO
        };
        accs[row] = running;
        running = running.add(coefficients[row].mul(bits[row]));
    }
    debug_assert_eq!(accs[n - 1], statement.total);

    let coset = F::new(COSET);
    let bits_lde = lde_coset(&bits, l, coset);
    let accs_lde = lde_coset(&accs, l, coset);
    let coefficients_lde = lde_coset(&coefficients, l, coset);

    let trace = commit_trace(&bits_lde, &accs_lde);
    let trace_root = trace.root();
    let weights = weights(trace_root);

    let composition: Vec<F> = (0..l)
        .map(|j| {
            let x = coset.mul(F::root_of_unity(l.trailing_zeros()).pow(j as u64));
            composed(
                &weights,
                bits_lde[j],
                accs_lde[j],
                accs_lde[(j + BLOWUP) % l],
                coefficients_lde[j],
                x,
                n,
                statement.total,
            )
        })
        .collect();
    let comp = MerkleTree::new(
        composition
            .iter()
            .map(|&v| merkle::leaf(&[&v.value().to_le_bytes()]))
            .collect(),
    );
    let comp_root = comp.root();

    let trace_indices: Vec<usize> = (0..QUERIES)
        .map(|q| challenge_index(comp_root, q, l))
        .collect();
    let trace_openings: Vec<TraceOpening> = trace_indices
        .iter()
        .map(|&j| TraceOpening {
            bit: bits_lde[j],
            acc: accs_lde[j],
            bit_next: bits_lde[(j + BLOWUP) % l],
            acc_next: accs_lde[(j + BLOWUP) % l],
            path: trace.open(j),
            path_next: trace.open((j + BLOWUP) % l),
        })
        .collect();
    let comp_openings: Vec<(F, Vec<Node>)> = trace_indices
        .iter()
        .map(|&j| (composition[j], comp.open(j)))
        .collect();

    let (_, fri) = fri::prove(&composition, BLOWUP, QUERIES);
    RangeProof {
        trace_root,
        comp_root,
        trace: trace_openings,
        comp: comp_openings,
        fri,
    }
}

/// Checks the proof against the statement.
pub fn verify(statement: &Statement, proof: &RangeProof) -> bool {
    let rows = statement.rows();
    let n = statement.trace_len();
    let l = statement.domain_len();
    if proof.trace.len() != QUERIES || proof.comp.len() != QUERIES {
        return false;
    }

    let mut coefficients = vec![F::ZERO; n];
    coefficients[..rows].copy_from_slice(&statement.coefficients);
    let coset = F::new(COSET);
    let coefficients_lde = lde_coset(&coefficients, l, coset);
    let weights = weights(proof.trace_root);

    let trace_indices: Vec<usize> = (0..QUERIES)
        .map(|q| challenge_index(proof.comp_root, q, l))
        .collect();
    for (query, &j) in trace_indices.iter().enumerate() {
        let opening = &proof.trace[query];
        if !merkle::verify(
            proof.trace_root,
            j,
            field_leaf(opening.bit, opening.acc),
            &opening.path,
        ) || !merkle::verify(
            proof.trace_root,
            (j + BLOWUP) % l,
            field_leaf(opening.bit_next, opening.acc_next),
            &opening.path_next,
        ) {
            return false;
        }
        let (value, path) = &proof.comp[query];
        if !merkle::verify(
            proof.comp_root,
            j,
            merkle::leaf(&[&value.value().to_le_bytes()]),
            path,
        ) {
            return false;
        }
        let x = coset.mul(F::root_of_unity(l.trailing_zeros()).pow(j as u64));
        let expected = composed(
            &weights,
            opening.bit,
            opening.acc,
            opening.acc_next,
            coefficients_lde[j],
            x,
            n,
            statement.total,
        );
        if expected != *value {
            return false;
        }
    }

    fri::verify(proof.comp_root, l, BLOWUP, QUERIES, &proof.fri)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A transfer: inputs contribute `+2^i`, outputs `-2^i`, over `width` bits.
    fn transfer(inputs: &[u64], outputs: &[u64], width: usize) -> (Statement, Witness) {
        let mut coefficients = Vec::new();
        let mut bits = Vec::new();
        for amount in inputs {
            for i in 0..width {
                coefficients.push(F::new(1 << i));
                bits.push((amount >> i) & 1 == 1);
            }
        }
        for amount in outputs {
            for i in 0..width {
                coefficients.push(F::new(1 << i).neg());
                bits.push((amount >> i) & 1 == 1);
            }
        }
        // Conservation: the signed sum of the committed amounts is zero.
        (
            Statement {
                coefficients,
                total: F::ZERO,
            },
            Witness { bits },
        )
    }

    #[test]
    fn balanced_transfer_verifies() {
        let (statement, witness) = transfer(&[100, 50], &[120, 30], 8);
        let proof = prove(&statement, &witness);
        assert!(verify(&statement, &proof));
    }

    #[test]
    #[should_panic(expected = "does not satisfy")]
    fn unbalanced_transfer_cannot_be_proven() {
        let (statement, witness) = transfer(&[100, 50], &[120, 40], 8);
        let _ = prove(&statement, &witness);
    }

    #[test]
    fn proof_for_one_statement_does_not_verify_against_another() {
        let (statement, witness) = transfer(&[100, 50], &[120, 30], 8);
        let proof = prove(&statement, &witness);
        let mut other = statement.clone();
        other.total = F::ONE;
        assert!(!verify(&other, &proof));
    }

    #[test]
    fn tampered_proof_is_rejected() {
        let (statement, witness) = transfer(&[100, 50], &[120, 30], 8);
        let mut proof = prove(&statement, &witness);
        proof.comp[0].0 = proof.comp[0].0.add(F::ONE);
        assert!(!verify(&statement, &proof));

        let mut proof = prove(&statement, &witness);
        proof.fri.final_layer[0] = proof.fri.final_layer[0].add(F::ONE);
        assert!(!verify(&statement, &proof));
    }

    #[test]
    #[should_panic(expected = "does not satisfy")]
    fn prove_refuses_an_unsatisfying_witness() {
        let (mut statement, witness) = transfer(&[100, 50], &[120, 30], 8);
        statement.total = statement.total.add(F::ONE);
        let _ = prove(&statement, &witness);
    }

    #[test]
    fn measures_size_and_time() {
        // 64 bits per amount, two inputs and two outputs.
        let inputs = [0xDEAD_BEEFu64, 0x1234_5678];
        let sum = inputs[0] as u128 + inputs[1] as u128;
        let outputs = [0xAAAA_5555u64, (sum - 0xAAAA_5555) as u64];
        let (statement, witness) = transfer(&inputs, &outputs, 64);

        let start = Instant::now();
        let proof = prove(&statement, &witness);
        let prove_time = start.elapsed();
        let start = Instant::now();
        assert!(verify(&statement, &proof));
        let verify_time = start.elapsed();

        println!(
            "range+conservation · rows {} · domain {} · proof {} B · prove {:?} · verify {:?}",
            statement.rows(),
            statement.domain_len(),
            encoded_len(&proof),
            prove_time,
            verify_time
        );
    }
}
