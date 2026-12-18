//! Program-owned note custody for a minted pool.
//!
//! A minted pool is a note holder whose owner tag commits to the pool program
//! rather than to a key. The program is `(pair, rule version)`, and its owner
//! tag and nullifier key are public by design: a spend is authorised by the
//! pool's rule (constant product, fee, slippage bound), not by a signature.
//! Pool notes are therefore public notes; no KEM envelope is involved, and a
//! node can recompute every commitment and nullifier from data it already has.
//!
//! A side's reserve is held as many notes because a note amount is a `u64`
//! while a WAD reserve is a `u128`. Each note carries a per-side serial, so its
//! `rho` (and therefore its commitment and nullifier) is unique forever.
//!
//! The unit a node validates is the transition: the notes spent and the notes
//! created by one swap. [`MintedPool::replay`] re-derives that transition from
//! the prior state and refuses anything that differs. Until the swap circuit
//! exists, this re-derivation is the trust anchor: the same one the ledger
//! already has for every nullifier.

use drypt_asset::AssetId;
use drypt_crypto::{Blake3Hasher, hash_parts};
use drypt_note::{Note, Node};
use thiserror::Error;

use crate::{Amm, Error as PoolError, Pair, Pool, Quote, Side, Swap};

/// Domain for a pool program id.
pub const DOMAIN_PROGRAM: &[u8] = b"drypt/amm/program/v0";
/// Domain for the owner tag a program's notes carry.
pub const DOMAIN_PROGRAM_OWNER: &[u8] = b"drypt/amm/program-owner/v0";
/// Domain for the public nullifier key of a program's notes.
pub const DOMAIN_PROGRAM_NULLIFIER_KEY: &[u8] = b"drypt/amm/program-nullifier-key/v0";
/// Domain for a pool note's `rho`.
pub const DOMAIN_POOL_RHO: &[u8] = b"drypt/amm/pool-rho/v0";

/// The pool program: what a minted pool's notes are owned by.
///
/// It commits to the canonical pair, the venue and the rule version, so a note
/// for one pool can never be spent as a note for another, a second venue is a
/// second owner rather than a shared reserve, and a rule change is a new
/// program rather than a silent upgrade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    pair: Pair,
    venue: AssetId,
}

impl Program {
    /// The rule this version implements: constant product, with the whole
    /// fee of a minted pool routed to the reward account.
    ///
    /// Version 0 kept the fee in the reserve. A minted pool has no LP who
    /// could redeem it, so version 1 pays it to stakers instead, and the
    /// reserve only holds what the notes back.
    pub const RULE: u32 = 1;

    pub fn new(pair: Pair, venue: AssetId) -> Self {
        Self { pair, venue }
    }

    /// The program of a pair's original pool.
    pub fn sole(pair: Pair) -> Self {
        Self::new(pair, crate::PoolKey::DEFAULT_VENUE)
    }

    pub fn pair(&self) -> Pair {
        self.pair
    }

    pub fn venue(&self) -> AssetId {
        self.venue
    }

    /// The program id: a commitment to the pair, the venue and the rule
    /// version.
    pub fn id(&self) -> Node {
        hash_parts(
            DOMAIN_PROGRAM,
            &[
                &self.pair.first(),
                &self.pair.second(),
                &self.venue,
                &Self::RULE.to_le_bytes(),
            ],
        )
    }

    /// The owner tag every note of this program carries.
    ///
    /// It is public: the owner is the rule, and anyone can check that a note
    /// belongs to the pool.
    pub fn owner(&self) -> Node {
        hash_parts(DOMAIN_PROGRAM_OWNER, &[&self.id()])
    }

    /// The nullifier key of this program's notes.
    ///
    /// Also public: a nullifier is a tag for double-spend detection, and the
    /// authorisation to spend is the rule, not knowledge of a secret.
    pub fn nullifier_key(&self) -> Node {
        hash_parts(DOMAIN_PROGRAM_NULLIFIER_KEY, &[&self.id()])
    }

    /// `rho` of the note with `serial` on `side`.
    pub fn rho(&self, side: Side, serial: u64) -> Node {
        let tag = match side {
            Side::A => 0u8,
            Side::B => 1u8,
        };
        hash_parts(
            DOMAIN_POOL_RHO,
            &[&self.id(), &[tag], &serial.to_le_bytes()],
        )
    }
}

