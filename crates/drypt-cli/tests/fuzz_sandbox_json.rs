//! Seeded mutation fuzzing for the devnet sandbox JSON handlers.
//!
//! `handle_vault`, `handle_amm` and `handle_asset` are the untrusted JSON
//! surfaces behind `POST /vault`, `/amm` and `/asset`: each parses a request
//! body and may mutate the shared devnet state. Hostile input must never
//! panic them, every answer must be the JSON state the portal decodes, and a
//! refused action must leave the engines exactly as they were (the stable
//! engine, the pools and the asset registry are only moved by an action that
//! reports success). Mutations are deterministic: the seed names the sequence.

use drypt_asset::NATIVE_ASSET;
use drypt_cli::{ServeState, handle_amm, handle_asset, handle_vault};
use drypt_crypto::kem_keypair;
use serde_json::{Value, json};

/// splitmix64: a tiny deterministic PRNG, so a failing case is reproduced by
/// its seed alone.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        (self.next() & 0xFF) as u8
    }
}

/// Mutates one request text: a byte flip, an insertion, a deletion, a
/// truncation, or a duplicated slice.
fn corrupt(rng: &mut Rng, raw: &mut Vec<u8>) {
    if raw.is_empty() {
        raw.push(rng.byte());
        return;
    }
    match rng.below(5) {
        0 => {
            let i = rng.below(raw.len());
            raw[i] ^= rng.byte();
        }
        1 => {
            let i = rng.below(raw.len() + 1);
            raw.insert(i, rng.byte());
        }
        2 => {
            let i = rng.below(raw.len());
            raw.remove(i);
        }
        3 => {
            let len = rng.below(raw.len() + 1);
            raw.truncate(len);
        }
        _ => {
            let start = rng.below(raw.len());
            let len = rng.below(raw.len() - start + 1);
            let slice: Vec<u8> = raw[start..start + len].to_vec();
            let at = rng.below(raw.len() + 1);
            raw.splice(at..at, slice);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Vault,
    Amm,
    Asset,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Route::Vault => "vault",
            Route::Amm => "amm",
            Route::Asset => "asset",
        }
    }

    fn apply(self, state: &mut ServeState, body: &str) -> String {
        match self {
            Route::Vault => handle_vault(state, body),
            Route::Amm => handle_amm(state, body),
            Route::Asset => handle_asset(state, body, false),
        }
    }
}

/// The engine state an answer is supposed to describe, read straight from the
/// engines. The vault's `price` is deliberately absent: a request may set it
/// even when the action it names is refused.
#[derive(Debug, PartialEq, Eq)]
enum Snapshot {
    Vault {
        vault: Option<(u128, u128)>,
        pool: (u128, u128),
        total_debt: u128,
        total_collateral: u128,
    },
    Amm(Vec<(String, String, String, u128, u128, u128)>),
    Asset(Vec<(String, u128)>),
}

fn snapshot(route: Route, state: &ServeState) -> Snapshot {
    match route {
        Route::Vault => {
            let vault = state.engine().vault(1).map(|vault| (vault.collateral, vault.debt));
            let pool = state.engine().pool();
            Snapshot::Vault {
                vault,
                pool: (pool.stable, pool.collateral),
                total_debt: state.engine().total_debt(),
                total_collateral: state.engine().total_collateral(),
            }
        }
        Route::Amm => Snapshot::Amm(
            state
                .pools()
                .list()
                .map(|(key, amm)| {
                    let pool = amm.pool();
                    (
                        hex::encode(key.pair().first()),
                        hex::encode(key.pair().second()),
                        hex::encode(key.venue()),
                        pool.reserve_a,
                        pool.reserve_b,
                        pool.shares,
                    )
                })
                .collect(),
        ),
        Route::Asset => Snapshot::Asset(
            state
                .node()
                .assets()
                .list()
                .map(|asset| (hex::encode(asset.id), asset.minted))
                .collect(),
        ),
    }
}

