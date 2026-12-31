//! Block tree and fork choice.
//!
//! The sequencer is a block producer, but a producer still needs to know which
//! chain it is producing on. [`Chain`] keeps every block it has seen in a
//! parent-linked tree, validates each one against the ledger state of its
//! parent before storing it, and elects one canonical tip: the highest chain,
//! ties broken by the smaller block id. A block that wins elects a new tip and
//! may abandon the old branch, which is a reorg.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use drypt_crypto::Blake3Hasher;
use drypt_ledger::{Block, Ledger, LedgerError, Node};
use thiserror::Error;

/// A block identifier: the hash of its header.
pub type BlockId = Node;

/// Why a block could not be added to the tree.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum ChainError {
    /// The parent is not in the tree (and is not the genesis tip).
    #[error("unknown parent block")]
    UnknownParent(BlockId),
    /// The requested block is not in the tree.
    #[error("unknown block")]
    UnknownBlock(BlockId),
    /// The header height does not follow its parent.
    #[error("block height {found} does not follow {expected}")]
    Height { expected: u64, found: u64 },
    /// The block does not apply to its parent's ledger state.
    #[error("block is invalid: {0}")]
    Invalid(#[from] LedgerError),
    /// The block conflicts with one that is already final.
    #[error("block {candidate:?} conflicts with finalized block {finalized:?}")]
    Finalized {
        finalized: BlockId,
        candidate: BlockId,
    },
}

/// What inserting a block did to the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insert {
    /// The block was already known; nothing changed.
    Known(BlockId),
    /// The block joined a branch that is not the canonical tip.
    Side(BlockId),
    /// The block became the canonical tip. `reorg` is true when it did not
    /// simply extend the previous tip.
    Best { id: BlockId, reorg: bool },
}

/// The block tree with one canonical tip.
#[derive(Clone, Debug)]
pub struct Chain {
    hasher: Blake3Hasher,
    genesis: BlockId,
    /// The ledger this chain was built on, kept so replaying any branch starts
    /// from the chain id and genesis validator set its blocks were validated
    /// against instead of a fresh devnet ledger.
    genesis_ledger: Ledger<Blake3Hasher>,
    blocks: BTreeMap<BlockId, Block>,
    children: BTreeMap<BlockId, BTreeSet<BlockId>>,
    /// Blocks grouped by height, so the best descendant is found from the
    /// top down instead of testing every block against a genesis walk.
    by_height: BTreeMap<u64, BTreeSet<BlockId>>,
    best: BlockId,
    /// The canonical branch from the first block to `best`, oldest first.
    /// Kept in step with `best`, so reading a block by height is a lookup, not
    /// a walk from the tip through every ancestor.
    canonical: Vec<BlockId>,
    /// Ledger state at `best`, kept so extending the tip never replays history.
    best_ledger: Ledger<Blake3Hasher>,
    /// The highest block a quorum signed off. No branch that does not descend
    /// from it may ever become the tip again.
    finalized: Option<BlockId>,
}

impl Default for Chain {
    fn default() -> Self {
        Self::new()
    }
}

impl Chain {
    /// A chain holding only the genesis tip.
    pub fn new() -> Self {
        Self::from_ledger(Ledger::new(Blake3Hasher))
    }

    /// A chain holding only the genesis tip of the network `chain_id` names.
    pub fn with_chain(chain_id: Node) -> Self {
        Self::from_ledger(Ledger::with_chain(Blake3Hasher, chain_id))
    }

    /// A chain rooted at `ledger`'s tip, which becomes its genesis.
    ///
    /// For a ledger that is not the default devnet genesis: another chain id,
    /// or a genesis ceremony that already names a validator set.
    pub fn from_ledger(ledger: Ledger<Blake3Hasher>) -> Self {
        let genesis = ledger.tip();
        Self {
            hasher: Blake3Hasher,
            genesis,
            genesis_ledger: ledger.clone(),
            blocks: BTreeMap::new(),
            children: BTreeMap::new(),
            by_height: BTreeMap::new(),
            best: genesis,
            canonical: Vec::new(),
            best_ledger: ledger,
            finalized: None,
        }
    }

    pub fn hasher(&self) -> Blake3Hasher {
        self.hasher
    }

    /// Identifier of the genesis tip.
    pub fn genesis(&self) -> BlockId {
        self.genesis
    }

    /// The canonical tip.
    pub fn best(&self) -> BlockId {
        self.best
    }