/// One note of a pool reserve.
///
/// The opening is public: `amount`, the program owner tag and `rho` are all
/// derivable from pool state. `serial` is what makes `rho` unique.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolNote {
    pub side: Side,
    pub serial: u64,
    pub amount: u64,
    pub asset: AssetId,
}

impl PoolNote {
    /// The ledger note this pool note is.
    pub fn note(&self, program: &Program) -> Note {
        Note {
            amount: self.amount,
            owner: program.owner(),
            rho: program.rho(self.side, self.serial),
            asset: self.asset,
        }
    }

    /// Its leaf in the ledger's note tree.
    pub fn commitment(&self, program: &Program) -> Node {
        self.note(program).commitment(&Blake3Hasher)
    }

    /// The tag revealed when it is spent.
    pub fn nullifier(&self, program: &Program) -> Node {
        self.note(program)
            .nullifier(&program.nullifier_key(), &Blake3Hasher)
    }
}

/// A spent pool note and the nullifier it reveals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spent {
    pub note: PoolNote,
    pub nullifier: Node,
}

/// Why a custody transition was refused.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum CustodyError {
    /// The pool arithmetic failed.
    #[error("pool arithmetic failed: {0}")]
    Pool(#[from] PoolError),
    /// The reserve does not hold enough for the requested debit.
    #[error("reserve holds {held} but {wanted} is needed")]
    ShortReserve { held: u128, wanted: u128 },
    /// A reserve total would not fit.
    #[error("reserve total overflow")]
    Overflow,
    /// The per-side serial ran out.
    #[error("note serial exhausted")]
    SerialExhausted,
    /// The claimed transition is not the one the rule derives.
    #[error("transition does not match the rule: {0}")]
    BadTransition(&'static str),
}

/// One side of a pool reserve: its live notes, the next serial and the total.
///
/// The total always equals the sum of the notes; the differential tests hold
/// that against [`Amm`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reserve {
    notes: Vec<PoolNote>,
    next_serial: u64,
    total: u128,
}

impl Reserve {
    pub fn total(&self) -> u128 {
        self.total
    }

    pub fn notes(&self) -> &[PoolNote] {
        &self.notes
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// Adds `amount` of `asset`, splitting it into `u64`-sized notes.
    fn credit(
        &mut self,
        side: Side,
        asset: AssetId,
        amount: u128,
    ) -> Result<Vec<PoolNote>, CustodyError> {
        let mut created = Vec::new();
        let mut left = amount;
        while left > 0 {
            let chunk = left.min(u128::from(u64::MAX));
            let note = self.mint(
                side,
                asset,
                u64::try_from(chunk).map_err(|_| CustodyError::Overflow)?,
            )?;
            created.push(note);
            left -= chunk;
        }
        Ok(created)
    }

    /// Removes `amount` of `asset`, spending the fewest notes and returning the
    /// spent notes plus any change notes.
    fn debit(
        &mut self,
        program: &Program,
        side: Side,
        asset: AssetId,
        amount: u128,
    ) -> Result<(Vec<Spent>, Vec<PoolNote>), CustodyError> {
        if amount > self.total {
            return Err(CustodyError::ShortReserve {
                held: self.total,
                wanted: amount,
            });
        }
        let mut left = amount;
        let mut spent = Vec::new();
        let mut created = Vec::new();
        while left > 0 {
            let Some(index) = self.largest() else {
                return Err(CustodyError::ShortReserve {
                    held: self.total,
                    wanted: amount,
                });
            };
            let note = self.notes.remove(index);
            self.total -= u128::from(note.amount);
            spent.push(Spent {
                nullifier: note.nullifier(program),
                note: note.clone(),
            });
            if u128::from(note.amount) > left {
                let leftover = u64::try_from(left).map_err(|_| CustodyError::Overflow)?;
                created.push(self.mint(side, asset, note.amount - leftover)?);
                left = 0;
            } else {
                left -= u128::from(note.amount);
            }
        }
        Ok((spent, created))
    }

    /// Index of the largest live note, so a debit spends the fewest notes.
    fn largest(&self) -> Option<usize> {
        self.notes
            .iter()
            .enumerate()
            .max_by_key(|(_, note)| note.amount)
            .map(|(index, _)| index)
    }

    /// Appends one note with the next serial.
    fn mint(&mut self, side: Side, asset: AssetId, amount: u64) -> Result<PoolNote, CustodyError> {
        let serial = self.next_serial;
        self.next_serial = serial
            .checked_add(1)
            .ok_or(CustodyError::SerialExhausted)?;
        self.total = self
            .total
            .checked_add(u128::from(amount))
            .ok_or(CustodyError::Overflow)?;
        let note = PoolNote {
            side,
            serial,
            amount,
            asset,
        };
        self.notes.push(note.clone());
        Ok(note)
    }
}

/// What one swap did to the pool's notes.
///
/// This is the witness a node checks with [`MintedPool::replay`]: the action,
/// the notes it spent and created, and the reserve movement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwapNotes {
    pub side: Side,
    pub amount_in: u128,
    pub min_out: u128,
    pub swap: Swap,
    /// The fee routed out of the reserve to the input asset's reward account.
    ///
    /// A minted pool has no LP shares, so the whole fee is routed. The node
    /// credits it to the account stakers of that asset share, and
    /// `amount_in == swap.amount_in - reward + reward` is value conservation.
    pub reward: u128,
    pub spent: Vec<Spent>,
    pub created: Vec<PoolNote>,
    pub before: Pool,
    pub after: Pool,
}

