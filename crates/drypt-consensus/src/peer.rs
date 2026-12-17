//! Peers and the fork-choice message loop.
//!
//! [`Consensus`] is the transport-agnostic brain of a node: it tracks a
//! [`PeerSet`], ingests head announcements and blocks, asks for what it is
//! missing, holds blocks whose parent has not arrived yet, and reports every
//! effect as an [`Action`] for a transport to carry out. [`crate::wire`] is one
//! such transport.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use drypt_ledger::{Block, Node};
use thiserror::Error;

use crate::chain::{BlockId, Chain, ChainError, Insert};

/// A peer identity: the node's public hash for now.
pub type PeerId = Node;

/// Default cap on blocks waiting for their parent.
pub const DEFAULT_ORPHAN_CAPACITY: usize = 64;

/// A peer's advertised tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub height: u64,
    pub id: BlockId,
}

/// What peers exchange.
// One message is alive at a time per link; boxing the block would only add
// an allocation to the path that carries them.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The sender's current tip.
    Head(Head),
    /// Ask for a block by id.
    Get(BlockId),
    /// A full block, requested or not.
    Block(Block),
    /// The sender's network and tip: always the first message on a link.
    Hello { chain_id: Node, head: Head },
    /// Ask for up to [`MAX_SYNC_BATCH`] blocks starting at a height.
    GetBlocks { from: u64 },
    /// A batch answer to [`Message::GetBlocks`], in chain order.
    Blocks(Vec<Block>),
    /// Addresses the sender knows, for discovery.
    Peers(Vec<SocketAddr>),
    /// One signed attestation, hex-encoded, relayed toward validators.
    Attestation(String),
}

/// Most blocks one sync answer carries: a frame stays far from the limit.
pub const MAX_SYNC_BATCH: usize = 64;

/// Why a peer was dropped.
// A fault is built once, when a link is dropped; the size is not worth an
// allocation or an indirection through `Box`.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Fault {
    #[error("peer is not registered")]
    UnknownPeer,
    #[error("peer is on another network: {found:?} is not {expected:?}")]
    WrongChain { expected: Node, found: Node },
    #[error("peer sent a block that does not verify: {0}")]
    InvalidBlock(#[source] ChainError),
}

/// An effect for the transport to carry out.
// Actions are produced and consumed one at a time, so the widest variant is
// not worth boxing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ask a peer for a block.
    Request { peer: PeerId, block: BlockId },
    /// Tell a peer about our tip.
    Announce { peer: PeerId, head: Head },
    /// Answer a peer's block request.
    Send { peer: PeerId, block: Block },
    /// Close a peer's connection.
    Drop { peer: PeerId, fault: Fault },
}

/// A registered peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub addr: Option<SocketAddr>,
    /// Last announced tip, if any.
    pub head: Option<Head>,
}

/// The known peers. Holds no identity beyond the peer id and address.
#[derive(Clone, Debug, Default)]
pub struct PeerSet {
    peers: BTreeMap<PeerId, Peer>,
}

impl PeerSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a peer, keeping any head it already announced. Returns true
    /// when the peer is new.
    pub fn insert(&mut self, peer: PeerId, addr: Option<SocketAddr>) -> bool {
        if let Some(record) = self.peers.get_mut(&peer) {
            if addr.is_some() {
                record.addr = addr;
            }
            false
        } else {
            self.peers.insert(peer, Peer { addr, head: None });
            true
        }
    }

    pub fn remove(&mut self, peer: &PeerId) -> bool {
        self.peers.remove(peer).is_some()
    }

    pub fn contains(&self, peer: &PeerId) -> bool {
        self.peers.contains_key(peer)
    }

    pub fn get(&self, peer: &PeerId) -> Option<&Peer> {
        self.peers.get(peer)
    }

    /// Records an announced head. False when the peer is not registered.
    pub fn note_head(&mut self, peer: &PeerId, head: Head) -> bool {
        match self.peers.get_mut(peer) {
            Some(record) => {
                record.head = Some(head);
                true
            }
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.peers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PeerId, &Peer)> {
        self.peers.iter()
    }
}

