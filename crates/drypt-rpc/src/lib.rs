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
    /// List every registered asset, ordered by id.
    Assets,
    /// Look up one registered asset by its 32-byte hex id.
    Asset { id: String },
    /// Assemble the next block from note commitments and nullifiers, without
    /// applying it. The client signs nothing: a nullifier is only computable
    /// by the note's owner, and the ledger rejects a repeat.
    Draft {
        notes: Vec<String>,
        nullifiers: Vec<String>,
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

/// One registered asset as seen by a client.
///
/// `minted` is a decimal string, not a JSON number: the registry total is a
/// `u128`, which a JavaScript client cannot hold exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetView {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    pub minted: String,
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
            Request::Assets,
            Request::Asset {
                id: "00".repeat(32),
            },
            Request::Draft {
                notes: vec!["aa".into()],
                nullifiers: vec!["bb".into()],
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
            Response::Assets(vec![AssetView {
                id: "00".repeat(32),
                name: "Drypt".into(),
                symbol: "DRYPT".into(),
                decimals: 0,
                minted: "42".into(),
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