/// A pool whose reserves are program-owned notes and whose rule is [`Amm`].
///
/// It has no LP shares: a minted pool has no owner who could redeem the
/// supply. Liquidity only grows by fees and donations, which is the point
/// (see `docs/adr/0006-minted-pools.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MintedPool {
    program: Program,
    amm: Amm,
    a: Reserve,
    b: Reserve,
}

/// The action a transition claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Swap {
        side: Side,
        amount_in: u128,
        min_out: u128,
    },
}

impl MintedPool {
    /// Opens a pool with both sides funded at a pair's original venue.
    ///
    /// In a genesis split, `reserve_a` is the minted supply and the note it
    /// becomes is exactly the commitment the `Mint` record authorises.
    pub fn open(pair: Pair, reserve_a: u128, reserve_b: u128) -> Result<Self, CustodyError> {
        Self::open_at(pair, crate::PoolKey::DEFAULT_VENUE, reserve_a, reserve_b)
    }

    /// Opens a pool at `venue`: a second pool for the same pair with its own
    /// program, its own notes and its own reserves.
    pub fn open_at(
        pair: Pair,
        venue: AssetId,
        reserve_a: u128,
        reserve_b: u128,
    ) -> Result<Self, CustodyError> {
        let mut amm = Amm::new();
        amm.add_liquidity(reserve_a, reserve_b)?;
        let program = Program::new(pair, venue);
        let mut a = Reserve::default();
        a.credit(Side::A, pair.first(), reserve_a)?;
        let mut b = Reserve::default();
        b.credit(Side::B, pair.second(), reserve_b)?;
        Ok(Self {
            program,
            amm,
            a,
            b,
        })
    }

