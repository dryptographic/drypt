//! drypt-governance: who may change a parameter, and when it takes effect.
//!
//! A parameter is named by a commitment ([`parameter_id`]), never by a string
//! the registry would have to parse, and each one has a [`Policy`]: the same
//! t-of-n key set an asset's issuance uses, with the same two-thirds floor.
//! Changing a parameter is a [`Proposal`]: a new value, an activation height,
//! and one approval per signer.
//!
//! Two rules keep a proposal from being a surprise:
//!
//! - **The quorum is checked against the policy**, exactly as a mint is
//!   checked against its descriptor's. One signer counts once.
//! - **Nothing activates in the block it was proposed.** A proposal names a
//!   height strictly above the one it was made at, and only [`Governance::activate`]
//!   at or after that height applies it. A later proposal for the same
//!   parameter replaces an earlier one, so a stale change cannot land after a
//!   newer decision.
//!
//! The registry is deterministic state: `register`, `propose` and `activate`
//! are the only mutations, and the same sequence of calls always yields the
//! same values.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use drypt_asset::{Approval, AssetError, Policy};
use drypt_crypto::hash_parts;
use thiserror::Error;

/// Domain for a parameter's name commitment.
pub const DOMAIN_PARAMETER: &[u8] = b"drypt/governance/parameter/v0";
/// Domain for the bytes a policy signs to change a parameter.
pub const DOMAIN_PROPOSAL: &[u8] = b"drypt/governance/proposal/v0";

/// A parameter's name: a commitment, not a string.
pub type ParameterId = [u8; 32];

/// The id of the parameter called `name`.
pub fn parameter_id(name: &str) -> ParameterId {
    hash_parts(DOMAIN_PARAMETER, &[name.as_bytes()])
}

/// Why a registration, proposal or activation was refused.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum GovernanceError {
    #[error("parameter is not registered")]
    UnknownParameter,
    #[error("parameter is already registered")]
    AlreadyRegistered,
    #[error("activation height {activate_height} is not after the current height {height}")]
    NotYetActive {
        activate_height: u64,
        height: u64,
    },
    #[error("the proposal sets the value the parameter already has")]
    NoChange,
    #[error("the policy refused the proposal: {0}")]
    Policy(#[from] AssetError),
}

/// A parameter's current value and the height it took effect at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub value: u128,
    pub since: u64,
}

/// A signed request to set one parameter at one height.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub parameter: ParameterId,
    pub value: u128,
    pub activate_height: u64,
    /// Distinct approvals, sorted by key commitment.
    pub approvals: Vec<Approval>,
}

impl Proposal {
    /// The exact bytes the policy signs. Fixed-width fields, so unambiguous.
    pub fn message(parameter: &ParameterId, value: u128, activate_height: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_PROPOSAL.len() + 32 + 16 + 8);
        out.extend_from_slice(DOMAIN_PROPOSAL);
        out.extend_from_slice(parameter);
        out.extend_from_slice(&value.to_le_bytes());
        out.extend_from_slice(&activate_height.to_le_bytes());
        out
    }

    /// Whether the approvals are distinct policy members that signed this
    /// proposal and reach the policy's threshold.
    pub fn approvals_valid(&self, policy: &Policy) -> Result<(), AssetError> {
        if self.approvals.len() > policy.keys().len() {
            return Err(AssetError::Malformed("more approvals than policy keys"));
        }
        let message = Self::message(&self.parameter, self.value, self.activate_height);
        let mut seen = std::collections::BTreeSet::new();
        for approval in &self.approvals {
            let commitment = approval.commitment();
            if !policy.contains(&commitment) {
                return Err(AssetError::WrongIssuer(self.parameter));
            }
            if !seen.insert(commitment) {
                return Err(AssetError::DuplicateSigner(self.parameter));
            }
            if !approval.signed(&message) {
                return Err(AssetError::BadSignature(self.parameter));
            }
        }
        if seen.len() < policy.threshold() {
            return Err(AssetError::NotEnoughSignatures {
                have: seen.len(),
                need: policy.threshold(),
            });
        }
        Ok(())
    }
}