    /// Height of the canonical tip.
    pub fn best_height(&self) -> u64 {
        self.best_ledger.header().height
    }

    /// Ledger state at the canonical tip.
    pub fn ledger(&self) -> &Ledger<Blake3Hasher> {
        &self.best_ledger
    }

    /// Whether `id` is in the tree (the genesis tip always is).
    pub fn contains(&self, id: &BlockId) -> bool {
        *id == self.genesis || self.blocks.contains_key(id)
    }

    /// The finalized block, once a quorum has signed one off.
    pub fn finalized(&self) -> Option<BlockId> {
        self.finalized
    }

    pub fn block(&self, id: &BlockId) -> Option<&Block> {
        self.blocks.get(id)
    }

    /// Number of blocks above genesis.
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Children of a block, sorted.
    pub fn children(&self, id: &BlockId) -> Option<&BTreeSet<BlockId>> {
        self.children.get(id)
    }

    fn height(&self, id: &BlockId) -> Option<u64> {
        if *id == self.genesis {
            Some(0)
        } else {
            self.blocks.get(id).map(|block| block.header.height)
        }
    }

    /// Canonical branch from genesis to the tip, oldest first.
    pub fn canonical(&self) -> Vec<&Block> {
        self.canonical
            .iter()
            .map(|id| {
                self.blocks
                    .get(id)
                    .expect("the canonical branch is always in the tree")
            })
            .collect()
    }

    /// The canonical block at `height` (1-based), or `None` past the tip.
    ///
    /// Heights on the canonical branch are consecutive, so this is a direct
    /// index instead of a walk from the tip that allocates the whole branch.
    pub fn block_at(&self, height: u64) -> Option<&Block> {
        let index = usize::try_from(height.checked_sub(1)?).ok()?;
        let id = self.canonical.get(index)?;
        self.blocks.get(id)
    }

