//! The AMM as chain state: the pools a block's AMM records move.
//!
//! A record is the *action*, never the witness: [`PoolOp`] names a pool and
//! what to do to it, and [`AmmState::apply`] re-derives the note movement from
//! the prior state with [`MintedPool`]'s rule. The node therefore trusts
//! nothing a submitter says about reserves, notes or nullifiers; it only
//! checks that the notes the rule derives are the ones the block carries.
//!
//! This is the shape ADR 0006 left open: a block section and root like the
//! mints, replay from the block log, and no LP shares on a minted pool.
//! Ordinary exchange pools with shares stay in the devnet sandbox.

use std::collections::BTreeMap;

use drypt_asset::AssetId;
use drypt_note::Node;
use thiserror::Error;

use crate::custody::{CustodyError, MintedPool};
use crate::{Pair, Pool, PoolKey, Side};

/// Record tag: open (or bootstrap) a pool.
const TAG_OPEN: u8 = 0;
/// Record tag: swap in a pool.
const TAG_SWAP: u8 = 1;

/// Why a record was refused.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum StateError {
    /// The record is not a canonical encoding.
    #[error("amm record is malformed")]
    Codec,
    /// The pool rule refused the action.
    #[error(transparent)]
    Custody(#[from] CustodyError),
    /// A pool is already open for this key.
    #[error("a pool is already open for this pair")]
    PoolExists,
    /// No pool is open for this key.
    #[error("no pool is open for this pair")]
    UnknownPool,
}

/// One action a block can take on a pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolOp {
    /// Open a pool with both reserves funded. Non-zero virtual reserves price
    /// the pool without a donated counterpart (ADR 0006 Decision 2).
    Open {
        key: PoolKey,
        reserve_a: u128,
        reserve_b: u128,
        virtual_a: u128,
        virtual_b: u128,
    },
    /// Swap `amount_in` of `side` back, requiring at least `min_out`.
    Swap {
        key: PoolKey,
        side: Side,
        amount_in: u128,
        min_out: u128,
    },
}

impl PoolOp {
    /// Opens a pool with real reserves only.
    pub fn open(key: PoolKey, reserve_a: u128, reserve_b: u128) -> Self {
        Self::Open {
            key,
            reserve_a,
            reserve_b,
            virtual_a: 0,
            virtual_b: 0,
        }
    }

    /// The pool this record moves.
    pub fn key(&self) -> &PoolKey {
        match self {
            Self::Open { key, .. } | Self::Swap { key, .. } => key,
        }
    }

    /// The canonical wire encoding. The ledger commits to these bytes, so the
    /// encoding must be unique: every field is fixed-width or length-prefixed
    /// by construction (three 32-byte asset ids, then fixed-width values).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 96 + 65);
        match self {
            Self::Open {
                key,
                reserve_a,
                reserve_b,
                virtual_a,
                virtual_b,
            } => {
                out.push(TAG_OPEN);
                encode_key(&mut out, key);
                for value in [reserve_a, reserve_b, virtual_a, virtual_b] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
            Self::Swap {
                key,
                side,
                amount_in,
                min_out,
            } => {
                out.push(TAG_SWAP);
                encode_key(&mut out, key);
                out.push(match side {
                    Side::A => 0,
                    Side::B => 1,
                });
                out.extend_from_slice(&amount_in.to_le_bytes());
                out.extend_from_slice(&min_out.to_le_bytes());
            }
        }
        out
    }

    /// Decode the canonical encoding, rejecting anything non-canonical.
    pub fn decode(raw: &[u8]) -> Result<Self, StateError> {
        let mut reader = Reader::new(raw);
        let op = match reader.u8().ok_or(StateError::Codec)? {
            TAG_OPEN => {
                let key = reader.key().ok_or(StateError::Codec)?;
                let reserve_a = reader.u128().ok_or(StateError::Codec)?;
                let reserve_b = reader.u128().ok_or(StateError::Codec)?;
                let virtual_a = reader.u128().ok_or(StateError::Codec)?;
                let virtual_b = reader.u128().ok_or(StateError::Codec)?;
                Self::Open {
                    key,
                    reserve_a,
                    reserve_b,
                    virtual_a,
                    virtual_b,
                }
            }
            TAG_SWAP => {
                let key = reader.key().ok_or(StateError::Codec)?;
                let side = match reader.u8().ok_or(StateError::Codec)? {
                    0 => Side::A,
                    1 => Side::B,
                    _ => return Err(StateError::Codec),
                };
                let amount_in = reader.u128().ok_or(StateError::Codec)?;
                let min_out = reader.u128().ok_or(StateError::Codec)?;
                Self::Swap {
                    key,
                    side,
                    amount_in,
                    min_out,
                }
            }
            _ => return Err(StateError::Codec),
        };
        if !reader.is_empty() {
            return Err(StateError::Codec);
        }
        Ok(op)
    }
}

fn encode_key(out: &mut Vec<u8>, key: &PoolKey) {
    out.extend_from_slice(&key.pair().first());
    out.extend_from_slice(&key.pair().second());
    out.extend_from_slice(&key.venue());
}