/// Fork choice plus the peer bookkeeping around it.
#[derive(Clone, Debug)]
pub struct Consensus {
    chain: Chain,
    peers: PeerSet,
    /// Blocks we asked for, and who we asked.
    wanted: BTreeMap<BlockId, PeerId>,
    /// Blocks whose parent we have not seen yet, with the sender.
    orphans: BTreeMap<BlockId, (PeerId, Block)>,
    orphan_capacity: usize,
}

impl Default for Consensus {
    fn default() -> Self {
        Self::new()
    }
}

impl Consensus {
    pub fn new() -> Self {
        Self::with_orphan_capacity(DEFAULT_ORPHAN_CAPACITY)
    }

    pub fn with_orphan_capacity(orphan_capacity: usize) -> Self {
        Self {
            chain: Chain::new(),
            peers: PeerSet::new(),
            wanted: BTreeMap::new(),
            orphans: BTreeMap::new(),
            orphan_capacity,
        }
    }

    pub fn chain(&self) -> &Chain {
        &self.chain
    }

    pub fn peers(&self) -> &PeerSet {
        &self.peers
    }

    /// Our current tip.
    pub fn head(&self) -> Head {
        Head {
            height: self.chain.best_height(),
            id: self.chain.best(),
        }
    }

    /// Registers a peer. Returns true when it is new.
    pub fn add_peer(&mut self, peer: PeerId, addr: Option<SocketAddr>) -> bool {
        self.peers.insert(peer, addr)
    }

    /// Forgets a peer and any request we were waiting on it for.
    pub fn disconnect(&mut self, peer: &PeerId) -> bool {
        self.wanted.retain(|_, owner| owner != peer);
        self.peers.remove(peer)
    }

    /// Handles one message from a peer, returning the effects to carry out.
    pub fn on_message(&mut self, from: PeerId, message: Message) -> Vec<Action> {
        if !self.peers.contains(&from) {
            return vec![Action::Drop {
                peer: from,
                fault: Fault::UnknownPeer,
            }];
        }
        match message {
            Message::Head(head) => self.on_head(from, head),
            Message::Get(id) => self.on_get(from, id),
            Message::Block(block) => self.on_block(from, block),
            // The handshake, range sync and discovery belong to the link, not
            // to fork choice: [`crate::sync`] handles them before this brain.
            Message::Hello { .. }
            | Message::GetBlocks { .. }
            | Message::Blocks(_)
            | Message::Peers(_)
            | Message::Attestation(_) => Vec::new(),
        }
    }

    fn on_head(&mut self, from: PeerId, head: Head) -> Vec<Action> {
        self.peers.note_head(&from, head);
        if self.chain.contains(&head.id) || self.orphans.contains_key(&head.id) {
            return Vec::new();
        }
        let best = self.head();
        let interesting =
            head.height > best.height || (head.height == best.height && head.id < best.id);
        if interesting {
            self.request(head.id, from)
        } else {
            Vec::new()
        }
    }

    fn on_get(&mut self, from: PeerId, id: BlockId) -> Vec<Action> {
        match self.chain.block(&id) {
            Some(block) => vec![Action::Send {
                peer: from,
                block: block.clone(),
            }],
            None => Vec::new(),
        }
    }