    /// The canonical branch without allocating a new list per call.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.canonical.iter().map(|id| {
            self.blocks
                .get(id)
                .expect("the canonical branch is always in the tree")
        })
    }

    /// Rebuilds the cached canonical order from `best` back to genesis.
    fn refresh_canonical(&mut self) {
        let mut order = Vec::new();
        let mut cursor = self.best;
        while cursor != self.genesis {
            let Some(block) = self.blocks.get(&cursor) else {
                break;
            };
            order.push(cursor);
            cursor = block.header.prev;
        }
        order.reverse();
        self.canonical = order;
    }

    /// Branch from genesis to `id`, oldest first.
    pub fn path(&self, id: &BlockId) -> Option<Vec<&Block>> {
        let mut path = Vec::new();
        let mut cursor = *id;
        while cursor != self.genesis {
            let block = self.blocks.get(&cursor)?;
            path.push(block);
            cursor = block.header.prev;
        }
        path.reverse();
        Some(path)
    }

    /// Replays the branch ending at `id` onto the chain's genesis ledger.
    ///
    /// Starting from a fresh devnet ledger would ignore the chain id and the
    /// genesis validator set, so a side branch on another network could never
    /// be replayed (and a reorg would reject its own blocks).
    pub fn ledger_at(&self, id: &BlockId) -> Result<Ledger<Blake3Hasher>, ChainError> {
        if !self.contains(id) {
            return Err(ChainError::UnknownBlock(*id));
        }
        let mut ledger = self.genesis_ledger.clone();
        for block in self.path(id).expect("contains checked above") {
            ledger.apply(block)?;
        }
        Ok(ledger)
    }

    /// Adds a block, validating it against its parent's state first.
    ///
    /// A block on a branch that is not the tip costs one replay of that
    /// branch; extending the tip only applies the block to the cached ledger.
    pub fn insert(&mut self, block: Block) -> Result<Insert, ChainError> {
        let id = block.header.id(&self.hasher);
        if self.blocks.contains_key(&id) {
            return Ok(Insert::Known(id));
        }
        let parent = block.header.prev;
        let parent_height = self
            .height(&parent)
            .ok_or(ChainError::UnknownParent(parent))?;
        let expected = parent_height + 1;
        if block.header.height != expected {
            return Err(ChainError::Height {
                expected,
                found: block.header.height,
            });
        }
        // Finality outranks fork choice: a block that does not descend from
        // the finalized one is not even kept as a side branch.
        if let Some(finalized) = self.finalized {
            if !self.is_ancestor(&finalized, &parent) {
                return Err(ChainError::Finalized {
                    finalized,
                    candidate: id,
                });
            }
        }

        // Validate against the parent's state before the tree can adopt it.
        // Extending the tip applies to the cached ledger in place (the
        // ledger checks before it commits), instead of cloning all state.
        // A side branch replays its parent once and keeps the result for the
        // tip move below instead of replaying the branch a second time.
        let old_best = self.best;
        let extends_tip = parent == old_best;
        let candidate_ledger = if extends_tip {
            self.best_ledger.apply(&block)?;
            None
        } else {
            let mut candidate = self.ledger_at(&parent)?;
            candidate.apply(&block)?;
            Some(candidate)
        };

        self.children.entry(parent).or_default().insert(id);
        self.by_height.entry(block.header.height).or_default().insert(id);
        self.blocks.insert(id, block);

        if self.is_better(&id, &old_best) {
            if let Some(candidate) = candidate_ledger {
                self.best_ledger = candidate;
            }
            self.best = id;
            if extends_tip {
                self.canonical.push(id);
            } else {
                self.refresh_canonical();
            }
            Ok(Insert::Best {
                id,
                reorg: parent != old_best,
            })
        } else {
            Ok(Insert::Side(id))
        }
    }

    /// Marks `id` final: no later tip may leave its branch.
    ///
    /// Finality only moves forward: a block that does not descend from the
    /// already-finalized one is refused. If the current tip is on another
    /// branch, finality wins over fork choice: the tip moves to the best
    /// descendant of `id` and its ledger is replayed. Returns whether the tip
    /// moved.
    pub fn finalize(&mut self, id: BlockId) -> Result<bool, ChainError> {
        if !self.contains(&id) {
            return Err(ChainError::UnknownBlock(id));
        }
        if let Some(current) = self.finalized {
            if current != id && !self.is_ancestor(&current, &id) {
                return Err(ChainError::Finalized {
                    finalized: current,
                    candidate: id,
                });
            }
        }
        self.finalized = Some(id);
        if self.is_ancestor(&id, &self.best) {
            return Ok(false);
        }
        let best = self.best_descendant(&id);
        if best == self.best {
            return Ok(false);
        }
        self.best_ledger = self.ledger_at(&best)?;
        self.best = best;
        self.refresh_canonical();
        Ok(true)
    }

    /// Drops every block that can never be the tip again: side branches that
    /// are not on the canonical branch.
    ///
    /// Finality outranks fork choice, so nothing off the finalized block's
    /// branch is adoptable. The canonical branch itself, from the first block
    /// through the finalized block to the tip, is kept: the tip must stay in
    /// the tree (`canonical()` walks it back to genesis) and the finalized
    /// block is the replay checkpoint. Without this the tree, the height index
    /// and the arrival map grew for the life of the process.
    pub fn prune_below_finalized(&mut self) -> usize {
        let Some(finalized) = self.finalized else {
            return 0;
        };
        let mut keep: BTreeSet<BlockId> = self.canonical.iter().copied().collect();
        // Defensive: after `finalize` the finalized block is on the canonical
        // branch, but a chain restored around one must keep it too.
        keep.insert(finalized);
        let dropped: Vec<BlockId> = self
            .blocks
            .keys()
            .filter(|id| !keep.contains(*id))
            .copied()
            .collect();
        for id in &dropped {
            if let Some(block) = self.blocks.remove(id) {
                if let Some(at) = self.by_height.get_mut(&block.header.height) {
                    at.remove(id);
                    if at.is_empty() {
                        self.by_height.remove(&block.header.height);
                    }
                }
                if let Some(siblings) = self.children.get_mut(&block.header.prev) {
                    siblings.remove(id);
                    if siblings.is_empty() {
                        self.children.remove(&block.header.prev);
                    }
                }
                self.children.remove(id);
            }
        }
        dropped.len()
    }

    /// Whether `ancestor` is on the path from genesis to `descendant`.
    fn is_ancestor(&self, ancestor: &BlockId, descendant: &BlockId) -> bool {
        let mut cursor = *descendant;
        loop {
            if cursor == *ancestor {
                return true;
            }
            if cursor == self.genesis {
                return false;
            }
            let Some(block) = self.blocks.get(&cursor) else {
                return false;
            };
            cursor = block.header.prev;
        }
    }

    /// The best block whose branch contains `id`, by fork choice.
    ///
    /// Walks heights downwards and stops at the first level that yields a
    /// descendant: nothing below the best height can beat it. Testing every
    /// block against a genesis walk made this O(blocks x depth).
    fn best_descendant(&self, id: &BlockId) -> BlockId {
        let floor = self.height(id).expect("in tree") + 1;
        for at in self.by_height.range(floor..).map(|(_, at)| at).rev() {
            let mut best: Option<BlockId> = None;
            for candidate in at {
                if !self.is_ancestor(id, candidate) {
                    continue;
                }
                if best.is_none_or(|current| self.is_better(candidate, &current)) {
                    best = Some(*candidate);
                }
            }
            if let Some(best) = best {
                return best;
            }
        }
        *id
    }

    /// Higher height wins; at equal height the smaller id wins. The rule is
    /// total, so every node elects the same tip from the same tree.
    fn is_better(&self, candidate: &BlockId, current: &BlockId) -> bool {
        let candidate_height = self.height(candidate).expect("candidate is in the tree");
        let current_height = self.height(current).expect("current is in the tree");
        match candidate_height.cmp(&current_height) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => candidate < current,
        }
    }
}

