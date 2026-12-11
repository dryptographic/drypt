//! Commit-reveal randomness beacon.
//!
//! Multi-producer leader selection needs an unpredictable, verifiable value
//! every epoch. A post-quantum VRF is not practical yet (see
//! `docs/research-spikes.md`), so the devnet fallback is a commit-reveal
//! beacon: every participant commits to a secret value before any reveal is
//! accepted, then reveals it, and the epoch randomness is a hash over the
//! epoch, the contributing peers and their values.
//!
//! The security argument uses symmetric assumptions only (BLAKE3 preimage and
//! collision resistance): a participant's value is fixed by their commitment,
//! which they publish before seeing anyone else's, so the last revealer cannot
//! grind the output. A participant who withholds a reveal stalls the beacon
//! rather than biasing it; [`Beacon::status`] names them so the caller can
//! drop the peer and re-run the epoch, or treat it as a fault.
//!
//! The caller owns the timing: commits must be accepted only during the commit
//! phase and reveals only after it closes. This type enforces the ordering
//! rules it can enforce locally (no reveal without a commit, one commit and one
//! reveal per peer) and binds every message to its epoch.

use std::collections::BTreeMap;

use drypt_crypto::hash_parts;
use drypt_ledger::Node;

use crate::peer::PeerId;

/// Domain for a commitment: `hash(epoch, value)`.
pub const DOMAIN_COMMIT: &[u8] = b"drypt/beacon/commit/v0";
/// Domain for the epoch output.
pub const DOMAIN_RANDOMNESS: &[u8] = b"drypt/beacon/randomness/v0";

/// An epoch number. Commitments are bound to it, so a value cannot be replayed
/// from one epoch into another.
pub type Epoch = u64;

/// The commitment a participant broadcasts for `value` in `epoch`.
pub fn commitment(epoch: Epoch, value: &[u8]) -> Node {
    hash_parts(DOMAIN_COMMIT, &[&epoch.to_le_bytes(), value])
}

/// Why a commit or reveal was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BeaconError {
    #[error("peer has not committed in this epoch")]
    NotCommitted,
    #[error("peer already committed in this epoch")]
    AlreadyCommitted,
    #[error("peer already revealed in this epoch")]
    AlreadyRevealed,
    #[error("revealed value does not match the commitment")]
    RevealMismatch,
}

/// What the beacon is waiting for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Peers that committed.
    pub committed: usize,
    /// Peers that revealed.
    pub revealed: usize,
    /// Committed peers that have not revealed yet, in peer order.
    pub missing: Vec<PeerId>,
}

/// One epoch of a commit-reveal randomness beacon.
#[derive(Clone, Debug)]
pub struct Beacon {
    epoch: Epoch,
    commits: BTreeMap<PeerId, Node>,
    reveals: BTreeMap<PeerId, Vec<u8>>,
}

impl Beacon {
    pub fn new(epoch: Epoch) -> Self {
        Self {
            epoch,
            commits: BTreeMap::new(),
            reveals: BTreeMap::new(),
        }
    }

    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// Records a peer's commitment. One per peer per epoch.
    pub fn accept_commit(&mut self, peer: PeerId, commitment: Node) -> Result<(), BeaconError> {
        if self.commits.contains_key(&peer) {
            return Err(BeaconError::AlreadyCommitted);
        }
        self.commits.insert(peer, commitment);
        Ok(())
    }

    /// Records a peer's revealed value. It must match the peer's commitment
    /// for this epoch, and each peer reveals at most once.
    pub fn reveal(&mut self, peer: PeerId, value: &[u8]) -> Result<(), BeaconError> {
        let Some(expected) = self.commits.get(&peer) else {
            return Err(BeaconError::NotCommitted);
        };
        if self.reveals.contains_key(&peer) {
            return Err(BeaconError::AlreadyRevealed);
        }
        if commitment(self.epoch, value) != *expected {
            return Err(BeaconError::RevealMismatch);
        }
        self.reveals.insert(peer, value.to_vec());
        Ok(())
    }

    pub fn status(&self) -> Status {
        Status {
            committed: self.commits.len(),
            revealed: self.reveals.len(),
            missing: self
                .commits
                .keys()
                .filter(|peer| !self.reveals.contains_key(*peer))
                .copied()
                .collect(),
        }
    }

