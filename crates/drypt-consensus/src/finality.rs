//! Attestation-based finality.
//!
//! Fork choice alone can always be rewritten by a longer branch. Finality is
//! the opposite promise: once a quorum of the validator set has signed a
//! block, no honest node may switch away from it, even to a longer chain.
//!
//! An [`Attestation`] is one validator's signature over the chain id and a
//! block id: the same identity the producer seal uses, so finality speaks
//! about exactly the blocks the network already produces. A [`Certificate`]
//! is a set of distinct attestations for one block that reaches a strict
//! two-thirds quorum. [`Finality`] collects attestations and yields the
//! certificate the moment the quorum is met; [`crate::Chain`] then refuses to
//! reorg away from the finalized block.
//!
//! Attestation signatures are ML-DSA-65, so they are large (3.3 KiB each) and
//! expensive to verify: a certificate is trimmed to the quorum it needs, and a
//! tracker keeps at most one attestation per validator per block.
//!
//! A [`ValidatorSet`] carries its own commitment, the same root a block header
//! names, so a certificate says which set it was made under and cannot be
//! replayed against another. A validator that signs two different blocks at one
//! height is an [`Equivocation`]: the tracker keeps the evidence.

use std::collections::{BTreeMap, BTreeSet};

use drypt_crypto::{Blake3Hasher, dsa_sign, dsa_verify, dsa_verifying_key, hash_parts};
use drypt_ledger::Node;
use thiserror::Error;

use crate::BlockId;

/// Domain for the bytes a validator signs.
pub const DOMAIN_ATTESTATION: &[u8] = b"drypt/consensus/attestation/v0";
/// Number of distinct validators that form a quorum: strictly more than two
/// thirds of the set.
///
/// An empty set has no quorum that can ever be satisfied by a valid
/// attestation, because there is no key to verify against.
pub fn quorum(size: usize) -> usize {
    size.saturating_mul(2) / 3 + 1
}

/// The commitment of a validator's ML-DSA-65 verifying key.
///
/// One definition, in the ledger, because a replayed chain must derive the
/// same commitment a producer signed under (ADR 0021).
pub fn validator_commitment(verifying_key: &[u8]) -> Node {
    drypt_ledger::validator_commitment(&drypt_crypto::Blake3Hasher, verifying_key)
}

/// A validator set and its commitment: the same root a block header names
/// (`drypt_ledger::validators_root`).
///
/// Keys are held in commitment order, so one set has one root whatever order it
/// was built from, and a key repeated is one member, never two votes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatorSet {
    keys: Vec<Vec<u8>>,
    /// The commitment of each key, in the same order. Hashing a ~2 KB
    /// post-quantum key on every lookup was the per-attestation cost.
    commitments: Vec<Node>,
    root: Node,
}

impl ValidatorSet {
    pub fn new(keys: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let mut keyed: Vec<(Node, Vec<u8>)> = keys
            .into_iter()
            .map(|key| (validator_commitment(&key), key))
            .collect();
        keyed.sort_by_key(|(commitment, _)| *commitment);
        keyed.dedup_by_key(|(commitment, _)| *commitment);
        let commitments: BTreeSet<Node> = keyed.iter().map(|(commitment, _)| *commitment).collect();
        let root = drypt_ledger::validators_root(&Blake3Hasher, &commitments);
        let (commitments, keys) = keyed.into_iter().unzip();
        Self {
            keys,
            commitments,
            root,
        }
    }

    pub fn keys(&self) -> &[Vec<u8>] {
        &self.keys
    }