impl fmt::Display for Insert {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known(id) => write!(f, "known {id:?}"),
            Self::Side(id) => write!(f, "side {id:?}"),
            Self::Best { id, reorg } => write!(f, "best {id:?} (reorg: {reorg})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extend(ledger: &Ledger<Blake3Hasher>, note: u8) -> (Block, Ledger<Blake3Hasher>) {
        let block = ledger
            .draft(vec![[note; 32]], Vec::new(), Vec::new(), Vec::new())
            .expect("draft");
        let mut next = ledger.clone();
        next.apply(&block).expect("apply");
        (block, next)
    }

    #[test]
    fn genesis_is_the_initial_tip() {
        let chain = Chain::new();
        assert_eq!(chain.best(), chain.genesis());
        assert_eq!(chain.best_height(), 0);
        assert!(chain.is_empty());
        assert!(chain.canonical().is_empty());
        assert!(chain.contains(&chain.genesis()));
    }

    #[test]
    fn extending_the_tip_is_not_a_reorg() {
        let base = Ledger::new(Blake3Hasher);
        let (block, _) = extend(&base, 1);
        let id = block.header.id(&Blake3Hasher);
        let mut chain = Chain::new();
        assert_eq!(
            chain.insert(block.clone()),
            Ok(Insert::Best { id, reorg: false })
        );
        assert_eq!(chain.best_height(), 1);
        assert_eq!(chain.canonical().len(), 1);
        assert_eq!(chain.ledger().header().height, 1);
        assert_eq!(chain.insert(block), Ok(Insert::Known(id)));
    }

    #[test]
    fn the_taller_branch_wins_and_reorganises() {
        let base = Ledger::new(Blake3Hasher);
        let (a1, la1) = extend(&base, 1);
        let (a2, _) = extend(&la1, 2);
        let (b1, lb1) = extend(&base, 3);
        let (b2, lb2) = extend(&lb1, 4);
        let (b3, _) = extend(&lb2, 5);

        let mut chain = Chain::new();
        chain.insert(a1).unwrap();
        chain.insert(a2).unwrap();
        assert_eq!(chain.best_height(), 2);

        // A shorter competing branch is kept but not elected.
        assert!(matches!(chain.insert(b1), Ok(Insert::Side(_))));
        assert_eq!(chain.best_height(), 2);

        let b2_id = b2.header.id(&Blake3Hasher);
        // Equal height: the tip may or may not change, but the height cannot.
        chain.insert(b2).unwrap();
        assert_eq!(chain.best_height(), 2);
        let b3_id = b3.header.id(&Blake3Hasher);
        assert!(matches!(
            chain.insert(b3),
            Ok(Insert::Best { id, .. }) if id == b3_id
        ));
        assert_eq!(chain.best(), b3_id);
        assert_eq!(chain.best_height(), 3);
        assert_eq!(chain.ledger().tip(), chain.ledger_at(&b3_id).unwrap().tip());
        assert!(
            chain
                .path(&b3_id)
                .unwrap()
                .iter()
                .any(|block| block.header.id(&Blake3Hasher) == b2_id),
            "the canonical path runs through b2"
        );
        // The abandoned branch is still in the tree.
        assert_eq!(chain.children(&chain.genesis()).unwrap().len(), 2);
    }

