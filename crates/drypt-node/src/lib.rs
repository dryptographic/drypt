//! drypt-node: the JSON-RPC node over the drypt ledger.
//!
//! One handler serves every surface (Tauri shell and web portal) through the
//! contract in `drypt-rpc`. Blocks arrive hex-encoded, decode canonically, and
//! apply transactionally: a rejected block changes nothing.

#![forbid(unsafe_code)]

use std::{collections::BTreeMap, path::Path};

use drypt_asset::{Asset, AssetError, AssetId, Mint, Registry};
use drypt_crypto::Blake3Hasher;
use drypt_ledger::{Block, Ledger};
use drypt_rpc::{
    AssetView, BlockHead, BlockView, BlockWindow, MAX_BLOCK_WINDOW, NoteView, NullifierView,
    PROTOCOL_VERSION, Request, Response, RpcError, Status, decode_request, encode_response,
};

mod store;
use store::BlockLog;
pub use store::{BLOCKS_FILE, StoreError};

/// One applied block as the contract's client view.
fn block_view(block: &Block) -> BlockView {
    BlockView {
        height: block.header.height,
        id: hex::encode(block.header.id(&Blake3Hasher)),
        prev: hex::encode(block.header.prev),
        notes_root: hex::encode(block.header.notes_root),
        nullifier_root: hex::encode(block.header.nullifier_root),
        notes: block.notes.iter().map(hex::encode).collect(),
        nullifiers: block.nullifiers.iter().map(hex::encode).collect(),
        encoded: hex::encode(block.encode()),
    }
}

/// One applied block without its payload.
fn block_head(block: &Block) -> BlockHead {
    BlockHead {
        height: block.header.height,
        id: hex::encode(block.header.id(&Blake3Hasher)),
        notes: block.notes.len() as u64,
        nullifiers: block.nullifiers.len() as u64,
    }
}

/// One registry entry as the contract's client view.
fn asset_view(asset: &Asset) -> AssetView {
    AssetView {
        id: hex::encode(asset.id),
        name: asset.descriptor.name.clone(),
        symbol: asset.descriptor.symbol.clone(),
        decimals: asset.descriptor.decimals,
        minted: asset.minted.to_string(),
        issuer: asset.descriptor.issuer.map(hex::encode),
    }
}

/// Parses hex bytes, naming the field in the error.
fn bytes(raw: &str, what: &str) -> Result<Vec<u8>, RpcError> {
    hex::decode(raw).map_err(|_| RpcError::new(RpcError::PARSE_ERROR, format!("{what} is not hex")))
}

/// Parses one 32-byte hex node, naming the field in the error.
fn node(raw: &str, what: &str) -> Result<[u8; 32], RpcError> {
    let bytes = bytes(raw, what)?;
    <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| RpcError::new(RpcError::PARSE_ERROR, format!("{what} must be 32 bytes")))
}

/// Enforces the issuance rule over a block's mint records.
///
/// Every record must decode, be authorised by the issuer named in its own
/// descriptor, be new, and back a note commitment the same block creates -
/// an authorisation cannot be separated from the note it minted.
fn apply_mints(
    assets: &mut Registry,
    notes: &[[u8; 32]],
    records: &[Vec<u8>],
) -> Result<(), AssetError> {
    for raw in records {
        let mint = Mint::decode(raw)?;
        if !notes.contains(&mint.commitment) {
            return Err(AssetError::UnbackedMint(mint.commitment));
        }
        assets.apply_mint(&mint)?;
    }
    Ok(())
}

/// A running node: chain state plus the commitment index clients query.
#[derive(Clone, Debug)]
pub struct Node {
    ledger: Ledger<Blake3Hasher>,
    commitments: BTreeMap<[u8; 32], u64>,
    /// The fungible asset registry this node serves. The native unit is always
    /// present. Issuance is consensus state: every mint record in a block is
    /// verified and accumulated here, and the registry is rebuilt from the
    /// block log on open. Descriptors and the native faucet total are devnet
    /// sandbox state, journaled separately.
    assets: Registry,
    /// The durable block log, when this node was opened on a data directory.
    store: Option<BlockLog>,
    /// Every applied block in order: the chain a client can browse.
    blocks: Vec<Block>,
}

impl Default for Node {
    fn default() -> Self {
        Self::new()
    }
}