/// What one record did, in terms the block must back.
///
/// `created` are the pool-note commitments the record adds and `spent` the
/// nullifiers it reveals: the node requires them in the block's own note and
/// nullifier lists, so a record can never move notes the block does not carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub created: Vec<Node>,
    pub spent: Vec<Node>,
    /// The fee this swap routed out of the reserve to the reward account.
    pub reward: u128,
    /// The pool after the record, for a caller that wants the receipt.
    pub pool: Pool,
}

/// Every minted pool, keyed by pair and venue.
///
/// Deterministic by construction: the same records from genesis produce the
/// same state, so a node rebuilds it from its block log and never stores it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AmmState {
    pools: BTreeMap<PoolKey, MintedPool>,
}

impl AmmState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &PoolKey) -> Option<&MintedPool> {
        self.pools.get(key)
    }

    /// Every pool, ordered by pair and venue.
    pub fn list(&self) -> impl Iterator<Item = (&PoolKey, &MintedPool)> {
        self.pools.iter()
    }

    pub fn len(&self) -> usize {
        self.pools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pools.is_empty()
    }

    /// Applies one encoded record. A refused record leaves the state untouched.
    pub fn apply(&mut self, raw: &[u8]) -> Result<Effect, StateError> {
        self.apply_op(&PoolOp::decode(raw)?)
    }

    /// Applies one record. A refused record leaves the state untouched.
    pub fn apply_op(&mut self, op: &PoolOp) -> Result<Effect, StateError> {
        match op {
            PoolOp::Open {
                key,
                reserve_a,
                reserve_b,
                virtual_a,
                virtual_b,
            } => {
                if self.pools.contains_key(key) {
                    return Err(StateError::PoolExists);
                }
                let pool = if *virtual_a == 0 && *virtual_b == 0 {
                    MintedPool::open_at(key.pair(), key.venue(), *reserve_a, *reserve_b)?
                } else {
                    MintedPool::bootstrap_at(
                        key.pair(),
                        key.venue(),
                        *reserve_a,
                        *reserve_b,
                        *virtual_a,
                        *virtual_b,
                    )?
                };
                let created = pool
                    .notes(Side::A)
                    .iter()
                    .chain(pool.notes(Side::B))
                    .map(|note| note.commitment(pool.program()))
                    .collect();
                let view = pool.pool();
                self.pools.insert(*key, pool);
                Ok(Effect {
                    created,
                    spent: Vec::new(),
                    reward: 0,
                    pool: view,
                })
            }
            PoolOp::Swap {
                key,
                side,
                amount_in,
                min_out,
            } => {
                let Some(pool) = self.pools.get(key) else {
                    return Err(StateError::UnknownPool);
                };
                // The swap runs on a copy: a refusal leaves the pool exactly as
                // it was, which is what makes a bad record inert.
                let mut next = pool.clone();
                let notes = next.swap(*side, *amount_in, *min_out)?;
                let created = notes
                    .created
                    .iter()
                    .map(|note| note.commitment(next.program()))
                    .collect();
                let spent = notes.spent.iter().map(|spent| spent.nullifier).collect();
                let view = next.pool();
                self.pools.insert(*key, next);
                Ok(Effect {
                    created,
                    spent,
                    reward: notes.reward,
                    pool: view,
                })
            }
        }
    }
}