/// The parameter registry: policies, current values, and pending proposals.
#[derive(Clone, Debug, Default)]
pub struct Governance {
    policies: BTreeMap<ParameterId, Policy>,
    active: BTreeMap<ParameterId, Value>,
    pending: BTreeMap<ParameterId, Proposal>,
}

impl Governance {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `parameter` under `policy`, starting at `initial` (height 0).
    pub fn register(
        &mut self,
        parameter: ParameterId,
        policy: Policy,
        initial: u128,
    ) -> Result<(), GovernanceError> {
        if self.policies.contains_key(&parameter) {
            return Err(GovernanceError::AlreadyRegistered);
        }
        self.policies.insert(parameter, policy);
        self.active.insert(
            parameter,
            Value {
                value: initial,
                since: 0,
            },
        );
        Ok(())
    }

    pub fn policy(&self, parameter: &ParameterId) -> Option<&Policy> {
        self.policies.get(parameter)
    }

    /// The value in force now, ignoring proposals not yet activated.
    pub fn value(&self, parameter: &ParameterId) -> Option<u128> {
        self.active.get(parameter).map(|value| value.value)
    }

    pub fn current(&self, parameter: &ParameterId) -> Option<&Value> {
        self.active.get(parameter)
    }

    /// The proposal waiting for its height, one per parameter at most.
    pub fn proposal(&self, parameter: &ParameterId) -> Option<&Proposal> {
        self.pending.get(parameter)
    }

    pub fn proposals(&self) -> impl Iterator<Item = (&ParameterId, &Proposal)> {
        self.pending.iter()
    }

    /// Accepts a proposal if its approvals reach the parameter's policy and
    /// it cannot take effect at once.
    ///
    /// It replaces any proposal already pending for the same parameter: a
    /// newer decision supersedes an older one rather than racing it.
    pub fn propose(&mut self, proposal: Proposal, height: u64) -> Result<(), GovernanceError> {
        let policy = self
            .policies
            .get(&proposal.parameter)
            .ok_or(GovernanceError::UnknownParameter)?;
        if proposal.activate_height <= height {
            return Err(GovernanceError::NotYetActive {
                activate_height: proposal.activate_height,
                height,
            });
        }
        if self.value(&proposal.parameter) == Some(proposal.value) {
            return Err(GovernanceError::NoChange);
        }
        proposal.approvals_valid(policy)?;
        self.pending.insert(proposal.parameter, proposal);
        Ok(())
    }

