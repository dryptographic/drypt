//! drypt-rpc: the single contract between every surface.
//!
//! The Tauri shell and the web portal both speak this protocol, so parity is a
//! type-level property rather than a promise. Requests are JSON objects tagged
//! by `method`; responses are JSON values tagged by their variant name.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// Wire protocol identifier.
pub const PROTOCOL_VERSION: &str = "drypt/0";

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
    /// Whether a nullifier has been spent. It is answered by nullifier alone:
    /// the node never links it to the commitment that produced it.
    Nullifier { nullifier: String },
    /// List every registered asset, ordered by id.
    Assets,
    /// Look up one registered asset by its 32-byte hex id.
    Asset { id: String },
    /// Assemble the next block from note commitments, nullifiers and encoded
    /// issuance records, without applying it. A nullifier is only computable
    /// by the note's owner and the ledger rejects a repeat; a mint record is
    /// checked against the asset registry's issuance rule.
    Draft {
        notes: Vec<String>,
        nullifiers: Vec<String>,
        mints: Vec<String>,
    },
    /// Submit an encoded block.
    Submit { block: String },
}

/// A response from a drypt node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Status(Status),
    Note(Option<NoteView>),
    Block(Option<BlockView>),
    Blocks(BlockWindow),
    Nullifier(NullifierView),
    Assets(Vec<AssetView>),
    Asset(Option<AssetView>),
    Drafted { block: String, height: u64 },
    Submitted { block_id: String },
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
/// `minted` is a decimal string, not a JSON number: the registry total is a
/// `u128`, which a JavaScript client cannot hold exactly. `issuer` is the hex
/// commitment to the issuer's verifying key, or null when the asset has none
/// (the native unit, and display-only registrations).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetView {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    pub minted: String,
    pub issuer: Option<String>,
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
                }],
            }),
            Response::Nullifier(NullifierView {
                nullifier: "22".repeat(32),
                spent: true,
            }),
            Response::Assets(vec![AssetView {
                id: "00".repeat(32),
                name: "Drypt".into(),
                symbol: "DRYPT".into(),
                decimals: 0,
                minted: "42".into(),
                issuer: None,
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
}
