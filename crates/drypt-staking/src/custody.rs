//! Stake custody: a note frozen into a stake, with an unlock height.
//!
//! A stake is registered under a public id, a commitment over the note and the
//! height it was frozen at, so two stakes of the same note are the same stake
//! and a note can never be frozen twice: the nullifier it reveals is recorded
//! for good, exactly as a spend's would be.
//!
//! Two heights bound a stake. It earns only from
//! [`MIN_STAKE_AGE_BLOCKS`] after it was created, so a stake cannot be created
//! just before a fee and diluted away from the stakers who earned it, and it
//! can only be thawed after [`UNBOND_BLOCKS`], so the principal cannot leave
//! the moment the reward lands.
//!
//! The age gate is enforced by keeping a young stake out of the reward account
//! until it is due. [`StakeCustody::advance`] enters the stakes whose age has
//! passed; a node calls it once per block, so every due stake enters at the
//! same height and the split between them is exact. A stake that is due but
//! not advanced reports nothing and earns nothing until it is: the error is
//! always on the pool's side.

use std::collections::BTreeMap;

use drypt_crypto::hash_parts;

use crate::{Error, RewardPool};

/// A 32-byte hash output.
pub type Node = [u8; 32];

/// The public id of a stake.
pub type StakeId = Node;

/// Blocks a stake must wait before its principal can be withdrawn.
pub const UNBOND_BLOCKS: u64 = 720;

/// Blocks a stake must age before it earns.
pub const MIN_STAKE_AGE_BLOCKS: u64 = 32;

/// Domain for a stake id.
pub const DOMAIN_STAKE_ID: &[u8] = b"drypt/staking/stake-id/v0";

/// The public id of the stake of `commitment` at `height`.
pub fn stake_id(commitment: &Node, height: u64) -> StakeId {
    hash_parts(DOMAIN_STAKE_ID, &[commitment, &height.to_le_bytes()])
}

/// The note a stake freezes, as the wallet sees it.
///
/// `amount` is public by design: staking is a privacy-reducing opt-in, and the
/// reward index is public, so anyone can check the accrued reward. The owner
/// is not part of this record; the spend key that authorises the thaw is the
/// note's own, checked where the note is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StakeNote {
    /// The note's leaf in the ledger's note tree.
    pub commitment: Node,
    /// The tag revealed when the note is spent.
    pub nullifier: Node,
    /// The staked amount, in the reward account's unit.
    pub amount: u128,
}

/// A note frozen into a stake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StakeRecord {
    id: StakeId,
    serial: u64,
    note: StakeNote,
    stake_height: u64,
    earning_since: u64,
    unlock_height: u64,
    active: bool,
}

impl StakeRecord {
    /// The public id.
    pub fn id(&self) -> StakeId {
        self.id
    }

    /// The key of this stake in the reward account.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// The note this stake froze.
    pub fn note(&self) -> StakeNote {
        self.note
    }

    /// The height the note was frozen at.
    pub fn stake_height(&self) -> u64 {
        self.stake_height
    }

    /// The height the stake starts earning at.
    pub fn earning_since(&self) -> u64 {
        self.earning_since
    }

    /// The earliest height the principal can be withdrawn at.
    pub fn unlock_height(&self) -> u64 {
        self.unlock_height
    }

    /// Whether the stake has entered the reward account.
    pub fn active(&self) -> bool {
        self.active
    }
}

/// What a thaw paid back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thawed {
    /// The staked amount, returned to the caller.
    pub principal: u128,
    /// The reward accrued up to the thaw.
    pub reward: u128,
}

/// The staking program's custody: frozen notes and their reward account.
///
/// One custody is the program of one asset, so it owns one [`RewardPool`].
#[derive(Clone, Debug, Default)]
pub struct StakeCustody {
    pool: RewardPool,
    records: BTreeMap<StakeId, StakeRecord>,
    /// Every staked note's nullifier, spent for good: a note freezes once.
    notes: BTreeMap<Node, StakeId>,
    next_serial: u64,
}

impl StakeCustody {
    /// An empty custody.
    pub fn new() -> Self {
        Self::default()
    }

    /// The reward account.
    pub fn pool(&self) -> &RewardPool {
        &self.pool
    }

    /// Credits a routed fee to the reward account.
    ///
    /// The AMM custody reports the reward part of a swap in
    /// `SwapNotes.reward`; the node credits it here, to the custody of the
    /// input asset, which is what makes the swap's fee reach stakers.
    pub fn deposit(&mut self, amount: u128) -> Result<(), Error> {
        self.pool.deposit(amount)
    }

    /// The record of `id`, if it is staked.
    pub fn stake_of(&self, id: &StakeId) -> Option<&StakeRecord> {
        self.records.get(id)
    }

    /// How many stakes are open.
    pub fn stake_count(&self) -> usize {
        self.records.len()
    }

    /// Every stake, in id order.
    pub fn stakes(&self) -> impl Iterator<Item = &StakeRecord> {
        self.records.values()
    }