    /// Applies every proposal due at `height`, returning what changed.
    ///
    /// The new value is in force from this height on, and its `since` is this
    /// height, never the proposal's own.
    pub fn activate(&mut self, height: u64) -> Vec<(ParameterId, u128)> {
        let due: Vec<ParameterId> = self
            .pending
            .iter()
            .filter(|(_, proposal)| proposal.activate_height <= height)
            .map(|(parameter, _)| *parameter)
            .collect();
        let mut changed = Vec::with_capacity(due.len());
        for parameter in due {
            let Some(proposal) = self.pending.remove(&parameter) else {
                continue;
            };
            if self.value(&parameter) == Some(proposal.value) {
                continue;
            }
            self.active.insert(
                parameter,
                Value {
                    value: proposal.value,
                    since: height,
                },
            );
            changed.push((parameter, proposal.value));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::{dsa_verifying_key, hash_parts};

    const POOL: ParameterId = [7u8; 32];
    const SEEDS: [[u8; 32]; 4] = [[1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]];

    fn policy() -> Policy {
        Policy::new(SEEDS.map(|seed| {
            drypt_asset::issuer_key(&dsa_verifying_key(&seed))
        }))
        .expect("policy")
    }

    fn registry() -> Governance {
        let mut governance = Governance::new();
        governance.register(POOL, policy(), 1_000).expect("register");
        governance
    }

    fn proposal(value: u128, activate_height: u64, seeds: &[[u8; 32]]) -> Proposal {
        let message = Proposal::message(&POOL, value, activate_height);
        let mut approvals: Vec<Approval> = seeds
            .iter()
            .map(|seed| Approval::sign(seed, &message))
            .collect();
        approvals.sort_by_key(Approval::commitment);
        Proposal {
            parameter: POOL,
            value,
            activate_height,
            approvals,
        }
    }

    #[test]
    fn a_parameter_is_named_by_a_commitment() {
        assert_eq!(parameter_id("stable.max_price"), parameter_id("stable.max_price"));
        assert_ne!(parameter_id("stable.max_price"), parameter_id("stable.fee"));
        assert_eq!(
            parameter_id("stable.max_price"),
            hash_parts(DOMAIN_PARAMETER, &[b"stable.max_price"])
        );
    }

    #[test]
    fn a_registration_is_unique_and_starts_in_force() {
        let mut governance = registry();
        assert_eq!(governance.value(&POOL), Some(1_000));
        assert_eq!(governance.current(&POOL).expect("value").since, 0);
        assert_eq!(
            governance.register(POOL, policy(), 5),
            Err(GovernanceError::AlreadyRegistered)
        );
        let mut elsewhere = proposal(5, 10, &SEEDS);
        elsewhere.parameter = [9u8; 32];
        assert_eq!(
            governance.propose(elsewhere, 1),
            Err(GovernanceError::UnknownParameter)
        );
    }

    #[test]
    fn a_proposal_needs_the_quorum_and_cannot_activate_at_once() {
        let mut governance = registry();
        // Three of four is the quorum; two is not.
        assert!(matches!(
            governance.propose(proposal(2_000, 10, &SEEDS[..2]), 1),
            Err(GovernanceError::Policy(AssetError::NotEnoughSignatures {
                have: 2,
                need: 3
            }))
        ));
        assert_eq!(
            governance.propose(proposal(2_000, 1, &SEEDS[..3]), 1),
            Err(GovernanceError::NotYetActive {
                activate_height: 1,
                height: 1
            })
        );
        governance
            .propose(proposal(2_000, 10, &SEEDS[..3]), 1)
            .expect("proposal");
        assert_eq!(governance.value(&POOL), Some(1_000), "nothing changed yet");
        assert!(governance.proposal(&POOL).is_some());
    }

    #[test]
    fn a_proposal_is_applied_only_at_its_height() {
        let mut governance = registry();
        governance
            .propose(proposal(2_000, 10, &SEEDS[..3]), 1)
            .expect("proposal");
        assert!(governance.activate(9).is_empty());
        assert_eq!(governance.value(&POOL), Some(1_000));
        assert_eq!(governance.activate(10), vec![(POOL, 2_000)]);
        assert_eq!(governance.value(&POOL), Some(2_000));
        assert_eq!(governance.current(&POOL).expect("value").since, 10);
        assert!(governance.activate(11).is_empty(), "applied once");
    }

    #[test]
    fn a_newer_proposal_supersedes_an_older_one() {
        let mut governance = registry();
        governance
            .propose(proposal(2_000, 10, &SEEDS[..3]), 1)
            .expect("first");
        governance
            .propose(proposal(3_000, 20, &SEEDS[..3]), 2)
            .expect("second");
        assert!(governance.activate(10).is_empty(), "the first was replaced");
        assert_eq!(governance.activate(20), vec![(POOL, 3_000)]);
    }

    #[test]
    fn a_proposal_without_change_is_refused() {
        let mut governance = registry();
        assert_eq!(
            governance.propose(proposal(1_000, 10, &SEEDS[..3]), 1),
            Err(GovernanceError::NoChange)
        );
    }

    #[test]
    fn a_forged_or_duplicate_approval_is_refused() {
        let mut governance = registry();
        let mut forged = proposal(2_000, 10, &SEEDS[..3]);
        forged.value = 9_999;
        assert!(matches!(
            governance.propose(forged, 1),
            Err(GovernanceError::Policy(AssetError::BadSignature(_)))
        ));

        let mut doubled = proposal(2_000, 10, &SEEDS[..3]);
        doubled.approvals.push(doubled.approvals[0].clone());
        assert!(matches!(
            governance.propose(doubled, 1),
            Err(GovernanceError::Policy(AssetError::DuplicateSigner(_)))
        ));

        let outsider = proposal(2_000, 10, &[[9u8; 32]]);
        assert!(matches!(
            governance.propose(outsider, 1),
            Err(GovernanceError::Policy(AssetError::WrongIssuer(_)))
        ));
    }
}
