//! drypt-consensus: the devnet sequencer and its fork choice.
//!
//! One sequencer orders pending entries into blocks, and [`Chain`] decides
//! which branch it is producing on: every block is validated against its
//! parent before it enters the tree, the highest chain wins, ties break on the
//! smaller block id, and a winning branch abandons the old one. [`Consensus`]
//! adds the peer bookkeeping around that choice (announcements, requests,
//! orphan blocks); [`Connection`] is a framed TCP transport for its messages.
//!
//! The sequencer drains a FIFO mempool and drops any entry the ledger refuses
//! instead of retrying it forever. Blocks are the same canonical
//! [`drypt_ledger::Block`] every node applies, so the sequencer is a producer,
//! not a second state machine.
//!
//! [`Beacon`] is the epoch-randomness primitive for multi-producer selection:
//! a commit-reveal round whose output is fixed before anyone can grind it.

#![forbid(unsafe_code)]

mod beacon;
mod chain;
mod finality;
mod peer;
mod sync;
mod wire;

pub use beacon::{
    Beacon, BeaconError, Epoch, Status as BeaconStatus, commitment as beacon_commitment,
};
pub use chain::{BlockId, Chain, ChainError, Insert};
pub use finality::{
    Attestation, Certificate, CertificateError, Finality, quorum, validator_commitment,
};
pub use peer::{Action, Consensus, Fault, Head, MAX_SYNC_BATCH, Message, Peer, PeerId, PeerSet};
pub use sync::{Sync, SyncAction, batch};
pub use wire::{
    Connection, MAX_FRAME, WireError, decode as decode_message, encode as encode_message,
    frame as frame_message,
};

use std::collections::{BTreeSet, VecDeque};

use drypt_crypto::Blake3Hasher;
use drypt_ledger::{Block, Ledger, Node};
use thiserror::Error;

/// Default cap on pending entries.
pub const DEFAULT_CAPACITY: usize = 1_024;

/// One pending ledger entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entry {
    /// A note commitment to append.
    Note(Node),
    /// A nullifier to mark spent.
    Nullifier(Node),
}

/// Why the mempool refused an entry.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("mempool is full")]
    Full,
    #[error("entry is already pending")]
    Duplicate,
}

/// FIFO pool of entries waiting for the next block.
#[derive(Clone, Debug)]
pub struct Mempool {
    queue: VecDeque<Entry>,
    pending: BTreeSet<Entry>,
    capacity: usize,
}

impl Default for Mempool {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }
}

impl Mempool {
    /// A pool holding at most `capacity` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            queue: VecDeque::new(),
            pending: BTreeSet::new(),
            capacity,
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn contains(&self, entry: &Entry) -> bool {
        self.pending.contains(entry)
    }

    /// Queues an entry. Exact duplicates and overflow are refused, so the
    /// same nullifier can never occupy two slots.
    pub fn accept(&mut self, entry: Entry) -> Result<(), Error> {
        if self.pending.contains(&entry) {
            return Err(Error::Duplicate);
        }
        if self.queue.len() >= self.capacity {
            return Err(Error::Full);
        }
        self.pending.insert(entry);
        self.queue.push_back(entry);
        Ok(())
    }

    fn pop(&mut self) -> Option<Entry> {
        let entry = self.queue.pop_front()?;
        self.pending.remove(&entry);
        Some(entry)
    }

    /// Keeps the entries `keep` accepts, preserving FIFO order, and returns
    /// the dropped ones.
    pub fn retain(&mut self, mut keep: impl FnMut(&Entry) -> bool) -> Vec<Entry> {
        let mut dropped = Vec::new();
        let mut queue = VecDeque::with_capacity(self.queue.len());
        for entry in self.queue.drain(..) {
            if keep(&entry) {
                queue.push_back(entry);
            } else {
                self.pending.remove(&entry);
                dropped.push(entry);
            }
        }
        self.queue = queue;
        dropped
    }
}

/// Outcome of one sequencing round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Round {
    /// The block that was applied, or `None` when every entry was rejected.
    pub block: Option<Block>,
    /// Entries the ledger refused; they are gone from the pool.
    pub rejected: Vec<Entry>,
}

/// What importing a peer block did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Import {
    /// The block was already in the tree.
    Known(BlockId),
    /// The block joined a branch that is not the canonical tip.
    Side(BlockId),
    /// The block became the tip. `dropped` lists mempool entries the new
    /// canonical state invalidated.
    Best {
        id: BlockId,
        reorg: bool,
        dropped: Vec<Entry>,
    },
}

