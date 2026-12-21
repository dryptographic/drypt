//! drypt-rpc: the single contract between every surface.
//!
//! The Tauri shell and the web portal both speak this protocol, so parity is a
//! type-level property rather than a promise. Requests are JSON objects tagged
//! by `method`; responses are JSON values tagged by their variant name.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// Wire protocol identifier.
pub const PROTOCOL_VERSION: &str = "drypt/0";

/// Shortest accepted @handle, without the leading `@`.
pub const MIN_HANDLE: usize = 3;
/// Longest accepted @handle, without the leading `@`.
pub const MAX_HANDLE: usize = 20;

/// Domain for the bytes a handle claim signs.
pub const DOMAIN_HANDLE_CLAIM: &[u8] = b"drypt/directory/handle/v0";

/// Domain for the bytes a signed receive card signs.
///
/// It differs from [`DOMAIN_HANDLE_CLAIM`] so a handle registration signature
/// can never be replayed as a payment card, or the reverse.
pub const DOMAIN_RECEIVE_CARD: &[u8] = b"drypt/wallet/receive-card/v0";

/// Canonical form of a handle: trimmed, one leading `@` dropped, lowercase.
///
/// Returns `None` unless it is 3-20 characters, starts with a letter and is
/// otherwise ASCII letters, digits or `_`. The node and the wallet both call
/// this, so a signature always covers the same spelling.
pub fn normalize_handle(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let handle = trimmed.strip_prefix('@').unwrap_or(trimmed).to_ascii_lowercase();
    let mut chars = handle.chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() || !(MIN_HANDLE..=MAX_HANDLE).contains(&handle.len()) {
        return None;
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return None;
    }
    Some(handle)
}

/// The exact bytes a @handle claim signs.
///
/// `handle` must already be normalized; the length prefix keeps the encoding
/// unambiguous even though the address keys are variable length.
pub fn handle_claim_message(handle: &str, view_pk: &[u8], spend_pk: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DOMAIN_HANDLE_CLAIM.len() + 2 + handle.len() + 8 + view_pk.len() + spend_pk.len());
    out.extend_from_slice(DOMAIN_HANDLE_CLAIM);
    out.extend_from_slice(&(handle.len() as u16).to_le_bytes());
    out.extend_from_slice(handle.as_bytes());
    out.extend_from_slice(&(view_pk.len() as u32).to_le_bytes());
    out.extend_from_slice(view_pk);
    out.extend_from_slice(&(spend_pk.len() as u32).to_le_bytes());
    out.extend_from_slice(spend_pk);
    out
}

/// The exact bytes a signed receive card signs.
///
/// A card names where to pay (`view_pk`, `spend_pk`), who to pay (`handle`,
/// optional) and when it was issued (`issued`, seconds since the epoch). Every
/// field is fixed-width or length-prefixed, so no two distinct cards share an
/// encoding. A handle must already be normalized; zero length means absent,
/// which is unambiguous because a normalized handle is never empty.
pub fn receive_card_message(
    view_pk: &[u8],
    spend_pk: &[u8],
    handle: Option<&str>,
    issued: u64,
) -> Vec<u8> {
    let handle = handle.unwrap_or("");
    debug_assert!(handle.is_empty() || normalize_handle(handle).as_deref() == Some(handle));
    let mut out = Vec::with_capacity(
        DOMAIN_RECEIVE_CARD.len() + 2 + handle.len() + 8 + view_pk.len() + spend_pk.len() + 8,
    );
    out.extend_from_slice(DOMAIN_RECEIVE_CARD);
    out.extend_from_slice(&(handle.len() as u16).to_le_bytes());
    out.extend_from_slice(handle.as_bytes());
    out.extend_from_slice(&(view_pk.len() as u32).to_le_bytes());
    out.extend_from_slice(view_pk);
    out.extend_from_slice(&(spend_pk.len() as u32).to_le_bytes());
    out.extend_from_slice(spend_pk);
    out.extend_from_slice(&issued.to_le_bytes());
    out
}

/// Capability level of the HTTP surface.
///
/// The protocol version names the shape of the JSON contract; the API level
/// names which routes and sandbox actions exist. A desktop shell compares it
/// with the level it was built against before reusing a node it did not start,
/// so an orphan from an older build is never silently trusted.
///
/// 1: status/note/block/blocks/nullifier/assets/asset/draft/submit, /vault, /amm, /asset
/// 2: /directory and the asset mark action
/// 3: the series method and observed-at on block heads
/// 4: the finalized head on status
/// 5: the attest method
/// 6: the witness method
/// 8: the pools method
pub const API_LEVEL: u32 = 8;

