//! The thaypley connector: drypt's side of `docs/thaypley-connector.md`.
//!
//! thaypley attests to an account by publishing a 32-byte commitment to its
//! account key and signing the challenge with that key. drypt stores neither
//! the account nor the key: it checks the commitment, verifies the signature,
//! and derives the salted profile key and epoch nullifier from the claim.
//!
//! The adapter that signs lives on the thaypley side and does not link drypt;
//! this module is the verifier it talks to, gated behind the `thaypley`
//! feature so a deployment that does not use the connector carries none of it.

use drypt_crypto::{Node, dsa_verify, hash_parts};

use crate::{Claim, Error, Registry, Verifier};

/// Connector name. A protocol constant, never user input.
pub const CONNECTOR: &str = "thaypley";

/// Domain for the subject commitment.
const SUBJECT_DOMAIN: &[u8] = b"drypt/connector/thaypley/subject/v0";

/// The 32-byte subject commitment for an account's ML-DSA-65 verifying key.
pub fn subject(verifying_key: &[u8]) -> Node {
    hash_parts(SUBJECT_DOMAIN, &[verifying_key])
}

/// Verifies thaypley claims: the subject commits to the account key and that
/// key signed the challenge.
#[derive(Clone, Debug)]
pub struct ThaypleyVerifier {
    verifying_key: Vec<u8>,
}

impl ThaypleyVerifier {
    pub fn new(verifying_key: impl Into<Vec<u8>>) -> Self {
        Self {
            verifying_key: verifying_key.into(),
        }
    }

    /// The subject this verifier's account key commits to.
    pub fn subject(&self) -> Node {
        subject(&self.verifying_key)
    }
}

impl Verifier for ThaypleyVerifier {
    fn verify(&self, challenge: &Node, claim: &Claim) -> bool {
        claim.connector == CONNECTOR
            && claim.subject == self.subject()
            && dsa_verify(&self.verifying_key, challenge, &claim.signature)
    }
}

/// Registers the connector in `registry`.
pub fn register(registry: &mut Registry, verifying_key: impl Into<Vec<u8>>) -> Result<(), Error> {
    registry.register(CONNECTOR, Box::new(ThaypleyVerifier::new(verifying_key)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::{DSA_SEED_LEN, dsa_sign, dsa_verifying_key};

    const SEED: [u8; DSA_SEED_LEN] = [4u8; DSA_SEED_LEN];
    const OTHER: [u8; DSA_SEED_LEN] = [5u8; DSA_SEED_LEN];

    fn signed(seed: &[u8; DSA_SEED_LEN], epoch: u64) -> (Node, Claim) {
        let challenge = crate::challenge(&[9u8; 32], epoch);
        let claim = Claim {
            connector: CONNECTOR.into(),
            subject: subject(&dsa_verifying_key(seed)),
            epoch,
            signature: dsa_sign(seed, &challenge),
        };
        (challenge, claim)
    }

    #[test]
    fn a_signed_claim_verifies() {
        let (challenge, claim) = signed(&SEED, 7);
        let verifier = ThaypleyVerifier::new(dsa_verifying_key(&SEED));
        assert!(verifier.verify(&challenge, &claim));
        assert_eq!(verifier.subject(), claim.subject);
    }

    #[test]
    fn a_forged_signature_is_rejected() {
        let (challenge, mut claim) = signed(&SEED, 7);
        claim.signature[0] ^= 1;
        let verifier = ThaypleyVerifier::new(dsa_verifying_key(&SEED));
        assert!(!verifier.verify(&challenge, &claim));
    }

    #[test]
    fn a_signature_for_another_epoch_is_rejected() {
        let (_, claim) = signed(&SEED, 7);
        let other_epoch = crate::challenge(&[9u8; 32], 8);
        let verifier = ThaypleyVerifier::new(dsa_verifying_key(&SEED));
        assert!(!verifier.verify(&other_epoch, &claim));
    }

    #[test]
    fn a_subject_for_another_key_is_rejected() {
        let (challenge, mut claim) = signed(&SEED, 7);
        claim.subject = subject(&dsa_verifying_key(&OTHER));
        let verifier = ThaypleyVerifier::new(dsa_verifying_key(&SEED));
        assert!(!verifier.verify(&challenge, &claim));
    }

    #[test]
    fn the_connector_name_is_bound() {
        let (challenge, mut claim) = signed(&SEED, 7);
        claim.connector = "thaycash".into();
        let verifier = ThaypleyVerifier::new(dsa_verifying_key(&SEED));
        assert!(!verifier.verify(&challenge, &claim));
    }

    #[test]
    fn the_registry_dispatches_to_the_verifier() {
        let mut registry = Registry::new();
        register(&mut registry, dsa_verifying_key(&SEED)).unwrap();
        assert_eq!(registry.connectors(), vec![CONNECTOR]);

        let (challenge, claim) = signed(&SEED, 7);
        assert_eq!(registry.verify(&challenge, &claim), Ok(()));

        let (_, stranger) = signed(&OTHER, 7);
        assert_eq!(
            registry.verify(&challenge, &stranger),
            Err(Error::InvalidClaim)
        );
    }
}