    /// The commitment the header carries for this set.
    pub fn root(&self) -> Node {
        self.root
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// How many attestations a certificate from this set needs.
    pub fn quorum(&self) -> usize {
        quorum(self.keys.len())
    }

    /// The verifying key behind `commitment`, if it is a member.
    fn key(&self, commitment: &Node) -> Option<&Vec<u8>> {
        // Commitments are sorted with the keys, so this is a binary search.
        self.commitments
            .binary_search(commitment)
            .ok()
            .map(|index| &self.keys[index])
    }
}

/// The identity of a network's genesis: its chain id and the validators that
/// may produce its first blocks.
///
/// A chain id is a name hashed from a string, so two networks can share one
/// while differing in authority. This digest commits to both, and a node
/// refuses to serve when the genesis it was configured for differs from the
/// one the network published. Keys are held in commitment order, so the digest
/// does not depend on the order they were configured in.
pub fn genesis_digest(chain_id: Node, validators: &ValidatorSet) -> Node {
    let mut parts: Vec<&[u8]> = vec![b"drypt-genesis-v1", &chain_id];
    parts.extend(validators.keys().iter().map(Vec::as_slice));
    hash_parts(b"drypt/genesis/v1", &parts)
}

/// One validator's signed statement that it has seen `block` at `height`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attestation {
    pub chain_id: Node,
    pub block: BlockId,
    pub height: u64,
    /// The commitment of the signing key.
    pub validator: Node,
    pub signature: Vec<u8>,
}

impl Attestation {
    /// The exact bytes a validator signs: the domain, the chain id and the
    /// block id. The height is bound because the block id commits to it.
    pub fn message(chain_id: &Node, block: &BlockId) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_ATTESTATION.len() + 64);
        out.extend_from_slice(DOMAIN_ATTESTATION);
        out.extend_from_slice(chain_id);
        out.extend_from_slice(block);
        out
    }

    /// Signs an attestation with a validator's ML-DSA-65 seed.
    pub fn sign(chain_id: Node, block: BlockId, height: u64, seed: &[u8; 32]) -> Self {
        let verifying_key = dsa_verifying_key(seed);
        Self {
            chain_id,
            block,
            height,
            validator: validator_commitment(&verifying_key),
            signature: dsa_sign(seed, &Self::message(&chain_id, &block)),
        }
    }

    /// Checks the chain id, the validator commitment and the signature.
    pub fn verify(&self, chain_id: &Node, verifying_key: &[u8]) -> bool {
        self.chain_id == *chain_id
            && self.validator == validator_commitment(verifying_key)
            && dsa_verify(
                verifying_key,
                &Self::message(&self.chain_id, &self.block),
                &self.signature,
            )
    }

    /// The canonical encoding: chain id, block id, height, validator
    /// commitment, then the length-prefixed signature. Every field is
    /// fixed-width or length-prefixed, so no two attestations share an
    /// encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FIXED + self.signature.len());
        out.extend_from_slice(&self.chain_id);
        out.extend_from_slice(&self.block);
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.validator);
        out.extend_from_slice(&(self.signature.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.signature);
        out
    }

    /// Decodes [`Self::encode`]. A truncated or over-long encoding is
    /// refused, never half-read: one attestation has exactly one encoding.
    pub fn decode(raw: &[u8]) -> Result<Self, AttestationError> {
        if raw.len() < FIXED {
            return Err(AttestationError::Truncated);
        }
        let chain_id: Node = raw[0..32]
            .try_into()
            .expect("slice of 32");
        let block: Node = raw[32..64]
            .try_into()
            .expect("slice of 32");
        let height = u64::from_le_bytes(raw[64..72].try_into().expect("slice of 8"));
        let validator: Node = raw[72..104]
            .try_into()
            .expect("slice of 32");
        let len = u32::from_le_bytes(raw[104..108].try_into().expect("slice of 4"));
        let len = usize::try_from(len).map_err(|_| AttestationError::Truncated)?;
        let end = FIXED.checked_add(len).ok_or(AttestationError::Truncated)?;
        if raw.len() < end {
            return Err(AttestationError::Truncated);
        }
        if raw.len() > end {
            return Err(AttestationError::Trailing);
        }
        Ok(Self {
            chain_id,
            block,
            height,
            validator,
            signature: raw[FIXED..end].to_vec(),
        })
    }
}