/// The devnet sequencer: the only block producer, on the best branch.
#[derive(Clone, Debug)]
pub struct Sequencer {
    chain: Chain,
    mempool: Mempool,
}

impl Default for Sequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl Sequencer {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            chain: Chain::new(),
            mempool: Mempool::with_capacity(capacity),
        }
    }

    pub fn ledger(&self) -> &Ledger<Blake3Hasher> {
        self.chain.ledger()
    }

    /// The block tree the sequencer produces on.
    pub fn chain(&self) -> &Chain {
        &self.chain
    }

    pub fn mempool(&self) -> &Mempool {
        &self.mempool
    }

    /// Queues an entry for the next round.
    pub fn submit(&mut self, entry: Entry) -> Result<(), Error> {
        self.mempool.accept(entry)
    }

    /// Builds and applies the next block from every includable entry.
    ///
    /// Returns `None` only when the pool is empty. FIFO order is preserved,
    /// and an entry the ledger refuses (a nullifier already spent, or repeated
    /// within the batch) is dropped and reported rather than blocking the
    /// entries behind it.
    pub fn produce(&mut self) -> Option<Round> {
        if self.mempool.is_empty() {
            return None;
        }
        let mut notes = Vec::new();
        let mut nullifiers = Vec::new();
        let mut spent = BTreeSet::new();
        let mut rejected = Vec::new();
        while let Some(entry) = self.mempool.pop() {
            match entry {
                Entry::Note(node) => notes.push(node),
                Entry::Nullifier(node) => {
                    if self.chain.ledger().is_spent(&node) || !spent.insert(node) {
                        rejected.push(entry);
                    } else {
                        nullifiers.push(node);
                    }
                }
            }
        }
        if notes.is_empty() && nullifiers.is_empty() {
            return Some(Round {
                block: None,
                rejected,
            });
        }
        // The batch above mirrors the ledger's own double-spend check, so
        // both calls are infallible against this ledger state.
        let block = self
            .chain
            .ledger()
            .draft(notes, nullifiers, Vec::new(), Vec::new())
            .expect("batch was pre-validated against the ledger");
        self.chain
            .insert(block.clone())
            .expect("block was drafted against the canonical tip");
        Some(Round {
            block: Some(block),
            rejected,
        })
    }

    /// Imports a block from a peer, following a reorg when it wins fork choice.
    ///
    /// Mempool nullifiers the new canonical chain already spent are dropped, so
    /// a reorg cannot strand an entry that could never land. Note entries are
    /// kept: a duplicated commitment is harmless, a lost spend is not.
    pub fn import(&mut self, block: Block) -> Result<Import, ChainError> {
        match self.chain.insert(block)? {
            Insert::Known(id) => Ok(Import::Known(id)),
            Insert::Side(id) => Ok(Import::Side(id)),
            Insert::Best { id, reorg } => {
                let ledger = self.chain.ledger();
                let dropped = self.mempool.retain(|entry| match entry {
                    Entry::Nullifier(nullifier) => !ledger.is_spent(nullifier),
                    Entry::Note(_) => true,
                });
                Ok(Import::Best { id, reorg, dropped })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_node::Node as RpcNode;
    use drypt_rpc::{Request, Response};

    fn note(byte: u8) -> Entry {
        Entry::Note([byte; 32])
    }

    fn nullifier(byte: u8) -> Entry {
        Entry::Nullifier([byte; 32])
    }

    #[test]
    fn fifo_order_is_preserved_in_the_block() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(note(1)).unwrap();
        sequencer.submit(nullifier(2)).unwrap();
        sequencer.submit(note(3)).unwrap();
        let round = sequencer.produce().expect("round");
        let block = round.block.expect("block");
        assert_eq!(block.notes, vec![[1u8; 32], [3u8; 32]]);
        assert_eq!(block.nullifiers, vec![[2u8; 32]]);
        assert!(round.rejected.is_empty());
        assert_eq!(sequencer.ledger().header().height, 1);
    }

    #[test]
    fn duplicates_and_overflow_are_refused() {
        let mut pool = Mempool::with_capacity(2);
        pool.accept(note(1)).unwrap();
        assert_eq!(pool.accept(note(1)), Err(Error::Duplicate));
        pool.accept(nullifier(1)).unwrap();
        assert_eq!(pool.accept(note(2)), Err(Error::Full));
        assert_eq!(pool.len(), 2);
    }

    #[test]
    fn empty_pool_produces_nothing() {
        let mut sequencer = Sequencer::new();
        assert_eq!(sequencer.produce(), None);
    }

    #[test]
    fn spent_nullifiers_are_dropped_not_retried() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(nullifier(7)).unwrap();
        sequencer.produce().expect("spend round");

        sequencer.submit(nullifier(7)).unwrap();
        sequencer.submit(note(9)).unwrap();
        let round = sequencer.produce().expect("second round");
        assert_eq!(round.rejected, vec![nullifier(7)]);
        let block = round.block.expect("the note still lands");
        assert_eq!(block.notes, vec![[9u8; 32]]);
        assert!(block.nullifiers.is_empty());
        assert_eq!(sequencer.ledger().header().height, 2);
    }

    #[test]
    fn a_round_of_only_rejects_seals_nothing() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(nullifier(5)).unwrap();
        sequencer.produce().unwrap();
        sequencer.submit(nullifier(5)).unwrap();
        let round = sequencer.produce().expect("round");
        assert_eq!(round.block, None);
        assert_eq!(round.rejected, vec![nullifier(5)]);
        assert_eq!(sequencer.ledger().header().height, 1);
    }

    #[test]
    fn produced_blocks_are_accepted_by_a_node() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(note(4)).unwrap();
        sequencer.submit(nullifier(6)).unwrap();
        let block = sequencer.produce().unwrap().block.unwrap();

        let mut node = RpcNode::new();
        let encoded = hex::encode(block.encode());
        match node.handle(Request::Submit { block: encoded }) {
            Response::Submitted { block_id } => assert_eq!(block_id.len(), 64),
            other => panic!("expected submission, got {other:?}"),
        }
        match node.handle(Request::Status) {
            Response::Status(status) => {
                assert_eq!(status.height, 1);
                assert_eq!(status.notes, 1);
            }
            other => panic!("expected status, got {other:?}"),
        }
    }

    #[test]
    fn imported_branch_reorganises_and_cleans_the_mempool() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(note(1)).unwrap();
        sequencer.produce().expect("round");
        assert_eq!(sequencer.ledger().header().height, 1);

        // A competing branch that spends a nullifier the mempool holds.
        let mut rival = Ledger::new(Blake3Hasher);
        let first = rival
            .draft(vec![[2u8; 32]], Vec::new(), Vec::new(), Vec::new())
            .expect("draft");
        rival.apply(&first).unwrap();
        let second = rival
            .draft(vec![[3u8; 32]], vec![[9u8; 32]], Vec::new(), Vec::new())
            .expect("draft");
        rival.apply(&second).unwrap();

        sequencer.submit(nullifier(9)).unwrap();
        assert!(sequencer.mempool().contains(&nullifier(9)));

        sequencer.import(first).expect("import first");
        let outcome = sequencer.import(second).expect("import second");

        assert_eq!(sequencer.ledger().header(), rival.header());
        assert_eq!(sequencer.ledger().tip(), rival.tip());
        assert_eq!(sequencer.chain().best_height(), 2);
        assert!(!sequencer.mempool().contains(&nullifier(9)));
        match outcome {
            Import::Best { dropped, .. } => assert_eq!(dropped, vec![nullifier(9)]),
            other => panic!("expected the rival branch to win, got {other:?}"),
        }
    }

    #[test]
    fn known_side_and_invalid_imports_leave_the_tip_alone() {
        let mut sequencer = Sequencer::new();
        sequencer.submit(note(1)).unwrap();
        sequencer.produce().unwrap();
        sequencer.submit(note(2)).unwrap();
        let block = sequencer.produce().unwrap().block.unwrap();
        let id = block.header.id(&Blake3Hasher);
        let tip = sequencer.ledger().tip();

        assert!(matches!(
            sequencer.import(block.clone()),
            Ok(Import::Known(known)) if known == id
        ));

        // A shorter branch is kept for fork choice but never elected.
        let rival = Ledger::new(Blake3Hasher);
        let side = rival
            .draft(vec![[7u8; 32]], Vec::new(), Vec::new(), Vec::new())
            .expect("draft");
        let side_id = side.header.id(&Blake3Hasher);
        assert!(matches!(
            sequencer.import(side),
            Ok(Import::Side(imported)) if imported == side_id
        ));
        assert_eq!(sequencer.ledger().tip(), tip);

        let mut bad = block;
        bad.header.notes_root = [0u8; 32];
        assert!(matches!(sequencer.import(bad), Err(ChainError::Invalid(_))));
        assert_eq!(sequencer.ledger().tip(), tip);
    }
}