    fn on_block(&mut self, from: PeerId, block: Block) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut best_changed = false;
        let (mut next, changed) = self.accept(from, block);
        actions.append(&mut next);
        best_changed |= changed;
        while let Some(id) = self.connectable_orphan() {
            let (from, block) = self.orphans.remove(&id).expect("id came from the pool");
            let (mut next, changed) = self.accept(from, block);
            actions.append(&mut next);
            best_changed |= changed;
        }
        if best_changed {
            actions.extend(self.announce());
        }
        actions
    }

    /// Inserts one block, returning effects and whether the tip changed.
    fn accept(&mut self, from: PeerId, block: Block) -> (Vec<Action>, bool) {
        let id = block.header.id(&self.chain.hasher());
        self.wanted.remove(&id);
        if self.chain.contains(&id) {
            return (Vec::new(), false);
        }
        let parent = block.header.prev;
        if !self.chain.contains(&parent) {
            if self.orphans.len() < self.orphan_capacity {
                self.orphans.entry(id).or_insert((from, block));
            }
            return (self.request(parent, from), false);
        }
        match self.chain.insert(block) {
            Ok(Insert::Best { .. }) => (Vec::new(), true),
            Ok(_) => (Vec::new(), false),
            Err(error) => (
                vec![Action::Drop {
                    peer: from,
                    fault: Fault::InvalidBlock(error),
                }],
                false,
            ),
        }
    }

    fn connectable_orphan(&self) -> Option<BlockId> {
        self.orphans
            .iter()
            .find(|(_, (_, block))| self.chain.contains(&block.header.prev))
            .map(|(&id, _)| id)
    }

    /// Asks `from` for `block` unless we have it or already asked someone.
    fn request(&mut self, block: BlockId, from: PeerId) -> Vec<Action> {
        if self.chain.contains(&block)
            || self.orphans.contains_key(&block)
            || self.wanted.contains_key(&block)
        {
            return Vec::new();
        }
        self.wanted.insert(block, from);
        vec![Action::Request { peer: from, block }]
    }

    fn announce(&self) -> Vec<Action> {
        let head = self.head();
        self.peers
            .iter()
            .map(|(peer, _)| Action::Announce { peer: *peer, head })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::Blake3Hasher;
    use drypt_ledger::Ledger;

    const PEER: PeerId = [9u8; 32];
    const OTHER: PeerId = [8u8; 32];

    /// A valid branch of `count` blocks, each carrying a distinct note.
    fn branch(count: usize, salt: u8) -> Vec<Block> {
        let mut ledger = Ledger::new(Blake3Hasher);
        let mut blocks = Vec::new();
        for i in 0..count {
            let block = ledger
                .draft(
                    vec![[salt.wrapping_add(i as u8); 32]],
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                )
                .expect("draft");
            ledger.apply(&block).expect("apply");
            blocks.push(block);
        }
        blocks
    }

    fn id(block: &Block) -> BlockId {
        block.header.id(&Blake3Hasher)
    }

    fn requests(actions: &[Action]) -> Vec<BlockId> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Request { block, .. } => Some(*block),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn peers_track_heads_and_disconnect() {
        let mut peers = PeerSet::new();
        assert!(peers.insert(PEER, None));
        assert!(!peers.insert(PEER, None));
        assert!(peers.contains(&PEER));
        let head = Head {
            height: 3,
            id: [1u8; 32],
        };
        assert!(peers.note_head(&PEER, head));
        assert_eq!(peers.get(&PEER).unwrap().head, Some(head));
        assert!(!peers.note_head(&OTHER, head));
        assert!(peers.remove(&PEER));
        assert!(peers.is_empty());
    }

    #[test]
    fn a_better_head_is_requested_once() {
        let blocks = branch(2, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        let head = Head {
            height: 2,
            id: id(&blocks[1]),
        };
        assert_eq!(
            consensus.on_message(PEER, Message::Head(head)),
            vec![Action::Request {
                peer: PEER,
                block: head.id
            }]
        );
        assert!(requests(&consensus.on_message(PEER, Message::Head(head))).is_empty());
    }

    #[test]
    fn lower_or_known_heads_are_ignored() {
        let blocks = branch(1, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        consensus
            .on_message(PEER, Message::Block(blocks[0].clone()))
            .into_iter()
            .for_each(drop);
        let stale = Head {
            height: 0,
            id: consensus.chain().genesis(),
        };
        assert!(consensus.on_message(PEER, Message::Head(stale)).is_empty());
        let known = Head {
            height: 1,
            id: id(&blocks[0]),
        };
        assert!(consensus.on_message(PEER, Message::Head(known)).is_empty());
    }

    #[test]
    fn a_valid_block_is_inserted_and_announced() {
        let blocks = branch(1, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        let actions = consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        assert_eq!(consensus.chain().best_height(), 1);
        assert!(actions.contains(&Action::Announce {
            peer: PEER,
            head: consensus.head()
        }));
    }

    #[test]
    fn stored_blocks_are_served_on_request() {
        let blocks = branch(1, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        assert_eq!(
            consensus.on_message(PEER, Message::Get(id(&blocks[0]))),
            vec![Action::Send {
                peer: PEER,
                block: blocks[0].clone()
            }]
        );
        assert!(
            consensus
                .on_message(PEER, Message::Get([7u8; 32]))
                .is_empty()
        );
        // Genesis is a tip, not a Block, so there is nothing to send.
        assert!(
            consensus
                .on_message(PEER, Message::Get(consensus.chain().genesis()))
                .is_empty()
        );
    }

    #[test]
    fn orphan_blocks_connect_after_their_parent() {
        let blocks = branch(2, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);

        let actions = consensus.on_message(PEER, Message::Block(blocks[1].clone()));
        assert_eq!(requests(&actions), vec![id(&blocks[0])]);
        assert_eq!(consensus.chain().best_height(), 0);

        let actions = consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        assert_eq!(consensus.chain().best_height(), 2);
        assert!(actions.contains(&Action::Announce {
            peer: PEER,
            head: consensus.head()
        }));
    }

    #[test]
    fn invalid_blocks_drop_the_peer() {
        let mut blocks = branch(1, 1);
        blocks[0].header.notes_root = [0u8; 32];
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        let actions = consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        assert!(matches!(
            actions.as_slice(),
            [Action::Drop {
                peer: PEER,
                fault: Fault::InvalidBlock(_)
            }]
        ));
        assert_eq!(consensus.chain().best_height(), 0);
    }

    #[test]
    fn unknown_peers_are_dropped() {
        let mut consensus = Consensus::new();
        assert_eq!(
            consensus.on_message(
                PEER,
                Message::Head(Head {
                    height: 1,
                    id: [1u8; 32]
                })
            ),
            vec![Action::Drop {
                peer: PEER,
                fault: Fault::UnknownPeer
            }]
        );
    }

    #[test]
    fn disconnect_releases_pending_requests() {
        let blocks = branch(1, 1);
        let head = Head {
            height: 1,
            id: id(&blocks[0]),
        };
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        assert_eq!(
            requests(&consensus.on_message(PEER, Message::Head(head))).len(),
            1
        );
        assert!(consensus.disconnect(&PEER));
        assert!(!consensus.peers().contains(&PEER));

        consensus.add_peer(OTHER, None);
        assert_eq!(
            requests(&consensus.on_message(OTHER, Message::Head(head))),
            vec![head.id]
        );
    }

    #[test]
    fn a_taller_peer_branch_reorganises_the_tip() {
        let short = branch(2, 1);
        let tall = branch(3, 40);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        consensus.add_peer(OTHER, None);

        for block in short {
            consensus.on_message(PEER, Message::Block(block));
        }
        assert_eq!(consensus.chain().best_height(), 2);

        for block in tall.iter() {
            consensus.on_message(OTHER, Message::Block(block.clone()));
        }
        assert_eq!(consensus.chain().best_height(), 3);
        assert_eq!(consensus.chain().best(), id(&tall[2]));
    }

    #[test]
    fn duplicate_blocks_change_nothing() {
        let blocks = branch(1, 1);
        let mut consensus = Consensus::new();
        consensus.add_peer(PEER, None);
        consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        let actions = consensus.on_message(PEER, Message::Block(blocks[0].clone()));
        assert!(actions.is_empty());
        assert_eq!(consensus.chain().len(), 1);
    }

    #[test]
    fn orphan_pool_is_bounded() {
        let a = branch(2, 1);
        let b = branch(2, 40);
        let mut consensus = Consensus::with_orphan_capacity(1);
        consensus.add_peer(PEER, None);
        consensus.on_message(PEER, Message::Block(a[1].clone()));
        consensus.on_message(PEER, Message::Block(b[1].clone()));
        // Only the first orphan survived; the second needs its parent again.
        consensus.on_message(PEER, Message::Block(a[0].clone()));
        assert_eq!(consensus.chain().best_height(), 2);
        assert_eq!(consensus.chain().len(), 2);
    }
}
