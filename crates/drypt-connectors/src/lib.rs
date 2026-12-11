//! Connector ABI: attestation without a user table.
//!
//! A connector (thaypley, thay(cash), a passkey, a hardware wallet) proves
//! that a subject controls an external account by signing a challenge.
//! drypt never stores that account: it derives a salted profile key locally
//! and a per-epoch nullifier, so one account counts once per epoch without
//! ever being named.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Debug;

use drypt_crypto::{Node, hash_parts};
use thiserror::Error;

#[cfg(feature = "thaypley")]
pub mod thaypley;

/// Domain for the signed challenge.
const CHALLENGE_DOMAIN: &[u8] = b"drypt/connector/challenge/v0";
/// Domain for local profile keys.
const PROFILE_DOMAIN: &[u8] = b"drypt/connector/profile/v0";
/// Domain for per-epoch nullifiers.
const EPOCH_DOMAIN: &[u8] = b"drypt/connector/epoch/v0";

/// A connector's signed claim about an external subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    /// Connector name, e.g. `thaypley`.
    pub connector: String,
    /// Commitment to the external account, chosen by the connector.
    pub subject: Node,
    /// Epoch this attestation is valid for.
    pub epoch: u64,
    /// Connector-specific signature bytes.
    pub signature: Vec<u8>,
}

/// Verifies claims for one connector.
pub trait Verifier: Debug {
    /// Returns true when `claim` is valid for `challenge`.
    fn verify(&self, challenge: &Node, claim: &Claim) -> bool;
}

/// Failures the registry can report.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("unknown connector")]
    UnknownConnector,
    #[error("connector already registered")]
    ConnectorExists,
    #[error("claim does not verify")]
    InvalidClaim,
}

/// The challenge a connector signs: binds a caller nonce to an epoch.
pub fn challenge(nonce: &Node, epoch: u64) -> Node {
    hash_parts(CHALLENGE_DOMAIN, &[nonce, &epoch.to_le_bytes()])
}

/// Connector name to verifier. Holds no user data.
#[derive(Default)]
pub struct Registry {
    verifiers: BTreeMap<String, Box<dyn Verifier>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a connector. Names are protocol constants, never user input.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        verifier: Box<dyn Verifier>,
    ) -> Result<(), Error> {
        let name = name.into();
        if self.verifiers.contains_key(&name) {
            return Err(Error::ConnectorExists);
        }
        self.verifiers.insert(name, verifier);
        Ok(())
    }

    /// Names of every registered connector, sorted.
    pub fn connectors(&self) -> Vec<&str> {
        self.verifiers.keys().map(String::as_str).collect()
    }

    /// Checks a claim against its connector's verifier.
    pub fn verify(&self, challenge: &Node, claim: &Claim) -> Result<(), Error> {
        let verifier = self
            .verifiers
            .get(&claim.connector)
            .ok_or(Error::UnknownConnector)?;
        if verifier.verify(challenge, claim) {
            Ok(())
        } else {
            Err(Error::InvalidClaim)
        }
    }

    /// The local profile key for a claim. `salt` is user-held, so the same
    /// external account can drive several unlinkable drypt profiles.
    pub fn profile_key(&self, claim: &Claim, salt: &[u8]) -> Node {
        hash_parts(
            PROFILE_DOMAIN,
            &[claim.connector.as_bytes(), &claim.subject, salt],
        )
    }

    /// The per-epoch nullifier for a claim: equal for every client holding
    /// the same attestation, so one account counts once per epoch.
    pub fn epoch_nullifier(&self, claim: &Claim) -> Node {
        hash_parts(
            EPOCH_DOMAIN,
            &[
                claim.connector.as_bytes(),
                &claim.subject,
                &claim.epoch.to_le_bytes(),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Echo;

    impl Verifier for Echo {
        fn verify(&self, challenge: &Node, claim: &Claim) -> bool {
            claim.signature == challenge
        }
    }

    fn claim(epoch: u64) -> Claim {
        Claim {
            connector: "thaypley".into(),
            subject: [7u8; 32],
            epoch,
            signature: Vec::new(),
        }
    }

    fn registry() -> Registry {
        let mut registry = Registry::new();
        registry.register("thaypley", Box::new(Echo)).unwrap();
        registry
    }

    #[test]
    fn claims_verify_against_the_challenge() {
        let registry = registry();
        let nonce = [1u8; 32];
        let challenge = challenge(&nonce, 9);
        let mut good = claim(9);
        good.signature = challenge.to_vec();
        assert_eq!(registry.verify(&challenge, &good), Ok(()));
        good.signature = vec![0u8; 32];
        assert_eq!(registry.verify(&challenge, &good), Err(Error::InvalidClaim));
    }

    #[test]
    fn unknown_connectors_are_rejected() {
        let registry = registry();
        let challenge = challenge(&[1u8; 32], 9);
        let mut stranger = claim(9);
        stranger.connector = "nobody".into();
        assert_eq!(
            registry.verify(&challenge, &stranger),
            Err(Error::UnknownConnector)
        );
        assert_eq!(registry.connectors(), vec!["thaypley"]);
    }

    #[test]
    fn profile_keys_are_salted_and_connector_bound() {
        let registry = registry();
        let base = claim(9);
        assert_eq!(
            registry.profile_key(&base, b"a"),
            registry.profile_key(&base, b"a")
        );
        assert_ne!(
            registry.profile_key(&base, b"a"),
            registry.profile_key(&base, b"b")
        );
        let mut other = base.clone();
        other.connector = "thaycash".into();
        assert_ne!(
            registry.profile_key(&base, b"a"),
            registry.profile_key(&other, b"a")
        );
    }

    #[test]
    fn epoch_nullifiers_count_once_per_epoch() {
        let registry = registry();
        let one = claim(1);
        let two = claim(2);
        assert_eq!(
            registry.epoch_nullifier(&one),
            registry.epoch_nullifier(&one)
        );
        assert_ne!(
            registry.epoch_nullifier(&one),
            registry.epoch_nullifier(&two)
        );
        let mut resigned = one.clone();
        resigned.signature = vec![9u8; 8];
        assert_eq!(
            registry.epoch_nullifier(&one),
            registry.epoch_nullifier(&resigned)
        );
    }

    #[test]
    fn duplicate_connector_names_are_rejected() {
        let mut registry = registry();
        assert_eq!(
            registry.register("thaypley", Box::new(Echo)),
            Err(Error::ConnectorExists)
        );
    }
}