/// A request from a client to a drypt node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// Node and chain summary.
    Status,
    /// Look up one note commitment by hex encoding.
    Note { commitment: String },
    /// One block by height, with the commitments and nullifiers it introduced.
    /// Height 0 is the empty genesis state and has no block.
    Block { height: u64 },
    /// A window of block summaries, oldest first. The node caps `count` at
    /// [`MAX_BLOCK_WINDOW`].
    Blocks { from: u64, count: u64 },
    /// Minted-supply history for every registered non-native asset, ordered
    /// by id. Every point is re-derived from the block log.
    Series,
    /// Whether a nullifier has been spent. It is answered by nullifier alone:
    /// the node never links it to the commitment that produced it.
    Nullifier { nullifier: String },
    /// List every registered asset, ordered by id.
    Assets,
    /// Look up one registered asset by its 32-byte hex id.
    Asset { id: String },
    /// List every minted AMM pool, ordered by pair and venue.
    Pools,
    /// Assemble the next block from note commitments, nullifiers and encoded
    /// issuance records, without applying it. A nullifier is only computable
    /// by the note's owner and the ledger rejects a repeat; a mint record is
    /// checked against the asset registry's issuance rule.
    Draft {
        notes: Vec<String>,
        nullifiers: Vec<String>,
        mints: Vec<String>,
        renounces: Vec<String>,
        /// Encoded AMM records (hex). Each is checked against the pool state
        /// and must name notes and nullifiers already in these lists.
        #[serde(default)]
        amm: Vec<String>,
    },
    /// Submit an encoded block.
    Submit { block: String },
    /// Relay one encoded attestation (hex) for a block this node holds. A
    /// validator signs the block it applied; any node forwards it, and only a
    /// quorum of the configured validators can advance the finalized head.
    Attest { attestation: String },
    /// This node's latest attestation (hex), if it made one: peers relay it
    /// to spread finality without trusting whoever carried it.
    Witness,
    /// The certificate behind this node's finalized head (hex-encoded), if it
    /// has one. Every attestation in it is re-verified by the peer, so the
    /// quorum spreads without trusting the node that carried it.
    Certificate,
}

/// A response from a drypt node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Status(Status),
    Note(Option<NoteView>),
    Block(Option<BlockView>),
    Blocks(BlockWindow),
    Series(Vec<AssetSeries>),
    Nullifier(NullifierView),
    Assets(Vec<AssetView>),
    Asset(Option<AssetView>),
    Pools(Vec<PoolView>),
    Drafted { block: String, height: u64 },
    Submitted { block_id: String },
    /// An attestation was relayed. `height` is the block it names, and
    /// `finalized_height` is the head after quorum, if any.
    Attested {
        height: u64,
        finalized_height: Option<u64>,
    },
    /// The node's latest attestation (hex), or none when it never attested.
    Witness { attestation: Option<String> },
    /// The certificate behind the finalized head (hex), or none when the head
    /// was not reached by a certificate this node built.
    Certificate { certificate: Option<String> },
    Error(RpcError),
}

/// Chain summary returned by `status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub protocol: String,
    pub version: String,
    pub height: u64,
    pub notes: u64,
    pub notes_root: String,
    pub nullifier_root: String,
    pub tip: String,
    /// Which network answered: nodes on different networks never merge.
    pub chain_id: String,
    /// The height of the highest block a validator quorum signed off, when
    /// this node has tracked one. Null until finality is wired and quorate.
    pub finalized_height: Option<u64>,
    /// The id of that block, so a client can check one node against another.
    pub finalized_block: Option<String>,
}

/// One note commitment as seen by a client.
///
/// Spend status is intentionally absent: a privacy node keeps no public link
/// between a commitment and the nullifier that spends it, so only the owning
/// wallet can know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteView {
    pub commitment: String,
    pub index: u64,
}

/// One minted AMM pool as seen by a client.
///
/// The reserves are decimal strings because they are `u128`. `key` is the
/// pool program id, and `pair` is the canonical asset pair: `reserve_a` is the
/// first asset's reserve. A minted pool has no LP shares, so none are reported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolView {
    pub key: String,
    pub pair: Vec<String>,
    pub venue: String,
    pub reserve_a: String,
    pub reserve_b: String,
    pub notes_a: u64,
    pub notes_b: u64,
}

/// The maximum number of block summaries one `blocks` window returns.
pub const MAX_BLOCK_WINDOW: u64 = 64;

