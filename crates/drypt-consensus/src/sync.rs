//! Catch-up sync: the handshake and block pull between two nodes.
//!
//! Pure: [`Sync`] turns messages into actions and never touches a socket or a
//! disk. The transport sends what it returns, applies the blocks in order, and
//! asks the brain again with its new head.

use std::net::SocketAddr;

use drypt_ledger::{Block, Node};

use crate::peer::{Fault, Head, MAX_SYNC_BATCH, Message};

/// What the transport should do with one message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncAction {
    /// Send this message on the link.
    Send(Message),
    /// Apply this block, in the order it was returned.
    Apply(Block),
    /// Close the link.
    Drop(Fault),
    /// Relay one attestation to the node, which verifies it.
    Attest(String),
}

/// The follower side of a peer link.
#[derive(Clone, Debug)]
pub struct Sync {
    chain_id: Node,
    /// The peer's tip, once it said hello.
    remote: Option<Head>,
    /// The height this link is waiting on, so one range is in flight.
    waiting: Option<u64>,
    /// Addresses the peer told us about, drained by the transport.
    learned: Vec<SocketAddr>,
    /// True once the peer answered the chain-id handshake.
    exchanged: bool,
}

impl Sync {
    pub fn new(chain_id: Node) -> Self {
        Self {
            chain_id,
            remote: None,
            waiting: None,
            learned: Vec::new(),
            exchanged: false,
        }
    }

    /// The opening message: who we are and where our chain ends.
    pub fn hello(&self, local: Head) -> Message {
        Message::Hello {
            chain_id: self.chain_id,
            head: local,
        }
    }

    /// Handles one message from the peer, given our head at this moment.
    pub fn on_message(&mut self, message: Message, local: Head) -> Vec<SyncAction> {
        // The handshake is the only message heard before it: an unsolicited
        // peer must not move the head, the block pull or the peer book.
        if !self.exchanged && !matches!(message, Message::Hello { .. }) {
            return Vec::new();
        }
        match message {
            Message::Hello { chain_id, head } => {
                if chain_id != self.chain_id {
                    return vec![SyncAction::Drop(Fault::WrongChain {
                        expected: self.chain_id,
                        found: chain_id,
                    })];
                }
                self.exchanged = true;
                self.remote = Some(head);
                self.catch_up(local)
            }
            Message::Head(head) => {
                self.remote = Some(head);
                self.catch_up(local)
            }
            Message::Blocks(blocks) => {
                // Blocks answer a range this link asked for; an unasked push
                // is ignored rather than applied.
                if self.waiting.take().is_none() {
                    return Vec::new();
                }
                blocks.into_iter().map(SyncAction::Apply).collect()
            }
            Message::Peers(addresses) => {
                self.learned.extend(addresses);
                Vec::new()
            }
            Message::Attestation(raw) => vec![SyncAction::Attest(raw)],
            // Serving a range or a gossip block is the transport's job.
            Message::Get(_) | Message::Block(_) | Message::GetBlocks { .. } => Vec::new(),
        }
    }

    /// Called when our tip moves (a block applied): asks for the next range.
    pub fn on_local_head(&mut self, local: Head) -> Vec<SyncAction> {
        self.catch_up(local)
    }

    fn catch_up(&mut self, local: Head) -> Vec<SyncAction> {
        let Some(remote) = self.remote else {
            return Vec::new();
        };
        if remote.height <= local.height {
            self.waiting = None;
            return Vec::new();
        }
        let from = local.height + 1;
        // One range in flight: a repeated announcement must not stack requests.
        if self.waiting == Some(from) {
            return Vec::new();
        }
        self.waiting = Some(from);
        vec![SyncAction::Send(Message::GetBlocks { from })]
    }

    /// Addresses learned from the peer since the last call.
    pub fn take_learned(&mut self) -> Vec<SocketAddr> {
        std::mem::take(&mut self.learned)
    }
}