    /// The stake id of a frozen note, if it is frozen.
    pub fn stake_of_note(&self, nullifier: &Node) -> Option<StakeId> {
        self.notes.get(nullifier).copied()
    }

    /// Freezes `note` at `height`, returning its stake id.
    ///
    /// The stake does not enter the reward account yet: it is entered by
    /// [`Self::advance`] once [`MIN_STAKE_AGE_BLOCKS`] have passed.
    pub fn stake(&mut self, note: StakeNote, height: u64) -> Result<StakeId, Error> {
        if note.amount == 0 {
            return Err(Error::ZeroAmount);
        }
        if self.notes.contains_key(&note.nullifier) {
            return Err(Error::AlreadyStaked);
        }
        let id = stake_id(&note.commitment, height);
        if self.records.contains_key(&id) {
            return Err(Error::AlreadyStaked);
        }
        let earning_since = height
            .checked_add(MIN_STAKE_AGE_BLOCKS)
            .ok_or(Error::Overflow)?;
        let unlock_height = height.checked_add(UNBOND_BLOCKS).ok_or(Error::Overflow)?;
        let serial = self.next_serial;
        self.next_serial = serial.checked_add(1).ok_or(Error::SerialExhausted)?;
        self.notes.insert(note.nullifier, id);
        self.records.insert(
            id,
            StakeRecord {
                id,
                serial,
                note,
                stake_height: height,
                earning_since,
                unlock_height,
                active: false,
            },
        );
        Ok(id)
    }

    /// Enters every stake that has aged into the reward account.
    ///
    /// Stakes are entered in id order, so the result depends only on the
    /// height, never on when the caller happened to run it.
    pub fn advance(&mut self, height: u64) -> Result<(), Error> {
        let due: Vec<(StakeId, u64, u128)> = self
            .records
            .values()
            .filter(|record| !record.active && record.earning_since <= height)
            .map(|record| (record.id, record.serial, record.note.amount))
            .collect();
        for (id, serial, amount) in due {
            self.pool.stake(serial, amount)?;
            if let Some(record) = self.records.get_mut(&id) {
                record.active = true;
            }
        }
        Ok(())
    }

    /// Reward the stake has accrued and not yet claimed.
    ///
    /// A stake that has not been entered reports nothing; see [`Self::advance`].
    pub fn accrued(&self, id: &StakeId) -> Result<u128, Error> {
        let record = self.records.get(id).ok_or(Error::UnknownStake)?;
        if !record.active {
            return Ok(0);
        }
        self.pool.accrued(record.serial)
    }

    /// Claims up to `amount` of the stake's reward at `height`.
    ///
    /// It never pays more than has accrued: the excess is refused, not
    /// truncated, so a wallet that asks for too much learns the real number.
    pub fn claim(&mut self, id: &StakeId, amount: u128, height: u64) -> Result<u128, Error> {
        self.advance(height)?;
        if amount == 0 {
            return Err(Error::ZeroAmount);
        }
        let record = *self.records.get(id).ok_or(Error::UnknownStake)?;
        let accrued = if record.active {
            self.pool.accrued(record.serial)?
        } else {
            0
        };
        if amount > accrued {
            return Err(Error::OverClaim {
                accrued,
                wanted: amount,
            });
        }
        self.pool.claim_up_to(record.serial, amount)
    }