impl Node {
    /// Fresh in-memory node at genesis.
    pub fn new() -> Self {
        Self {
            ledger: Ledger::new(Blake3Hasher),
            commitments: BTreeMap::new(),
            assets: Registry::new(),
            store: None,
            blocks: Vec::new(),
        }
    }

    /// Opens (or creates) the node stored in `dir` and replays its chain.
    ///
    /// Every block in the log is re-applied through the same path a submitted
    /// block takes, so the commitment index is rebuilt exactly. A stored block
    /// that no longer applies means the log and this build disagree - that is
    /// reported as corruption, never skipped.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let (blocks, log) = BlockLog::open(dir.as_ref())?;
        let path = log.path().to_path_buf();
        let mut node = Self {
            ledger: Ledger::new(Blake3Hasher),
            commitments: BTreeMap::new(),
            assets: Registry::new(),
            store: Some(log),
            blocks: Vec::new(),
        };
        for (index, block) in blocks.iter().enumerate() {
            if let Err(error) = node.apply(block) {
                return Err(StoreError::Corrupt {
                    path,
                    line: index as u64 + 1,
                    reason: error,
                });
            }
        }
        Ok(node)
    }

    /// Applies one block and indexes its notes: the single mutation point.
    ///
    /// The issuance rule runs first on a registry copy, so a block that the
    /// ledger accepts can never leave an unverified mint behind.
    fn apply(&mut self, block: &Block) -> Result<(), String> {
        let first = self.ledger.note_count();
        let mut assets = self.assets.clone();
        apply_mints(&mut assets, &block.notes, &block.mints).map_err(|error| error.to_string())?;
        self.ledger.apply(block).map_err(|error| error.to_string())?;
        self.assets = assets;
        self.index_notes(block, first);
        self.blocks.push(block.clone());
        Ok(())
    }

    /// Records where a just-applied block's notes landed in the chain.
    fn index_notes(&mut self, block: &Block, first: u64) {
        for (offset, note) in block.notes.iter().enumerate() {
            self.commitments
                .entry(*note)
                .or_insert(first + offset as u64);
        }
    }

    /// The chain state.
    pub fn ledger(&self) -> &Ledger<Blake3Hasher> {
        &self.ledger
    }

    /// The asset registry this node serves.
    pub fn assets(&self) -> &Registry {
        &self.assets
    }

    /// Mutable registry access for the devnet sandbox: descriptor registration
    /// and the native faucet. Issued assets are minted by submitting a block,
    /// never by editing the registry.
    pub fn assets_mut(&mut self) -> &mut Registry {
        &mut self.assets
    }

    /// Forgets sandbox registrations and faucet totals, then re-derives what
    /// the chain proves. Issuance cannot be reset away.
    pub fn reset_assets(&mut self) {
        let mut assets = Registry::new();
        for block in &self.blocks {
            // Stored blocks passed this rule when they were applied.
            if apply_mints(&mut assets, &block.notes, &block.mints).is_err() {
                debug_assert!(false, "a stored block failed the issuance rule");
            }
        }
        self.assets = assets;
    }

    /// Serve one request.
    pub fn handle(&mut self, request: Request) -> Response {
        match request {
            Request::Status => Response::Status(self.status()),
            Request::Note { commitment } => self.note(&commitment),
            Request::Block { height } => Response::Block(self.block(height)),
            Request::Blocks { from, count } => Response::Blocks(self.blocks_window(from, count)),
            Request::Nullifier { nullifier } => self.nullifier(&nullifier),
            Request::Assets => Response::Assets(self.assets.list().map(asset_view).collect()),
            Request::Asset { id } => self.asset(&id),
            Request::Draft {
                notes,
                nullifiers,
                mints,
            } => self.draft(&notes, &nullifiers, &mints),
            Request::Submit { block } => self.submit(&block),
        }
    }

    /// Serves one JSON request and returns one JSON response.
    ///
    /// The single string-in, string-out facade every surface shares: the
    /// wasm bindings, the HTTP server and the Tauri commands. Malformed JSON
    /// becomes a structured parse error rather than a panic.
    pub fn handle_json(&mut self, request: &str) -> String {
        let response = match decode_request(request) {
            Ok(request) => self.handle(request),
            Err(error) => Response::Error(RpcError::new(RpcError::PARSE_ERROR, error.to_string())),
        };
        encode_response(&response).unwrap_or_else(|_| {
            String::from(r#"{"error":{"code":-32603,"message":"serialization failure"}}"#)
        })
    }

    fn status(&self) -> Status {
        Status {
            protocol: PROTOCOL_VERSION.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            height: self.ledger.header().height,
            notes: self.ledger.note_count(),
            notes_root: hex::encode(self.ledger.notes_root()),
            nullifier_root: hex::encode(self.ledger.nullifier_root()),
            tip: hex::encode(self.ledger.tip()),
        }
    }

    fn asset(&self, id: &str) -> Response {
        let id: AssetId = match node(id, "asset id") {
            Ok(id) => id,
            Err(error) => return Response::Error(error),
        };
        Response::Asset(self.assets.get(&id).map(asset_view))
    }

    fn note(&self, commitment: &str) -> Response {
        let node = match node(commitment, "commitment") {
            Ok(node) => node,
            Err(error) => return Response::Error(error),
        };
        Response::Note(self.commitments.get(&node).map(|&index| NoteView {
            commitment: hex::encode(node),
            index,
        }))
    }

    /// One block by height. Height 0 is the empty genesis state - no block
    /// exists there - and a height past the tip is `None`.
    fn block(&self, height: u64) -> Option<BlockView> {
        let index = usize::try_from(height.checked_sub(1)?).ok()?;
        self.blocks.get(index).map(block_view)
    }

    /// A window of block summaries, oldest first, capped at the contract's
    /// [`MAX_BLOCK_WINDOW`]. `from` is clamped to the first real height and
    /// echoed back, so a client can page with `last height + 1`.
    fn blocks_window(&self, from: u64, count: u64) -> BlockWindow {
        let tip = self.ledger.header().height;
        let from = from.max(1);
        let blocks = self
            .blocks
            .iter()
            .filter(|block| block.header.height >= from)
            .take(count.min(MAX_BLOCK_WINDOW) as usize)
            .map(block_head)
            .collect();
        BlockWindow { from, tip, blocks }
    }

    /// Whether a nullifier is spent. Answered by nullifier alone: no
    /// commitment is ever linked to it.
    fn nullifier(&self, raw: &str) -> Response {
        match node(raw, "nullifier") {
            Ok(nullifier) => Response::Nullifier(NullifierView {
                nullifier: hex::encode(nullifier),
                spent: self.ledger.is_spent(&nullifier),
            }),
            Err(error) => Response::Error(error),
        }
    }

    /// Assembles the next block without applying it. The header is computed
    /// from the current tip, so a client never reimplements the MMR.
    fn draft(&self, notes: &[String], nullifiers: &[String], mints: &[String]) -> Response {
        let mut parsed_notes = Vec::with_capacity(notes.len());
        for (index, raw) in notes.iter().enumerate() {
            match node(raw, &format!("note {index}")) {
                Ok(node) => parsed_notes.push(node),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_nullifiers = Vec::with_capacity(nullifiers.len());
        for (index, raw) in nullifiers.iter().enumerate() {
            match node(raw, &format!("nullifier {index}")) {
                Ok(node) => parsed_nullifiers.push(node),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_mints = Vec::with_capacity(mints.len());
        for (index, raw) in mints.iter().enumerate() {
            match bytes(raw, &format!("mint {index}")) {
                Ok(raw) => parsed_mints.push(raw),
                Err(error) => return Response::Error(error),
            }
        }
        // A draft is never a block this node would reject: run the issuance
        // rule before assembling it.
        let mut assets = self.assets.clone();
        if let Err(error) = apply_mints(&mut assets, &parsed_notes, &parsed_mints) {
            return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()));
        }
        match self
            .ledger
            .draft(parsed_notes, parsed_nullifiers, parsed_mints)
        {
            Ok(block) => Response::Drafted {
                height: block.header.height,
                block: hex::encode(block.encode()),
            },
            Err(error) => {
                Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()))
            }
        }
    }

    fn submit(&mut self, encoded: &str) -> Response {
        let Ok(raw) = hex::decode(encoded) else {
            return Response::Error(RpcError::new(RpcError::PARSE_ERROR, "block is not hex"));
        };
        let block = match Block::decode(&raw) {
            Ok(block) => block,
            Err(err) => {
                return Response::Error(RpcError::new(RpcError::PARSE_ERROR, err.to_string()));
            }
        };
        let block_id = hex::encode(block.header.id(&Blake3Hasher));
        // Validate on copies and persist before committing: memory can never
        // run ahead of the log, so a restart cannot lose an acknowledged block.
        let first = self.ledger.note_count();
        let mut assets = self.assets.clone();
        if let Err(error) = apply_mints(&mut assets, &block.notes, &block.mints) {
            return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()));
        }
        let mut ledger = self.ledger.clone();
        if let Err(error) = ledger.apply(&block) {
            return Response::Error(RpcError::new(
                RpcError::BLOCK_REJECTED,
                error.to_string(),
            ));
        }
        if let Some(log) = &mut self.store {
            if let Err(error) = log.append(&block) {
                return Response::Error(RpcError::new(RpcError::INTERNAL, error.to_string()));
            }
        }
        self.ledger = ledger;
        self.assets = assets;
        self.index_notes(&block, first);
        self.blocks.push(block);
        Response::Submitted { block_id }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(
        ledger: &Ledger<Blake3Hasher>,
        notes: Vec<[u8; 32]>,
        nullifiers: Vec<[u8; 32]>,
    ) -> String {
        hex::encode(
            ledger
                .draft(notes, nullifiers, Vec::new())
                .expect("draft")
                .encode(),
        )
    }

    fn status(node: &mut Node) -> Status {
        match node.handle(Request::Status) {
            Response::Status(status) => status,
            other => panic!("expected status, got {other:?}"),
        }
    }

    #[test]
    fn fresh_node_reports_genesis() {
        let mut node = Node::new();
        let status = status(&mut node);
        assert_eq!(status.protocol, PROTOCOL_VERSION);
        assert_eq!(status.height, 0);
        assert_eq!(status.notes, 0);
        assert_eq!(status.tip, hex::encode(node.ledger().tip()));
    }

    #[test]
    fn submitted_block_advances_the_chain_and_index() {
        let mut node = Node::new();
        let side = Ledger::new(Blake3Hasher);
        let note = [7u8; 32];
        let raw = draft(&side, vec![note], Vec::new());
        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { block_id } => assert_eq!(block_id.len(), 64),
            other => panic!("expected submission, got {other:?}"),
        }
        let status = status(&mut node);
        assert_eq!(status.height, 1);
        assert_eq!(status.notes, 1);
        assert_eq!(status.notes_root, hex::encode(node.ledger().notes_root()));
        match node.handle(Request::Note {
            commitment: hex::encode(note),
        }) {
            Response::Note(Some(view)) => {
                assert_eq!(view.index, 0);
                assert_eq!(view.commitment, hex::encode(note));
            }
            other => panic!("expected note, got {other:?}"),
        }
    }

    #[test]
    fn blocks_are_browsable_and_nullifiers_are_tracked() {
        let mut node = Node::new();
        let note = [7u8; 32];
        let nullifier = [8u8; 32];
        let raw = match node.handle(Request::Draft {
            notes: vec![hex::encode(note)],
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        };
        let _ = node.handle(Request::Submit { block: raw });

        match node.handle(Request::Block { height: 1 }) {
            Response::Block(Some(view)) => {
                assert_eq!(view.height, 1);
                assert_eq!(view.id.len(), 64);
                assert_eq!(view.notes, vec![hex::encode(note)]);
                assert_eq!(view.nullifiers, vec![hex::encode(nullifier)]);
                // The encoded block relays: it decodes back to the same id.
                let raw = hex::decode(&view.encoded).expect("encoded is hex");
                let decoded = Block::decode(&raw).expect("encoded block decodes");
                assert_eq!(hex::encode(decoded.header.id(&Blake3Hasher)), view.id);
            }
            other => panic!("expected block, got {other:?}"),
        }
        // Genesis has no block and the tip is the last height.
        assert_eq!(
            node.handle(Request::Block { height: 0 }),
            Response::Block(None)
        );
        assert_eq!(
            node.handle(Request::Block { height: 2 }),
            Response::Block(None)
        );

        match node.handle(Request::Blocks {
            from: 0,
            count: 10,
        }) {
            Response::Blocks(window) => {
                assert_eq!(window.from, 1, "from is clamped to the first height");
                assert_eq!(window.tip, 1);
                assert_eq!(window.blocks.len(), 1);
                assert_eq!(window.blocks[0].height, 1);
                assert_eq!(window.blocks[0].notes, 1);
                assert_eq!(window.blocks[0].nullifiers, 1);
            }
            other => panic!("expected blocks, got {other:?}"),
        }
        assert_eq!(
            node.handle(Request::Blocks {
                from: 2,
                count: 10,
            }),
            Response::Blocks(BlockWindow {
                from: 2,
                tip: 1,
                blocks: Vec::new(),
            })
        );
        match node.handle(Request::Blocks {
            from: 1,
            count: 0,
        }) {
            Response::Blocks(window) => assert!(window.blocks.is_empty()),
            other => panic!("expected blocks, got {other:?}"),
        }

        match node.handle(Request::Nullifier {
            nullifier: hex::encode(nullifier),
        }) {
            Response::Nullifier(view) => {
                assert!(view.spent);
                assert_eq!(view.nullifier, hex::encode(nullifier));
            }
            other => panic!("expected nullifier, got {other:?}"),
        }
        assert_eq!(
            node.handle(Request::Nullifier {
                nullifier: hex::encode([1u8; 32]),
            }),
            Response::Nullifier(NullifierView {
                nullifier: hex::encode([1u8; 32]),
                spent: false,
            })
        );
        match node.handle(Request::Nullifier {
            nullifier: "zz".into(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn replay_is_rejected_and_state_unchanged() {
        let mut node = Node::new();
        let side = Ledger::new(Blake3Hasher);
        let raw = draft(&side, vec![[1u8; 32]], Vec::new());
        let _ = node.handle(Request::Submit { block: raw.clone() });
        match node.handle(Request::Submit { block: raw }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(status(&mut node).height, 1);
    }

    #[test]
    fn malformed_input_is_a_parse_error() {
        let mut node = Node::new();
        match node.handle(Request::Submit { block: "zz".into() }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
        match node.handle(Request::Note {
            commitment: "abc".into(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn json_facade_speaks_the_contract() {
        let mut node = Node::new();
        assert!(
            node.handle_json(r#"{"method":"status"}"#)
                .contains("\"protocol\":\"drypt/0\"")
        );
        assert!(node.handle_json("{").contains("-32700"));
    }

    #[test]
    fn unknown_note_is_none() {
        let mut node = Node::new();
        assert_eq!(
            node.handle(Request::Note {
                commitment: hex::encode([9u8; 32]),
            }),
            Response::Note(None)
        );
    }

    #[test]
    fn assets_speak_the_contract() {
        let mut node = Node::new();
        match node.handle(Request::Assets) {
            Response::Assets(list) => {
                assert_eq!(list.len(), 1);
                assert_eq!(list[0].id, hex::encode([0u8; 32]));
                assert_eq!(list[0].symbol, "DRYPT");
                assert_eq!(list[0].minted, "0");
            }
            other => panic!("expected assets, got {other:?}"),
        }

        let descriptor = drypt_asset::Descriptor::new("Solar", "SOLR", 6).expect("descriptor");
        let id = node.assets_mut().register(descriptor).expect("register");
        node.assets_mut().mint(id, 7).expect("mint");
        match node.handle(Request::Asset { id: hex::encode(id) }) {
            Response::Asset(Some(view)) => {
                assert_eq!(view.symbol, "SOLR");
                assert_eq!(view.decimals, 6);
                assert_eq!(view.minted, "7");
            }
            other => panic!("expected asset, got {other:?}"),
        }

        assert_eq!(
            node.handle(Request::Asset {
                id: hex::encode([9u8; 32]),
            }),
            Response::Asset(None)
        );
        match node.handle(Request::Asset { id: "zz".into() }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn draft_is_the_block_the_ledger_would_build_and_submits() {
        let mut node = Node::new();
        let note = [7u8; 32];
        let nullifier = [8u8; 32];
        let raw = match node.handle(Request::Draft {
            notes: vec![hex::encode(note)],
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
        }) {
            Response::Drafted { block, height } => {
                assert_eq!(height, 1);
                block
            }
            other => panic!("expected draft, got {other:?}"),
        };
        let expected = hex::encode(
            Ledger::new(Blake3Hasher)
                .draft(vec![note], vec![nullifier], Vec::new())
                .expect("draft")
                .encode(),
        );
        assert_eq!(raw, expected);

        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { block_id } => assert_eq!(block_id.len(), 64),
            other => panic!("expected submission, got {other:?}"),
        }
        let status = status(&mut node);
        assert_eq!(status.height, 1);
        assert_eq!(status.notes, 1);

        // The nullifier is spent now, so drafting it again is refused.
        match node.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn draft_rejects_malformed_nodes() {
        let mut node = Node::new();
        for (notes, nullifiers) in [
            (vec!["zz".to_owned()], Vec::new()),
            (Vec::new(), vec!["00".to_owned()]),
        ] {
            match node.handle(Request::Draft {
                notes,
                nullifiers,
                mints: Vec::new(),
            }) {
                Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
                other => panic!("expected parse error, got {other:?}"),
            }
        }
    }

    /// A fresh data directory per test (tests run in parallel).
    fn data_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("drypt-node-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_durable_node_reopens_with_its_chain_and_index() {
        let dir = data_dir("reopen");
        let note_a = [11u8; 32];
        let note_b = [12u8; 32];
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let first = draft(&side, vec![note_a], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: first }),
                Response::Submitted { .. }
            ));
            let second = draft(node.ledger(), vec![note_b], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: second }),
                Response::Submitted { .. }
            ));
        }
        {
            let mut node = Node::open(&dir).expect("reopen");
            let status = status(&mut node);
            assert_eq!(status.height, 2);
            assert_eq!(status.notes, 2);
            assert_eq!(status.tip, hex::encode(node.ledger().tip()));
            // The commitment index is rebuilt from the log, not just the MMR.
            match node.handle(Request::Note {
                commitment: hex::encode(note_b),
            }) {
                Response::Note(Some(view)) => assert_eq!(view.index, 1),
                other => panic!("expected note, got {other:?}"),
            }
            // The browsable chain is rebuilt from the log too.
            match node.handle(Request::Block { height: 2 }) {
                Response::Block(Some(view)) => {
                    assert_eq!(view.height, 2);
                    assert_eq!(view.notes, vec![hex::encode(note_b)]);
                }
                other => panic!("expected block, got {other:?}"),
            }
            // A reopened log keeps appending after its last block.
            let next = draft(node.ledger(), vec![[13u8; 32]], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: next }),
                Response::Submitted { .. }
            ));
        }
        assert_eq!(Node::open(&dir).expect("third open").ledger().header().height, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_torn_tail_is_dropped_and_the_log_keeps_working() {
        use std::io::Write;

        let dir = data_dir("torn");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let raw = draft(&side, vec![[21u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: raw });
        }
        let path = dir.join(BLOCKS_FILE);
        let good_len = std::fs::metadata(&path).expect("metadata").len();
        // A crash mid-append leaves a partial line with no newline.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open log")
            .write_all(b"deadbeef")
            .expect("torn write");
        {
            let mut node = Node::open(&dir).expect("reopen");
            assert_eq!(status(&mut node).height, 1);
            assert_eq!(
                std::fs::metadata(&path).expect("metadata").len(),
                good_len,
                "the torn tail is truncated"
            );
            let next = draft(node.ledger(), vec![[22u8; 32]], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: next }),
                Response::Submitted { .. }
            ));
        }
        assert_eq!(Node::open(&dir).expect("third open").ledger().header().height, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_middle_line_is_reported_not_skipped() {
        let dir = data_dir("corrupt");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let first = draft(&side, vec![[31u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: first });
            let second = draft(node.ledger(), vec![[32u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: second });
        }
        let path = dir.join(BLOCKS_FILE);
        let text = std::fs::read_to_string(&path).expect("read");
        let mut lines: Vec<&str> = text.lines().collect();
        lines[0] = "not hex at all";
        std::fs::write(&path, lines.join("\n") + "\n").expect("write");
        match Node::open(&dir) {
            Err(StoreError::Corrupt { line, .. }) => assert_eq!(line, 1),
            other => panic!("expected corruption, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rejected_block_is_never_persisted() {
        let dir = data_dir("rejected");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let raw = draft(&side, vec![[41u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: raw.clone() });
            match node.handle(Request::Submit { block: raw }) {
                Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
                other => panic!("expected rejection, got {other:?}"),
            }
        }
        assert_eq!(Node::open(&dir).expect("reopen").ledger().header().height, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stored_block_that_no_longer_applies_is_corruption() {
        let dir = data_dir("replay");
        // Well-formed but on a foreign chain: it decodes, then fails to apply.
        let side = Ledger::new(Blake3Hasher);
        let mut tampered = side
            .draft(vec![[51u8; 32]], Vec::new(), Vec::new())
            .expect("draft");
        tampered.header.prev = [9u8; 32];
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join(BLOCKS_FILE),
            format!("{}\n", hex::encode(tampered.encode())),
        )
        .expect("write");
        match Node::open(&dir) {
            Err(StoreError::Corrupt { line, reason, .. }) => {
                assert_eq!(line, 1);
                assert!(reason.contains("prev"), "{reason}");
            }
            other => panic!("expected replay corruption, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn issued(seed: &[u8; 32]) -> drypt_asset::Descriptor {
        drypt_asset::Descriptor::issued(
            "Solar",
            "SOLR",
            6,
            drypt_asset::issuer_key(&drypt_crypto::dsa_verifying_key(seed)),
        )
        .expect("descriptor")
    }

    fn draft_mint(node: &mut Node, mint: &Mint) -> String {
        match node.handle(Request::Draft {
            notes: vec![hex::encode(mint.commitment)],
            nullifiers: Vec::new(),
            mints: vec![hex::encode(mint.encode())],
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        }
    }

    #[test]
    fn issuance_is_consensus_state_and_survives_reopening() {
        let dir = data_dir("issuance");
        let seed = [3u8; 32];
        let descriptor = issued(&seed);
        let mint = Mint::authorize(&seed, descriptor.clone(), 250, [11u8; 32]);

        let mut node = Node::open(&dir).expect("open");
        let raw = draft_mint(&mut node, &mint);
        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { .. } => {}
            other => panic!("expected submission, got {other:?}"),
        }
        let id = descriptor.id();
        assert_eq!(node.assets().get(&id).expect("asset").minted, 250);
        match node.handle(Request::Assets) {
            Response::Assets(list) => {
                let view = list.iter().find(|view| view.id == hex::encode(id)).expect("listed");
                assert_eq!(view.issuer, Some(hex::encode(descriptor.issuer.expect("issuer"))));
            }
            other => panic!("expected assets, got {other:?}"),
        }

        // A restart re-derives the total from the block log alone.
        let mut reopened = Node::open(&dir).expect("reopen");
        assert_eq!(reopened.assets().get(&id).expect("asset").minted, 250);

        // Reset drops sandbox state but cannot un-mint.
        reopened.reset_assets();
        assert_eq!(reopened.assets().get(&id).expect("asset").minted, 250);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_forged_mint_is_rejected_and_changes_nothing() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let descriptor = issued(&seed);
        let good = Mint::authorize(&seed, descriptor.clone(), 10, [1u8; 32]);
        let raw = draft_mint(&mut node, &good);
        let _ = node.handle(Request::Submit { block: raw });

        // The same asset id, signed by a key that is not its issuer.
        let forged = Mint::authorize(&[9u8; 32], descriptor.clone(), 10, [2u8; 32]);
        let forged_block = node
            .ledger()
            .draft(vec![forged.commitment], Vec::new(), vec![forged.encode()])
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(forged_block.encode()),
        }) {
            Response::Error(error) => assert_eq!(error.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.assets().get(&descriptor.id()).expect("asset").minted, 10);
        assert_eq!(node.ledger().header().height, 1);
    }

    #[test]
    fn a_mint_must_back_a_note_in_its_block() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let mint = Mint::authorize(&seed, issued(&seed), 5, [4u8; 32]);
        let block = node
            .ledger()
            .draft(Vec::new(), Vec::new(), vec![mint.encode()])
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(block.encode()),
        }) {
            Response::Error(error) => {
                assert!(error.message.contains("not created by this block"), "{error:?}")
            }
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.ledger().header().height, 0);
    }

    #[test]
    fn one_authorisation_mints_once_on_the_chain() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let mint = Mint::authorize(&seed, issued(&seed), 5, [4u8; 32]);
        let raw = draft_mint(&mut node, &mint);
        let _ = node.handle(Request::Submit { block: raw });

        let again = node
            .ledger()
            .draft(vec![mint.commitment], Vec::new(), vec![mint.encode()])
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(again.encode()),
        }) {
            Response::Error(error) => assert_eq!(error.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.assets().get(&mint.descriptor.id()).expect("asset").minted, 5);
        assert_eq!(node.ledger().header().height, 1);
    }
}