/// One block as seen by a client: its header fields plus what it introduced.
///
/// `encoded` is the canonical block encoding, so a node can relay a block it
/// has indexed without reimplementing the ledger's codec.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockView {
    pub height: u64,
    pub id: String,
    pub prev: String,
    pub notes_root: String,
    pub nullifier_root: String,
    pub notes: Vec<String>,
    pub nullifiers: Vec<String>,
    pub encoded: String,
}

/// A block without its payload, for browsing the chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockHead {
    pub height: u64,
    pub id: String,
    pub notes: u64,
    pub nullifiers: u64,
    /// When this node first saw the block, Unix milliseconds. Node metadata,
    /// not consensus: the header has no clock and the block id never commits
    /// to this. None for a legacy log line stored before arrival times.
    pub observed_at: Option<u64>,
}

/// One point in an asset's minted-supply history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeriesPoint {
    /// The block that moved the total, or 0 for the genesis point.
    pub height: u64,
    /// When this node first saw that block, Unix milliseconds.
    pub observed_at: Option<u64>,
    /// Total minted after the block, as a decimal string: it is a `u128`.
    pub minted: String,
}

/// The minted-supply history of one asset, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetSeries {
    pub id: String,
    pub symbol: String,
    /// Display precision of the asset, so a client can format a point.
    pub decimals: u8,
    pub points: Vec<SeriesPoint>,
}

/// A window of the chain, oldest first.
///
/// `from` is the first height the window holds (at least 1) and `tip` is the
/// node's height when it answered, so a client can page forward without
/// guessing where the chain ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockWindow {
    pub from: u64,
    pub tip: u64,
    pub blocks: Vec<BlockHead>,
}

/// One nullifier's spend status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NullifierView {
    pub nullifier: String,
    pub spent: bool,
}

/// One registered asset as seen by a client.
///
/// `minted`, `cap`, `remaining` and `mint_limit` are decimal strings, not JSON
/// numbers: the registry totals are `u128`, which a JavaScript client cannot
/// hold exactly. `policy` is the list of hex key commitments (empty when the
/// asset has none: the native unit, and display-only registrations) and
/// `threshold` is how many of them must approve a mint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetView {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    pub minted: String,
    /// The policy's member key commitments, sorted; empty when the asset has
    /// none and cannot be minted by a signed record.
    pub policy: Vec<String>,
    /// How many members must approve a mint.
    pub threshold: u8,
    /// The supply cap as a decimal string, when one is fixed.
    pub cap: Option<String>,
    /// The amount still mintable under the cap, as a decimal string.
    pub remaining: Option<String>,
    /// The per-record mint limit as a decimal string, when one is fixed.
    pub mint_limit: Option<String>,
    /// The policy ended the mint: `minted` can never grow again.
    pub renounced: bool,
}

/// Structured failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