/// Bytes every attestation encoding carries before its signature.
const FIXED: usize = 32 + 32 + 8 + 32 + 4;

/// Why an attestation's bytes do not decode.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum AttestationError {
    #[error("an attestation is truncated")]
    Truncated,
    #[error("an attestation has trailing bytes")]
    Trailing,
}

/// Why a certificate is not valid.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum CertificateError {
    #[error("the certificate has no attestations")]
    Empty,
    #[error("an attestation names a different block or height")]
    Mismatch,
    #[error("a validator attested twice")]
    Duplicate,
    #[error("an attestation is not signed by a member of the set")]
    UnknownValidator,
    #[error("an attestation's signature does not verify")]
    BadSignature,
    #[error("{} of {} attestations is short of the quorum {}", .have, .size, .need)]
    NoQuorum { have: usize, need: usize, size: usize },
    #[error("a certificate is truncated")]
    Truncated,
    #[error("a certificate has trailing bytes")]
    Trailing,
}

/// A quorum of attestations for one block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    pub block: BlockId,
    pub height: u64,
    /// The commitment of the set that attested: the header's validators root.
    pub validators_root: Node,
    /// Distinct attestations, sorted by validator commitment.
    pub attestations: Vec<Attestation>,
}

impl Certificate {
    /// Builds the certificate for `(block, height)` from whatever valid
    /// attestations the iterator holds, trimmed to exactly the quorum.
    ///
    /// Deterministic: attestations are sorted by validator and the first
    /// `quorum` are kept, so two nodes with the same set build the same
    /// certificate.
    pub fn new(
        block: BlockId,
        height: u64,
        attestations: impl IntoIterator<Item = Attestation>,
        validators: &ValidatorSet,
        chain_id: &Node,
    ) -> Result<Self, CertificateError> {
        let mut seen: BTreeMap<Node, Attestation> = BTreeMap::new();
        for attestation in attestations {
            if attestation.block != block || attestation.height != height {
                return Err(CertificateError::Mismatch);
            }
            let Some(key) = validators.key(&attestation.validator) else {
                return Err(CertificateError::UnknownValidator);
            };
            if !attestation.verify(chain_id, key) {
                return Err(CertificateError::BadSignature);
            }
            if seen.insert(attestation.validator, attestation).is_some() {
                return Err(CertificateError::Duplicate);
            }
        }
        let need = validators.quorum();
        if seen.len() < need {
            return Err(CertificateError::NoQuorum {
                have: seen.len(),
                need,
                size: validators.len(),
            });
        }
        let mut attestations: Vec<Attestation> = seen.into_values().collect();
        attestations.truncate(need);
        Ok(Self {
            block,
            height,
            validators_root: validators.root(),
            attestations,
        })
    }

    /// Checks every attestation and the quorum after the fact.
    ///
    /// This is what a node does with a certificate a peer sent: nothing in it
    /// is trusted, including the count.
    pub fn verify(&self, validators: &ValidatorSet, chain_id: &Node) -> bool {
        // The set is part of the certificate: one made under another set, or
        // under another version of this one, never verifies.
        if self.validators_root != validators.root() || self.attestations.is_empty() {
            return false;
        }
        let mut seen = BTreeSet::new();
        for attestation in &self.attestations {
            if attestation.block != self.block || attestation.height != self.height {
                return false;
            }
            if !seen.insert(attestation.validator) {
                return false;
            }
            let Some(key) = validators.key(&attestation.validator) else {
                return false;
            };
            if !attestation.verify(chain_id, key) {
                return false;
            }
        }
        self.attestations.len() >= validators.quorum()
    }