    /// The epoch randomness, once every committed peer has revealed.
    ///
    /// Contributions are folded in peer order, each bound to its peer id, so
    /// the result does not depend on the order reveals arrived in. Returns
    /// `None` for an empty or incomplete epoch: there is nothing to randomize
    /// before someone participates, and a withheld reveal must stall the
    /// beacon instead of silently shrinking the contributor set.
    pub fn randomness(&self) -> Option<Node> {
        if self.commits.is_empty() || self.reveals.len() != self.commits.len() {
            return None;
        }
        let epoch = self.epoch.to_le_bytes();
        let mut parts: Vec<&[u8]> = Vec::with_capacity(1 + self.reveals.len() * 2);
        parts.push(&epoch);
        for (peer, value) in &self.reveals {
            parts.push(peer);
            parts.push(value);
        }
        Some(hash_parts(DOMAIN_RANDOMNESS, &parts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(byte: u8) -> PeerId {
        [byte; 32]
    }

    /// Runs one complete epoch with the given (peer, value) contributions,
    /// revealing in the given order.
    fn run(epoch: Epoch, contributions: &[(u8, &[u8])], reveal_order: &[usize]) -> Beacon {
        let mut beacon = Beacon::new(epoch);
        for (id, value) in contributions {
            beacon
                .accept_commit(peer(*id), commitment(epoch, value))
                .expect("commit");
        }
        for &i in reveal_order {
            beacon
                .reveal(peer(contributions[i].0), contributions[i].1)
                .expect("reveal");
        }
        beacon
    }

    #[test]
    fn complete_epoch_produces_randomness() {
        let beacon = run(7, &[(1, b"alice"), (2, b"bob"), (3, b"carol")], &[0, 1, 2]);
        assert_eq!(
            beacon.status(),
            Status {
                committed: 3,
                revealed: 3,
                missing: Vec::new()
            }
        );
        assert!(beacon.randomness().is_some());
    }

    #[test]
    fn randomness_is_independent_of_reveal_order() {
        let contributions: &[(u8, &[u8])] = &[(1, b"a"), (2, b"b"), (3, b"c")];
        let a = run(9, contributions, &[0, 1, 2]).randomness();
        let b = run(9, contributions, &[2, 0, 1]).randomness();
        let c = run(9, contributions, &[1, 2, 0]).randomness();
        assert_eq!(a, b);
        assert_eq!(b, c);
    }

    #[test]
    fn epoch_binds_commitment_and_output() {
        assert_ne!(commitment(1, b"x"), commitment(2, b"x"));
        let a = run(1, &[(1, b"x")], &[0]).randomness();
        let b = run(2, &[(1, b"x")], &[0]).randomness();
        assert_ne!(a, b);

        // A commitment from epoch 1 cannot be revealed in epoch 2.
        let mut beacon = Beacon::new(2);
        beacon
            .accept_commit(peer(1), commitment(1, b"x"))
            .expect("commit");
        assert_eq!(
            beacon.reveal(peer(1), b"x"),
            Err(BeaconError::RevealMismatch)
        );
    }

    #[test]
    fn peer_binding_prevents_transplanting_values() {
        // The same value from different peers must not produce the same output.
        let a = run(4, &[(1, b"v")], &[0]).randomness();
        let b = run(4, &[(2, b"v")], &[0]).randomness();
        assert_ne!(a, b);
    }

    #[test]
    fn reveal_without_commit_is_refused() {
        let mut beacon = Beacon::new(0);
        assert_eq!(beacon.reveal(peer(1), b"x"), Err(BeaconError::NotCommitted));
        assert_eq!(beacon.randomness(), None);
    }

    #[test]
    fn duplicate_commit_and_reveal_are_refused() {
        let mut beacon = Beacon::new(0);
        beacon
            .accept_commit(peer(1), commitment(0, b"x"))
            .expect("commit");
        assert_eq!(
            beacon.accept_commit(peer(1), commitment(0, b"y")),
            Err(BeaconError::AlreadyCommitted)
        );
        beacon.reveal(peer(1), b"x").expect("reveal");
        assert_eq!(
            beacon.reveal(peer(1), b"x"),
            Err(BeaconError::AlreadyRevealed)
        );
    }

    #[test]
    fn wrong_reveal_leaves_the_epoch_pending() {
        let mut beacon = Beacon::new(3);
        beacon
            .accept_commit(peer(1), commitment(3, b"honest"))
            .expect("commit");
        beacon
            .accept_commit(peer(2), commitment(3, b"other"))
            .expect("commit");
        assert_eq!(
            beacon.reveal(peer(1), b"lie"),
            Err(BeaconError::RevealMismatch)
        );
        beacon.reveal(peer(1), b"honest").expect("reveal");

        // Peer 2 has not revealed: the output must not silently exclude them.
        assert_eq!(beacon.randomness(), None);
        assert_eq!(
            beacon.status(),
            Status {
                committed: 2,
                revealed: 1,
                missing: vec![peer(2)]
            }
        );
    }

    #[test]
    fn empty_epoch_has_no_output() {
        let beacon = Beacon::new(0);
        assert_eq!(beacon.randomness(), None);
        assert_eq!(beacon.status(), Status::default());
    }

    #[test]
    fn single_participant_epoch_matches_the_devnet_today() {
        let beacon = run(0, &[(1, b"sequencer")], &[0]);
        assert!(beacon.randomness().is_some());
    }

    #[test]
    fn distinct_contributions_give_distinct_outputs() {
        let a = run(5, &[(1, b"a"), (2, b"b")], &[0, 1]).randomness();
        let b = run(5, &[(1, b"a"), (2, b"c")], &[0, 1]).randomness();
        let c = run(5, &[(1, b"b"), (2, b"b")], &[0, 1]).randomness();
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
    }
}