/// Bounded reader over a record: no length field, so nothing to abuse.
struct Reader<'a> {
    raw: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(raw: &'a [u8]) -> Self {
        Self { raw, at: 0 }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.raw.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u128(&mut self) -> Option<u128> {
        let bytes = self.take(16)?;
        let mut raw = [0u8; 16];
        raw.copy_from_slice(bytes);
        Some(u128::from_le_bytes(raw))
    }

    fn asset(&mut self) -> Option<AssetId> {
        let bytes = self.take(32)?;
        let mut raw = [0u8; 32];
        raw.copy_from_slice(bytes);
        Some(raw)
    }

    fn key(&mut self) -> Option<PoolKey> {
        let first = self.asset()?;
        let second = self.asset()?;
        let venue = self.asset()?;
        Pair::new(first, second)
            .ok()
            .map(|pair| PoolKey::new(pair, venue))
    }

    fn is_empty(&self) -> bool {
        self.at == self.raw.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custody::PoolNote;
    use crate::WAD;

    fn native() -> AssetId {
        drypt_asset::NATIVE_ASSET
    }

    fn coin() -> AssetId {
        [7u8; 32]
    }

    fn key() -> PoolKey {
        PoolKey::sole(Pair::new(native(), coin()).expect("distinct assets"))
    }

    fn open(reserve_a: u128, reserve_b: u128) -> PoolOp {
        PoolOp::open(key(), reserve_a, reserve_b)
    }

    #[test]
    fn records_round_trip() {
        for op in [
            open(10 * WAD, 5 * WAD),
            PoolOp::Open {
                key: key(),
                reserve_a: 3,
                reserve_b: 4,
                virtual_a: 5,
                virtual_b: 6,
            },
            PoolOp::Swap {
                key: key(),
                side: Side::B,
                amount_in: 7,
                min_out: 8,
            },
        ] {
            assert_eq!(PoolOp::decode(&op.encode()), Ok(op));
        }
    }

    #[test]
    fn decode_rejects_non_canonical_records() {
        let raw = open(10, 5).encode();
        for cut in 0..raw.len() {
            assert_eq!(PoolOp::decode(&raw[..cut]), Err(StateError::Codec));
        }
        let mut trailing = raw.clone();
        trailing.push(0);
        assert_eq!(PoolOp::decode(&trailing), Err(StateError::Codec));

        // An unknown tag and a non-canonical side byte are both refused.
        let mut unknown = raw.clone();
        unknown[0] = 9;
        assert_eq!(PoolOp::decode(&unknown), Err(StateError::Codec));
        let swap = PoolOp::Swap {
            key: key(),
            side: Side::A,
            amount_in: 1,
            min_out: 0,
        };
        let mut bad_side = swap.encode();
        bad_side[97] = 2;
        assert_eq!(PoolOp::decode(&bad_side), Err(StateError::Codec));
    }

    #[test]
    fn open_funds_both_reserves_as_notes() {
        let mut state = AmmState::new();
        let effect = state.apply(&open(10 * WAD, 5 * WAD).encode()).expect("open");
        assert_eq!(effect.created.len(), 2, "one note per side");
        assert!(effect.spent.is_empty());
        assert_eq!(effect.pool.reserve_a, 10 * WAD);
        assert_eq!(effect.pool.reserve_b, 5 * WAD);
        let pool = state.get(&key()).expect("open");
        assert_eq!(pool.total(Side::A), 10 * WAD);
        assert_eq!(pool.total(Side::B), 5 * WAD);
        assert_eq!(state.len(), 1);
    }

    #[test]
    fn open_twice_is_refused_and_leaves_state_alone() {
        let mut state = AmmState::new();
        state.apply(&open(10, 5).encode()).expect("open");
        let before = state.clone();
        assert_eq!(state.apply(&open(9, 9).encode()), Err(StateError::PoolExists));
        assert_eq!(state, before);
    }

    #[test]
    fn swap_moves_reserves_and_names_its_notes() {
        let mut state = AmmState::new();
        state.apply(&open(10 * WAD, 100 * WAD).encode()).expect("open");
        let before = state.get(&key()).expect("open").pool();
        let op = PoolOp::Swap {
            key: key(),
            side: Side::A,
            amount_in: WAD,
            min_out: 0,
        };
        let effect = state.apply(&op.encode()).expect("swap");
        // Buying the coin with the native unit: the native side grows, the
        // coin side shrinks, and the difference is the fee.
        assert!(effect.pool.reserve_a > before.reserve_a);
        assert!(effect.pool.reserve_b < before.reserve_b);
        assert!(effect.reward > 0, "a minted pool routes its whole fee");
        assert!(!effect.spent.is_empty(), "the debit reveals nullifiers");
        assert!(!effect.created.is_empty(), "the credit mints fresh notes");
        // The notes still add up to the reserves: the custody invariant.
        let pool = state.get(&key()).expect("open");
        assert_eq!(pool.total(Side::A), effect.pool.reserve_a);
        assert_eq!(pool.total(Side::B), effect.pool.reserve_b);
    }

    #[test]
    fn a_refused_swap_leaves_the_pool_untouched() {
        let mut state = AmmState::new();
        state.apply(&open(10 * WAD, 100 * WAD).encode()).expect("open");
        let before = state.clone();
        // Impossible slippage bound: the rule refuses it.
        let op = PoolOp::Swap {
            key: key(),
            side: Side::A,
            amount_in: WAD,
            min_out: u128::MAX,
        };
        assert!(matches!(state.apply(&op.encode()), Err(StateError::Custody(_))));
        assert_eq!(state, before);
    }

    #[test]
    fn swap_on_an_unknown_pool_is_refused() {
        let mut state = AmmState::new();
        let op = PoolOp::Swap {
            key: key(),
            side: Side::A,
            amount_in: 1,
            min_out: 0,
        };
        assert_eq!(state.apply(&op.encode()), Err(StateError::UnknownPool));
    }

    #[test]
    fn replay_is_deterministic() {
        let records: Vec<Vec<u8>> = vec![
            open(10 * WAD, 100 * WAD).encode(),
            PoolOp::Swap {
                key: key(),
                side: Side::A,
                amount_in: WAD,
                min_out: 0,
            }
            .encode(),
            PoolOp::Swap {
                key: key(),
                side: Side::B,
                amount_in: WAD / 2,
                min_out: 0,
            }
            .encode(),
        ];
        let mut first = AmmState::new();
        let mut second = AmmState::new();
        for record in &records {
            first.apply(record).expect("first");
            second.apply(record).expect("second");
        }
        assert_eq!(first, second);
        let pool = first.get(&key()).expect("open");
        for side in [Side::A, Side::B] {
            let sum: u128 = pool
                .notes(side)
                .iter()
                .map(|note: &PoolNote| u128::from(note.amount))
                .sum();
            assert_eq!(sum, pool.total(side), "the notes add up to the reserve");
        }
    }
}
