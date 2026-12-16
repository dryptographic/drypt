//! Golden shapes for the portal's sandbox decoders (`portal/src/sandbox.ts`).
//!
//! The `/vault`, `/amm`, `/staking`, `/asset` and `/directory` answers are
//! served by `drypt serve`, not by `drypt-rpc`, so their shapes are rendered
//! here by the real handlers and pinned in `tests/fixtures/sandbox.json`.
//! `portal/tests/sandbox.test.ts` decodes the same file, so a shape change on
//! either side fails a suite instead of drifting silently.
//!
//! Regenerate after an intentional shape change:
//!
//! ```sh
//! DRYPT_UPDATE_SANDBOX_FIXTURE=1 cargo test -p drypt-cli --test sandbox_fixture
//! ```

use std::fs;
use std::path::PathBuf;

use drypt_cli::{
    ServeState, handle_amm, handle_asset, handle_directory, handle_staking, handle_vault,
};
use serde_json::{Value, json};

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sandbox.json")
}

/// One handler answer, parsed: the handler's own JSON, never hand-written.
fn parse(raw: &str) -> Value {
    serde_json::from_str(&raw).unwrap_or_else(|error| panic!("handler emitted non-JSON: {error}\n{raw}"))
}

/// The fixture document, rendered by running the handlers; only the file on
/// disk can be stale.
fn render() -> String {
    let mut state = ServeState::in_memory().expect("sandbox state");

    // Stable unit: a funded vault, then a refusal that leaves it unchanged.
    let vault_opened = parse(&handle_vault(&mut state, r#"{"action":"open"}"#));
    handle_vault(&mut state, r#"{"action":"deposit","amount":"200000000000000000000"}"#);
    let vault_minted = parse(&handle_vault(
        &mut state,
        r#"{"action":"mint","amount":"100000000000000000000"}"#,
    ));
    let vault_refused = parse(&handle_vault(
        &mut state,
        r#"{"action":"mint","amount":"999000000000000000000"}"#,
    ));

    // Pools: empty, a funded pair, a quote against it, and a swap on a pair
    // that does not exist.
    let a = hex::encode([1u8; 32]);
    let b = hex::encode([2u8; 32]);
    let amm_empty = parse(&handle_amm(&mut state, r#"{"action":"status"}"#));
    let amm_added = parse(&handle_amm(
        &mut state,
        &json!({
            "action": "add", "asset_a": a, "asset_b": b,
            "amount_a": "100000000000000000000", "amount_b": "100000000000000000000",
        })
        .to_string(),
    ));
    let amm_quoted = parse(&handle_amm(
        &mut state,
        &json!({
            "action": "quote", "asset_a": b, "asset_b": a,
            "side": "a", "amount": "1000000000000000000",
        })
        .to_string(),
    ));
    let amm_refused = parse(&handle_amm(
        &mut state,
        &json!({
            "action": "swap", "asset_a": a, "asset_b": hex::encode([3u8; 32]),
            "side": "a", "amount": "1000000000000000000",
        })
        .to_string(),
    ));

    // Rewards: a young stake, then one that has aged, claimed, and cannot
    // leave before its unbond.
    let stake_young = parse(&handle_staking(
        &mut state,
        r#"{"action":"stake","amount":"50000000000000000000"}"#,
    ));
    handle_staking(&mut state, r#"{"action":"route","amount":"1000000000000000000"}"#);
    handle_staking(&mut state, r#"{"action":"advance","height":32}"#);
    let stake_claimed = parse(&handle_staking(&mut state, r#"{"action":"claim"}"#));
    let stake_refused = parse(&handle_staking(&mut state, r#"{"action":"unstake"}"#));

    // Assets: a registered issuerless coin, then a mark that cannot exist.
    let asset_registered = parse(&handle_asset(
        &mut state,
        &json!({ "action": "register", "name": "Solar", "symbol": "SOLR", "decimals": 6 })
            .to_string(),
        false,
    ));
    let asset_refused = parse(&handle_asset(
        &mut state,
        &json!({
            "action": "mark", "asset": hex::encode([9u8; 32]),
            "sealed": "00", "issuer_key": "00", "signature": "00",
        })
        .to_string(),
        false,
    ));

    // Handles: a miss (nullable entry) and a poll.
    let directory_miss = parse(&handle_directory(
        &mut state,
        r#"{"action":"lookup","handle":"nobody"}"#,
        false,
    ));
    let directory_status = parse(&handle_directory(&mut state, r#"{"action":"status"}"#, false));

    let document = json!({
        "comment": "Rendered by crates/drypt-cli/tests/sandbox_fixture.rs; regenerate with \
                    DRYPT_UPDATE_SANDBOX_FIXTURE=1 cargo test -p drypt-cli --test sandbox_fixture.",
        "vault": { "opened": vault_opened, "minted": vault_minted, "refused": vault_refused },
        "amm": { "empty": amm_empty, "added": amm_added, "quoted": amm_quoted, "refused": amm_refused },
        "staking": { "young": stake_young, "claimed": stake_claimed, "refused": stake_refused },
        "asset": { "registered": asset_registered, "refused": asset_refused },
        "directory": { "miss": directory_miss, "status": directory_status },
    });
    let mut rendered = serde_json::to_string_pretty(&document).expect("render");
    rendered.push('\n');
    rendered
}

#[test]
fn the_sandbox_fixture_matches_the_handlers() {
    let path = fixture_path();
    let rendered = render();
    if std::env::var_os("DRYPT_UPDATE_SANDBOX_FIXTURE").is_some() {
        fs::create_dir_all(path.parent().expect("fixture directory")).expect("create fixture dir");
        fs::write(&path, &rendered).expect("write fixture");
        return;
    }
    let pinned = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}\nregenerate with DRYPT_UPDATE_SANDBOX_FIXTURE=1 \
             cargo test -p drypt-cli --test sandbox_fixture",
            path.display()
        )
    });
    assert_eq!(
        pinned, rendered,
        "a sandbox shape changed: regenerate the fixture, then update portal/src/sandbox.ts"
    );
}