    /// The canonical encoding: block id, height, validators root, count, then
    /// the attestations, each self-delimiting. No two certificates share one.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(76 + self.attestations.len() * FIXED);
        out.extend_from_slice(&self.block);
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.validators_root);
        out.extend_from_slice(&(self.attestations.len() as u32).to_le_bytes());
        for attestation in &self.attestations {
            out.extend_from_slice(&attestation.encode());
        }
        out
    }

    /// Decodes [`Self::encode`]. Truncation, trailing bytes and an empty
    /// certificate are refused. Nothing decoded is trusted: [`Self::verify`]
    /// is what a node runs before acting on a certificate a peer sent.
    pub fn decode(raw: &[u8]) -> Result<Self, CertificateError> {
        if raw.len() < 76 {
            return Err(CertificateError::Truncated);
        }
        let block: BlockId = raw[0..32].try_into().expect("slice of 32");
        let height = u64::from_le_bytes(raw[32..40].try_into().expect("slice of 8"));
        let validators_root: Node = raw[40..72].try_into().expect("slice of 32");
        let count = u32::from_le_bytes(raw[72..76].try_into().expect("slice of 4"));
        let count = usize::try_from(count).map_err(|_| CertificateError::Truncated)?;
        if count == 0 {
            return Err(CertificateError::Empty);
        }
        let mut attestations = Vec::with_capacity(count.min(64));
        let mut cursor = 76;
        for _ in 0..count {
            let rest = &raw[cursor..];
            if rest.len() < FIXED {
                return Err(CertificateError::Truncated);
            }
            let len = u32::from_le_bytes(rest[104..108].try_into().expect("slice of 4"));
            let len = usize::try_from(len).map_err(|_| CertificateError::Truncated)?;
            let end = cursor
                .checked_add(FIXED)
                .and_then(|fixed| fixed.checked_add(len))
                .ok_or(CertificateError::Truncated)?;
            if raw.len() < end {
                return Err(CertificateError::Truncated);
            }
            let attestation = Attestation::decode(&raw[cursor..end]).map_err(|error| match error {
                AttestationError::Truncated => CertificateError::Truncated,
                AttestationError::Trailing => CertificateError::Trailing,
            })?;
            attestations.push(attestation);
            cursor = end;
        }
        if cursor != raw.len() {
            return Err(CertificateError::Trailing);
        }
        Ok(Self {
            block,
            height,
            validators_root,
            attestations,
        })
    }
}

/// How many blocks a tracker holds attestations for.
pub const MAX_PENDING_BLOCKS: usize = 64;

/// How much equivocation evidence a tracker keeps.
pub const MAX_EVIDENCE: usize = 64;

/// Two attestations by one validator at one height, naming different blocks.
///
/// This is the evidence a slashing rule would consume; the tracker only keeps
/// and validates it, because the finality module holds no stake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Equivocation {
    pub validator: Node,
    pub first: Attestation,
    pub second: Attestation,
}

impl Equivocation {
    /// Checks both attestations against the set: one validator, one height,
    /// two blocks, both signatures valid.
    pub fn verify(&self, validators: &ValidatorSet, chain_id: &Node) -> bool {
        let Some(key) = validators.key(&self.validator) else {
            return false;
        };
        self.first.block != self.second.block
            && self.first.height == self.second.height
            && self.first.validator == self.validator
            && self.second.validator == self.validator
            && self.first.verify(chain_id, key)
            && self.second.verify(chain_id, key)
    }
}

/// Collects attestations and reports the highest finalized block.
///
/// Finality only moves forward: an attestation at or below the finalized
/// height is ignored, and a certificate can never lower it.
#[derive(Clone, Debug, Default)]
pub struct Finality {
    finalized: Option<(BlockId, u64)>,
    pending: BTreeMap<BlockId, BTreeMap<Node, Attestation>>,
    equivocations: Vec<Equivocation>,
}

impl Finality {
    /// The finalized block and its height, if any.
    pub fn finalized(&self) -> Option<(BlockId, u64)> {
        self.finalized
    }