/// Checks one answer: it is JSON with the state keys, it describes the engines
/// truthfully, and (when it reports an error) the engines did not move.
fn check(before: &Snapshot, after: &Snapshot, answer: &str, request: &str) {
    let value: Value = serde_json::from_str(answer)
        .unwrap_or_else(|error| panic!("answer is not JSON: {error}\nrequest: {request:?}\nanswer: {answer}"));
    for key in ["event", "error"] {
        let field = &value[key];
        assert!(
            field.is_null() || field.is_string(),
            "{key} is neither null nor a string: {answer}"
        );
    }
    let refused = !value["error"].is_null();
    if refused {
        assert_eq!(
            before, after,
            "a refused action moved the engines\nrequest: {request:?}\nanswer: {answer}"
        );
    }

    match after {
        Snapshot::Vault {
            vault,
            pool,
            total_debt,
            total_collateral,
        } => {
            let expected_vault = vault.map_or(Value::Null, |(collateral, debt)| {
                json!({ "collateral": collateral.to_string(), "debt": debt.to_string() })
            });
            assert_eq!(value["vault"], expected_vault, "{answer}");
            assert_eq!(
                value["pool"],
                json!({ "stable": pool.0.to_string(), "collateral": pool.1.to_string() }),
                "{answer}"
            );
            assert_eq!(value["total_debt"], total_debt.to_string(), "{answer}");
            assert_eq!(
                value["total_collateral"],
                total_collateral.to_string(),
                "{answer}"
            );
        }
        Snapshot::Amm(pools) => {
            let entries = value["pools"]
                .as_array()
                .unwrap_or_else(|| panic!("pools is not an array: {answer}"));
            assert_eq!(entries.len(), pools.len(), "{answer}");
            for (entry, (a, b, venue, reserve_a, reserve_b, shares)) in entries.iter().zip(pools) {
                assert!(a < b, "a pool pair is not canonical: {a} >= {b}");
                assert_eq!(entry["pair"], json!({ "a": a, "b": b }), "{answer}");
                assert_eq!(entry["venue"], venue.as_str(), "{answer}");
                assert_eq!(
                    entry["pool"],
                    json!({
                        "a": reserve_a.to_string(),
                        "b": reserve_b.to_string(),
                        "shares": shares.to_string(),
                    }),
                    "{answer}"
                );
            }
        }
        Snapshot::Asset(assets) => {
            let entries = value["assets"]
                .as_array()
                .unwrap_or_else(|| panic!("assets is not an array: {answer}"));
            assert_eq!(entries.len(), assets.len(), "{answer}");
            for (entry, (id, minted)) in entries.iter().zip(assets) {
                assert_eq!(entry["id"], id.as_str(), "{answer}");
                assert_eq!(entry["minted"], minted.to_string(), "{answer}");
            }
        }
    }
}