impl RpcError {
    pub const INVALID_REQUEST: i32 = -32600;
    pub const PARSE_ERROR: i32 = -32700;
    pub const UNKNOWN_NOTE: i32 = -32001;
    pub const BLOCK_REJECTED: i32 = -32002;
    pub const INTERNAL: i32 = -32603;

    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub fn encode_request(request: &Request) -> Result<String, serde_json::Error> {
    serde_json::to_string(request)
}

pub fn decode_request(raw: &str) -> Result<Request, serde_json::Error> {
    serde_json::from_str(raw)
}

pub fn encode_response(response: &Response) -> Result<String, serde_json::Error> {
    serde_json::to_string(response)
}

pub fn decode_response(raw: &str) -> Result<Response, serde_json::Error> {
    serde_json::from_str(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_shape_is_stable() {
        let raw = encode_request(&Request::Status).expect("encode");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("json");
        assert_eq!(value["method"], "status");

        let raw = encode_request(&Request::Note {
            commitment: "00ff".into(),
        })
        .expect("encode");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("json");
        assert_eq!(value["method"], "note");
        assert_eq!(value["params"]["commitment"], "00ff");
    }

    #[test]
    fn requests_round_trip() {
        for request in [
            Request::Status,
            Request::Note {
                commitment: "deadbeef".into(),
            },
            Request::Block { height: 3 },
            Request::Blocks {
                from: 1,
                count: 10,
            },
            Request::Nullifier {
                nullifier: "00".repeat(32),
            },
            Request::Assets,
            Request::Asset {
                id: "00".repeat(32),
            },
            Request::Draft {
                notes: vec!["aa".into()],
                nullifiers: vec!["bb".into()],
                mints: vec!["cc".into()],
                renounces: vec!["dd".into()],
                amm: vec![],
            },
            Request::Submit {
                block: "0102".into(),
            },
        ] {
            let raw = encode_request(&request).expect("encode");
            assert_eq!(decode_request(&raw).expect("decode"), request);
        }
    }

    #[test]
    fn responses_round_trip() {
        for response in [
            Response::Status(Status {
                protocol: PROTOCOL_VERSION.into(),
                version: "0.0.1".into(),
                height: 7,
                notes: 12,
                notes_root: "aa".into(),
                nullifier_root: "bb".into(),
                tip: "cc".into(),
                chain_id: "dd".into(),
                finalized_height: Some(6),
                finalized_block: Some("ee".into()),
            }),
            Response::Note(None),
            Response::Note(Some(NoteView {
                commitment: "11".into(),
                index: 3,
            })),
            Response::Block(None),
            Response::Block(Some(BlockView {
                height: 1,
                id: "aa".into(),
                prev: "bb".into(),
                notes_root: "cc".into(),
                nullifier_root: "dd".into(),
                notes: vec!["11".repeat(32)],
                nullifiers: vec!["22".repeat(32)],
                encoded: "0102".into(),
            })),
            Response::Blocks(BlockWindow {
                from: 1,
                tip: 2,
                blocks: vec![BlockHead {
                    height: 1,
                    id: "aa".into(),
                    notes: 1,
                    nullifiers: 0,
                    observed_at: Some(1_700_000_000_000),
                }],
            }),
            Response::Nullifier(NullifierView {
                nullifier: "22".repeat(32),
                spent: true,
            }),
            Response::Assets(vec![AssetView {
                id: "00".repeat(32),
                name: "drypt".into(),
                symbol: "drypt".into(),
                decimals: 0,
                minted: "42".into(),
                policy: Vec::new(),
                threshold: 0,
                cap: None,
                remaining: None,
                mint_limit: None,
                renounced: false,
            }]),
            Response::Asset(None),
            Response::Drafted {
                block: "0102".into(),
                height: 1,
            },
            Response::Submitted {
                block_id: "22".into(),
            },
            Response::Error(RpcError::new(RpcError::UNKNOWN_NOTE, "no such note")),
        ] {
            let raw = encode_response(&response).expect("encode");
            assert_eq!(decode_response(&raw).expect("decode"), response);
        }
    }

    #[test]
    fn unknown_method_is_a_parse_error() {
        let raw = serde_json::json!({ "method": "teleport" }).to_string();
        assert!(decode_request(&raw).is_err());
    }

    #[test]
    fn handles_normalize_to_one_spelling() {
        for (raw, want) in [
            ("alice", "alice"),
            ("@Alice", "alice"),
            ("  @ALICE_9 ", "alice_9"),
            ("a_1", "a_1"),
        ] {
            assert_eq!(normalize_handle(raw).as_deref(), Some(want), "{raw}");
        }
        for bad in ["", "@", "ab", "1alice", "al ice", "alice!", "@@alice", &"a".repeat(MAX_HANDLE + 1)] {
            assert_eq!(normalize_handle(bad), None, "{bad:?}");
        }
        assert!(normalize_handle(&format!("a{}", "b".repeat(MAX_HANDLE - 1))).is_some());
    }

    #[test]
    fn a_handle_claim_message_is_unambiguous() {
        let a = handle_claim_message("ab", b"view", b"spend");
        let b = handle_claim_message("a", b"bview", b"spend");
        assert_ne!(a, b, "the length prefix keeps the fields apart");
        assert_eq!(a, handle_claim_message("ab", b"view", b"spend"));
    }

    #[test]
    fn a_receive_card_message_is_unambiguous() {
        let card = receive_card_message(b"view", b"spend", Some("alice"), 7);
        assert_eq!(card, receive_card_message(b"view", b"spend", Some("alice"), 7));
        // Moving a byte between neighbouring fields changes the message.
        assert_ne!(card, receive_card_message(b"viewspend", b"", Some("alice"), 7));
        assert_ne!(card, receive_card_message(b"view", b"spends", Some("alic"), 7));
        // An absent handle is distinct from any present one, and a different
        // issue time is distinct even when every other field matches.
        assert_ne!(card, receive_card_message(b"view", b"spend", None, 7));
        assert_ne!(card, receive_card_message(b"view", b"spend", Some("alice"), 8));
        // The domain keeps a card apart from a handle claim over the same keys.
        let claim = handle_claim_message("alice", b"view", b"spend");
        assert_ne!(&card[..DOMAIN_RECEIVE_CARD.len()], &claim[..DOMAIN_HANDLE_CLAIM.len()]);
    }
}