    #[test]
    fn equal_heights_break_ties_by_the_smaller_id() {
        let base = Ledger::new(Blake3Hasher);
        let (one, _) = extend(&base, 1);
        let (two, _) = extend(&base, 2);
        let one_id = one.header.id(&Blake3Hasher);
        let two_id = two.header.id(&Blake3Hasher);
        let winner = one_id.min(two_id);

        let mut chain = Chain::new();
        chain.insert(one).unwrap();
        let outcome = chain.insert(two).unwrap();
        match outcome {
            Insert::Best { id, reorg } => {
                assert_eq!(id, winner);
                assert!(reorg, "a tie-break replaces the tip");
            }
            Insert::Side(id) => assert_ne!(id, winner),
            Insert::Known(_) => panic!("distinct blocks"),
        }
        assert_eq!(chain.best(), winner);
        assert_eq!(chain.best_height(), 1);
    }

    #[test]
    fn unknown_parents_and_bad_heights_are_rejected() {
        let base = Ledger::new(Blake3Hasher);
        let (block, _) = extend(&base, 1);
        let mut chain = Chain::new();

        let mut orphan = block.clone();
        orphan.header.prev = [9u8; 32];
        assert_eq!(
            chain.insert(orphan),
            Err(ChainError::UnknownParent([9u8; 32]))
        );

        let mut tall = block;
        tall.header.height = 7;
        assert_eq!(
            chain.insert(tall),
            Err(ChainError::Height {
                expected: 1,
                found: 7
            })
        );
        assert!(chain.is_empty());
    }

    #[test]
    fn invalid_blocks_never_enter_the_tree() {
        let base = Ledger::new(Blake3Hasher);
        let (mut block, _) = extend(&base, 1);
        block.header.notes_root = [0u8; 32];
        let mut chain = Chain::new();
        assert!(matches!(
            chain.insert(block),
            Err(ChainError::Invalid(LedgerError::NotesRoot { .. }))
        ));
        assert!(chain.is_empty());
        assert_eq!(chain.best_height(), 0);
    }

    #[test]
    fn a_finalized_block_cannot_be_replaced() {
        let base = Ledger::new(Blake3Hasher);
        let (a1, la1) = extend(&base, 1);
        let (a2, _) = extend(&la1, 2);
        let (b1, lb1) = extend(&base, 3);
        let (b2, lb2) = extend(&lb1, 4);
        let (b3, lb3) = extend(&lb2, 5);
        let a2_id = a2.header.id(&Blake3Hasher);
        let b3_id = b3.header.id(&Blake3Hasher);

        let mut chain = Chain::new();
        chain.insert(a1).unwrap();
        chain.insert(a2).unwrap();
        chain.insert(b1).unwrap();
        chain.insert(b2).unwrap();
        chain.insert(b3).unwrap();
        assert_eq!(chain.best(), b3_id, "the longer branch wins");
        assert_eq!(chain.finalized(), None);

        // Finalizing the shorter branch pulls the tip back to it.
        assert!(chain.finalize(a2_id).unwrap());
        assert_eq!(chain.best(), a2_id);
        assert_eq!(chain.finalized(), Some(a2_id));

        // A block on the abandoned branch is refused outright.
        let (b4, _) = extend(&lb3, 6);
        assert!(matches!(
            chain.insert(b4),
            Err(ChainError::Finalized { finalized, .. }) if finalized == a2_id
        ));
        // And a conflicting block cannot be finalized.
        assert!(matches!(
            chain.finalize(b3_id),
            Err(ChainError::Finalized { finalized, candidate })
                if finalized == a2_id && candidate == b3_id
        ));

        // Extending the finalized branch still works and moves the tip.
        let (a3, _) = extend(chain.ledger(), 7);
        let a3_id = a3.header.id(&Blake3Hasher);
        chain.insert(a3).unwrap();
        assert_eq!(chain.best(), a3_id);
        assert!(!chain.finalize(a3_id).unwrap(), "the tip is already on it");
        assert_eq!(chain.finalized(), Some(a3_id));
    }

    #[test]
    fn finalizing_an_unknown_block_is_an_error() {
        let mut chain = Chain::new();
        assert_eq!(
            chain.finalize([4u8; 32]),
            Err(ChainError::UnknownBlock([4u8; 32]))
        );
    }

    #[test]
    fn ledger_at_unknown_blocks_is_an_error() {
        let chain = Chain::new();
        assert!(matches!(
            chain.ledger_at(&[4u8; 32]),
            Err(ChainError::UnknownBlock(id)) if id == [4u8; 32]
        ));
    }

