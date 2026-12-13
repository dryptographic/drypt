//! Peer-to-peer sync for `drypt serve`.
//!
//! One link is one TCP connection speaking the consensus wire: a chain-id
//! handshake, then batched catch-up by height and periodic tip announcements.
//! Every block a peer serves is submitted through the node's own `Submit`, so
//! the chain id, the producer seal and the issuance rule are checked exactly
//! as they are for a block that arrives over HTTP - a peer is never trusted.
//!
//! Discovery is a seed list plus the addresses peers exchange: the book is
//! persisted beside the chain and dialed on the next start. A node follows the
//! first branch it catches up with; fork choice has no finality yet, and a
//! reorg is not implemented, which is why a public network is documented as a
//! testnet.

use std::{
    collections::BTreeSet,
    fs,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use drypt_consensus::{Connection, MAX_SYNC_BATCH, Message, Sync, SyncAction};
use drypt_rpc::{Request, Response};

use crate::ServeState;

/// The peer book file inside a node data directory.
pub const PEERS_FILE: &str = "peers.txt";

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
    pub fn add(&mut self, address: SocketAddr) -> Result<bool, String> {
        if !self.addresses.insert(address) {
            return Ok(false);
        }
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

fn chain_id(state: &Shared) -> [u8; 32] {
    state
        .lock()
        .map(|state| state.node.ledger().chain_id())
        .unwrap_or([0u8; 32])
}

/// Runs one link to completion: a handshake, then sync until it closes.
fn link(mut conn: Connection, state: Shared, book: Arc<Mutex<PeerBook>>) -> Result<(), String> {
    conn.set_timeout(Some(IO_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut sync = Sync::new(chain_id(&state));
    conn.send(&sync.hello(local_head(&state)))
        .map_err(|error| error.to_string())?;
    // Share what we know once per link; the receiver persists it for the next
    // start rather than dialing from inside the loop.
    let known = book.lock().map(|book| book.list()).unwrap_or_default();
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
                conn.send(&Message::Head(local_head(&state)))
                    .map_err(|error| error.to_string())?;
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        // Answering a range is the one thing a link does on the serving side.
        if let Message::GetBlocks { from } = message {
            let blocks = state
                .lock()
                .map(|state| state.node.blocks_from(from, MAX_SYNC_BATCH))
                .unwrap_or_default();
            conn.send(&Message::Blocks(blocks))
                .map_err(|error| error.to_string())?;
            continue;
        }
        for action in sync.on_message(message, local_head(&state)) {
            match action {
                SyncAction::Send(message) => conn
                    .send(&message)
                    .map_err(|error| error.to_string())?,
                SyncAction::Drop(fault) => return Err(fault.to_string()),
                SyncAction::Apply(block) => {
                    let raw = hex::encode(block.encode());
                    let answer = state
                        .lock()
                        .map(|mut state| state.node.handle(Request::Submit { block: raw }));
                    match answer {
                        Ok(Response::Submitted { .. }) => {
                            for next in sync.on_local_head(local_head(&state)) {
                                if let SyncAction::Send(message) = next {
                                    conn.send(&message).map_err(|error| error.to_string())?;
                                }
                            }
                        }
                        Ok(Response::Error(error)) => {
                            return Err(format!(
                                "the peer served a block this node refused: {}",
                                error.message
                            ));
                        }
                        Ok(other) => return Err(format!("unexpected submit answer: {other:?}")),
                        Err(_) => return Err("state lock poisoned".to_owned()),
                    }
                }
            }
        }
        for address in sync.take_learned() {
            if let Ok(mut book) = book.lock() {
                let _ = book.add(address);
            }
        }
    }
}

/// Accepts links forever on `listener`.
fn accept(listener: TcpListener, state: Shared, book: Arc<Mutex<PeerBook>>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let state = Arc::clone(&state);
        let book = Arc::clone(&book);
        thread::spawn(move || {
            if let Ok(conn) = Connection::new(stream) {
                let _ = link(conn, state, book);
            }
        });
    }
}

/// Dials one address forever, reconnecting with a fixed backoff.
fn dial(address: SocketAddr, state: Shared, book: Arc<Mutex<PeerBook>>) {
    loop {
        if let Ok(conn) = Connection::connect(address) {
            // A link ends for a reason worth retrying: the peer restarted.
            let _ = link(conn, Arc::clone(&state), Arc::clone(&book));
        }
        thread::sleep(RECONNECT);
    }
}

/// Starts the network: a listener when `p2p` is set, and one dialer for every
/// address in the book (seeds included).
pub fn spawn(p2p: Option<TcpListener>, state: Shared, book: Arc<Mutex<PeerBook>>) {
    if let Some(listener) = p2p {
        let state = Arc::clone(&state);
        let book = Arc::clone(&book);
        thread::spawn(move || accept(listener, state, book));
    }
    let addresses = book.lock().map(|book| book.list()).unwrap_or_default();
    for address in addresses {
        let state = Arc::clone(&state);
        let book = Arc::clone(&book);
        thread::spawn(move || dial(address, state, book));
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
            link(conn, serving, Arc::new(Mutex::new(PeerBook::default())))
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
                }
            }
        }
        assert_eq!(height(&follower), 2);
        drop(conn);
        let _ = server.join();
    }
}