    /// Opens a pool that prices against virtual depth.
    ///
    /// The real reserves are the notes; the virtual depth only prices trades,
    /// so a pool with `reserve_b = 0` and `virtual_b = v` still has a finite
    /// price and no patron had to donate to set it (ADR 0006 Decision 2). The
    /// curve caps any payout at the real reserve, so the virtual side is never
    /// spent, and [`MintedPool::replay`] still requires the notes to add up to
    /// the real reserves exactly.
    pub fn bootstrap_at(
        pair: Pair,
        venue: AssetId,
        reserve_a: u128,
        reserve_b: u128,
        virtual_a: u128,
        virtual_b: u128,
    ) -> Result<Self, CustodyError> {
        let amm = Amm::open_with_virtual(reserve_a, reserve_b, virtual_a, virtual_b)?;
        let program = Program::new(pair, venue);
        let mut a = Reserve::default();
        a.credit(Side::A, pair.first(), reserve_a)?;
        let mut b = Reserve::default();
        b.credit(Side::B, pair.second(), reserve_b)?;
        Ok(Self {
            program,
            amm,
            a,
            b,
        })
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn pool(&self) -> Pool {
        self.amm.pool()
    }

    pub fn quote(&self, side: Side, amount_in: u128) -> Result<Quote, PoolError> {
        self.amm.quote(side, amount_in)
    }

    /// The live notes of one side.
    pub fn notes(&self, side: Side) -> &[PoolNote] {
        match side {
            Side::A => self.a.notes(),
            Side::B => self.b.notes(),
        }
    }

    /// The reserve total of one side.
    pub fn total(&self, side: Side) -> u128 {
        match side {
            Side::A => self.a.total(),
            Side::B => self.b.total(),
        }
    }

    /// Swaps `amount_in` of `side`, requiring at least `min_out` back.
    ///
    /// The note movement happens on copies first, so a refused swap (slippage,
    /// arithmetic) leaves both the reserves and the notes untouched.
    pub fn swap(
        &mut self,
        side: Side,
        amount_in: u128,
        min_out: u128,
    ) -> Result<SwapNotes, CustodyError> {
        let action = Action::Swap {
            side,
            amount_in,
            min_out,
        };
        let (transition, next) = advance(&self.program, &self.amm, &self.a, &self.b, &action)?;
        *self = next;
        Ok(transition)
    }

    /// Re-derives a claimed transition from this state and returns the pool it
    /// would produce, or refuses it.
    ///
    /// This is the node's validator: it trusts nothing in the witness beyond
    /// what the rule reproduces exactly.
    pub fn replay(&self, transition: &SwapNotes) -> Result<Self, CustodyError> {
        let action = Action::Swap {
            side: transition.side,
            amount_in: transition.amount_in,
            min_out: transition.min_out,
        };
        let (expected, next) = advance(&self.program, &self.amm, &self.a, &self.b, &action)?;
        if expected != *transition {
            return Err(CustodyError::BadTransition(
                "the transition is not what the rule derives",
            ));
        }
        Ok(next)
    }
}

/// The rule: one action from one state, producing the witness and the next
/// state. Both [`MintedPool::swap`] and [`MintedPool::replay`] go through it,
/// so there is exactly one implementation of what a valid transition is.
fn advance(
    program: &Program,
    amm: &Amm,
    a: &Reserve,
    b: &Reserve,
    action: &Action,
) -> Result<(SwapNotes, MintedPool), CustodyError> {
    if a.total() != amm.pool().reserve_a || b.total() != amm.pool().reserve_b {
        return Err(CustodyError::BadTransition(
            "the notes do not add up to the reserves",
        ));
    }
    let Action::Swap {
        side,
        amount_in,
        min_out,
    } = *action;
    let pair = program.pair();
    let (input_side, input_asset, output_side, output_asset) = match side {
        Side::A => (Side::A, pair.first(), Side::B, pair.second()),
        Side::B => (Side::B, pair.second(), Side::A, pair.first()),
    };

    let mut next_amm = amm.clone();
    let swap = next_amm.swap(side, amount_in, min_out)?;

    // A minted pool has no LP shares, so the whole fee is the reward part:
    // it leaves the reserve and is credited to the input asset's account.
    let reward = swap.fee;
    next_amm.settle(input_side, reward)?;

    let mut next_a = a.clone();
    let mut next_b = b.clone();
    let (spent, created) = {
        let (input, output) = match side {
            Side::A => (&mut next_a, &mut next_b),
            Side::B => (&mut next_b, &mut next_a),
        };
        let (spent, mut created) = output.debit(program, output_side, output_asset, swap.amount_out)?;
        created.extend(input.credit(input_side, input_asset, amount_in - reward)?);
        (spent, created)
    };

    if next_a.total() != next_amm.pool().reserve_a || next_b.total() != next_amm.pool().reserve_b {
        return Err(CustodyError::BadTransition(
            "the notes do not add up to the reserves",
        ));
    }

    let transition = SwapNotes {
        side,
        amount_in,
        min_out,
        swap,
        reward,
        spent,
        created,
        before: amm.pool(),
        after: next_amm.pool(),
    };
    Ok((
        transition,
        MintedPool {
            program: *program,
            amm: next_amm,
            a: next_a,
            b: next_b,
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use drypt_asset::{Descriptor, Mint, issuer_key};
    use drypt_crypto::dsa_verifying_key;
    use drypt_stable::{WAD, full_mul};

    use super::*;

    fn pair() -> Pair {
        Pair::new([1u8; 32], [2u8; 32]).expect("pair")
    }

    /// Deterministic pseudo-random source: the tests must not depend on the
    /// machine's RNG.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0
        }
    }

    #[test]
    fn the_program_identity_is_stable_and_pair_scoped() {
        let program = Program::sole(pair());
        assert_eq!(program, Program::sole(pair()));
        assert_eq!(program.owner(), Program::sole(pair()).owner());
        assert_ne!(
            program.owner(),
            Program::sole(Pair::new([1u8; 32], [3u8; 32]).unwrap()).owner()
        );
        assert_ne!(program.owner(), program.nullifier_key());
        assert_ne!(program.rho(Side::A, 0), program.rho(Side::B, 0));
        assert_ne!(program.rho(Side::A, 0), program.rho(Side::A, 1));
    }

    #[test]
    fn a_second_venue_is_a_second_program() {
        // The same pair at another venue has its own id, owner and notes: one
        // pool is never the only owner of a pair's liquidity.
        let first = Program::sole(pair());
        let second = Program::new(pair(), [7u8; 32]);
        assert_ne!(first.id(), second.id());
        assert_ne!(first.owner(), second.owner());
        assert_ne!(first.nullifier_key(), second.nullifier_key());
        assert_ne!(first.rho(Side::A, 0), second.rho(Side::A, 0));

        let one = MintedPool::open_at(pair(), [0u8; 32], 100 * WAD, 100 * WAD).expect("pool");
        let two = MintedPool::open_at(pair(), [7u8; 32], 100 * WAD, 100 * WAD).expect("pool");
        assert_ne!(
            one.notes(Side::A)[0].commitment(one.program()),
            two.notes(Side::A)[0].commitment(two.program())
        );
    }

    #[test]
    fn a_pool_note_is_a_real_ledger_note() {
        let program = Program::sole(pair());
        let note = PoolNote {
            side: Side::A,
            serial: 3,
            amount: 42,
            asset: pair().first(),
        };
        let ledger = note.note(&program);
        assert_eq!(ledger.owner, program.owner());
        assert_eq!(ledger.rho, program.rho(Side::A, 3));
        assert_eq!(ledger.amount, 42);
        assert_eq!(note.commitment(&program), ledger.commitment(&Blake3Hasher));
        assert_eq!(
            note.nullifier(&program),
            ledger.nullifier(&program.nullifier_key(), &Blake3Hasher)
        );
    }

    #[test]
    fn reserve_totals_are_exact_across_the_u64_boundary() {
        let program = Program::sole(pair());
        let mut reserve = Reserve::default();
        let amount = 100 * WAD;
        reserve.credit(Side::A, pair().first(), amount).unwrap();
        assert_eq!(reserve.total(), amount);
        assert!(reserve.notes().len() > 1, "a WAD reserve needs several u64 notes");
        assert!(reserve.notes().iter().all(|note| note.amount > 0));
        let commitments: BTreeSet<_> = reserve
            .notes()
            .iter()
            .map(|note| note.commitment(&program))
            .collect();
        assert_eq!(commitments.len(), reserve.notes().len());

        let (spent, created) = reserve
            .debit(&program, Side::A, pair().first(), 40 * WAD)
            .unwrap();
        assert_eq!(reserve.total(), 60 * WAD);
        assert!(!spent.is_empty());
        // A partial note returns change; a full spend does not.
        assert!(created.iter().all(|note| note.amount > 0));
        // What was spent is what was taken plus what came back as change.
        let spent_sum: u128 = spent.iter().map(|s| u128::from(s.note.amount)).sum();
        let change_sum: u128 = created.iter().map(|note| u128::from(note.amount)).sum();
        assert_eq!(spent_sum, 40 * WAD + change_sum);
    }

    #[test]
    fn a_short_debit_is_refused() {
        let program = Program::sole(pair());
        let mut reserve = Reserve::default();
        reserve.credit(Side::A, pair().first(), WAD).unwrap();
        assert_eq!(
            reserve.debit(&program, Side::A, pair().first(), WAD + 1),
            Err(CustodyError::ShortReserve {
                held: WAD,
                wanted: WAD + 1
            })
        );
        assert_eq!(reserve.total(), WAD);
    }

    #[test]
    fn the_genesis_note_is_what_the_mint_authorises() {
        let seed = [9u8; 32];
        let descriptor = Descriptor::issued(
            "Minted",
            "MNT",
            6,
            issuer_key(&dsa_verifying_key(&seed)),
        )
        .expect("descriptor");
        let asset = descriptor.id();
        let pair = Pair::new(asset, [2u8; 32]).expect("pair");
        let program = Program::sole(pair);
        let supply = 1_000_000u64;
        // The pair is canonical, so the minted asset may be either side.
        let side = pair.side(&asset).expect("the asset is in the pair");

        // The genesis split: the mint's commitment is the pool's first note.
        let genesis = PoolNote {
            side,
            serial: 0,
            amount: supply,
            asset,
        };
        let mint = Mint::authorize(&seed, descriptor, supply, genesis.commitment(&program));
        assert!(mint.signed());
        assert_eq!(mint.asset, asset);
        assert_eq!(mint.commitment, genesis.commitment(&program));

        // Opening the pool makes exactly that note, so the mint is bound to
        // the note the pool actually holds.
        let (reserve_a, reserve_b) = match side {
            Side::A => (u128::from(supply), 10 * WAD),
            Side::B => (10 * WAD, u128::from(supply)),
        };
        let pool = MintedPool::open(pair, reserve_a, reserve_b).expect("pool");
        assert_eq!(pool.notes(side)[0], genesis);
        assert_eq!(pool.total(side), u128::from(supply));
    }

    #[test]
    fn every_swap_keeps_the_notes_equal_to_the_amm() {
        let pair = pair();
        let mut pool = MintedPool::open(pair, 1_000 * WAD, 1_000 * WAD).expect("pool");
        let mut amm = Amm::new();
        amm.add_liquidity(1_000 * WAD, 1_000 * WAD).unwrap();

        let mut rng = Lcg(7);
        let mut nullifiers = BTreeSet::new();
        let mut commitments = BTreeSet::new();
        for _ in 0..200 {
            let side = if rng.next() & 1 == 0 { Side::A } else { Side::B };
            let reserve = match side {
                Side::A => amm.pool().reserve_a,
                Side::B => amm.pool().reserve_b,
            };
            let amount = (u128::from(rng.next()) % (reserve / 4).max(1)) + 1;
            let before = full_mul(amm.pool().reserve_a, amm.pool().reserve_b);

            let snapshot = pool.clone();
            let transition = pool.swap(side, amount, 0).expect("swap");
            amm.swap(side, amount, 0).expect("amm swap");
            // The reference routes the same fee out that the custody does.
            amm.settle(side, transition.reward).expect("settle");

            // A minted pool has no LP shares: the whole fee is the reward.
            assert_eq!(transition.reward, transition.swap.fee);
            assert_eq!(pool.pool(), amm.pool());
            assert_eq!(pool.total(Side::A), amm.pool().reserve_a);
            assert_eq!(pool.total(Side::B), amm.pool().reserve_b);

            // Fees never shrink the pool: k is monotone across every swap.
            let after = full_mul(amm.pool().reserve_a, amm.pool().reserve_b);
            assert!(after >= before, "k decreased");

            // Every nullifier is spent once and every commitment is new.
            for spent in &transition.spent {
                assert!(nullifiers.insert(spent.nullifier), "nullifier reused");
            }
            for note in &transition.created {
                assert!(commitments.insert(note.commitment(pool.program())), "commitment reused");
            }

            // The witness replays against the prior state and not against the
            // state it produced.
            let replayed = snapshot.replay(&transition).expect("replay");
            assert_eq!(replayed.pool(), pool.pool());
            assert_eq!(replayed.notes(Side::A), pool.notes(Side::A));
            assert_eq!(replayed.notes(Side::B), pool.notes(Side::B));
            assert!(pool.replay(&transition).is_err(), "a spent transition replays");
        }
    }

    #[test]
    fn the_reward_leaves_the_reserve_and_funds_a_claim() {
        use drypt_staking::RewardPool;

        let mut pool = MintedPool::open(pair(), 1_000 * WAD, 1_000 * WAD).expect("pool");
        let mut account = RewardPool::new();
        account.stake(0, 100 * WAD).expect("stake");

        let mut routed = 0u128;
        let mut rng = Lcg(11);
        for _ in 0..50 {
            let side = if rng.next() & 1 == 0 { Side::A } else { Side::B };
            let amount = (u128::from(rng.next()) % (100 * WAD)) + 1;
            let before = full_mul(pool.pool().reserve_a, pool.pool().reserve_b);
            let notes = pool.total(Side::A) + pool.total(Side::B);

            let transition = pool.swap(side, amount, 0).expect("swap");
            routed += transition.reward;
            account.deposit(transition.reward).expect("deposit");

            // Value conservation: what came in is what the notes kept, what
            // the trader took out, and what went to the reward account.
            let after = pool.total(Side::A) + pool.total(Side::B);
            assert_eq!(notes + amount, after + transition.swap.amount_out + transition.reward);

            // Routing the whole fee out still never shrinks k.
            let now = full_mul(pool.pool().reserve_a, pool.pool().reserve_b);
            assert!(now >= before, "k decreased");
        }

        assert_eq!(account.deposited(), routed);
        let claimed = account.claim(0).expect("claim");
        assert_eq!(account.claimed(), claimed);
        // The account keeps the rounding: claims plus what stays never exceed
        // what the swaps routed, and together they are exactly it.
        assert!(claimed <= routed);
        assert_eq!(
            account.deposited(),
            claimed + account.remainder() + account.dust() / WAD
        );
        assert_eq!(account.total_staked(), 100 * WAD);
    }

    #[test]
    fn a_tampered_transition_is_refused() {
        let mut pool = MintedPool::open(pair(), 100 * WAD, 100 * WAD).expect("pool");
        let snapshot = pool.clone();
        let transition = pool.swap(Side::A, WAD, 0).expect("swap");

        let mut wrong_amount = transition.clone();
        wrong_amount.created[0].amount += 1;
        assert!(matches!(
            snapshot.replay(&wrong_amount),
            Err(CustodyError::BadTransition(_))
        ));

        let mut wrong_nullifier = transition.clone();
        wrong_nullifier.spent[0].nullifier[0] ^= 1;
        assert!(snapshot.replay(&wrong_nullifier).is_err());

        let mut wrong_out = transition.clone();
        wrong_out.swap.amount_out -= 1;
        assert!(snapshot.replay(&wrong_out).is_err());

        let mut wrong_reward = transition.clone();
        wrong_reward.reward -= 1;
        assert!(snapshot.replay(&wrong_reward).is_err());

        assert!(snapshot.replay(&transition).is_ok());
    }

    #[test]
    fn a_refused_swap_moves_neither_reserves_nor_notes() {
        let mut pool = MintedPool::open(pair(), 100 * WAD, 100 * WAD).expect("pool");
        let before = pool.pool();
        let notes_a = pool.notes(Side::A).to_vec();
        let notes_b = pool.notes(Side::B).to_vec();
        assert_eq!(
            pool.swap(Side::A, WAD, 2 * WAD),
            Err(CustodyError::Pool(PoolError::SlippageExceeded))
        );
        assert_eq!(pool.pool(), before);
        assert_eq!(pool.notes(Side::A), notes_a);
        assert_eq!(pool.notes(Side::B), notes_b);
    }

    #[test]
    fn a_bootstrapped_pool_prices_without_a_donation_and_never_spends_depth() {
        let pair = pair();
        // The whole A supply, no B at all, virtual B depth: the minted pool
        // starts with a price nobody chose and no donated B note.
        let mut pool =
            MintedPool::bootstrap_at(pair, crate::PoolKey::DEFAULT_VENUE, 1_000 * WAD, 0, 0, 100 * WAD)
                .expect("bootstrap");
        assert_eq!(pool.total(Side::B), 0);
        assert!(pool.notes(Side::B).is_empty());
        assert_eq!(pool.program().pair(), pair);

        // The first buy works with no B reserve behind it.
        let quote = pool.quote(Side::B, WAD).expect("finite price");
        let bought = pool.swap(Side::B, WAD, 0).expect("buy");
        assert_eq!(bought.swap.amount_out, quote.amount_out);
        assert_eq!(pool.total(Side::B), WAD - bought.reward);

        // Selling A can take at most the B the notes really hold, and the
        // witness still replays exactly.
        let snapshot = pool.clone();
        let real_b = pool.total(Side::B);
        let quote = pool.quote(Side::A, 100_000 * WAD).expect("quote");
        assert_eq!(quote.amount_out, real_b);
        let sold = pool.swap(Side::A, 100_000 * WAD, 0).expect("sell");
        assert_eq!(sold.swap.amount_out, real_b);
        assert_eq!(pool.total(Side::B), 0);
        let replayed = snapshot.replay(&sold).expect("replay");
        assert_eq!(replayed.pool(), pool.pool());
        assert_eq!(replayed.notes(Side::B), pool.notes(Side::B));
    }

    #[test]
    fn a_pool_opened_with_a_zero_side_is_refused() {
        assert!(matches!(
            MintedPool::open(pair(), WAD, 0),
            Err(CustodyError::Pool(PoolError::ZeroAmount))
        ));
        assert!(matches!(
            MintedPool::open(pair(), 0, WAD),
            Err(CustodyError::Pool(PoolError::ZeroAmount))
        ));
    }
}