/// One request per action, plus text that is not a request at all.
fn corpus(route: Route) -> Vec<String> {
    let view = kem_keypair(&[7u8; 64]);
    let spend = kem_keypair(&[9u8; 64]);
    let address = json!({
        "view_pk": hex::encode(&view.public_key),
        "spend_pk": hex::encode(&spend.public_key),
    });
    let a = hex::encode(NATIVE_ASSET);
    let b = hex::encode([1u8; 32]);
    let other = hex::encode([2u8; 32]);
    let strings = ["{", "[1,2,3]", "null", "", "1"];
    let mut bodies: Vec<String> = match route {
        Route::Vault => vec![
            r#"{"action":"status"}"#.into(),
            r#"{"action":"reset"}"#.into(),
            r#"{"action":"open"}"#.into(),
            r#"{"action":"deposit","amount":"200000000000000000000"}"#.into(),
            r#"{"action":"mint","amount":"100000000000000000000"}"#.into(),
            r#"{"action":"stability","amount":"1000000000000000000"}"#.into(),
            r#"{"action":"unstake","amount":"1"}"#.into(),
            r#"{"action":"claim"}"#.into(),
            r#"{"action":"redeem","amount":"1"}"#.into(),
            r#"{"action":"liquidate"}"#.into(),
            r#"{"action":"withdraw","amount":"1"}"#.into(),
            r#"{"action":"deposit"}"#.into(),
            r#"{"action":"deposit","amount":"1","price":"500000000000000000"}"#.into(),
        ],
        Route::Amm => vec![
            r#"{"action":"status"}"#.into(),
            r#"{"action":"reset"}"#.into(),
            format!(
                r#"{{"action":"add","asset_a":"{a}","asset_b":"{b}","amount_a":"1000000000000000000","amount_b":"2000000000000000000"}}"#
            ),
            format!(
                r#"{{"action":"quote","asset_a":"{a}","asset_b":"{b}","side":"a","amount":"100000000000000000"}}"#
            ),
            format!(
                r#"{{"action":"swap","asset_a":"{a}","asset_b":"{b}","side":"b","amount":"10000000000000000","min_out":"0"}}"#
            ),
            format!(
                r#"{{"action":"swap","asset_a":"{a}","asset_b":"{b}","side":"a","amount":"10000000000000000","tolerance_bps":500}}"#
            ),
            format!(r#"{{"action":"remove","asset_a":"{a}","asset_b":"{b}","shares":"1"}}"#),
            format!(r#"{{"action":"reset","asset_a":"{a}","asset_b":"{b}"}}"#),
            format!(
                r#"{{"action":"swap","asset_a":"{a}","asset_b":"{b}","side":"c","amount":"1"}}"#
            ),
            format!(r#"{{"action":"add","asset_a":"{a}","asset_b":"{b}","amount_a":"1"}}"#),
            r#"{"action":"status","asset_a":"zz"}"#.into(),
        ],
        Route::Asset => vec![
            r#"{"action":"status"}"#.into(),
            r#"{"action":"reset"}"#.into(),
            r#"{"action":"register","name":"Solar","symbol":"SOLR","decimals":6}"#.into(),
            format!(
                r#"{{"action":"register","name":"Solar","symbol":"SOLR","decimals":6,"issuer":"{}"}}"#,
                hex::encode([3u8; 32])
            ),
            r#"{"action":"register","name":"","symbol":"","decimals":0}"#.into(),
            json!({ "action": "mint", "asset": "native", "amount": "1", "address": address })
                .to_string(),
            json!({
                "action": "mint",
                "asset": "native",
                "amount": "1",
                "address": { "view_pk": "not-hex", "spend_pk": "" },
            })
            .to_string(),
            format!(r#"{{"action":"mint","asset":"{other}","amount":"1"}}"#),
            r#"{"action":"mint","asset":"native","amount":1}"#.into(),
            format!(
                r#"{{"action":"mint","asset":"{other}","amount":"1","issuer_seed":"{}"}}"#,
                hex::encode([3u8; 32])
            ),
            r#"{"action":"teleport"}"#.into(),
        ],
    };
    bodies.extend(strings.iter().map(|body| (*body).to_owned()));
    bodies
}

/// How many answers accepted and how many refused: the run must exercise both.
#[derive(Default)]
struct Stats {
    accepted: usize,
    refused: usize,
}

fn exercise(route: Route, seeds: u64, rounds: usize) -> Stats {
    let mut stats = Stats::default();
    for seed in 0..seeds {
        let mut rng = Rng(seed);
        let mut state = ServeState::in_memory().expect("in-memory state");
        for body in corpus(route) {
            for _ in 0..rounds {
                let mut raw = body.clone().into_bytes();
                corrupt(&mut rng, &mut raw);
                let request = String::from_utf8_lossy(&raw).into_owned();
                let before = snapshot(route, &state);
                let answer = route.apply(&mut state, &request);
                let after = snapshot(route, &state);
                check(&before, &after, &answer, &request);
                if answer.contains("\"error\":null") {
                    stats.accepted += 1;
                } else {
                    stats.refused += 1;
                }
            }
        }
    }
    stats
}

#[test]
fn mutated_sandbox_requests_never_panic_and_keep_the_state_faithful() {
    for (route, seeds, rounds) in [
        (Route::Vault, 64, 8),
        (Route::Amm, 64, 8),
        (Route::Asset, 32, 8),
    ] {
        let stats = exercise(route, seeds, rounds);
        // A corpus of valid actions plus mutations must reach both sides:
        // otherwise the run proves nothing about either.
        assert!(
            stats.accepted > 0,
            "{}: no mutation was accepted",
            route.name()
        );
        assert!(
            stats.refused > 0,
            "{}: no mutation was refused",
            route.name()
        );
    }
}

#[test]
fn minted_totals_only_shrink_on_a_reset() {
    // The asset registry is the one sandbox state with a monotonic quantity:
    // `reset` is the only action that may take a minted total down.
    let mut state = ServeState::in_memory().expect("state");
    let mut rng = Rng(0xA55E7);
    let mut previous: Vec<(String, u128)> = Vec::new();
    for body in corpus(Route::Asset) {
        for _ in 0..8 {
            let mut raw = body.clone().into_bytes();
            corrupt(&mut rng, &mut raw);
            let request = String::from_utf8_lossy(&raw).into_owned();
            let is_reset = serde_json::from_str::<Value>(&request)
                .ok()
                .and_then(|value| value["action"].as_str().map(|action| action == "reset"))
                .unwrap_or(false);
            handle_asset(&mut state, &request, false);
            let now: Vec<(String, u128)> = state
                .node()
                .assets()
                .list()
                .map(|asset| (hex::encode(asset.id), asset.minted))
                .collect();
            if !is_reset {
                for (id, minted) in &now {
                    if let Some((_, before)) = previous.iter().find(|(seen, _)| seen == id) {
                        assert!(
                            minted >= before,
                            "asset {id} shrank from {before} to {minted} without a reset\nrequest: {request:?}"
                        );
                    }
                }
            }
            previous = now;
        }
    }
}

#[test]
fn hostile_shapes_are_answered_not_fatal() {
    let deep = "[".repeat(100_000);
    let huge = format!(r#"{{"action":"status","junk":"{}"}}"#, "x".repeat(1 << 20));
    let hostile = [
        deep,
        huge,
        r#"{"action":"status","action":"reset"}"#.into(),
        r#"{"action":"\uD800"}"#.into(),
        r#"{"action":null}"#.into(),
        r#"{"action":{}}"#.into(),
    ];
    for route in [Route::Vault, Route::Amm, Route::Asset] {
        let mut state = ServeState::in_memory().expect("state");
        for request in &hostile {
            let answer = route.apply(&mut state, request);
            let value: Value = serde_json::from_str(&answer).unwrap_or_else(|error| {
                panic!("{}: answer is not JSON: {error}\nanswer: {answer}", route.name())
            });
            assert!(
                value["error"].is_null() || value["error"].is_string(),
                "{}: {answer}",
                route.name()
            );
        }
    }
}