    /// Thaws the stake at `height`, paying its reward and returning the
    /// principal.
    ///
    /// Refused before [`UNBOND_BLOCKS`] have passed since the stake was
    /// created, whatever the reward.
    pub fn unstake(&mut self, id: &StakeId, height: u64) -> Result<Thawed, Error> {
        self.advance(height)?;
        let record = *self.records.get(id).ok_or(Error::UnknownStake)?;
        if height < record.unlock_height {
            return Err(Error::Locked {
                unlock: record.unlock_height,
                height,
            });
        }
        let reward = self.pool.unstake(record.serial)?;
        self.records.remove(id);
        Ok(Thawed {
            principal: record.note.amount,
            reward,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAD: u128 = 1_000_000_000_000_000_000;

    fn note(seed: u8, amount: u128) -> StakeNote {
        StakeNote {
            commitment: [seed; 32],
            nullifier: [seed.wrapping_add(0x80); 32],
            amount,
        }
    }

    #[test]
    fn a_stake_earns_only_after_it_ages() {
        let mut custody = StakeCustody::new();
        let id = custody.stake(note(1, WAD), 100).unwrap();
        assert_eq!(custody.stake_of(&id).unwrap().earning_since(), 132);
        assert_eq!(custody.stake_of(&id).unwrap().unlock_height(), 820);

        // Nothing is staked in the reward account yet, so a fee parks.
        custody.pool.deposit(10).unwrap();
        custody.advance(131).unwrap();
        assert_eq!(custody.accrued(&id), Ok(0));
        assert_eq!(custody.pool().total_staked(), 0);

        // At the age the stake enters, and the first staker takes the parked fee.
        custody.advance(132).unwrap();
        assert!(custody.stake_of(&id).unwrap().active());
        assert_eq!(custody.accrued(&id), Ok(10));

        custody.pool.deposit(WAD).unwrap();
        assert_eq!(custody.accrued(&id), Ok(10 + WAD));
    }

    #[test]
    fn a_late_stake_earns_nothing_for_the_past() {
        let mut custody = StakeCustody::new();
        let first = custody.stake(note(1, WAD), 100).unwrap();
        custody.advance(132).unwrap();
        custody.pool.deposit(WAD).unwrap();
        assert_eq!(custody.accrued(&first), Ok(WAD));

        // Staked at 140 but entered at its age, 172: the fee of 132-172 is the
        // first stake's.
        let late = custody.stake(note(2, WAD), 140).unwrap();
        custody.advance(172).unwrap();
        assert_eq!(custody.accrued(&late), Ok(0));
        assert_eq!(custody.accrued(&first), Ok(WAD));

        // From 172 both share.
        custody.pool.deposit(WAD).unwrap();
        assert_eq!(custody.accrued(&first), Ok(WAD + WAD / 2));
        assert_eq!(custody.accrued(&late), Ok(WAD / 2));
    }

    #[test]
    fn a_note_cannot_be_staked_twice() {
        let mut custody = StakeCustody::new();
        custody.stake(note(1, WAD), 100).unwrap();
        // The same note at another height is still the same spent note.
        assert_eq!(custody.stake(note(1, WAD), 101), Err(Error::AlreadyStaked));
        assert_eq!(custody.stake_count(), 1);
    }

    #[test]
    fn a_stake_cannot_be_withdrawn_early() {
        let mut custody = StakeCustody::new();
        let id = custody.stake(note(1, WAD), 100).unwrap();
        custody.advance(132).unwrap();
        custody.pool.deposit(WAD).unwrap();
        assert_eq!(
            custody.unstake(&id, 819),
            Err(Error::Locked {
                unlock: 820,
                height: 819
            })
        );
        // Still there, still earning.
        assert!(custody.stake_of(&id).is_some());
        let thawed = custody.unstake(&id, 820).unwrap();
        assert_eq!(
            thawed,
            Thawed {
                principal: WAD,
                reward: WAD
            }
        );
        assert_eq!(custody.stake_of(&id), None);
    }

    #[test]
    fn a_claim_cannot_exceed_the_accrued_amount() {
        let mut custody = StakeCustody::new();
        let id = custody.stake(note(1, WAD), 100).unwrap();
        custody.advance(132).unwrap();
        custody.pool.deposit(3).unwrap();
        assert_eq!(custody.accrued(&id), Ok(3));
        assert_eq!(
            custody.claim(&id, 4, 140),
            Err(Error::OverClaim {
                accrued: 3,
                wanted: 4
            })
        );
        assert_eq!(custody.claim(&id, 2, 140), Ok(2));
        assert_eq!(custody.accrued(&id), Ok(1));
        assert_eq!(custody.claim(&id, 1, 140), Ok(1));
        assert_eq!(custody.claim(&id, 0, 140), Err(Error::ZeroAmount));
    }

    #[test]
    fn an_unknown_stake_is_refused() {
        let mut custody = StakeCustody::new();
        let id = [7u8; 32];
        assert_eq!(custody.accrued(&id), Err(Error::UnknownStake));
        assert_eq!(custody.claim(&id, 1, 0), Err(Error::UnknownStake));
        assert_eq!(custody.unstake(&id, u64::MAX), Err(Error::UnknownStake));
    }

    #[test]
    fn the_reward_account_holds_exactly_the_entered_stakes() {
        let mut custody = StakeCustody::new();
        let a = custody.stake(note(1, 3 * WAD), 10).unwrap();
        let b = custody.stake(note(2, WAD), 20).unwrap();
        custody.stake(note(3, WAD), 200).unwrap();
        // Due at 42, 52 and 232: the stake at 20 is not entered with the one at 10.
        custody.advance(42).unwrap();
        assert_eq!(custody.pool().total_staked(), 3 * WAD);
        custody.advance(232).unwrap();
        assert_eq!(custody.pool().total_staked(), 5 * WAD);

        custody.pool.deposit(11).unwrap();
        custody.claim(&a, 1, 300).unwrap();
        custody.unstake(&b, 800).unwrap();
        let entered: u128 = custody
            .records
            .values()
            .filter(|record| record.active)
            .map(|record| record.note.amount)
            .sum();
        assert_eq!(entered, custody.pool().total_staked());
    }

    #[test]
    fn a_routed_fee_funds_a_claim() {
        let mut custody = StakeCustody::new();
        let id = custody.stake(note(7, WAD), 0).unwrap();
        custody.advance(MIN_STAKE_AGE_BLOCKS).unwrap();
        assert_eq!(custody.accrued(&id).unwrap(), 0);

        // The AMM custody reports this as the reward of a swap.
        custody.deposit(WAD).unwrap();
        assert_eq!(custody.accrued(&id).unwrap(), WAD);
        assert_eq!(custody.claim(&id, WAD, 100).unwrap(), WAD);
        assert_eq!(custody.pool().claimed(), WAD);
        assert_eq!(custody.pool().deposited(), WAD);
    }
}