    /// Observes one attestation, returning the certificate once its block has
    /// a quorum.
    pub fn observe(
        &mut self,
        attestation: Attestation,
        validators: &ValidatorSet,
        chain_id: &Node,
    ) -> Option<Certificate> {
        if attestation.chain_id != *chain_id {
            return None;
        }
        if let Some((_, height)) = self.finalized {
            if attestation.height <= height {
                return None;
            }
        }
        let key = validators.key(&attestation.validator)?;
        if !attestation.verify(chain_id, key) {
            return None;
        }
        let block = attestation.block;
        let height = attestation.height;
        // A second, different block at the same height by the same validator
        // is an equivocation: keep the evidence before the map hides it. A
        // repeat of an attestation already held is not new evidence.
        let already = self
            .pending
            .get(&block)
            .is_some_and(|attestations| attestations.contains_key(&attestation.validator));
        let mut conflicts = Vec::new();
        for (other_block, attestations) in &self.pending {
            if already || *other_block == block {
                continue;
            }
            if let Some(other) = attestations.get(&attestation.validator) {
                if other.height == height {
                    conflicts.push(Equivocation {
                        validator: attestation.validator,
                        first: other.clone(),
                        second: attestation.clone(),
                    });
                }
            }
        }
        for evidence in conflicts {
            if self.equivocations.len() < MAX_EVIDENCE {
                self.equivocations.push(evidence);
            }
        }
        self.pending
            .entry(block)
            .or_default()
            .insert(attestation.validator, attestation);
        self.cap_pending();

        let collected: Vec<Attestation> = self
            .pending
            .get(&block)?
            .values()
            .cloned()
            .collect();
        let certificate = Certificate::new(block, height, collected, validators, chain_id).ok()?;
        self.advance(block, height);
        Some(certificate)
    }

    /// Observes a certificate, e.g. one a peer relayed.
    ///
    /// Returns whether it advanced the finalized block.
    pub fn observe_certificate(
        &mut self,
        certificate: &Certificate,
        validators: &ValidatorSet,
        chain_id: &Node,
    ) -> bool {
        if !certificate.verify(validators, chain_id) {
            return false;
        }
        if let Some((_, height)) = self.finalized {
            if certificate.height <= height {
                return false;
            }
        }
        self.advance(certificate.block, certificate.height);
        true
    }

    /// Restores a finalized head this node persisted after verifying a
    /// certificate. It only moves forward, and it trusts the caller to have
    /// checked the head against the chain it belongs to: local state written
    /// after verification has the same trust tier as the block log.
    pub fn restore(&mut self, block: BlockId, height: u64) -> bool {
        if let Some((_, current)) = self.finalized {
            if height <= current {
                return false;
            }
        }
        self.advance(block, height);
        true
    }

    /// The equivocation evidence seen so far, oldest first.
    pub fn equivocations(&self) -> &[Equivocation] {
        &self.equivocations
    }

    fn advance(&mut self, block: BlockId, height: u64) {
        self.finalized = Some((block, height));
        // Attestations at or below the finalized height are settled; higher
        // ones may still form the next certificate.
        self.pending
            .retain(|_, attestations| attestations.values().all(|a| a.height > height));
    }

