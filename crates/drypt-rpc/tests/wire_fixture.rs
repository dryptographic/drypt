//! Golden fixture for the portal's TypeScript mirror (`portal/src/wire.ts`).
//!
//! Renders every `Request` and `Response` variant to JSON and pins the result
//! in `tests/fixtures/wire.json`. `portal/tests/wire.test.ts` reads the same
//! file, so a contract change on either side fails a suite instead of drifting
//! silently.
//!
//! Regenerate after an intentional contract change:
//!
//! ```sh
//! DRYPT_UPDATE_WIRE_FIXTURES=1 cargo test -p drypt-rpc --test wire_fixture
//! ```

use std::fs;
use std::path::PathBuf;

use drypt_rpc::{
    API_LEVEL, AssetSeries, AssetView, BlockHead, BlockView, BlockWindow, NoteView, NullifierView,
    PROTOCOL_VERSION, PoolView, Request, Response, RpcError, SeriesPoint, Status,
};
use serde_json::json;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wire.json")
}

/// The fixture document, rendered from the real types so it cannot be stale
/// by construction; only the file on disk can be.
fn render() -> String {
    let requests = json!({
        "status": serde_json::to_value(Request::Status).expect("request"),
        "note": serde_json::to_value(Request::Note { commitment: "00ff".into() }).expect("request"),
        "block": serde_json::to_value(Request::Block { height: 2 }).expect("request"),
        "blocks": serde_json::to_value(Request::Blocks { from: 1, count: 10 }).expect("request"),
        "series": serde_json::to_value(Request::Series).expect("request"),
        "nullifier": serde_json::to_value(Request::Nullifier {
            nullifier: "22".repeat(32),
        })
        .expect("request"),
        "assets": serde_json::to_value(Request::Assets).expect("request"),
        "asset": serde_json::to_value(Request::Asset { id: "00".repeat(32) }).expect("request"),
        "pools": serde_json::to_value(Request::Pools).expect("request"),
        "draft": serde_json::to_value(Request::Draft {
            notes: vec!["11".repeat(32)],
            nullifiers: vec!["22".repeat(32)],
            mints: vec!["33".repeat(4)],
            renounces: vec!["44".repeat(5)],
            amm: vec![],
        })
        .expect("request"),
        "submit": serde_json::to_value(Request::Submit { block: "0102".into() }).expect("request"),
    });
    let status = Status {
        protocol: PROTOCOL_VERSION.into(),
        version: "0.0.1".into(),
        height: 7,
        notes: 12,
        notes_root: "aa".repeat(32),
        nullifier_root: "bb".repeat(32),
        tip: "cc".repeat(32),
        chain_id: "dd".repeat(32),
        finalized_height: Some(6),
        finalized_block: Some("ee".repeat(32)),
    };
    let responses = json!({
        "status": serde_json::to_value(Response::Status(status)).expect("response"),
        "note_none": serde_json::to_value(Response::Note(None)).expect("response"),
        "note_some": serde_json::to_value(Response::Note(Some(NoteView {
            commitment: "11".repeat(32),
            index: 3,
        })))
        .expect("response"),
        "block_none": serde_json::to_value(Response::Block(None)).expect("response"),
        "block_some": serde_json::to_value(Response::Block(Some(BlockView {
            height: 2,
            id: "aa".repeat(32),
            prev: "bb".repeat(32),
            notes_root: "cc".repeat(32),
            nullifier_root: "dd".repeat(32),
            notes: vec!["11".repeat(32)],
            nullifiers: vec!["22".repeat(32)],
            encoded: "0102".into(),
        })))
        .expect("response"),
        "blocks": serde_json::to_value(Response::Blocks(BlockWindow {
            from: 1,
            tip: 2,
            blocks: vec![BlockHead {
                height: 1,
                id: "aa".repeat(32),
                notes: 1,
                nullifiers: 0,
                observed_at: Some(1_700_000_000_000),
            }],
        }))
        .expect("response"),
        "series": serde_json::to_value(Response::Series(vec![AssetSeries {
            id: "ab".repeat(32),
            symbol: "SOLR".into(),
            decimals: 6,
            points: vec![
                SeriesPoint {
                    height: 0,
                    observed_at: None,
                    minted: "0".into(),
                },
                SeriesPoint {
                    height: 2,
                    observed_at: Some(1_700_000_000_000),
                    minted: "1000".into(),
                },
            ],
        }]))
        .expect("response"),
        "nullifier": serde_json::to_value(Response::Nullifier(NullifierView {
            nullifier: "22".repeat(32),
            spent: true,
        }))
        .expect("response"),
        "assets": serde_json::to_value(Response::Assets(vec![AssetView {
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
        }]))
        .expect("response"),
        "asset_none": serde_json::to_value(Response::Asset(None)).expect("response"),
        "pools_empty": serde_json::to_value(Response::Pools(Vec::new())).expect("response"),
        "pools_some": serde_json::to_value(Response::Pools(vec![PoolView {
            key: "12".repeat(32),
            pair: vec!["00".repeat(32), "ab".repeat(32)],
            venue: "00".repeat(32),
            reserve_a: "1000".into(),
            reserve_b: "2500".into(),
            notes_a: 1,
            notes_b: 2,
        }]))
        .expect("response"),
        "asset_some": serde_json::to_value(Response::Asset(Some(AssetView {
            id: "ab".repeat(32),
            name: "Solar".into(),
            symbol: "SOLR".into(),
            decimals: 6,
            minted: "1000".into(),
            policy: vec!["cd".repeat(32), "ef".repeat(32)],
            threshold: 2,
            cap: Some("5000".into()),
            remaining: Some("4000".into()),
            mint_limit: Some("250".into()),
            renounced: true,
        })))
        .expect("response"),
        "drafted": serde_json::to_value(Response::Drafted {
            block: "0102".into(),
            height: 8,
        })
        .expect("response"),
        "submitted": serde_json::to_value(Response::Submitted {
            block_id: "22".repeat(32),
        })
        .expect("response"),
        "error": serde_json::to_value(Response::Error(RpcError::new(
            RpcError::UNKNOWN_NOTE,
            "no such note",
        )))
        .expect("response"),
    });
    let document = json!({
        "comment": "Rendered by crates/drypt-rpc/tests/wire_fixture.rs; regenerate with \
                    DRYPT_UPDATE_WIRE_FIXTURES=1 cargo test -p drypt-rpc --test wire_fixture.",
        "protocol": PROTOCOL_VERSION,
        "api_level": API_LEVEL,
        "requests": requests,
        "responses": responses,
    });
    let mut rendered = serde_json::to_string_pretty(&document).expect("render");
    rendered.push('\n');
    rendered
}

#[test]
fn portal_mirror_fixture_matches_the_contract() {
    let path = fixture_path();
    let rendered = render();
    if std::env::var_os("DRYPT_UPDATE_WIRE_FIXTURES").is_some() {
        fs::create_dir_all(path.parent().expect("fixture directory")).expect("create fixture dir");
        fs::write(&path, &rendered).expect("write fixture");
        return;
    }
    let pinned = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}\nregenerate with DRYPT_UPDATE_WIRE_FIXTURES=1 \
             cargo test -p drypt-rpc --test wire_fixture",
            path.display()
        )
    });
    assert_eq!(
        pinned, rendered,
        "the drypt-rpc contract changed: regenerate the fixture, then update portal/src/wire.ts"
    );
}
