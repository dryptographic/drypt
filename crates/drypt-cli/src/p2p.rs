//! Peer-to-peer sync for `drypt serve`.
//!
//! One link is one TCP connection speaking the consensus wire: a chain-id
//! handshake, then batched catch-up by height and periodic tip announcements.
//! Every block a peer serves is submitted through the node's own `Submit`, so
//! the chain id, the producer seal and the issuance rule are checked exactly
//! as they are for a block that arrives over HTTP: a peer is never trusted.
//!
//! Discovery is a seed list plus the addresses peers exchange. Every learned
//! address is persisted in the book beside the chain and handed to a dial
//! queue, so a peer discovered while running is dialed now, not on the next
//! start; the book bounds how many peers one node keeps. A node follows the
//! first branch it catches up with, and adopts a peer's longer branch through
//! the node's own `reorg`: finality outranks fork choice, so a branch that
//! would orphan a finalized block is refused. That is still why a public
//! network is documented as a testnet.

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    net::{IpAddr, SocketAddr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use drypt_consensus::{Certificate, Connection, MAX_SYNC_BATCH, Message, Sync, SyncAction};
use drypt_ledger::Block;
use drypt_rpc::{Request, Response};

use crate::ServeState;

/// The peer book file inside a node data directory.
pub const PEERS_FILE: &str = "peers.txt";

/// Most attestations the relay remembers.
const MAX_RELAY: usize = 256;

/// Attestations heard on any link of this node, shared so each link can
/// forward them onward.
///
/// Bounded and duplicate-free: the relay keeps the most recent distinct
/// attestations, and every link forwards only what it has not sent yet. The
/// ring is a `VecDeque` plus a set, so a duplicate check and the oldest-entry
/// eviction are both O(1) instead of a scan and a shift.
#[derive(Clone, Default)]
struct Relay(Arc<Mutex<RelayRing>>);

#[derive(Default)]
struct RelayRing {
    order: VecDeque<String>,
    known: BTreeSet<String>,
}

impl Relay {
    /// Records an attestation heard on a link; a duplicate is ignored.
    fn record(&self, raw: &str) {
        let Ok(mut ring) = self.0.lock() else {
            return;
        };
        if !ring.known.insert(raw.to_owned()) {
            return;
        }
        ring.order.push_back(raw.to_owned());
        while ring.order.len() > MAX_RELAY {
            if let Some(oldest) = ring.order.pop_front() {
                ring.known.remove(&oldest);
            }
        }
    }

    /// Every attestation heard so far, oldest first.
    fn heard(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|ring| ring.order.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Most addresses one node keeps. A peer can suggest addresses freely, so the
/// book and the dialers it feeds are bounded: past this, suggestions are
/// ignored. It is generous for a testnet and small enough to dial.
pub const MAX_PEERS: usize = 256;

/// Most blocks one branch adoption may buffer. A peer serves the branch, so
/// memory must not follow its answer: past this the adoption is refused.
const MAX_BRANCH_BLOCKS: u64 = 1024;

/// Most encoded bytes one branch adoption may buffer, for the same reason.
const MAX_BRANCH_BYTES: usize = 64 * 1024 * 1024;

/// An idle link waits this long before announcing our tip again; a read that
/// takes longer than twice this drops the link.
const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a dialer waits before retrying an unreachable peer.
const RECONNECT: Duration = Duration::from_secs(5);

type Shared = Arc<Mutex<ServeState>>;

/// The addresses this node knows, persisted as one address per line.
#[derive(Clone, Debug, Default)]
pub struct PeerBook {
    path: Option<PathBuf>,
    addresses: BTreeSet<SocketAddr>,
}

impl PeerBook {
    /// Reads the book at `path` (none keeps it in memory). Unreadable lines
    /// are skipped: a book is a hint, never a reason to refuse to boot.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut addresses = BTreeSet::new();
        if let Some(path) = &path {
            if let Ok(text) = fs::read_to_string(path) {
                for line in text.lines() {
                    if let Ok(address) = line.trim().parse() {
                        addresses.insert(address);
                    }
                }
            }
        }
        Self { path, addresses }
    }

    pub fn list(&self) -> Vec<SocketAddr> {
        self.addresses.iter().copied().collect()
    }

    #[cfg(test)]
    pub fn contains(&self, address: &SocketAddr) -> bool {
        self.addresses.contains(address)
    }

    /// Records an address and persists the book. True when it was new.
    ///
    /// A full book refuses new addresses (returning false, not an error): a
    /// suggestion is a hint, and a peer must never be able to grow this
    /// node's state without bound.
    pub fn add(&mut self, address: SocketAddr) -> Result<bool, String> {
        if self.addresses.contains(&address) {
            return Ok(false);
        }
        if self.addresses.len() >= MAX_PEERS {
            return Ok(false);
        }
        self.addresses.insert(address);
        let Some(path) = &self.path else {
            return Ok(true);
        };
        let text: String = self
            .addresses
            .iter()
            .map(|address| format!("{address}\n"))
            .collect();
        // Written beside the book then renamed, so a crash leaves the old one.
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text).map_err(|error| format!("{}: {error}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(true)
    }
}

/// Whether this node may dial an address a peer suggested.
///
/// A suggestion is untrusted input: dialing loopback, private, link-local or
/// otherwise local ranges would turn the peer book into a probe of the node's
/// own host and network, so only a globally routable address is dialed.
fn dialable(address: SocketAddr) -> bool {
    match address.ip() {
        IpAddr::V4(ip) => {
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_unspecified()
                || ip.is_broadcast())
        }
        IpAddr::V6(ip) => {
            !(ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
                || ip.is_unspecified())
        }
    }
}

/// The block and byte budget one branch adoption may buffer.
#[derive(Default)]
struct BranchBudget {
    blocks: u64,
    bytes: usize,
}

impl BranchBudget {
    /// Folds one served batch in, refusing a branch past the budget.
    fn take(&mut self, blocks: &[Block], local: u64) -> Result<(), String> {
        self.blocks += blocks.len() as u64;
        self.bytes += blocks
            .iter()
            .map(|block| block.encode().len())
            .sum::<usize>();
        if self.blocks > local.saturating_add(MAX_BRANCH_BLOCKS) {
            return Err(format!(
                "the peer's branch is longer than {MAX_BRANCH_BLOCKS} blocks past the local tip"
            ));
        }
        if self.bytes > MAX_BRANCH_BYTES {
            return Err(format!(
                "the peer's branch is larger than {MAX_BRANCH_BYTES} bytes"
            ));
        }
        Ok(())
    }
}

/// The node's tip as peers see it.
fn local_head(state: &Shared) -> drypt_consensus::Head {
    let answer = state
        .lock()
        .map(|mut state| state.node.handle(Request::Status));
    match answer {
        Ok(Response::Status(status)) => {
            let mut id = [0u8; 32];
            if let Ok(bytes) = hex::decode(&status.tip) {
                if let Ok(node) = <[u8; 32]>::try_from(bytes.as_slice()) {
                    id = node;
                }
            }
            drypt_consensus::Head {
                height: status.height,
                id,
            }
        }
        _ => drypt_consensus::Head {
            height: 0,
            id: [0u8; 32],
        },
    }
}

/// This node's latest attestation, hex-encoded, if it made one.
fn local_witness(state: &Shared) -> Option<String> {
    match state
        .lock()
        .map(|mut state| state.node.handle(Request::Witness))
    {
        Ok(Response::Witness { attestation }) => attestation,
        _ => None,
    }
}

/// Sends the attestations behind our finalized head once per link.
///
/// The certificate is not sent as a unit: each attestation travels as an
/// ordinary relay, so the peer re-verifies every signature and forms the
/// quorum itself instead of trusting this node's word.
fn announce_finality(
    state: &Shared,
    conn: &mut Connection,
    announced: &mut Option<[u8; 32]>,
) -> Result<(), String> {
    let finalized = match state.lock().map(|mut state| state.node.handle(Request::Status)) {
        Ok(Response::Status(status)) => status.finalized_block.and_then(|raw| {
            let bytes = hex::decode(raw).ok()?;
            <[u8; 32]>::try_from(bytes.as_slice()).ok()
        }),
        _ => None,
    };
    let Some(block) = finalized else {
        return Ok(());
    };
    if *announced == Some(block) {
        return Ok(());
    }
    let certificate = match state
        .lock()
        .map(|mut state| state.node.handle(Request::Certificate))
    {
        Ok(Response::Certificate {
            certificate: Some(raw),
        }) => raw,
        _ => return Ok(()),
    };
    let bytes = hex::decode(&certificate).map_err(|error| error.to_string())?;
    let certificate = Certificate::decode(&bytes).map_err(|error| error.to_string())?;
    for attestation in certificate.attestations {
        conn.send(&Message::Attestation(hex::encode(attestation.encode())))
            .map_err(|error| error.to_string())?;
    }
    *announced = Some(block);
    Ok(())
}

fn chain_id(state: &Shared) -> [u8; 32] {
    state
        .lock()
        .map(|state| state.node.ledger().chain_id())
        .unwrap_or([0u8; 32])
}

/// Adopts a peer's chain after it served a block this node cannot extend.
///
/// The peer's whole branch is fetched by height (the first block is height 1)
/// and handed to the node's `reorg`, which re-checks every block and refuses
/// to orphan the finalized head: a peer is heard, never trusted. The branch
/// is buffered under a fixed budget, so a peer that never stops serving
/// exhausts the budget, not this process. Returns the new height, or the
/// reason the branch was refused.
fn adopt_longer_branch(state: &Shared, conn: &mut Connection) -> Result<u64, String> {
    let local = local_head(state).height;
    let mut budget = BranchBudget::default();
    let mut branch = Vec::new();
    loop {
        conn.send(&Message::GetBlocks {
            from: branch.len() as u64 + 1,
        })
        .map_err(|error| error.to_string())?;
        let served = loop {
            match conn.recv().map_err(|error| error.to_string())? {
                Some(Message::Blocks(blocks)) => {
                    let served = blocks.len();
                    budget.take(&blocks, local)?;
                    branch.extend(blocks);
                    break served;
                }
                Some(_) => continue,
                None => return Err("the peer closed while serving its branch".to_owned()),
            }
        };
        // An empty batch is the peer's tip: the branch is complete.
        if served == 0 {
            break;
        }
    }
    state
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .node
        .reorg(&branch)
}

/// Everything a link or a dialer shares.
#[derive(Clone)]
struct Net {
    state: Shared,
    book: Arc<Mutex<PeerBook>>,
    /// Addresses a link learned, drained by the supervisor.
    dials: mpsc::Sender<SocketAddr>,
    /// Attestations heard on any link, spread onward by the rest.
    relay: Relay,
}

/// Runs one link to completion: a handshake, then sync until it closes.
fn link(mut conn: Connection, net: Net) -> Result<(), String> {
    conn.set_timeout(Some(IO_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut sync = Sync::new(chain_id(&net.state));
    // The finalized head already announced on this link, so a certificate is
    // sent once, not on every exchange.
    let mut announced = None;
    // Attestations already forwarded on this link: the relay is shared, so
    // each link filters it by what it has sent.
    let mut forwarded: BTreeSet<String> = BTreeSet::new();
    conn.send(&sync.hello(local_head(&net.state)))
        .map_err(|error| error.to_string())?;
    // Share what we know once per link; the receiver persists it for the next
    // start rather than dialing from inside the loop.
    let known = net.book.lock().map(|book| book.list()).unwrap_or_default();
    if !known.is_empty() {
        conn.send(&Message::Peers(known))
            .map_err(|error| error.to_string())?;
    }
    loop {
        let message = match conn.recv() {
            Ok(Some(message)) => message,
            Ok(None) => return Ok(()),
            // An idle link is a heartbeat: say where our chain ends, so a
            // peer that fell behind starts catching up.
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                conn.send(&Message::Head(local_head(&net.state)))
                    .map_err(|error| error.to_string())?;
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        // Answering a range is the one thing a link does on the serving side.
        if let Message::GetBlocks { from } = message {
            let blocks = net
                .state
                .lock()
                .map(|state| state.node.blocks_from(from, MAX_SYNC_BATCH))
                .unwrap_or_default();
            conn.send(&Message::Blocks(blocks))
                .map_err(|error| error.to_string())?;
            continue;
        }
        for action in sync.on_message(message, local_head(&net.state)) {
            match action {
                SyncAction::Send(message) => {
                    conn.send(&message).map_err(|error| error.to_string())?
                }
                SyncAction::Drop(fault) => return Err(fault.to_string()),
                SyncAction::Apply(block) => {
                    let raw = hex::encode(block.encode());
                    let answer = net
                        .state
                        .lock()
                        .map(|mut state| state.node.handle(Request::Submit { block: raw }));
                    match answer {
                        Ok(Response::Submitted { .. }) => {}
                        // A refused block is often a competing branch rather
                        // than a forgery: adopt the peer's chain if it is
                        // longer. The node's reorg re-checks every block and
                        // refuses to orphan the finalized head.
                        Ok(Response::Error(error)) => {
                            adopt_longer_branch(&net.state, &mut conn).map_err(|adoption| {
                                format!(
                                    "the peer served a block this node refused: {}; \
                                     adopting its branch: {adoption}",
                                    error.message
                                )
                            })?;
                        }
                        Ok(other) => return Err(format!("unexpected submit answer: {other:?}")),
                        Err(_) => return Err("state lock poisoned".to_owned()),
                    }
                    for next in sync.on_local_head(local_head(&net.state)) {
                        if let SyncAction::Send(message) = next {
                            conn.send(&message).map_err(|error| error.to_string())?;
                        }
                    }
                    // Share the attestation this node just made, if any:
                    // finality spreads peer to peer, never by trust.
                    if let Some(raw) = local_witness(&net.state) {
                        conn.send(&Message::Attestation(raw))
                            .map_err(|error| error.to_string())?;
                    }
                }
                // A peer's attestation goes to the node, which verifies it
                // like any other: a relay is never trusted.
                SyncAction::Attest(raw) => {
                    let _ = net.state.lock().map(|mut state| {
                        state.node.handle(Request::Attest {
                            attestation: raw.clone(),
                        })
                    });
                    // Heard here, spread by every link: never trusted, only carried.
                    net.relay.record(&raw);
                }
            }
        }
        // Finality spreads after the exchange: if our finalized head moved,
        // the peer gets the attestations that justify it.
        announce_finality(&net.state, &mut conn, &mut announced)?;
        // Onward gossip: whatever any link heard is spread to this peer too,
        // once. The peer verifies each attestation like any other.
        for raw in net.relay.heard() {
            if forwarded.insert(raw.clone()) {
                conn.send(&Message::Attestation(raw))
                    .map_err(|error| error.to_string())?;
            }
            if forwarded.len() > MAX_RELAY {
                if let Some(oldest) = forwarded.iter().next().cloned() {
                    forwarded.remove(&oldest);
                }
            }
        }
        // The book is the supervisor's: a link only reports what it heard, so
        // persistence and dialing happen in one place.
        for address in sync.take_learned() {
            let _ = net.dials.send(address);
        }
    }
}

/// Accepts links forever on `listener`.
fn accept(listener: TcpListener, net: Net) {
    let connections = crate::Connections::default();
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue };
        // Past the cap a link is refused instead of growing a thread per peer.
        let Some(slot) = connections.enter() else {
            continue;
        };
        let net = net.clone();
        thread::spawn(move || {
            let _slot = slot;
            if let Ok(conn) = Connection::new(stream) {
                let _ = link(conn, net);
            }
        });
    }
}

/// Dials one address forever, reconnecting with a fixed backoff.
fn dial(address: SocketAddr, net: Net) {
    loop {
        if let Ok(conn) = Connection::connect(address) {
            // A link ends for a reason worth retrying: the peer restarted.
            let _ = link(conn, net.clone());
        }
        thread::sleep(RECONNECT);
    }
}

/// Drains the dial queue: every reported address is persisted, and a new one
/// gets a dialer immediately.
///
/// `dial` is a parameter so the decision can be tested without a socket: the
/// supervisor's job is exactly "persist once, dial once".
fn supervise(
    queue: mpsc::Receiver<SocketAddr>,
    book: Arc<Mutex<PeerBook>>,
    mut dial: impl FnMut(SocketAddr),
) {
    for address in queue {
        // A suggestion is untrusted: a local address would turn the dialer
        // into a probe of this node's own host and network.
        if !dialable(address) {
            continue;
        }
        let fresh = book
            .lock()
            .map(|mut book| book.add(address).unwrap_or(false))
            .unwrap_or(false);
        if fresh {
            dial(address);
        }
    }
}

/// Starts the network: a listener when `p2p` is set, one dialer for every
/// address already in the book (seeds included), and a supervisor that dials
/// what links learn while running.
pub fn spawn(p2p: Option<TcpListener>, state: Shared, book: Arc<Mutex<PeerBook>>) {
    let (dials, queue) = mpsc::channel();
    // One relay for every link: an attestation heard anywhere goes everywhere.
    let relay = Relay::default();
    {
        let net = Net {
            state: Arc::clone(&state),
            book: Arc::clone(&book),
            dials: dials.clone(),
            relay: relay.clone(),
        };
        let supervised = Arc::clone(&book);
        thread::spawn(move || {
            supervise(queue, supervised, move |address| {
                let net = net.clone();
                thread::spawn(move || dial(address, net));
            });
        });
    }
    let net = Net {
        state,
        book,
        dials: dials.clone(),
        relay,
    };
    if let Some(listener) = p2p {
        let net = net.clone();
        thread::spawn(move || accept(listener, net));
    }
    let addresses = net.book.lock().map(|book| book.list()).unwrap_or_default();
    for address in addresses {
        let net = net.clone();
        thread::spawn(move || dial(address, net));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_rpc::{Request, Response};

    fn draft_and_submit(state: &mut ServeState, byte: u8) {
        let block = match state.node.handle(Request::Draft {
            notes: vec![hex::encode([byte; 32])],
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        };
        match state.node.handle(Request::Submit { block }) {
            Response::Submitted { .. } => {}
            other => panic!("expected submit, got {other:?}"),
        }
    }

    fn height(state: &Shared) -> u64 {
        state
            .lock()
            .map(|state| state.node.ledger().header().height)
            .expect("state")
    }

    #[test]
    fn the_peer_book_persists_and_deduplicates() {
        let dir = std::env::temp_dir().join(format!("drypt-peers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(PEERS_FILE);
        let address: SocketAddr = "127.0.0.1:8787".parse().expect("address");

        let mut book = PeerBook::open(Some(path.clone()));
        assert!(book.add(address).expect("add"));
        assert!(!book.add(address).expect("again"));
        assert_eq!(book.list(), vec![address]);

        let reopened = PeerBook::open(Some(path));
        assert!(reopened.contains(&address));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dial_queue_persists_once_and_dials_once() {
        let dir = std::env::temp_dir().join(format!("drypt-dials-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(PEERS_FILE);
        let book = Arc::new(Mutex::new(PeerBook::open(Some(path))));

        let (dials, queue) = mpsc::channel();
        let dialed = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&dialed);
        let supervised = Arc::clone(&book);
        let supervisor = std::thread::spawn(move || {
            supervise(queue, supervised, move |address| {
                recorded.lock().expect("record").push(address);
            });
        });

        // Benchmarking range: routable enough to pass the dial filter, and the
        // dial closure records instead of connecting.
        let first: SocketAddr = "198.18.0.10:9100".parse().expect("address");
        let second: SocketAddr = "198.18.0.11:9200".parse().expect("address");
        dials.send(first).expect("send");
        dials.send(first).expect("send again");
        dials.send(second).expect("send");
        drop(dials);
        supervisor.join().expect("supervisor");

        assert_eq!(*dialed.lock().expect("read"), vec![first, second]);
        assert_eq!(
            *book.lock().expect("book").list(),
            vec![first, second],
            "the book persisted both"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_peer_cannot_suggest_a_local_address() {
        let (dials, queue) = mpsc::channel();
        let book = Arc::new(Mutex::new(PeerBook::default()));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&recorded);
        let supervised = Arc::clone(&book);
        let supervisor = std::thread::spawn(move || {
            supervise(queue, supervised, move |address| {
                kept.lock().expect("record").push(address);
            });
        });
        for suggested in [
            "127.0.0.1:8787",
            "10.0.0.5:22",
            "169.254.169.254:80",
            "[::1]:9000",
            "[fd00::1]:9000",
        ] {
            dials
                .send(suggested.parse().expect("address"))
                .expect("send");
        }
        let public: SocketAddr = "198.18.0.10:9100".parse().expect("address");
        dials.send(public).expect("send");
        drop(dials);
        supervisor.join().expect("supervisor");
        assert_eq!(
            *recorded.lock().expect("read"),
            vec![public],
            "only a routable address is dialed"
        );
        assert_eq!(
            *book.lock().expect("book").list(),
            vec![public],
            "and only it is persisted"
        );
    }

    #[test]
    fn a_branch_adoption_is_bounded() {
        use drypt_crypto::Blake3Hasher;
        use drypt_ledger::Ledger;

        let mut ledger = Ledger::new(Blake3Hasher);
        let blocks: Vec<Block> = (0..=MAX_BRANCH_BLOCKS)
            .map(|_| {
                let block = ledger
                    .draft(Vec::new(), Vec::new(), Vec::new(), Vec::new())
                    .expect("draft");
                ledger.apply(&block).expect("apply");
                block
            })
            .collect();
        let mut budget = BranchBudget::default();
        assert!(
            budget
                .take(&blocks[..MAX_BRANCH_BLOCKS as usize], 0)
                .is_ok()
        );
        assert!(
            budget
                .take(&blocks[MAX_BRANCH_BLOCKS as usize..], 0)
                .is_err(),
            "a peer cannot grow the branch past its budget"
        );
    }

    #[test]
    fn the_peer_book_is_bounded() {
        let mut book = PeerBook::default();
        for port in 0..MAX_PEERS as u16 {
            let address: SocketAddr = format!("127.0.0.1:{port}").parse().expect("address");
            assert!(book.add(address).expect("add"));
        }
        let extra: SocketAddr = "127.0.0.1:65535".parse().expect("address");
        assert!(
            !book.add(extra).expect("refuse"),
            "a full book ignores new addresses instead of growing"
        );
        assert_eq!(book.list().len(), MAX_PEERS);
    }

    #[test]
    fn a_follower_catches_up_over_a_real_link() {
        let mut source = crate::serve_state(None, None).expect("source");
        draft_and_submit(&mut source, 1);
        draft_and_submit(&mut source, 2);
        let source = Arc::new(Mutex::new(source));
        let follower = Arc::new(Mutex::new(crate::serve_state(None, None).expect("follower")));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let serving = Arc::clone(&source);
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let conn = Connection::new(stream).expect("connection");
            let (dials, _) = mpsc::channel();
            link(
                conn,
                Net {
                    state: serving,
                    book: Arc::new(Mutex::new(PeerBook::default())),
                    dials,
                    relay: Relay::default(),
                },
            )
        });

        let mut conn = Connection::connect(address).expect("connect");
        conn.set_timeout(Some(Duration::from_secs(10))).expect("timeout");
        let chain = follower
            .lock()
            .map(|state| state.node.ledger().chain_id())
            .expect("chain");
        let mut sync = Sync::new(chain);
        conn.send(&sync.hello(local_head(&follower))).expect("hello");
        while height(&follower) < 2 {
            let message = conn.recv().expect("recv").expect("open link");
            for action in sync.on_message(message, local_head(&follower)) {
                match action {
                    SyncAction::Send(message) => conn.send(&message).expect("send"),
                    SyncAction::Apply(block) => {
                        let raw = hex::encode(block.encode());
                        match follower
                            .lock()
                            .map(|mut state| state.node.handle(Request::Submit { block: raw }))
                        {
                            Ok(Response::Submitted { .. }) => {}
                            other => panic!("expected submit, got {other:?}"),
                        }
                    }
                    SyncAction::Drop(fault) => panic!("link dropped: {fault}"),
                    SyncAction::Attest(raw) => {
                        follower
                            .lock()
                            .map(|mut state| {
                                state.node.handle(Request::Attest { attestation: raw })
                            })
                            .expect("attest");
                    }
                }
            }
        }
        assert_eq!(height(&follower), 2);
        drop(conn);
        let _ = server.join();
    }

    #[test]
    fn the_relay_is_bounded_and_deduplicated() {
        let relay = Relay::default();
        relay.record("aa");
        relay.record("aa");
        assert_eq!(relay.heard(), vec!["aa".to_owned()], "a duplicate is kept once");
        for i in 0..MAX_RELAY + 10 {
            relay.record(&format!("{i:04}"));
        }
        let heard = relay.heard();
        assert_eq!(heard.len(), MAX_RELAY, "the relay never grows past its cap");
        assert_eq!(heard.last(), Some(&format!("{:04}", MAX_RELAY + 9)));
        assert!(
            !heard.iter().any(|raw| raw == "aa"),
            "the oldest attestations were evicted"
        );
    }

    #[test]
    fn a_follower_adopts_a_longer_branch() {
        let mut source = crate::serve_state(None, None).expect("source");
        draft_and_submit(&mut source, 1);
        draft_and_submit(&mut source, 2);
        let source = Arc::new(Mutex::new(source));
        // The follower holds a different block at height 1: same chain, other branch.
        let mut follower = crate::serve_state(None, None).expect("follower");
        draft_and_submit(&mut follower, 9);
        let follower = Arc::new(Mutex::new(follower));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let receiving = Arc::clone(&follower);
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let conn = Connection::new(stream).expect("connection");
            let (dials, _) = mpsc::channel();
            link(
                conn,
                Net {
                    state: receiving,
                    book: Arc::new(Mutex::new(PeerBook::default())),
                    dials,
                    relay: Relay::default(),
                },
            )
        });

        let mut conn = Connection::connect(address).expect("connect");
        // A short read timeout turns the wait into a poll: adoption completes
        // on the link side, so the only way to observe it is to check again.
        conn.set_timeout(Some(Duration::from_millis(200))).expect("timeout");
        let chain = follower
            .lock()
            .map(|state| state.node.ledger().chain_id())
            .expect("chain");
        let sync = Sync::new(chain);
        conn.send(&sync.hello(local_head(&source))).expect("hello");
        // Announce our tip, as an idle peer does, so the link asks for blocks.
        conn.send(&Message::Head(local_head(&source))).expect("head");
        // Serve whatever the link asks for until it has adopted our chain.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while height(&follower) != 2 {
            assert!(std::time::Instant::now() < deadline, "the link never adopted the branch");
            match conn.recv() {
                Ok(Some(Message::GetBlocks { from })) => {
                    let blocks = source
                        .lock()
                        .map(|state| state.node.blocks_from(from, MAX_SYNC_BATCH))
                        .expect("source");
                    conn.send(&Message::Blocks(blocks)).expect("blocks");
                }
                Ok(Some(_)) => {}
                Ok(None) => panic!("the link closed before adopting"),
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut => {}
                Err(error) => panic!("recv: {error}"),
            }
        }
        assert_eq!(height(&follower), 2, "the longer branch replaced the shorter one");
        drop(conn);
        let _ = server.join();
    }
}