/// The answer to a [`Message::GetBlocks`]: up to `max` blocks in chain order,
/// starting at `from` (heights are 1-based, `blocks` is height-1 indexed).
///
/// An empty answer means the range is past our tip: a peer asking beyond it
/// learns nothing, and is never told it asked wrong.
pub fn batch(blocks: &[Block], from: u64, max: usize) -> Vec<Block> {
    // Heights are 1-based: there is no block 0 to serve.
    if from == 0 {
        return Vec::new();
    }
    let start = usize::try_from(from - 1).unwrap_or(usize::MAX);
    blocks
        .iter()
        .skip(start)
        .take(max.min(MAX_SYNC_BATCH))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::Blake3Hasher;
    use drypt_ledger::Ledger;

    const CHAIN: Node = [1u8; 32];

    fn head(height: u64) -> Head {
        Head { height, id: [2u8; 32] }
    }

    fn block(ledger: &mut Ledger<Blake3Hasher>) -> Block {
        let block = ledger
            .draft(Vec::new(), Vec::new(), Vec::new(), Vec::new())
            .expect("draft");
        ledger.apply(&block).expect("apply");
        block
    }

    #[test]
    fn the_handshake_asks_for_the_missing_range_once() {
        let mut sync = Sync::new(CHAIN);
        let hello = sync.hello(head(0));
        assert_eq!(hello, Message::Hello { chain_id: CHAIN, head: head(0) });

        let actions = sync.on_message(Message::Hello { chain_id: CHAIN, head: head(3) }, head(0));
        assert_eq!(actions, vec![SyncAction::Send(Message::GetBlocks { from: 1 })]);

        // A repeated announcement while the range is in flight changes nothing.
        assert_eq!(sync.on_message(Message::Head(head(3)), head(0)), Vec::new());
    }

    #[test]
    fn another_network_is_dropped() {
        let mut sync = Sync::new(CHAIN);
        let actions = sync.on_message(
            Message::Hello { chain_id: [9u8; 32], head: head(3) },
            head(0),
        );
        assert_eq!(
            actions,
            vec![SyncAction::Drop(Fault::WrongChain {
                expected: CHAIN,
                found: [9u8; 32]
            })]
        );
    }

    #[test]
    fn a_peer_at_or_behind_us_is_not_asked() {
        let mut sync = Sync::new(CHAIN);
        sync.on_message(Message::Hello { chain_id: CHAIN, head: head(2) }, head(2));
        assert_eq!(sync.on_message(Message::Head(head(1)), head(2)), Vec::new());
    }

    #[test]
    fn blocks_are_applied_in_order_and_the_next_range_follows() {
        let mut ledger = Ledger::new(Blake3Hasher);
        let blocks: Vec<Block> = (0..3).map(|_| block(&mut ledger)).collect();
        let mut sync = Sync::new(CHAIN);
        sync.on_message(Message::Hello { chain_id: CHAIN, head: head(3) }, head(0));

        let answer = sync.on_message(Message::Blocks(blocks.clone()), head(0));
        assert_eq!(
            answer,
            blocks.into_iter().map(SyncAction::Apply).collect::<Vec<_>>()
        );

        // Once two applied, the next range starts at three.
        assert_eq!(
            sync.on_local_head(head(2)),
            vec![SyncAction::Send(Message::GetBlocks { from: 3 })]
        );
        // At the peer's tip, nothing is asked.
        assert_eq!(sync.on_local_head(head(3)), Vec::new());
    }

    #[test]
    fn a_batch_is_bounded_and_starts_at_the_asked_height() {
        let mut ledger = Ledger::new(Blake3Hasher);
        let blocks: Vec<Block> = (0..5).map(|_| block(&mut ledger)).collect();
        assert_eq!(batch(&blocks, 1, 64), blocks);
        assert_eq!(batch(&blocks, 3, 64), blocks[2..].to_vec());
        assert_eq!(batch(&blocks, 2, 2).len(), 2);
        assert!(batch(&blocks, 6, 64).is_empty());
        assert!(batch(&blocks, 0, 64).is_empty(), "heights are 1-based");
        assert_eq!(batch(&blocks, 1, usize::MAX).len(), 5);
    }

    #[test]
    fn an_attestation_is_relayed_and_never_trusted_here() {
        let mut sync = Sync::new(CHAIN);
        sync.on_message(
            Message::Hello {
                chain_id: CHAIN,
                head: head(0),
            },
            head(0),
        );
        // The brain only forwards it: verification is the node's job.
        assert_eq!(
            sync.on_message(Message::Attestation("ab".into()), head(0)),
            vec![SyncAction::Attest("ab".into())]
        );
        // It never moves the sync head or asks for blocks.
        assert_eq!(sync.on_local_head(head(0)), Vec::new());
    }

    #[test]
    fn learned_addresses_drain_once() {
        let mut sync = Sync::new(CHAIN);
        sync.on_message(
            Message::Hello {
                chain_id: CHAIN,
                head: head(0),
            },
            head(0),
        );
        let addresses = vec!["127.0.0.1:8787".parse().expect("address")];
        sync.on_message(Message::Peers(addresses.clone()), head(0));
        assert_eq!(sync.take_learned(), addresses);
        assert_eq!(sync.take_learned(), Vec::new());
    }

    #[test]
    fn nothing_is_heard_before_the_handshake() {
        let mut sync = Sync::new(CHAIN);
        assert_eq!(sync.on_message(Message::Head(head(9)), head(0)), Vec::new());
        assert_eq!(
            sync.on_message(Message::Blocks(Vec::new()), head(0)),
            Vec::new()
        );
        assert_eq!(
            sync.on_message(Message::Attestation("ab".into()), head(0)),
            Vec::new()
        );
        let addresses = vec!["127.0.0.1:8787".parse().expect("address")];
        sync.on_message(Message::Peers(addresses), head(0));
        assert_eq!(
            sync.take_learned(),
            Vec::new(),
            "the peer book is closed until hello"
        );
    }

    #[test]
    fn blocks_nobody_asked_for_are_ignored() {
        let mut ledger = Ledger::new(Blake3Hasher);
        let blocks: Vec<Block> = (0..2).map(|_| block(&mut ledger)).collect();
        let mut sync = Sync::new(CHAIN);
        // A handshake from a peer that is behind asks for nothing.
        sync.on_message(
            Message::Hello {
                chain_id: CHAIN,
                head: head(0),
            },
            head(0),
        );
        assert_eq!(
            sync.on_message(Message::Blocks(blocks), head(0)),
            Vec::new()
        );
    }
}