    #[test]
    fn block_at_reads_the_canonical_branch_by_height() {
        let base = Ledger::new(Blake3Hasher);
        let (a1, la1) = extend(&base, 1);
        let (a2, _) = extend(&la1, 2);
        let a1_id = a1.header.id(&Blake3Hasher);
        let a2_id = a2.header.id(&Blake3Hasher);

        let mut chain = Chain::new();
        chain.insert(a1).unwrap();
        chain.insert(a2).unwrap();
        assert_eq!(chain.block_at(0), None, "genesis has no block");
        assert_eq!(
            chain.block_at(1).map(|b| b.header.id(&Blake3Hasher)),
            Some(a1_id)
        );
        assert_eq!(
            chain.block_at(2).map(|b| b.header.id(&Blake3Hasher)),
            Some(a2_id)
        );
        assert_eq!(chain.block_at(3), None, "past the tip");
    }

    #[test]
    fn ledger_at_starts_from_the_chains_own_genesis() {
        let chain_id = [7u8; 32];
        let validators: BTreeSet<Node> = [[9u8; 32]].into_iter().collect();
        let base = Ledger::with_genesis(Blake3Hasher, chain_id, validators.clone());
        let (block, _) = extend(&base, 1);

        let mut chain = Chain::from_ledger(base);
        chain.insert(block).unwrap();
        let replayed = chain.ledger_at(&chain.genesis()).expect("genesis replays");
        assert_eq!(replayed.chain_id(), chain_id);
        assert_eq!(replayed.genesis_validators(), &validators);
    }

    #[test]
    fn a_side_branch_replays_on_the_chains_own_network() {
        let chain_id = [7u8; 32];
        let base = Ledger::with_chain(Blake3Hasher, chain_id);
        let (tall_1, tall_ledger) = extend(&base, 1);
        let (tall_2, _) = extend(&tall_ledger, 2);
        let (side_1, _) = extend(&base, 3);

        let mut chain = Chain::with_chain(chain_id);
        chain.insert(tall_1).unwrap();
        chain.insert(tall_2).unwrap();
        // Replaying the parent from a fresh devnet ledger would reject the
        // side branch with a chain-id mismatch; it must be a plain side block.
        assert_eq!(
            chain.insert(side_1.clone()),
            Ok(Insert::Side(side_1.header.id(&Blake3Hasher)))
        );
        assert_eq!(chain.best_height(), 2);
    }

    #[test]
    fn pruning_keeps_the_canonical_branch_and_drops_side_branches() {
        let base = Ledger::new(Blake3Hasher);
        let (a1, la1) = extend(&base, 1);
        let (a2, la2) = extend(&la1, 2);
        let (a3, _) = extend(&la2, 3);
        let (b1, lb1) = extend(&base, 4);
        let (b2, _) = extend(&lb1, 5);
        let b1_id = b1.header.id(&Blake3Hasher);
        let b2_id = b2.header.id(&Blake3Hasher);
        let a1_id = a1.header.id(&Blake3Hasher);
        let a3_id = a3.header.id(&Blake3Hasher);

        let mut chain = Chain::new();
        chain.insert(a1).unwrap();
        chain.insert(a2).unwrap();
        chain.insert(a3).unwrap();
        chain.insert(b1).unwrap();
        chain.insert(b2).unwrap();
        assert_eq!(chain.best(), a3_id);
        chain.finalize(a1_id).unwrap();

        // Finalizing an older block must never drop the canonical tip or the
        // blocks above the finalized one.
        let dropped = chain.prune_below_finalized();
        assert_eq!(dropped, 2, "only the two side-branch blocks go");
        assert_eq!(chain.best(), a3_id);
        assert!(chain.contains(&a3_id));
        assert_eq!(chain.canonical().len(), 3);
        assert_eq!(chain.canonical()[2].header.id(&Blake3Hasher), a3_id);
        assert!(!chain.contains(&b1_id));
        assert!(!chain.contains(&b2_id));
        assert_eq!(
            chain.block_at(3).map(|b| b.header.id(&Blake3Hasher)),
            Some(a3_id)
        );
    }

    #[test]
    fn pruning_without_finality_drops_nothing() {
        let base = Ledger::new(Blake3Hasher);
        let (a1, _) = extend(&base, 1);
        let mut chain = Chain::new();
        chain.insert(a1).unwrap();
        assert_eq!(chain.prune_below_finalized(), 0);
        assert_eq!(chain.canonical().len(), 1);
    }
}