    /// Keeps the pending map bounded: one entry per validator per block, and
    /// at most [`MAX_PENDING_BLOCKS`] blocks. The lowest block is dropped
    /// first, which is deterministic across nodes.
    fn cap_pending(&mut self) {
        while self.pending.len() > MAX_PENDING_BLOCKS {
            let lowest = self
                .pending
                .iter()
                .min_by_key(|(block, attestations)| {
                    let height = attestations
                        .values()
                        .map(|attestation| attestation.height)
                        .min()
                        .unwrap_or(0);
                    (height, **block)
                })
                .map(|(block, _)| *block);
            match lowest {
                Some(block) => {
                    self.pending.remove(&block);
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAIN: Node = [1u8; 32];

    fn validator_set(count: u8) -> ValidatorSet {
        ValidatorSet::new(validators(count))
    }

    fn validators(count: u8) -> Vec<Vec<u8>> {
        (0..count)
            .map(|index| dsa_verifying_key(&[index + 1; 32]))
            .collect()
    }

    fn block(byte: u8) -> BlockId {
        [byte; 32]
    }

    #[test]
    fn quorum_is_strictly_more_than_two_thirds() {
        assert_eq!(quorum(1), 1);
        assert_eq!(quorum(2), 2);
        assert_eq!(quorum(3), 3);
        assert_eq!(quorum(4), 3);
        assert_eq!(quorum(6), 5);
        assert_eq!(quorum(7), 5);
    }

    #[test]
    fn validator_commitment_is_the_producer_commitment() {
        // Finality and production must name a validator the same way.
        for seed in [[3u8; 32], [9u8; 32]] {
            let key = dsa_verifying_key(&seed);
            assert_eq!(
                validator_commitment(&key),
                drypt_node::producer_commitment(&key)
            );
        }
    }

    #[test]
    fn an_attestation_binds_chain_block_and_key() {
        let seeds = validators(1);
        let key = &seeds[0];
        let attestation = Attestation::sign(CHAIN, block(2), 2, &[1u8; 32]);
        assert!(attestation.verify(&CHAIN, key));
        // Another network, another block, another key: all refused.
        assert!(!attestation.verify(&[9u8; 32], key));
        let mut other_block = attestation.clone();
        other_block.block = block(3);
        assert!(!other_block.verify(&CHAIN, key));
        assert!(!attestation.verify(&CHAIN, &dsa_verifying_key(&[2u8; 32])));
        // A tampered signature is refused.
        let mut forged = attestation;
        forged.signature[0] ^= 1;
        assert!(!forged.verify(&CHAIN, key));
    }

    #[test]
    fn a_certificate_needs_a_quorum_and_counts_each_validator_once() {
        let keys = validator_set(4);
        let attestations: Vec<Attestation> = (1..=4)
            .map(|seed| Attestation::sign(CHAIN, block(5), 5, &[seed; 32]))
            .collect();

        // Two of four is not enough (quorum is three).
        assert_eq!(
            Certificate::new(block(5), 5, attestations[..2].to_vec(), &keys, &CHAIN),
            Err(CertificateError::NoQuorum {
                have: 2,
                need: 3,
                size: 4
            })
        );
        let certificate =
            Certificate::new(block(5), 5, attestations, &keys, &CHAIN).expect("certificate");
        assert_eq!(certificate.attestations.len(), 3, "trimmed to the quorum");
        assert!(certificate.verify(&keys, &CHAIN));

        // A duplicated validator does not count twice.
        let duplicate = vec![
            Attestation::sign(CHAIN, block(5), 5, &[1u8; 32]),
            Attestation::sign(CHAIN, block(5), 5, &[1u8; 32]),
            Attestation::sign(CHAIN, block(5), 5, &[2u8; 32]),
        ];
        assert_eq!(
            Certificate::new(block(5), 5, duplicate, &keys, &CHAIN),
            Err(CertificateError::Duplicate)
        );
    }

    #[test]
    fn a_certificate_round_trips_and_tampering_is_refused() {
        let keys = validator_set(4);
        let attestations: Vec<Attestation> = (1..=4)
            .map(|seed| Attestation::sign(CHAIN, block(5), 5, &[seed; 32]))
            .collect();
        let certificate =
            Certificate::new(block(5), 5, attestations, &keys, &CHAIN).expect("certificate");
        let raw = certificate.encode();
        assert_eq!(Certificate::decode(&raw), Ok(certificate));
        assert!(Certificate::decode(&raw).expect("decoded").verify(&keys, &CHAIN));

        // Truncation at each boundary: header, fixed part, last byte.
        for cut in [0, 31, 75, 80, raw.len() - 1] {
            assert_eq!(
                Certificate::decode(&raw[..cut]),
                Err(CertificateError::Truncated),
                "cut {cut}"
            );
        }
        // Trailing bytes and an empty or over-long count are refused.
        let mut longer = raw.clone();
        longer.push(0);
        assert_eq!(Certificate::decode(&longer), Err(CertificateError::Trailing));
        let mut empty = raw.clone();
        empty[72..76].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(Certificate::decode(&empty), Err(CertificateError::Empty));
        let mut overcount = raw;
        overcount[72..76].copy_from_slice(&9u32.to_le_bytes());
        assert_eq!(Certificate::decode(&overcount), Err(CertificateError::Truncated));
    }

    #[test]
    fn a_certificate_does_not_verify_against_another_set_or_network() {
        let keys = validator_set(3);
        let attestations: Vec<Attestation> = (1..=3)
            .map(|seed| Attestation::sign(CHAIN, block(5), 5, &[seed; 32]))
            .collect();
        let certificate =
            Certificate::new(block(5), 5, attestations, &keys, &CHAIN).expect("certificate");
        assert!(!certificate.verify(&keys, &[9u8; 32]));
        // Three signatures are still a quorum of a four-member set, but the
        // certificate names the set it was made under: another set's root is
        // refused even when the signatures would count.
        assert!(!certificate.verify(&validator_set(4), &CHAIN));
        // A set that omits a signer cannot verify it either.
        assert!(!certificate.verify(&validator_set(2), &CHAIN));
        let mut tampered = certificate;
        tampered.block = block(6);
        assert!(!tampered.verify(&keys, &CHAIN));
    }

    #[test]
    fn finality_advances_only_forward() {
        let keys = validator_set(3);
        let mut finality = Finality::default();
        assert_eq!(finality.finalized(), None);

        for seed in [1u8, 2u8, 3u8] {
            let attestation = Attestation::sign(CHAIN, block(5), 5, &[seed; 32]);
            let certificate = finality.observe(attestation, &keys, &CHAIN);
            if seed < 3 {
                assert_eq!(certificate, None);
            } else {
                assert!(certificate.is_some());
            }
        }
        assert_eq!(finality.finalized(), Some((block(5), 5)));

        // A later certificate for an older block cannot lower it.
        let old = Certificate::new(
            block(4),
            4,
            (1..=3).map(|seed| Attestation::sign(CHAIN, block(4), 4, &[seed; 32])),
            &keys,
            &CHAIN,
        )
        .expect("old certificate");
        assert!(!finality.observe_certificate(&old, &keys, &CHAIN));
        assert_eq!(finality.finalized(), Some((block(5), 5)));

        // A valid higher certificate advances it.
        let next = Certificate::new(
            block(6),
            6,
            (1..=3).map(|seed| Attestation::sign(CHAIN, block(6), 6, &[seed; 32])),
            &keys,
            &CHAIN,
        )
        .expect("next certificate");
        assert!(finality.observe_certificate(&next, &keys, &CHAIN));
        assert_eq!(finality.finalized(), Some((block(6), 6)));
    }

    #[test]
    fn a_forged_or_foreign_attestation_is_ignored() {
        let keys = validator_set(1);
        let mut finality = Finality::default();
        let mut forged = Attestation::sign(CHAIN, block(1), 1, &[1u8; 32]);
        forged.signature[0] ^= 1;
        assert_eq!(finality.observe(forged, &keys, &CHAIN), None);
        let foreign = Attestation::sign([9u8; 32], block(1), 1, &[1u8; 32]);
        assert_eq!(finality.observe(foreign, &keys, &CHAIN), None);
        let stranger = Attestation::sign(CHAIN, block(1), 1, &[7u8; 32]);
        assert_eq!(finality.observe(stranger, &keys, &CHAIN), None);
        assert_eq!(finality.finalized(), None);
    }

    #[test]
    fn pending_blocks_are_bounded() {
        // Three validators mean a quorum of three, so one attestation per
        // block stays pending and the map grows until the cap drops the
        // lowest blocks.
        let keys = validator_set(3);
        let mut finality = Finality::default();
        for height in 1..=(MAX_PENDING_BLOCKS as u64 + 10) {
            let attestation = Attestation::sign(CHAIN, block(height as u8), height, &[1u8; 32]);
            assert_eq!(finality.observe(attestation, &keys, &CHAIN), None);
        }
        assert_eq!(finality.pending.len(), MAX_PENDING_BLOCKS);
        assert_eq!(finality.finalized(), None);
        let kept_lowest = finality
            .pending
            .values()
            .map(|attestations| attestations.values().next().unwrap().height)
            .min()
            .unwrap();
        assert_eq!(kept_lowest, 11, "the ten lowest blocks were dropped");
    }

    #[test]
    fn a_certificate_names_the_set_it_was_made_under() {
        let keys = validator_set(3);
        let attestations: Vec<Attestation> = (1..=3)
            .map(|seed| Attestation::sign(CHAIN, block(5), 5, &[seed; 32]))
            .collect();
        let certificate =
            Certificate::new(block(5), 5, attestations, &keys, &CHAIN).expect("certificate");
        assert_eq!(certificate.validators_root, keys.root());
        // The same three attestations are also a quorum of a four-member set,
        // but the certificate names the set it was made under and does not
        // verify against another one's root.
        assert!(certificate.verify(&keys, &CHAIN));
        assert!(!certificate.verify(&validator_set(4), &CHAIN));
    }

    #[test]
    fn a_validator_signing_two_blocks_is_evidence() {
        let keys = validator_set(3);
        let mut finality = Finality::default();
        let first = Attestation::sign(CHAIN, block(1), 5, &[1u8; 32]);
        let second = Attestation::sign(CHAIN, block(2), 5, &[1u8; 32]);
        assert_eq!(finality.observe(first, &keys, &CHAIN), None);
        assert_eq!(finality.observe(second.clone(), &keys, &CHAIN), None);

        let evidence = finality.equivocations();
        assert_eq!(evidence.len(), 1);
        assert!(evidence[0].verify(&keys, &CHAIN));
        assert_eq!(
            evidence[0].validator,
            validator_commitment(&dsa_verifying_key(&[1u8; 32]))
        );
        assert_ne!(evidence[0].first.block, evidence[0].second.block);
        assert_eq!(evidence[0].second, second);

        // Repeating an attestation is not new evidence, and another height is
        // not an equivocation at all.
        assert_eq!(finality.observe(second, &keys, &CHAIN), None);
        assert_eq!(
            finality.observe(Attestation::sign(CHAIN, block(9), 9, &[1u8; 32]), &keys, &CHAIN),
            None
        );
        assert_eq!(finality.equivocations().len(), 1);
    }

    #[test]
    fn an_attestation_encoding_round_trips_and_is_canonical() {
        let attestation = Attestation::sign(CHAIN, block(7), 7, &[1u8; 32]);
        let raw = attestation.encode();
        assert_eq!(Attestation::decode(&raw), Ok(attestation.clone()));
        // Every truncation is refused, never half-read.
        for len in 0..raw.len() {
            assert!(Attestation::decode(&raw[..len]).is_err(), "prefix {len}");
        }
        // A trailing byte is not ignored.
        let mut longer = raw.clone();
        longer.push(0);
        assert_eq!(Attestation::decode(&longer), Err(AttestationError::Trailing));
        // A length field that runs past the buffer is truncated, not trusted.
        let mut lying = raw;
        let len_at = lying.len() - attestation.signature.len() - 4;
        lying[len_at..len_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Attestation::decode(&lying), Err(AttestationError::Truncated));
    }

    #[test]
    fn a_restored_head_only_moves_forward() {
        let mut finality = Finality::default();
        assert!(finality.restore(block(5), 5));
        assert_eq!(finality.finalized(), Some((block(5), 5)));
        // A stale or equal head is refused; a higher one advances.
        assert!(!finality.restore(block(4), 4));
        assert!(!finality.restore(block(5), 5));
        assert_eq!(finality.finalized(), Some((block(5), 5)));
        assert!(finality.restore(block(6), 6));
        assert_eq!(finality.finalized(), Some((block(6), 6)));
    }
}
