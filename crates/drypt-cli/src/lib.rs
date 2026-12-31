//! `drypt`: the command line walkthrough of the drypt protocol.
//!
//! Runs the real pipeline on production primitives: ML-DSA-65 identity,
//! ML-KEM-768 shielded notes, the append-only ledger, inclusion proofs,
//! double-spend rejection, the stable unit, the liquidity pool, connectors
//! and the consent-gated agent.
//!
//! The binary (`src/main.rs`) is only a wrapper around [`run`]. The serving
//! surface lives here so the sandbox handlers, which parse untrusted JSON,
//! are reachable from an integration test and can be fuzzed.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use drypt_agent::{
    Agent, Capability, Keychain, MemoryKeychain, Outcome, ProviderConfig, Tool, redact,
};
use drypt_amm::{Amm, Pair, PoolKey, Pools, Quote, Side, min_out as amm_min_out};
use drypt_asset::{
    AssetId, Descriptor, IssuanceRule, Mint, NATIVE_ASSET, Policy, Registry as AssetRegistry,
    Renounce, issuer_key, mark_message,
};
use drypt_connectors::{Claim, Registry, challenge, thaypley};
use drypt_consensus::{Beacon, beacon_commitment};
use drypt_crypto::{
    Blake3Hasher, MlKem768Kem, NotePlaintext, dsa_sign, dsa_verify, dsa_verifying_key, hash_parts,
    kem_keypair, open, scan, seal,
};
use drypt_ledger::{Ledger, Mmr, network_id, verify as verify_inclusion};
use drypt_node::Node as RpcNode;
use drypt_note::{Address, Kem};
use drypt_oracle::{PriceProof, Quorum, Quote as PriceQuote};
use drypt_rpc::{
    API_LEVEL, PROTOCOL_VERSION, Request, Response, handle_claim_message, normalize_handle,
};
use drypt_stable::{Params, StableEngine, WAD, mul_div, mul_wad};
use drypt_staking::custody::{StakeCustody, StakeNote};

mod node;
mod p2p;

const RULE: usize = 68;

pub fn run() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("demo") => {
            let phrase = args.next().unwrap_or_else(|| "drypto".to_owned());
            match run_demo(&phrase) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("drypt: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("serve") => {
            let env_dir = std::env::var_os("DRYPT_DATA_DIR").map(PathBuf::from);
            match serve_options(args, env_dir) {
                Ok(options) => match run_serve(options) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("drypt: {error}");
                        ExitCode::FAILURE
                    }
                },
                Err(error) => {
                    eprintln!("drypt: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("node") => match node::run(args) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("drypt: {error}");
                ExitCode::FAILURE
            }
        },
        Some("producer") => match producer_key(args.next().as_deref()) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("drypt: {error}");
                ExitCode::FAILURE
            }
        },
        Some("bench") => match run_bench() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("drypt: {error}");
                ExitCode::FAILURE
            }
        },
        Some("-h" | "--help" | "help") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("drypt: unknown command `{other}`");
            eprintln!("try `drypt demo` or `drypt --help`");
            ExitCode::FAILURE
        }
    }
}

/// What one `serve` invocation asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ServeOptions {
    addr: String,
    data_dir: Option<PathBuf>,
    peers: Vec<String>,
    /// The network name; its chain id is derived from it.
    chain: String,
    /// Validator verifying keys (hex): blocks must be sealed by one of them.
    producers: Vec<String>,
    /// This node's producing seed (hex), when it is one of them.
    producer_seed: Option<String>,
    /// The genesis digest (hex) the network published, when one is pinned.
    genesis_digest: Option<String>,
    /// The address the peer-to-peer listener binds, when networking is on.
    p2p: Option<String>,
    /// Seed peers (`host:port`), resolved through DNS on every start.
    seeds: Vec<String>,
    /// Extra browser origins allowed to call the HTTP surface, beyond the
    /// local dev server and the Tauri shells.
    cors_origins: Vec<String>,
    /// The feeder set a vault price must be signed by, when one is configured.
    /// With it, a raw price is refused.
    price_policy: Vec<String>,
    /// How old a signed quote may be, in milliseconds.
    price_max_age_ms: u64,
    /// How far the accepted quotes may spread around their median, in bps.
    price_max_spread_bps: u16,
}

/// Validates one configured CORS origin. The allowlist is never a wildcard:
/// an origin is a scheme, a host and an optional port, echoed only on an
/// exact (case-insensitive) match.
fn cors_origin(raw: &str) -> Result<String, String> {
    let origin = raw.trim().trim_end_matches('/');
    if origin.is_empty() {
        return Err("a CORS origin cannot be empty".to_owned());
    }
    if origin == "*" {
        return Err("a CORS origin cannot be a wildcard".to_owned());
    }
    if !(origin.starts_with("http://") || origin.starts_with("https://")) {
        return Err(format!("CORS origin {origin:?} must start with http:// or https://"));
    }
    if origin.chars().any(char::is_whitespace) {
        return Err(format!("CORS origin {origin:?} cannot contain whitespace"));
    }
    Ok(origin.to_owned())
}

/// Parses `serve` arguments: an optional `addr`, `--data-dir PATH`,
/// repeatable `--peer http://host:port` peers to follow, and `--chain-id NAME`
/// naming the network.
///
/// `env_data_dir` is the fallback from `DRYPT_DATA_DIR`; an explicit flag wins.
fn serve_options(
    args: impl Iterator<Item = String>,
    env_data_dir: Option<PathBuf>,
) -> Result<ServeOptions, String> {
    let mut options = ServeOptions {
        addr: "127.0.0.1:8787".to_owned(),
        data_dir: env_data_dir,
        peers: Vec::new(),
        chain: "devnet".to_owned(),
        producers: Vec::new(),
        producer_seed: std::env::var("DRYPT_PRODUCER_SEED")
            .ok()
            .filter(|seed| !seed.is_empty()),
        genesis_digest: std::env::var("DRYPT_GENESIS_DIGEST")
            .ok()
            .filter(|digest| !digest.is_empty()),
        p2p: None,
        seeds: Vec::new(),
        cors_origins: Vec::new(),
        price_policy: Vec::new(),
        price_max_age_ms: 300_000,
        price_max_spread_bps: 500,
    };
    if let Ok(configured) = std::env::var("DRYPT_CORS_ORIGINS") {
        for part in configured.split(',') {
            if part.trim().is_empty() {
                continue;
            }
            options.cors_origins.push(cors_origin(part)?);
        }
    }
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => {
                let path = args.next().ok_or("--data-dir needs a path")?;
                options.data_dir = Some(PathBuf::from(path));
            }
            "--peer" => {
                let peer = args.next().ok_or("--peer needs a URL")?;
                options.peers.push(peer);
            }
            "--chain-id" => {
                let chain = args.next().ok_or("--chain-id needs a name")?;
                if chain.is_empty() || chain.chars().any(char::is_whitespace) {
                    return Err("--chain-id needs a non-empty name without spaces".to_owned());
                }
                options.chain = chain;
            }
            "--producer" => {
                let key = args.next().ok_or("--producer needs a verifying key")?;
                options.producers.push(key);
            }
            "--producer-seed" => {
                options.producer_seed = Some(args.next().ok_or("--producer-seed needs a seed")?);
            }
            "--genesis-digest" => {
                options.genesis_digest =
                    Some(args.next().ok_or("--genesis-digest needs a digest")?);
            }
            "--p2p" => {
                options.p2p = Some(args.next().ok_or("--p2p needs an address")?);
            }
            "--seed" => {
                options.seeds.push(args.next().ok_or("--seed needs host:port")?);
            }
            "--cors-origin" => {
                let origin = args.next().ok_or("--cors-origin needs an origin")?;
                options.cors_origins.push(cors_origin(&origin)?);
            }
            "--price-policy" => {
                let keys = args.next().ok_or("--price-policy needs key commitments")?;
                for key in keys.split(',').filter(|key| !key.trim().is_empty()) {
                    options.price_policy.push(key.trim().to_owned());
                }
            }
            "--price-max-age-ms" => {
                let raw = args.next().ok_or("--price-max-age-ms needs a number")?;
                options.price_max_age_ms = raw
                    .parse()
                    .map_err(|_| "--price-max-age-ms must be a u64")?;
            }
            "--price-max-spread-bps" => {
                let raw = args.next().ok_or("--price-max-spread-bps needs a number")?;
                options.price_max_spread_bps = raw
                    .parse()
                    .map_err(|_| "--price-max-spread-bps must be a u16")?;
            }
            // A bare argument is the bind address. Anything that looks like a
            // flag but is not one is refused, so a typo cannot silently bind
            // an address the operator never meant.
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}"));
            }
            other => options.addr = other.to_owned(),
        }
    }
    Ok(options)
}

/// Prints a producer's verifying key for a seed, or a fresh pair.
///
/// The key is what `serve --producer` restricts production to; the seed is
/// what `serve --producer-seed` (or `DRYPT_PRODUCER_SEED`) holds. The seed is
/// a secret: it is printed only when it was just generated.
fn producer_key(seed: Option<&str>) -> Result<String, String> {
    let (seed, fresh) = match seed {
        Some(raw) => {
            let bytes = hex::decode(raw).map_err(|_| "seed is not hex".to_owned())?;
            let seed: [u8; 32] = bytes
                .as_slice()
                .try_into()
                .map_err(|_| "seed must be 32 bytes".to_owned())?;
            (seed, false)
        }
        None => {
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).map_err(|_| "the OS random number generator failed".to_owned())?;
            (seed, true)
        }
    };
    let key = dsa_verifying_key(&seed);
    Ok(if fresh {
        format!(
            "seed  {}\nkey   {}\n\nKeep the seed secret: it signs every block you produce.\n",
            hex::encode(seed),
            hex::encode(key)
        )
    } else {
        format!("key   {}\n", hex::encode(key))
    })
}

fn print_help() {
    println!("drypt · a post-quantum monetary substrate");
    println!();
    println!("usage:");
    println!("  drypt demo [phrase]   walk the protocol end to end");
    println!("  drypt serve [addr] [--data-dir PATH] [--peer URL]... [--chain-id NAME]");
    println!("              [--producer KEY]... [--producer-seed SEED] [--p2p ADDR] [--seed HOST:PORT]...");
    println!("              [--cors-origin ORIGIN]... [--price-policy KEY[,KEY]...]");
    println!("              [--price-max-age-ms N] [--price-max-spread-bps N]");
    println!("                        the node contract over HTTP (default 127.0.0.1:8787);");
    println!("                        with a data dir the chain survives restarts;");
    println!("                        each --peer follows another node's chain;");
    println!("                        --chain-id names the network (default devnet);");
    println!("                        --producer restricts block production to the named keys,");
    println!("                        --producer-seed is this node's key (or DRYPT_PRODUCER_SEED)");
    println!("                        --genesis-digest pins the network's published genesis");
    println!("                        (or DRYPT_GENESIS_DIGEST)");
    println!("                        --cors-origin lets one more web origin call the API");
    println!("                        (or DRYPT_CORS_ORIGINS, comma-separated; never *)");
    println!("                        --price-policy requires /vault prices to be signed");
    println!("                        by that feeder quorum (key commitments, hex)");
    println!("  drypt node start [addr] [serve options]   run the node detached, no app or window");
    println!("  drypt node stop|status|logs [--data-dir PATH] [--lines N]");
    println!("                        start writes node.pid, node.addr and node.log beside the chain");
    println!("                        (default data dir: DRYPT_DATA_DIR or ~/.drypt/node;");
    println!("                        status exits 0 when running, 3 when stopped)");
    println!("  drypt producer [seed] print a producer key (or generate a fresh seed and key)");
    println!("  drypt bench           measure the primitives (run with --release)");
    println!("  drypt --help          this text");
}

fn run_demo(phrase: &str) -> Result<(), String> {
    let hasher = Blake3Hasher;
    let kem = MlKem768Kem;

    section("00 · phrase");
    println!("  {phrase:?} → every seed below derives from it");
    println!("  a real wallet draws the same seeds from OS entropy");

    section("01 · identity");
    let identity_seed = seed32(phrase, b"identity");
    let verifying_key = dsa_verifying_key(&identity_seed);
    let signature = dsa_sign(&identity_seed, b"drypt");
    row(
        "ML-DSA-65",
        format!(
            "verifying key {} B · signature {} B",
            count(verifying_key.len() as u128),
            count(signature.len() as u128)
        ),
    );
    let verified = dsa_verify(&verifying_key, b"drypt", &signature);
    let mut tampered_signature = signature.clone();
    let last = tampered_signature.len() - 1;
    tampered_signature[last] ^= 1;
    let tampered_verified = dsa_verify(&verifying_key, b"drypt", &tampered_signature);
    row("verify", format!("ok: {verified}"));
    row("tampered", format!("rejected: {}", !tampered_verified));
    if !verified || tampered_verified {
        return Err("ML-DSA identity check failed".into());
    }

    section("02 · wallet");
    let view_seed = seed64(phrase, b"view");
    let spend_seed = seed64(phrase, b"spend");
    let view = kem_keypair(&view_seed);
    let spend = kem_keypair(&spend_seed);
    let address = Address {
        view_pk: view.public_key.clone(),
        spend_pk: spend.public_key.clone(),
    };
    row(
        "ML-KEM-768",
        format!(
            "view key {} B · spend key {} B",
            count(address.view_pk.len() as u128),
            count(address.spend_pk.len() as u128)
        ),
    );
    row("split", "view reads amounts · spend authorises the note");

    section("03 · seal a note");
    let plaintext = NotePlaintext {
        amount: 1_000,
        rho: seed32(phrase, b"rho"),
        asset: [0u8; 32],
    };
    let (sealed, sender_keys) =
        seal(&kem, &hasher, &address, 0, &plaintext).map_err(|error| error.to_string())?;
    row(
        "envelope",
        format!(
            "view ct {} B · spend ct {} B · counter {}",
            count(sealed.envelope.view_ct.len() as u128),
            count(sealed.envelope.spend_ct.len() as u128),
            sealed.envelope.counter
        ),
    );
    row(
        "payload",
        format!(
            "{} B · ChaCha20-Poly1305",
            count(sealed.payload.len() as u128)
        ),
    );
    let (opened, receiver_keys) =
        open(&sealed, &kem, &hasher, &view_seed, &spend_seed).map_err(|error| error.to_string())?;
    row(
        "recipient",
        format!("opens {} drops", count(opened.amount as u128)),
    );
    let view_only = scan(&sealed, &kem, &view_seed).map_err(|error| error.to_string())?;
    let stranger =
        scan(&sealed, &kem, &seed64(phrase, b"stranger")).map_err(|error| error.to_string())?;
    row(
        "view-only",
        format!("reads amount: {} · owner tag: hidden", view_only.is_some()),
    );
    row(
        "stranger",
        format!("learns nothing: {}", stranger.is_none()),
    );
    if opened != plaintext || receiver_keys.otpk != sender_keys.otpk {
        return Err("note sealing invariants failed".into());
    }
    if view_only.is_none() || stranger.is_some() {
        return Err("view split invariants failed".into());
    }

    section("04 · ledger");
    let note = opened.to_note(&receiver_keys, &hasher);
    let commitment = note.commitment(&hasher);
    let mut ledger = Ledger::new(Blake3Hasher);
    let block = ledger
        .draft(vec![commitment], vec![], vec![], vec![])
        .map_err(|error| error.to_string())?;
    ledger.apply(&block).map_err(|error| error.to_string())?;
    row(
        "block 1",
        format!(
            "height {} · {} note · {} nullifiers",
            ledger.header().height,
            block.notes.len(),
            block.nullifiers.len()
        ),
    );
    row("notes root", short(&ledger.notes_root()));
    let proof = ledger
        .prove_note(0)
        .ok_or("no inclusion proof for note 0")?;
    let included = verify_inclusion(&Blake3Hasher, ledger.notes_root(), &commitment, &proof);
    let wrong_leaf = verify_inclusion(&Blake3Hasher, ledger.notes_root(), &[0u8; 32], &proof);
    row(
        "inclusion",
        format!("index {} · verified: {included}", proof.leaf_index),
    );
    row("wrong leaf", format!("verified: {wrong_leaf}"));
    if !included || wrong_leaf {
        return Err("inclusion proof check failed".into());
    }

    section("05 · spend");
    let nullifier = note.nullifier(&receiver_keys.nullifier_key, &hasher);
    let spend_block = ledger
        .draft(vec![], vec![nullifier], vec![], vec![])
        .map_err(|error| error.to_string())?;
    ledger
        .apply(&spend_block)
        .map_err(|error| error.to_string())?;
    row(
        "block 2",
        format!(
            "height {} · {} nullifier",
            ledger.header().height,
            spend_block.nullifiers.len()
        ),
    );
    match ledger.draft(vec![], vec![nullifier], vec![], vec![]) {
        Err(error) => row("double spend", format!("rejected · {error}")),
        Ok(_) => return Err("double spend was accepted".into()),
    }
    let mut tampered = ledger
        .draft(vec![[7u8; 32]], vec![], vec![], vec![])
        .map_err(|error| error.to_string())?;
    tampered.header.notes_root[0] ^= 1;
    match ledger.apply(&tampered) {
        Err(error) => row("tampered block", format!("rejected · {error}")),
        Ok(()) => return Err("tampered block was accepted".into()),
    }

    section("06 · state");
    row("height", ledger.header().height);
    row("notes", ledger.note_count());
    row("spent", ledger.is_spent(&nullifier));
    row("tip", short(&ledger.tip()));

    demo_stable()?;
    demo_amm()?;
    demo_staking()?;
    demo_connectors(&identity_seed, &verifying_key)?;
    demo_agent(&ledger)?;
    Ok(())
}

/// The stable unit: a CDP mints DRIP, a crash liquidates, a redemption exits.
fn demo_stable() -> Result<(), String> {
    section("07 · stable unit");
    let mut engine = StableEngine::new(Params::default()).map_err(|error| error.to_string())?;
    engine.open(1).map_err(|error| error.to_string())?;
    engine.open(2).map_err(|error| error.to_string())?;
    engine
        .deposit(1, 200 * WAD)
        .map_err(|error| error.to_string())?;
    engine
        .mint(1, 100 * WAD, WAD)
        .map_err(|error| error.to_string())?;
    engine
        .deposit(2, 100 * WAD)
        .map_err(|error| error.to_string())?;
    engine
        .mint(2, 60 * WAD, WAD)
        .map_err(|error| error.to_string())?;
    row(
        "vault 1",
        format!(
            "200 collateral · 100 DRIP debt · {} ratio",
            percent(engine.health(1, WAD).map_err(|error| error.to_string())?)
        ),
    );
    row(
        "vault 2",
        format!(
            "100 collateral · 60 DRIP debt · {} ratio",
            percent(engine.health(2, WAD).map_err(|error| error.to_string())?)
        ),
    );
    engine
        .deposit_stability(1, 100 * WAD)
        .map_err(|error| error.to_string())?;
    let price = WAD * 7 / 10;
    row("price", format!("{} USD/DRIP", wad(price)));
    let liquidation = engine
        .liquidate(2, price)
        .map_err(|error| format!("liquidation failed: {error}"))?;
    row(
        "liquidated 2",
        format!(
            "{} DRIP repaid · {} collateral seized",
            wad(liquidation.debt_repaid),
            wad(liquidation.collateral_seized)
        ),
    );
    row(
        "pool",
        format!(
            "{} DRIP · {} collateral",
            wad(engine.pool().stable),
            wad(engine.pool().collateral)
        ),
    );
    let redemption = engine
        .redeem(40 * WAD, price)
        .map_err(|error| error.to_string())?;
    row(
        "redemption",
        format!(
            "{} DRIP burned → {} collateral",
            wad(redemption.stable_burned),
            wad(redemption.collateral_out)
        ),
    );
    row(
        "vault 1 after",
        format!(
            "{} ratio · {} DRIP outstanding",
            percent(engine.health(1, price).map_err(|error| error.to_string())?),
            wad(engine.total_debt())
        ),
    );
    Ok(())
}

/// Staking: a note frozen, its age gate, the routed fee, and the unbond.
fn demo_staking() -> Result<(), String> {
    section("09 · staking");
    let mut custody = StakeCustody::new();
    let note = StakeNote {
        commitment: hash_parts(b"drypt/demo/stake-commitment", &[&[1u8]]),
        nullifier: hash_parts(b"drypt/demo/stake-nullifier", &[&[1u8]]),
        amount: 50 * WAD,
    };
    let id = custody
        .stake(note, 100)
        .map_err(|error| error.to_string())?;
    let record = *custody.stake_of(&id).ok_or("the stake vanished")?;
    row(
        "stake",
        format!(
            "{} frozen at {} · earns from {} · unlock at {}",
            wad(note.amount),
            record.stake_height(),
            record.earning_since(),
            record.unlock_height()
        ),
    );

    // The fee a minted pool routes out of its reserve lands here.
    custody
        .advance(record.earning_since())
        .map_err(|error| error.to_string())?;
    custody.deposit(WAD / 2).map_err(|error| error.to_string())?;
    row("fee routed", format!("{} to stakers of this asset", wad(WAD / 2)));
    let accrued = custody.accrued(&id).map_err(|error| error.to_string())?;
    row("accrued", wad(accrued));
    let paid = custody
        .claim(&id, accrued, record.earning_since())
        .map_err(|error| error.to_string())?;
    row("claim", format!("{} paid · stake {}", wad(paid), short(&id)));

    match custody.unstake(&id, record.unlock_height() - 1) {
        Err(error) => row("early unbond", format!("rejected · {error}")),
        Ok(_) => return Err("an unbond before the unlock height was accepted".into()),
    }
    let thawed = custody
        .unstake(&id, record.unlock_height())
        .map_err(|error| error.to_string())?;
    row(
        "unbond",
        format!(
            "{} principal + {} reward",
            wad(thawed.principal),
            wad(thawed.reward)
        ),
    );
    Ok(())
}

/// The AMM: geometric-mean seeding, a fee-paying swap, slippage protection.
fn demo_amm() -> Result<(), String> {
    section("08 · liquidity pool");
    let mut amm = Amm::new();
    let seed = amm
        .add_liquidity(4 * WAD, 9 * WAD)
        .map_err(|error| error.to_string())?;
    row(
        "seed",
        format!("4 A + 9 B → {} shares", wad(seed.shares_minted)),
    );
    let before = amm.pool();
    let swap = amm
        .swap(Side::A, WAD, 0)
        .map_err(|error| error.to_string())?;
    let after = amm.pool();
    row(
        "swap",
        format!(
            "1 A in → {} B out · fee {}",
            wad(swap.amount_out),
            wad(swap.fee)
        ),
    );
    let k_before = mul_wad(before.reserve_a, before.reserve_b).ok_or("k overflow")?;
    let k_after = mul_wad(after.reserve_a, after.reserve_b).ok_or("k overflow")?;
    row(
        "k",
        format!("{} → {} · fees stay with LPs", wad(k_before), wad(k_after)),
    );
    match amm.swap(Side::A, WAD, 2 * WAD) {
        Err(error) => row("min out", format!("rejected · {error}")),
        Ok(_) => return Err("slippage bound was ignored".into()),
    }
    let shares = amm.pool().shares;
    let exit = amm
        .remove_liquidity(shares / 2)
        .map_err(|error| error.to_string())?;
    row(
        "exit",
        format!(
            "{} shares → {} A + {} B",
            wad(shares / 2),
            wad(exit.amount_a),
            wad(exit.amount_b)
        ),
    );
    Ok(())
}

/// Connectors: attestation with no user table, just salted keys and epochs.
fn demo_connectors(identity_seed: &[u8; 32], verifying_key: &[u8]) -> Result<(), String> {
    section("10 · connectors");
    let mut registry = Registry::new();
    thaypley::register(&mut registry, verifying_key).map_err(|error| error.to_string())?;
    let nonce = hash_parts(b"drypt/cli/nonce/v0", &[identity_seed]);
    let epoch = 9;
    let challenge = challenge(&nonce, epoch);
    let claim = Claim {
        connector: "thaypley".into(),
        subject: thaypley::subject(verifying_key),
        epoch,
        signature: dsa_sign(identity_seed, &challenge),
    };
    row("challenge", short(&challenge));
    row(
        "verify",
        format!("ok: {}", registry.verify(&challenge, &claim).is_ok()),
    );
    let mut forged = claim.clone();
    forged.signature[0] ^= 1;
    row(
        "forged",
        format!(
            "rejected: {}",
            registry.verify(&challenge, &forged).is_err()
        ),
    );
    row("epoch nullifier", short(&registry.epoch_nullifier(&claim)));
    row(
        "profile keys",
        format!(
            "unlinkable across salts: {}",
            registry.profile_key(&claim, b"one") != registry.profile_key(&claim, b"two")
        ),
    );
    Ok(())
}

/// A tool with fixed output, enough to show the capability ladder.
#[derive(Debug)]
struct DemoTool {
    name: &'static str,
    capability: Capability,
    output: String,
}

impl Tool for DemoTool {
    fn name(&self) -> &str {
        self.name
    }

    fn capability(&self) -> Capability {
        self.capability
    }

    fn run(&self, _payload: &str) -> Result<String, String> {
        Ok(self.output.clone())
    }
}

/// The agent: reads run, drafts wait for consent, secrets stay in the keychain.
fn demo_agent(ledger: &Ledger<Blake3Hasher>) -> Result<(), String> {
    section("11 · agent");
    let mut agent = Agent::new();
    agent.register(Box::new(DemoTool {
        name: "status",
        capability: Capability::Read,
        output: format!(
            "height {} · {} note{}",
            ledger.header().height,
            ledger.note_count(),
            if ledger.note_count() == 1 { "" } else { "s" }
        ),
    }));
    agent.register(Box::new(DemoTool {
        name: "simulate",
        capability: Capability::Simulate,
        output: "dry run: nothing changed".into(),
    }));
    agent.register(Box::new(DemoTool {
        name: "transfer",
        capability: Capability::Draft,
        output: String::new(),
    }));
    row("tools", agent.tools().join(" · "));
    match agent
        .invoke("status", "")
        .map_err(|error| error.to_string())?
    {
        Outcome::Value(value) => row("read", value),
        Outcome::DraftQueued(_) => return Err("a read was queued as a draft".into()),
    }
    match agent
        .invoke("transfer", "send 5 DRIP to drip1q…")
        .map_err(|error| error.to_string())?
    {
        Outcome::DraftQueued(id) => {
            row("draft", format!("{id} waiting · the agent cannot sign"));
            let draft = agent.approve(id).map_err(|error| error.to_string())?;
            row("approved", draft.payload);
        }
        Outcome::Value(_) => return Err("a draft executed without consent".into()),
    }
    let secret = "sk-demo-123";
    row("redaction", redact(&format!("key={secret}"), &[secret]));
    let config = ProviderConfig {
        name: "local".into(),
        base_url: "http://127.0.0.1:11434".into(),
        model: "llama".into(),
        key_ref: "drypt/provider/local".into(),
    };
    let mut keychain = MemoryKeychain::default();
    keychain.set(&config.key_ref, secret);
    row(
        "provider key",
        format!(
            "resolved from keychain: {}",
            config.resolve_key(&keychain).is_ok()
        ),
    );
    Ok(())
}

/// Largest request head (request line plus headers) the server accepts.
const MAX_HEAD: usize = 16 * 1024;
/// Largest request body the server accepts.
const MAX_BODY: usize = 1024 * 1024;
/// How long a silent client may hold a connection.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Largest sealed mint mark the asset sandbox accepts, in bytes.
const MAX_MARK_BYTES: usize = 64 * 1024;
/// Largest @handle directory this devnet node keeps.
const MAX_HANDLES: usize = 4096;

/// An issuer-signed mark for one asset: the sealed image plus the verifying
/// key that can be checked against the descriptor's issuer commitment.
#[derive(Clone, Debug)]
struct Mark {
    sealed: String,
    issuer_key: String,
}

/// One signed @handle claim: who the handle names, and the key that signed it.
#[derive(Clone, Debug)]
struct HandleEntry {
    handle: String,
    view_pk: Vec<u8>,
    spend_pk: Vec<u8>,
    verifying_key: Vec<u8>,
}

/// One asset's staking lane: its custody, and the note serial it mints for
/// the sandbox's synthetic stakes.
#[derive(Clone, Debug, Default)]
struct StakeLane {
    custody: StakeCustody,
    next_note: u64,
}

/// The staking sandbox: one lane per asset, and the height they share.
///
/// The stake card drives it, and each lane's reward account is the receiving
/// end of the fee the pool splits out for that asset.
#[derive(Clone, Debug, Default)]
struct StakeSandbox {
    lanes: BTreeMap<AssetId, StakeLane>,
    height: u64,
}

impl StakeSandbox {
    /// The lane of `asset`, created empty on first use.
    fn lane_mut(&mut self, asset: AssetId) -> &mut StakeLane {
        self.lanes.entry(asset).or_default()
    }

    /// The lane of `asset`, if anything ever touched it.
    fn lane(&self, asset: &AssetId) -> Option<&StakeLane> {
        self.lanes.get(asset)
    }
}

/// Everything the HTTP surface shares between connections.
pub struct ServeState {
    node: RpcNode,
    engine: StableEngine,
    amm: Pools,
    staking: StakeSandbox,
    price: u128,
    /// Bearer token required on the stateful routes, when set.
    token: Option<String>,
    /// The sandbox journal, when the server runs on a data directory.
    journal: Option<Journal>,
    /// Issuer-signed mint marks, by asset id.
    marks: BTreeMap<AssetId, Mark>,
    /// The signed @handle directory, keyed by its canonical handle.
    handles: BTreeMap<String, HandleEntry>,
    /// Extra browser origins the HTTP surface may answer, beyond the local
    /// dev server and the Tauri shells.
    cors_origins: Vec<String>,
    /// The feeder set a vault price must be signed by, when one is configured.
    price_quorum: Option<Quorum>,
    /// The proof behind `price`, when it came from a quorum rather than the caller.
    price_proof: Option<PriceProof>,
}

/// The journal file inside a node data directory.
const JOURNAL_FILE: &str = "sandbox.jsonl";

/// The append-only journal that carries the sandbox engines across restarts.
///
/// Every vault and pool request is written and synced before it runs, so a
/// replay reproduces the exact state: including failed actions, which are
/// deterministic and leave the engine unchanged. A torn final line from a
/// crash is dropped on open, like the node's block log.
#[derive(Clone, Debug)]
struct Journal {
    path: PathBuf,
    /// The writer thread, when the journal is served over a channel. The
    /// fsync happens there while the caller still holds the state lock, so
    /// the journal order and the apply order can never diverge.
    writer: Option<JournalWriter>,
}

/// One journalled action: route, body, and the channel its result comes back on.
type JournalRequest = (
    String,
    String,
    std::sync::mpsc::SyncSender<Result<(), String>>,
);

/// Handle to the journal's writer thread: appends are sent over a channel and
/// acknowledged only once the line is durable.
#[derive(Clone, Debug)]
struct JournalWriter {
    requests: std::sync::mpsc::Sender<JournalRequest>,
}

impl JournalWriter {
    fn spawn(path: PathBuf) -> Result<Self, String> {
        // The writer thread owns the open file: each append is one write, one
        // flush and one fsync, with no open/close per action.
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .map_err(|error| format!("sandbox journal {}: {error}", path.display()))?;
        let (requests, queue) = std::sync::mpsc::channel::<JournalRequest>();
        let writer_path = path.clone();
        std::thread::Builder::new()
            .name("drypt-journal".to_owned())
            .spawn(move || {
                for (route, body, ack) in queue {
                    let _ = ack.send(append_line(&mut file, &writer_path, &route, &body));
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { requests })
    }
}

/// Appends one line to an open journal file durably, rolling back a partial
/// line on failure.
fn append_line(
    file: &mut std::fs::File,
    path: &Path,
    route: &str,
    body: &str,
) -> Result<(), String> {
    use std::io::Write;

    let start = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let line = serde_json::json!({ "route": route, "body": body }).to_string();
    let written = file
        .write_all(line.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_data());
    if let Err(error) = written {
        let _ = file.set_len(start);
        return Err(format!("sandbox journal {}: {error}", path.display()));
    }
    Ok(())
}

impl Journal {
    /// Opens the journal in `dir` and returns its recorded actions.
    fn open(dir: &Path) -> Result<(Vec<(String, String)>, Self), String> {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        let path = dir.join(JOURNAL_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("sandbox journal {}: {error}", path.display())),
        };
        let mut actions = Vec::new();
        let mut good = 0usize;
        for (index, chunk) in text.split_inclusive('\n').enumerate() {
            let line = chunk.trim_end_matches(['\r', '\n']);
            let parsed = serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|value| {
                    Some((
                        value["route"].as_str()?.to_owned(),
                        value["body"].as_str()?.to_owned(),
                    ))
                });
            match parsed {
                Some(action) => {
                    actions.push(action);
                    good += chunk.len();
                }
                // No newline means a crash mid-write: drop only that tail.
                None if !chunk.ends_with('\n') => break,
                None => {
                    return Err(format!(
                        "sandbox journal {} is corrupt at line {}",
                        path.display(),
                        index + 1
                    ));
                }
            }
        }
        if good < text.len() {
            std::fs::write(&path, &text[..good]).map_err(|error| error.to_string())?;
        }
        let writer = JournalWriter::spawn(path.clone())?;
        Ok((actions, Self { path, writer: Some(writer) }))
    }

    /// Appends one action durably. With a writer thread the blocking fsync
    /// runs there, and this waits for its acknowledgement.
    fn append(&mut self, route: &str, body: &str) -> Result<(), String> {
        if let Some(writer) = &self.writer {
            let (ack, done) = std::sync::mpsc::sync_channel(1);
            writer
                .requests
                .send((route.to_owned(), body.to_owned(), ack))
                .map_err(|_| format!("sandbox journal {}: writer stopped", self.path.display()))?;
            return done
                .recv()
                .map_err(|_| format!("sandbox journal {}: writer stopped", self.path.display()))?;
        }
        self.append_sync(route, body)
    }

    /// Appends one action durably, rolling back a partial line on failure.
    /// Used only when the journal has no writer thread (in-memory tests).
    fn append_sync(&mut self, route: &str, body: &str) -> Result<(), String> {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)
            .map_err(|error| format!("sandbox journal {}: {error}", self.path.display()))?;
        append_line(&mut file, &self.path, route, body)
    }
}

impl ServeState {
    /// A fresh in-memory state: no data dir, no journal, no bearer token.
    pub fn in_memory() -> Result<Self, String> {
        serve_state(None, None)
    }

    /// The stable-unit engine behind the vault sandbox.
    pub fn engine(&self) -> &StableEngine {
        &self.engine
    }

    /// The pools behind the AMM sandbox.
    pub fn pools(&self) -> &Pools {
        &self.amm
    }

    /// The node behind the asset sandbox and the RPC contract.
    pub fn node(&self) -> &RpcNode {
        &self.node
    }

    /// Journals one sandbox request before it runs, when a data dir is set.
    fn record(&mut self, route: &str, body: &str) -> Result<(), String> {
        match &mut self.journal {
            Some(journal) => journal.append(route, body),
            None => Ok(()),
        }
    }

    /// The stateful routes are open when no token is configured.
    fn authorized(&self, header: Option<&str>) -> bool {
        let Some(expected) = &self.token else {
            return true;
        };
        let Some(presented) = header.and_then(bearer) else {
            return false;
        };
        constant_time_eq(presented.as_bytes(), expected.as_bytes())
    }
}

/// Journals one sandbox request and runs it under the same state lock.
///
/// Holding the lock across both is what keeps the journal order equal to the
/// apply order under concurrent requests: released in between, two requests
/// could journal in one order and apply in the other, and a replay would
/// diverge from the live state. The append's fsync blocks this request (and,
/// by the lock, the others) until the line is durable, which is the same
/// cost the single-threaded node already paid per mutation.
fn journaled(
    state: &Mutex<ServeState>,
    route: &str,
    body: &str,
    run: fn(&mut ServeState, &str) -> String,
    on_error: fn(&ServeState, String) -> String,
) -> Result<String, String> {
    let mut state = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
    match record_if_mutating(&mut state, route, body) {
        Ok(()) => Ok(run(&mut state, body)),
        Err(error) => Ok(on_error(&state, error)),
    }
}

/// Journals a sandbox request unless it is a read-only poll.
///
/// A `status` action changes nothing, so replaying it is pointless and
/// journaling it would grow `sandbox.jsonl` on every screen refresh.
fn record_if_mutating(state: &mut ServeState, route: &str, body: &str) -> Result<(), String> {
    let read_only = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|request| request["action"].as_str().map(str::to_owned))
        .is_some_and(|action| action == "status" || action == "lookup");
    if read_only {
        return Ok(());
    }
    state.record(route, body)
}

/// Whether an `Origin` names the same authority as the request's `Host`
/// header. A same-origin browser POST sends `Origin` even when the node has no
/// `--cors-origin` for that page (the one-origin Caddy deploy), so matching the
/// Host keeps that deploy working without weakening the foreign-origin refusal.
fn same_origin(origin: &str, host: Option<&str>) -> bool {
    let Some(host) = host else { return false };
    let Some((_, rest)) = origin.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    !authority.is_empty() && authority.eq_ignore_ascii_case(host)
}

/// Origins the local node answers to a browser: the Tauri webview, and: in a
/// debug build only: the Vite dev server. A release binary must not answer a
/// page from localhost:5173, so the dev origins are compiled out of it.
/// Anything else is never echoed and its preflight is refused.
fn allowed_origin<'a>(origin: Option<&'a str>, extra: &[String]) -> Option<&'a str> {
    const DESKTOP: [&str; 3] = [
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
    ];
    const DEV: [&str; 2] = ["http://localhost:5173", "http://127.0.0.1:5173"];
    let origin = origin?;
    let known = DESKTOP
        .iter()
        .chain(DEV.iter().filter(|_| cfg!(debug_assertions)))
        .any(|allowed| allowed.eq_ignore_ascii_case(origin))
        || extra.iter().any(|allowed| allowed.eq_ignore_ascii_case(origin));
    known.then_some(origin)
}

/// The token from an `Authorization: Bearer <token>` header.
fn bearer(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// Equality that does not short-circuit on the first differing byte.
///
/// Both sides are hashed first so the comparison runs over fixed-width
/// digests: even the length check leaks nothing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    let left = blake3::hash(a);
    let right = blake3::hash(b);
    left.as_bytes().ct_eq(right.as_bytes()).into()
}

/// Refuses a listener another host can reach when the stateful routes have
/// no token: the bearer token is their only gate, so an open bind would be an
/// unauthenticated API.
fn check_exposure(local: SocketAddr, token: Option<&str>) -> Result<(), String> {
    if !local.ip().is_loopback() && token.is_none() {
        return Err(format!(
            "refusing to serve {local} without DRYPT_SERVE_TOKEN: \
             bind a loopback address or set the token"
        ));
    }
    Ok(())
}

/// Reads a WAD amount from a JSON field, rejecting anything that is not a
/// base-unit integer string.
fn field(request: &serde_json::Value, name: &str) -> Option<u128> {
    request[name].as_str().and_then(|raw| raw.parse().ok())
}

fn required(amount: Option<u128>) -> Result<u128, String> {
    amount.ok_or_else(|| "amount is required".to_owned())
}

/// Renders the stable engine as the vault screen's JSON state.
fn vault_state(
    engine: &StableEngine,
    price: u128,
    source: Option<&PriceProof>,
    event: Option<String>,
    error: Option<String>,
) -> String {
    let vault = engine.vault(1);
    let ratio = vault
        .filter(|vault| vault.debt > 0)
        .and_then(|_| engine.health(1, price).ok());
    serde_json::json!({
        "vault": vault.map(|vault| serde_json::json!({
            "collateral": vault.collateral.to_string(),
            "debt": vault.debt.to_string(),
        })),
        "ratio": ratio.map(|ratio| ratio.to_string()),
        "pool": {
            "stable": engine.pool().stable.to_string(),
            "collateral": engine.pool().collateral.to_string(),
        },
        // Vault 1 is the sandbox's only owner, so its pool stake is shown too.
        "pool_share": engine.pool_share(1).map(|share| serde_json::json!({
            "stable": share.stable.to_string(),
            "collateral": share.collateral.to_string(),
        })),
        "total_debt": engine.total_debt().to_string(),
        "total_collateral": engine.total_collateral().to_string(),
        "price": price.to_string(),
        // Where the price came from: the caller's own number, or a signed
        // quorum of feeders this node verified.
        "price_source": match source {
            Some(proof) => serde_json::json!({
                "kind": "quorum",
                "feeders": proof.feeders.len(),
                "at": proof.at,
            }),
            None => serde_json::json!({ "kind": "caller" }),
        },
        "event": event.filter(|event| !event.is_empty()),
        "error": error,
    })
    .to_string()
}

/// Applies one vault action and returns the full state plus the outcome.
pub fn handle_vault(state: &mut ServeState, body: &str) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => {
            return vault_state(
                &state.engine,
                state.price,
                state.price_proof.as_ref(),
                None,
                Some(error.to_string()),
            );
        }
    };
    // With a feeder policy configured, the price must arrive signed: a caller
    // cannot simply assert one. Without one, the caller's number is the price
    // (devnet), and the state says so. The request is validated before any of
    // it is applied: a bad price must not move the live price, and a status
    // poll must not either.
    if state.price_quorum.is_some() {
        if request["price"].is_string() {
            return vault_state(
                &state.engine,
                state.price,
                state.price_proof.as_ref(),
                None,
                Some("a raw price is not accepted while a feeder policy is configured: send price_quotes".into()),
            );
        }
        if request["price_quotes"].is_array() {
            if let Err(error) = accept_quotes(state, &request) {
                return vault_state(
                    &state.engine,
                    state.price,
                    state.price_proof.as_ref(),
                    None,
                    Some(error),
                );
            }
        }
    }
    // A present `price` must parse, and only a non-status action applies it.
    let action = request["action"].as_str().unwrap_or_default();
    let requested_price: Option<u128> = if state.price_quorum.is_none() && !request["price"].is_null() {
        match field(&request, "price") {
            Some(price) => Some(price),
            None => {
                return vault_state(
                    &state.engine,
                    state.price,
                    state.price_proof.as_ref(),
                    None,
                    Some("price must be a u128 decimal string".into()),
                );
            }
        }
    } else {
        None
    };
    if action != "status" {
        if let Some(price) = requested_price {
            state.price = price;
            state.price_proof = None;
        }
    }
    let amount = field(&request, "amount");
    let price = state.price;
    let outcome: Result<String, String> = match action {
        "status" => Ok(String::new()),
        "reset" => match StableEngine::new(Params::default()) {
            Ok(engine) => {
                state.engine = engine;
                state.price = WAD;
                state.price_proof = None;
                Ok("engine reset".into())
            }
            Err(error) => Err(error.to_string()),
        },
        "open" => state
            .engine
            .open(1)
            .map(|()| "opened vault 1".into())
            .map_err(|error| error.to_string()),
        "deposit" => required(amount).and_then(|amount| {
            state
                .engine
                .deposit(1, amount)
                .map(|()| format!("deposited {} collateral", wad(amount)))
                .map_err(|error| error.to_string())
        }),
        "mint" => required(amount).and_then(|amount| {
            state
                .engine
                .mint(1, amount, price)
                .map(|()| format!("minted {} DRIP", wad(amount)))
                .map_err(|error| error.to_string())
        }),
        "liquidate" => state
            .engine
            .liquidate(1, price)
            .map(|out| {
                format!(
                    "repaid {} DRIP for {} collateral",
                    wad(out.debt_repaid),
                    wad(out.collateral_seized)
                )
            })
            .map_err(|error| error.to_string()),
        "redeem" => required(amount).and_then(|amount| {
            state
                .engine
                .redeem(amount, price)
                .map(|out| {
                    format!(
                        "burned {} DRIP for {} collateral",
                        wad(out.stable_burned),
                        wad(out.collateral_out)
                    )
                })
                .map_err(|error| error.to_string())
        }),
        "stability" => required(amount).and_then(|amount| {
            state
                .engine
                .deposit_stability(1, amount)
                .map_err(|error| error.to_string())?;
            Ok(format!(
                "pool holds {} DRIP",
                wad(state.engine.pool().stable)
            ))
        }),
        "unstake" => required(amount).and_then(|amount| {
            state
                .engine
                .withdraw_stability(1, amount)
                .map_err(|error| error.to_string())?;
            Ok(format!("withdrew {} DRIP from the pool", wad(amount)))
        }),
        "claim" => state
            .engine
            .claim_collateral(1)
            .map(|claimed| format!("claimed {} collateral", wad(claimed)))
            .map_err(|error| error.to_string()),
        other => Err(format!("unknown action {other:?}")),
    };
    match outcome {
        Ok(event) => vault_state(&state.engine, price, state.price_proof.as_ref(), Some(event), None),
        Err(error) => vault_state(&state.engine, price, state.price_proof.as_ref(), None, Some(error)),
    }
}

/// Parses a feeder policy from key commitments (hex) and configures a quorum.
fn feeder_quorum(keys: &[String], max_age_ms: u64, max_spread_bps: u16) -> Result<Quorum, String> {
    let keys = keys
        .iter()
        .map(|raw| {
            let bytes = hex::decode(raw).map_err(|_| format!("price policy key {raw:?} is not hex"))?;
            <[u8; 32]>::try_from(bytes.as_slice())
                .map_err(|_| format!("price policy key {raw:?} must be 32 bytes"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let policy = drypt_asset::Policy::new(keys).map_err(|error| error.to_string())?;
    Ok(Quorum::new(policy, max_age_ms, max_spread_bps))
}

/// Reads one signed quote from JSON.
fn price_quote(value: &serde_json::Value) -> Result<PriceQuote, String> {
    let asset = asset_field(value, "asset")?;
    let quote_asset = asset_field(value, "quote_asset")?;
    let price = value["price"]
        .as_str()
        .ok_or("quote.price must be a decimal string")?
        .parse::<u128>()
        .map_err(|_| "quote.price must be a u128 decimal string")?;
    let at = value["at"]
        .as_u64()
        .ok_or("quote.at must be Unix milliseconds")?;
    let key = hex::decode(value["key"].as_str().ok_or("quote.key is required")?)
        .map_err(|_| "quote.key is not hex")?;
    let signature = hex::decode(value["signature"].as_str().ok_or("quote.signature is required")?)
        .map_err(|_| "quote.signature is not hex")?;
    Ok(PriceQuote {
        asset,
        quote_asset,
        price,
        at,
        key,
        signature,
    })
}

/// Verifies the request's quotes against the configured feeder policy and
/// adopts the agreed price. The pair is `asset`/`price_asset`, both defaulting
/// to the native unit.
fn accept_quotes(state: &mut ServeState, request: &serde_json::Value) -> Result<(), String> {
    let quorum = state
        .price_quorum
        .as_ref()
        .ok_or("no feeder policy is configured")?;
    let raw = request["price_quotes"]
        .as_array()
        .ok_or("price_quotes must be an array")?;
    let quotes = raw
        .iter()
        .map(price_quote)
        .collect::<Result<Vec<_>, String>>()?;
    let asset = match request["asset"].as_str() {
        Some(_) => asset_field(request, "asset")?,
        None => NATIVE_ASSET,
    };
    let quote_asset = match request["price_asset"].as_str() {
        Some(_) => asset_field(request, "price_asset")?,
        None => NATIVE_ASSET,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "the system clock is before the Unix epoch".to_owned())?
        .as_millis()
        .try_into()
        .map_err(|_| "the system clock is out of range".to_owned())?;
    let proof = quorum
        .price(&quotes, &asset, &quote_asset, now)
        .map_err(|error| error.to_string())?;
    state.price = proof.price;
    state.price_proof = Some(proof);
    Ok(())
}

/// Renders every pool as the trade screen's JSON state.
fn amm_state(
    pools: &Pools,
    quote: Option<Quote>,
    event: Option<String>,
    error: Option<String>,
) -> String {
    let entries: Vec<serde_json::Value> = pools
        .list()
        .map(|(key, amm)| {
            let pair = key.pair();
            let pool = amm.pool();
            let (virtual_a, virtual_b) = amm.virtual_reserves();
            // Price of one A in B, in WAD, against the reserves the curve
            // prices with: virtual depth is part of the price, not of the
            // notes. An empty side has no price.
            let effective_a = pool.reserve_a.saturating_add(virtual_a);
            let effective_b = pool.reserve_b.saturating_add(virtual_b);
            let price = (effective_a != 0)
                .then(|| mul_div(effective_b, WAD, effective_a))
                .flatten();
            serde_json::json!({
                "pair": {
                    "a": hex::encode(pair.first()),
                    "b": hex::encode(pair.second()),
                },
                "venue": hex::encode(key.venue()),
                "pool": {
                    "a": pool.reserve_a.to_string(),
                    "b": pool.reserve_b.to_string(),
                    "shares": pool.shares.to_string(),
                },
                "virtual": {
                    "a": virtual_a.to_string(),
                    "b": virtual_b.to_string(),
                },
                "price": price.map(|price| price.to_string()),
            })
        })
        .collect();
    serde_json::json!({
        "pools": entries,
        "quote": quote.map(|quote| serde_json::json!({
            "amount_in": quote.amount_in.to_string(),
            "amount_out": quote.amount_out.to_string(),
            "fee": quote.fee.to_string(),
            "lp_fee": quote.lp_fee.to_string(),
            "reward_fee": quote.reward_fee.to_string(),
            "price_impact": quote.price_impact.to_string(),
        })),
        "event": event.filter(|event| !event.is_empty()),
        "error": error,
    })
    .to_string()
}

/// Renders the staking sandbox as the stake card's JSON state.
fn staking_state(
    sandbox: &StakeSandbox,
    asset: AssetId,
    event: Option<String>,
    error: Option<String>,
) -> String {
    // The selected lane keeps the shape the card always read; a lane nothing
    // has touched yet reads as an empty one instead of minting state on read.
    let empty = StakeLane::default();
    let lane = sandbox.lane(&asset).unwrap_or(&empty);
    let pool = lane.custody.pool();
    let stakes: Vec<serde_json::Value> = lane
        .custody
        .stakes()
        .map(|record| {
            serde_json::json!({
                "id": hex::encode(record.id()),
                "amount": record.note().amount.to_string(),
                "stake_height": record.stake_height().to_string(),
                "earning_since": record.earning_since().to_string(),
                "unlock_height": record.unlock_height().to_string(),
                "active": record.active(),
                "accrued": lane
                    .custody
                    .accrued(&record.id())
                    .map_or_else(|_| "0".to_owned(), |reward| reward.to_string()),
            })
        })
        .collect();
    let lanes: Vec<serde_json::Value> = sandbox
        .lanes
        .iter()
        .map(|(id, lane)| {
            let pool = lane.custody.pool();
            serde_json::json!({
                "asset": hex::encode(id),
                "staked": pool.total_staked().to_string(),
                "deposited": pool.deposited().to_string(),
                "claimed": pool.claimed().to_string(),
                "stakes": lane.custody.stake_count(),
            })
        })
        .collect();
    serde_json::json!({
        "asset": hex::encode(asset),
        "height": sandbox.height.to_string(),
        "account": {
            "staked": pool.total_staked().to_string(),
            "index": pool.reward_per_share().to_string(),
            "deposited": pool.deposited().to_string(),
            "claimed": pool.claimed().to_string(),
        },
        "stakes": stakes,
        "lanes": lanes,
        "event": event.filter(|event| !event.is_empty()),
        "error": error,
    })
    .to_string()
}

/// Applies one staking action and returns the full state plus the outcome.
pub fn handle_staking(state: &mut ServeState, body: &str) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => {
            return staking_state(&state.staking, NATIVE_ASSET, None, Some(error.to_string()));
        }
    };
    let asset = match staking_asset(&request) {
        Ok(asset) => asset,
        Err(error) => return staking_state(&state.staking, NATIVE_ASSET, None, Some(error)),
    };
    let outcome = match request["action"].as_str().unwrap_or_default() {
        "status" => Ok(String::new()),
        "stake" => stake_note(&mut state.staking, asset, &request),
        "advance" => advance_height(&mut state.staking, &request),
        "route" => route_fee(&mut state.staking, asset, &request),
        "claim" => claim_reward(&mut state.staking, asset, &request),
        "unstake" => unstake_principal(&mut state.staking, asset, &request),
        other => Err(format!("unknown action {other:?}")),
    };
    match outcome {
        Ok(event) => staking_state(&state.staking, asset, Some(event), None),
        Err(error) => staking_state(&state.staking, asset, None, Some(error)),
    }
}

/// The lane a request names: an explicit `asset`, or the native unit.
fn staking_asset(request: &serde_json::Value) -> Result<AssetId, String> {
    if request.get("asset").is_some() {
        asset_field(request, "asset")
    } else {
        Ok(NATIVE_ASSET)
    }
}

/// Reads a block height from a number or a decimal string.
fn height_field(request: &serde_json::Value, name: &str) -> Option<u64> {
    request[name]
        .as_u64()
        .or_else(|| request[name].as_str().and_then(|raw| raw.parse().ok()))
}

/// The stake a request names, or the first open one.
fn stake_field(custody: &StakeCustody, request: &serde_json::Value) -> Result<[u8; 32], String> {
    match request["id"].as_str() {
        Some(raw) => node_field(raw, "id"),
        None => custody
            .stakes()
            .next()
            .map(|record| record.id())
            .ok_or_else(|| "no stake is open in this asset".to_owned()),
    }
}

/// Reads a 32-byte hex field: a commitment, a nullifier or a stake id.
fn node_field(raw: &str, name: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(raw).map_err(|_| format!("{name} is not hex"))?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| format!("{name} must be 32 bytes"))
}

/// Freezes a held note (its real commitment and nullifier, so a note can only
/// stake once) or, when the request carries no identity, a fresh sandbox note.
fn stake_note(
    sandbox: &mut StakeSandbox,
    asset: AssetId,
    request: &serde_json::Value,
) -> Result<String, String> {
    let amount = required(field(request, "amount"))?;
    let note = match (request["commitment"].as_str(), request["nullifier"].as_str()) {
        (Some(commitment), Some(nullifier)) => StakeNote {
            commitment: node_field(commitment, "commitment")?,
            nullifier: node_field(nullifier, "nullifier")?,
            amount,
        },
        (None, None) => {
            let lane = sandbox.lane_mut(asset);
            let serial = lane.next_note.to_le_bytes();
            lane.next_note += 1;
            StakeNote {
                commitment: hash_parts(b"drypt/sandbox/stake-commitment", &[&serial]),
                nullifier: hash_parts(b"drypt/sandbox/stake-nullifier", &[&serial]),
                amount,
            }
        }
        _ => return Err("commitment and nullifier come together".to_owned()),
    };
    let height = sandbox.height;
    // A note is frozen once, whichever lane it is staked in: each lane keeps
    // its own nullifier map, so the check has to span them.
    if sandbox.lanes.values().any(|lane| {
        lane.custody
            .stakes()
            .any(|record| record.note().nullifier == note.nullifier)
    }) {
        return Err("this note is already staked".to_owned());
    }
    let lane = sandbox.lane_mut(asset);
    let id = lane
        .custody
        .stake(note, height)
        .map_err(|error| error.to_string())?;
    let record = lane.custody.stake_of(&id).ok_or("the stake vanished")?;
    Ok(format!(
        "froze {} of {} at {} · earns from {} · unlock at {}",
        wad(amount),
        short(&asset),
        record.stake_height(),
        record.earning_since(),
        record.unlock_height()
    ))
}

/// Moves the sandbox to `height`, entering every stake that has aged.
fn advance_height(
    sandbox: &mut StakeSandbox,
    request: &serde_json::Value,
) -> Result<String, String> {
    let height = height_field(request, "height").ok_or("height is required")?;
    if height < sandbox.height {
        return Err(format!(
            "height cannot go back from {} to {height}",
            sandbox.height
        ));
    }
    // Every lane advances or none does: a half-advanced sandbox would report
    // a height its stakes have not entered at.
    let mut next = sandbox.lanes.clone();
    for lane in next.values_mut() {
        lane.custody
            .advance(height)
            .map_err(|error| error.to_string())?;
    }
    sandbox.lanes = next;
    sandbox.height = height;
    Ok(format!("height {height}"))
}

/// Credits the reward account with a fee routed out of a pool.
fn route_fee(
    sandbox: &mut StakeSandbox,
    asset: AssetId,
    request: &serde_json::Value,
) -> Result<String, String> {
    let amount = required(field(request, "amount"))?;
    sandbox
        .lane_mut(asset)
        .custody
        .deposit(amount)
        .map_err(|error| error.to_string())?;
    Ok(format!("routed {} to stakers of {}", wad(amount), short(&asset)))
}

/// Claims reward, bounded by what is accrued when no amount is given.
fn claim_reward(
    sandbox: &mut StakeSandbox,
    asset: AssetId,
    request: &serde_json::Value,
) -> Result<String, String> {
    let height = sandbox.height;
    let lane = sandbox.lane_mut(asset);
    let id = stake_field(&lane.custody, request)?;
    let amount = match field(request, "amount") {
        Some(amount) => amount,
        None => lane
            .custody
            .accrued(&id)
            .map_err(|error| error.to_string())?,
    };
    let paid = lane
        .custody
        .claim(&id, amount, height)
        .map_err(|error| error.to_string())?;
    Ok(format!("claimed {} · stake {}", wad(paid), short(&id)))
}

/// Thaws a stake once its unlock height has passed.
fn unstake_principal(
    sandbox: &mut StakeSandbox,
    asset: AssetId,
    request: &serde_json::Value,
) -> Result<String, String> {
    let height = sandbox.height;
    let lane = sandbox.lane_mut(asset);
    let id = stake_field(&lane.custody, request)?;
    let thawed = lane
        .custody
        .unstake(&id, height)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "thawed {} principal + {} reward",
        wad(thawed.principal),
        wad(thawed.reward)
    ))
}

/// Reads a 32-byte asset id from a hex field.
fn asset_field(request: &serde_json::Value, name: &str) -> Result<AssetId, String> {
    let raw = request[name]
        .as_str()
        .ok_or_else(|| format!("{name} is required"))?;
    let bytes = hex::decode(raw).map_err(|_| format!("{name} is not hex"))?;
    AssetId::try_from(bytes.as_slice()).map_err(|_| format!("{name} must be 32 bytes"))
}

/// Reads the canonical pool pair from `asset_a`/`asset_b`.
fn pair_field(request: &serde_json::Value) -> Result<Pair, String> {
    let a = asset_field(request, "asset_a")?;
    let b = asset_field(request, "asset_b")?;
    Pair::new(a, b).map_err(|error| error.to_string())
}

/// Reads the pool key: the pair plus an optional `venue` (32-byte hex,
/// defaulting to the pair's original pool).
fn key_field(request: &serde_json::Value) -> Result<PoolKey, String> {
    let pair = pair_field(request)?;
    let venue = match request["venue"].as_str() {
        Some(raw) if !raw.is_empty() => {
            let bytes = hex::decode(raw).map_err(|_| "venue is not hex")?;
            <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| "venue must be 32 bytes")?
        }
        _ => PoolKey::DEFAULT_VENUE,
    };
    Ok(PoolKey::new(pair, venue))
}

fn side_field(request: &serde_json::Value) -> Result<Side, String> {
    match request["side"].as_str().unwrap_or("a") {
        "a" => Ok(Side::A),
        "b" => Ok(Side::B),
        other => Err(format!("unknown side {other:?}")),
    }
}

/// The swap's minimum output: the explicit bound, raised by the pool's quote
/// when a `tolerance_bps` slippage budget is given.
fn swap_min_out(
    pools: &Pools,
    key: &PoolKey,
    side: Side,
    amount: u128,
    request: &serde_json::Value,
) -> Result<u128, String> {
    let explicit = field(request, "min_out").unwrap_or(0);
    let Some(raw) = request["tolerance_bps"].as_u64() else {
        return Ok(explicit);
    };
    let tolerance = u16::try_from(raw).map_err(|_| "tolerance_bps must be at most 10000")?;
    if tolerance > 10_000 {
        return Err("tolerance_bps must be at most 10000".into());
    }
    let quote = pools
        .quote(key, side, amount)
        .map_err(|error| error.to_string())?;
    let bound = amm_min_out(quote.amount_out, tolerance)
        .ok_or("tolerance_bps must be at most 10000")?;
    Ok(explicit.max(bound))
}

/// Applies one pool action and returns the full state plus the outcome.
pub fn handle_amm(state: &mut ServeState, body: &str) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => return amm_state(&state.amm, None, None, Some(error.to_string())),
    };
    let amount = field(&request, "amount");
    let outcome: Result<(String, Option<Quote>), String> =
        match request["action"].as_str().unwrap_or_default() {
            "status" => Ok((String::new(), None)),
            "reset" => reset_pools(&mut state.amm, &request),
            "quote" => quote_pool(&state.amm, &request, amount),
            "add" => add_liquidity(&mut state.amm, &request),
            "bootstrap" => bootstrap_pool(&mut state.amm, &request),
            "remove" => remove_liquidity(&mut state.amm, &request),
            "swap" => swap_pool(&mut state.amm, &request, amount),
            other => Err(format!("unknown action {other:?}")),
        };
    match outcome {
        Ok((event, quote)) => amm_state(&state.amm, quote, Some(event), None),
        Err(error) => amm_state(&state.amm, None, None, Some(error)),
    }
}

/// Opens a pool with virtual depth: a finite price without a donation.
fn bootstrap_pool(
    pools: &mut Pools,
    request: &serde_json::Value,
) -> Result<(String, Option<Quote>), String> {
    let key = key_field(request)?;
    let amount_a = field(request, "amount_a").unwrap_or(0);
    let amount_b = field(request, "amount_b").unwrap_or(0);
    let virtual_a = field(request, "virtual_a").unwrap_or(0);
    let virtual_b = field(request, "virtual_b").unwrap_or(0);
    pools
        .bootstrap(key, amount_a, amount_b, virtual_a, virtual_b)
        .map_err(|error| error.to_string())?;
    Ok((
        format!(
            "bootstrapped {} + {} virtual depth at venue {}",
            wad(virtual_a),
            wad(virtual_b),
            hex::encode(key.venue())
        ),
        None,
    ))
}

/// Drops one pool. Naming no pair is refused: clearing every pool needs an
/// explicit `"all": true`, so a missing selection can never wipe them all.
fn reset_pools(
    pools: &mut Pools,
    request: &serde_json::Value,
) -> Result<(String, Option<Quote>), String> {
    if request["asset_a"].is_null() && request["asset_b"].is_null() {
        if request["all"].as_bool() != Some(true) {
            return Err("reset needs a pair (asset_a and asset_b), or all: true".to_owned());
        }
        pools.clear();
        return Ok(("all pools reset".to_owned(), None));
    }
    let key = key_field(request)?;
    Ok((
        if pools.remove(&key) {
            "pool reset".to_owned()
        } else {
            "no pool for this pair".to_owned()
        },
        None,
    ))
}

/// Previews a swap in one pool without moving it.
fn quote_pool(
    pools: &Pools,
    request: &serde_json::Value,
    amount: Option<u128>,
) -> Result<(String, Option<Quote>), String> {
    let key = key_field(request)?;
    let side = side_field(request)?;
    let amount = required(amount)?;
    let quote = pools
        .quote(&key, side, amount)
        .map_err(|error| error.to_string())?;
    Ok((String::new(), Some(quote)))
}

/// Adds liquidity, opening the pair's pool on its first deposit.
fn add_liquidity(
    pools: &mut Pools,
    request: &serde_json::Value,
) -> Result<(String, Option<Quote>), String> {
    let key = key_field(request)?;
    match (field(request, "amount_a"), field(request, "amount_b")) {
        (Some(a), Some(b)) => pools
            .add_liquidity(key, a, b)
            .map(|receipt| {
                (
                    format!(
                        "added {} A + {} B · {} shares",
                        wad(receipt.amount_a),
                        wad(receipt.amount_b),
                        wad(receipt.shares_minted)
                    ),
                    None,
                )
            })
            .map_err(|error| error.to_string()),
        (None, _) => Err("amount_a is required".into()),
        (_, None) => Err("amount_b is required".into()),
    }
}

/// Burns pool shares for a proportional slice of both reserves.
fn remove_liquidity(
    pools: &mut Pools,
    request: &serde_json::Value,
) -> Result<(String, Option<Quote>), String> {
    let key = key_field(request)?;
    let shares = field(request, "shares").ok_or("shares is required")?;
    pools
        .remove_liquidity(&key, shares)
        .map(|receipt| {
            (
                format!(
                    "removed shares for {} A + {} B",
                    wad(receipt.amount_a),
                    wad(receipt.amount_b)
                ),
                None,
            )
        })
        .map_err(|error| error.to_string())
}

/// Swaps in one pool, enforcing the explicit bound or a slippage budget.
fn swap_pool(
    pools: &mut Pools,
    request: &serde_json::Value,
    amount: Option<u128>,
) -> Result<(String, Option<Quote>), String> {
    let key = key_field(request)?;
    let side = side_field(request)?;
    let amount = required(amount)?;
    let min_out = swap_min_out(pools, &key, side, amount, request)?;
    let (input, output) = if side == Side::A { ("A", "B") } else { ("B", "A") };
    pools
        .swap(&key, side, amount, min_out)
        .map(|swap| {
            (
                format!(
                    "swapped {} {input} for {} {output} (fee {}: {} to the pool, {} to stakers of {input})",
                    wad(swap.amount_in),
                    wad(swap.amount_out),
                    wad(swap.fee),
                    wad(swap.lp_fee),
                    wad(swap.reward_fee)
                ),
                None,
            )
        })
        .map_err(|error| error.to_string())
}

/// Renders the asset registry as the Assets screen's JSON state.
fn asset_state(
    registry: &AssetRegistry,
    marks: &BTreeMap<AssetId, Mark>,
    minted: Option<serde_json::Value>,
    event: Option<String>,
    error: Option<String>,
) -> String {
    let assets: Vec<serde_json::Value> = registry
        .list()
        .map(|asset| {
            serde_json::json!({
                "id": hex::encode(asset.id),
                "name": asset.descriptor.name,
                "symbol": asset.descriptor.symbol,
                "decimals": asset.descriptor.decimals,
                "minted": asset.minted.to_string(),
                "policy": asset.descriptor.policy.as_ref().map(|policy| {
                    policy.keys().iter().map(hex::encode).collect::<Vec<_>>()
                }).unwrap_or_default(),
                "threshold": asset.descriptor.policy.as_ref().map_or(0, Policy::threshold),
                "cap": asset.descriptor.cap.map(|cap| cap.to_string()),
                "remaining": asset.remaining().map(|remaining| remaining.to_string()),
                "mint_limit": match asset.descriptor.rule {
                    IssuanceRule::PerMint { limit } => Some(limit.to_string()),
                    IssuanceRule::Open => None,
                },
                "renounced": asset.renounced,
                "mark": marks.get(&asset.id).map(|mark| serde_json::json!({
                    "sealed": mark.sealed,
                    "issuer_key": mark.issuer_key,
                })),
            })
        })
        .collect();
    serde_json::json!({
        "assets": assets,
        "minted": minted,
        "event": event.filter(|event| !event.is_empty()),
        "error": error,
    })
    .to_string()
}

/// Applies one asset action and returns the full registry state.
///
/// `replay` restores journaled state at boot: registry mutations are applied,
/// but a mint never seals or submits again: the note was created once and the
/// node's block log already holds its commitment.
pub fn handle_asset(state: &mut ServeState, body: &str, replay: bool) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => {
            return asset_state(
                state.node.assets(),
                &state.marks,
                None,
                None,
                Some(error.to_string()),
            );
        }
    };
    let action = request["action"].as_str().unwrap_or_default();
    // Registry actions are deterministic, so they are journaled before they
    // run and a replay reproduces them exactly. A mint is not: it seals a note
    // and submits it to the node, so it is journaled only once the node holds
    // the note. A crash can then under-count `minted`, but a restart can never
    // claim a note that does not exist.
    if !replay && action != "mint" && action != "renounce" {
        if let Err(error) = record_if_mutating(state, "asset", body) {
            return asset_state(state.node.assets(), &state.marks, None, None, Some(error));
        }
    }
    let mut minted = None;
    let outcome: Result<String, String> = match action {
        "status" => Ok(String::new()),
        "reset" => {
            // Sandbox registrations and the native faucet total go; anything
            // the chain has issued stays, because a block cannot be unwritten.
            state.node.reset_assets();
            // A mark is sandbox metadata, not chain state: keep only the ones
            // whose asset survived the reset.
            let live: Vec<AssetId> = state.node.assets().list().map(|asset| asset.id).collect();
            state.marks.retain(|id, _| live.contains(id));
            Ok("registry reset to chain state".into())
        }
        "register" => register_asset(state, &request),
        "mark" => set_mark(state, &request),
        "mint" => mint_asset(state, &request, body, replay, &mut minted),
        "renounce" => renounce_asset(state, &request),
        other => Err(format!("unknown action {other:?}")),
    };
    match outcome {
        Ok(event) => asset_state(state.node.assets(), &state.marks, minted, Some(event), None),
        Err(error) => asset_state(state.node.assets(), &state.marks, minted, None, Some(error)),
    }
}

/// Publishes an issuer-signed, sealed mark for one issued asset.
///
/// The image is sealed by the client (keyed by the asset id), so the node
/// stores ciphertext. The issuer's ML-DSA key signs the asset id and the hash
/// of that ciphertext; the verifying key travels with the record and must
/// hash to the descriptor's issuer commitment.
fn set_mark(state: &mut ServeState, request: &serde_json::Value) -> Result<String, String> {
    let asset = asset_field(request, "asset")?;
    let (symbol, policy) = state
        .node
        .assets()
        .get(&asset)
        .map(|entry| {
            (
                entry.descriptor.symbol.clone(),
                entry.descriptor.policy.clone(),
            )
        })
        .ok_or_else(|| format!("asset {} is not registered", hex::encode(asset)))?;
    let policy = policy.ok_or("only an issued asset can carry an official mark")?;
    let sealed = request["sealed"].as_str().ok_or("sealed is required")?;
    let sealed_bytes = hex::decode(sealed).map_err(|_| "sealed is not hex")?;
    if sealed_bytes.is_empty() {
        return Err("sealed is empty".into());
    }
    if sealed_bytes.len() > MAX_MARK_BYTES {
        return Err(format!("sealed is larger than {MAX_MARK_BYTES} bytes"));
    }
    let raw_key = request["issuer_key"].as_str().ok_or("issuer_key is required")?;
    let verifying_key = hex::decode(raw_key).map_err(|_| "issuer_key is not hex")?;
    if !policy.contains(&issuer_key(&verifying_key)) {
        return Err("issuer_key is not a member of this asset's policy".into());
    }
    let signature = request["signature"].as_str().ok_or("signature is required")?;
    let signature = hex::decode(signature).map_err(|_| "signature is not hex")?;
    if !dsa_verify(
        &verifying_key,
        &mark_message(&asset, &sealed_bytes),
        &signature,
    ) {
        return Err("the mark is not signed by the issuer".into());
    }
    state.marks.insert(
        asset,
        Mark {
            sealed: sealed.to_owned(),
            issuer_key: raw_key.to_owned(),
        },
    );
    Ok(format!("mint mark sealed for {symbol}"))
}

/// Renders the @handle directory as the Trade screen's JSON state.
fn directory_state(
    handles: &BTreeMap<String, HandleEntry>,
    entry: Option<&HandleEntry>,
    event: Option<String>,
    error: Option<String>,
) -> String {
    let list: Vec<serde_json::Value> = handles.values().map(handle_json).collect();
    serde_json::json!({
        "handles": list,
        "entry": entry.map(handle_json),
        "event": event.filter(|event| !event.is_empty()),
        "error": error,
    })
    .to_string()
}

fn handle_json(entry: &HandleEntry) -> serde_json::Value {
    serde_json::json!({
        "handle": entry.handle,
        "address": {
            "view_pk": hex::encode(&entry.view_pk),
            "spend_pk": hex::encode(&entry.spend_pk),
        },
        "verifying_key": hex::encode(&entry.verifying_key),
    })
}

/// Applies one directory action and returns the full directory state.
///
/// Registration is a signed claim, so a handle cannot be taken by someone
/// else's key and an address cannot be swapped under a claimed name. The
/// directory is node state, not chain state: it is journaled beside the
/// sandbox engines and rebuilt on restart, with no consensus change.
pub fn handle_directory(state: &mut ServeState, body: &str, replay: bool) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => {
            return directory_state(&state.handles, None, None, Some(error.to_string()));
        }
    };
    let action = request["action"].as_str().unwrap_or_default();
    // `register` is the only mutating action and it is deterministic, so it is
    // journaled before it runs and a replay reproduces it exactly. Nothing
    // else is journaled: `status` and `lookup` are polls, and `reset` is not a
    // public action at all. In particular no request can write a record that a
    // replay would treat as a privileged wipe: a replay must never do more
    // than the live request did.
    if !replay && action == "register" {
        if let Err(error) = state.record("directory", body) {
            return directory_state(&state.handles, None, None, Some(error));
        }
    }
    let mut entry = None;
    let outcome: Result<String, String> = match action {
        "status" => Ok(String::new()),
        "lookup" => lookup_handle(state, &request, &mut entry),
        "register" => register_handle(state, &request, &mut entry),
        // Clearing every claimed handle has no public action: a stranger must
        // not be able to erase the directory, live or through the journal.
        "reset" => Err("\"reset\" is not a public action".into()),
        other => Err(format!("unknown action {other:?}")),
    };
    match outcome {
        Ok(event) => directory_state(&state.handles, entry.as_ref(), Some(event), None),
        Err(error) => directory_state(&state.handles, entry.as_ref(), None, Some(error)),
    }
}

/// The longest key or signature the directory will even attempt to verify.
const MAX_CLAIM_FIELD: usize = 8 * 1024;

fn register_handle(
    state: &mut ServeState,
    request: &serde_json::Value,
    entry: &mut Option<HandleEntry>,
) -> Result<String, String> {
    let raw = request["handle"].as_str().ok_or("handle is required")?;
    let handle = normalize_handle(raw).ok_or(
        "a handle is 3-20 characters: a letter first, then letters, digits or _",
    )?;
    let view_pk = hex::decode(request["address"]["view_pk"].as_str().unwrap_or_default())
        .map_err(|_| "address.view_pk is not hex")?;
    let spend_pk = hex::decode(request["address"]["spend_pk"].as_str().unwrap_or_default())
        .map_err(|_| "address.spend_pk is not hex")?;
    let key_len = MlKem768Kem.public_key_len();
    if view_pk.len() != key_len || spend_pk.len() != key_len {
        return Err(format!("address keys must be {key_len} bytes each"));
    }
    let verifying_key = hex::decode(
        request["verifying_key"]
            .as_str()
            .ok_or("verifying_key is required")?,
    )
    .map_err(|_| "verifying_key is not hex")?;
    let signature = hex::decode(
        request["signature"]
            .as_str()
            .ok_or("signature is required")?,
    )
    .map_err(|_| "signature is not hex")?;
    if verifying_key.is_empty()
        || signature.is_empty()
        || verifying_key.len() > MAX_CLAIM_FIELD
        || signature.len() > MAX_CLAIM_FIELD
    {
        return Err("verifying_key and signature must be non-empty and bounded".into());
    }
    if !dsa_verify(
        &verifying_key,
        &handle_claim_message(&handle, &view_pk, &spend_pk),
        &signature,
    ) {
        return Err("the handle claim is not signed by its key".into());
    }
	    if let Some(existing) = state.handles.get(&handle) {
	        if existing.verifying_key != verifying_key {
	            return Err(format!("@{handle} is already claimed by another key"));
	        }
	        // Same key, different address: a handle names one wallet for good.
	        // Rebinding it would silently redirect everyone who trusts the name.
	        if existing.view_pk != view_pk || existing.spend_pk != spend_pk {
	            return Err(format!("@{handle} cannot be moved to another address"));
	        }
	    } else if state.handles.len() >= MAX_HANDLES {
        return Err(format!("the directory is full ({MAX_HANDLES} handles)"));
    }
    let claimed = HandleEntry {
        handle: handle.clone(),
        view_pk,
        spend_pk,
        verifying_key,
    };
    state.handles.insert(handle.clone(), claimed.clone());
    *entry = Some(claimed);
    Ok(format!("@{handle} is yours"))
}

fn lookup_handle(
    state: &ServeState,
    request: &serde_json::Value,
    entry: &mut Option<HandleEntry>,
) -> Result<String, String> {
    let raw = request["handle"].as_str().ok_or("handle is required")?;
    let handle = normalize_handle(raw).ok_or(
        "a handle is 3-20 characters: a letter first, then letters, digits or _",
    )?;
    *entry = state.handles.get(&handle).cloned();
    Ok(match entry {
        Some(found) => format!("@{} found", found.handle),
        None => format!("no one has claimed @{handle}"),
    })
}

fn register_asset(state: &mut ServeState, request: &serde_json::Value) -> Result<String, String> {
    let name = request["name"].as_str().ok_or("name is required")?;
    let symbol = request["symbol"].as_str().ok_or("symbol is required")?;
    let decimals = request["decimals"].as_u64().ok_or("decimals is required")?;
    let decimals = u8::try_from(decimals).map_err(|_| "decimals must fit in a byte")?;
    // A single `issuer` is the one-key shorthand; `policy` names every member
    // and an optional `threshold` (never below the quorum) raises the bar.
    let keys = match request["policy"].as_array() {
        Some(list) => list
            .iter()
            .map(|value| {
                let raw = value.as_str().ok_or("policy entries must be hex strings")?;
                let bytes = hex::decode(raw).map_err(|_| "policy entry is not hex")?;
                <[u8; 32]>::try_from(bytes.as_slice())
                    .map_err(|_| "policy entry must be 32 bytes".to_owned())
            })
            .collect::<Result<Vec<_>, String>>()?,
        None => match request["issuer"].as_str() {
            Some(raw) if !raw.is_empty() => {
                let bytes = hex::decode(raw).map_err(|_| "issuer is not hex")?;
                vec![<[u8; 32]>::try_from(bytes.as_slice())
                    .map_err(|_| "issuer must be 32 bytes")?]
            }
            _ => Vec::new(),
        },
    };
    let mut descriptor = if keys.is_empty() {
        Descriptor::new(name, symbol, decimals)
    } else {
        let policy = match request["threshold"].as_u64() {
            Some(threshold) => {
                let threshold = usize::try_from(threshold).map_err(|_| "threshold is too large")?;
                Policy::with_threshold(keys, threshold)
            }
            None => Policy::new(keys),
        }
        .map_err(|error| error.to_string())?;
        Descriptor::issued_by(name, symbol, decimals, policy)
    }
    .map_err(|error| error.to_string())?;
    if let Some(raw) = request["cap"].as_str() {
        let cap = raw.parse::<u128>().map_err(|_| "cap must be a u128 decimal string")?;
        descriptor = descriptor.with_cap(cap);
    }
    if let Some(raw) = request["mint_limit"].as_str() {
        let limit = raw.parse::<u64>().map_err(|_| "mint_limit must be a u64 decimal string")?;
        descriptor = descriptor
            .with_rule(IssuanceRule::PerMint { limit })
            .map_err(|error| error.to_string())?;
    }
    let id = state
        .node
        .assets_mut()
        .register(descriptor)
        .map_err(|error| error.to_string())?;
    Ok(format!("registered {symbol} · {}", hex::encode(id)))
}

/// Reads the signing seeds from a mint request: `issuer_seed` (one) or
/// `issuer_seeds` (many, for a policy that needs more than one signer).
fn issuer_seeds(request: &serde_json::Value) -> Result<Vec<[u8; 32]>, String> {
    let mut seeds = Vec::new();
    if let Some(raw) = request["issuer_seed"].as_str() {
        seeds.push(issuer_seed_from_hex(raw)?);
    }
    if let Some(list) = request["issuer_seeds"].as_array() {
        for value in list {
            let raw = value
                .as_str()
                .ok_or("issuer_seeds entries must be hex strings")?;
            seeds.push(issuer_seed_from_hex(raw)?);
        }
    }
    if seeds.is_empty() {
        return Err("issuer_seed is required to mint an issued asset".into());
    }
    Ok(seeds)
}

fn issuer_seed_from_hex(raw: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(raw).map_err(|_| "issuer_seed is not hex")?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| "issuer_seed must be 32 bytes".to_owned())
}

/// Ends an asset's mint for good by carrying the issuer's renunciation in a
/// block. The record is signed in the page; the node only checks that it names
/// the asset it is applied to and lets the registry verify the signature.
fn renounce_asset(state: &mut ServeState, request: &serde_json::Value) -> Result<String, String> {
    let asset = asset_field(request, "asset")?;
    let raw = request["renounce"].as_str().ok_or("renounce is required")?;
    let record = hex::decode(raw).map_err(|_| "renounce is not hex")?;
    let renounce = Renounce::decode(&record).map_err(|error| error.to_string())?;
    if renounce.asset != asset {
        return Err("the renunciation names a different asset".into());
    }
    let symbol = state
        .node
        .assets()
        .get(&asset)
        .map(|entry| entry.descriptor.symbol.clone())
        .ok_or_else(|| format!("asset {} is not registered", hex::encode(asset)))?;
    if state
        .node
        .assets()
        .get(&asset)
        .is_some_and(|entry| entry.renounced)
    {
        return Err(format!("{symbol} is already renounced"));
    }
    let block = match state.node.handle(Request::Draft {
        notes: Vec::new(),
        nullifiers: Vec::new(),
        mints: Vec::new(),
        renounces: vec![raw.to_owned()],
            amm: Vec::new(),
    }) {
        Response::Drafted { block, .. } => block,
        Response::Error(error) => return Err(error.message),
        other => return Err(format!("unexpected draft answer: {other:?}")),
    };
    match state.node.handle(Request::Submit { block }) {
        Response::Submitted { block_id } => Ok(format!(
            "{symbol} is renounced: its supply is fixed · block {}",
            &block_id[..12.min(block_id.len())]
        )),
        Response::Error(error) => Err(error.message),
        other => Err(format!("unexpected submit answer: {other:?}")),
    }
}

fn mint_asset(
    state: &mut ServeState,
    request: &serde_json::Value,
    body: &str,
    replay: bool,
    minted: &mut Option<serde_json::Value>,
) -> Result<String, String> {
    let asset = match request["asset"].as_str().unwrap_or("native") {
        "native" => NATIVE_ASSET,
        raw => {
            let bytes = hex::decode(raw).map_err(|_| "asset is not hex")?;
            AssetId::try_from(bytes.as_slice()).map_err(|_| "asset must be 32 bytes")?
        }
    };
    let amount = request["amount"]
        .as_str()
        .ok_or("amount must be a decimal string")?
        .parse::<u64>()
        .map_err(|_| "amount must be a u64 decimal string")?;
    let descriptor = state
        .node
        .assets()
        .get(&asset)
        .map(|asset| asset.descriptor.clone())
        .ok_or_else(|| format!("asset {} is not registered", hex::encode(asset)))?;
    let issuable = descriptor.policy.is_some();
    let symbol = descriptor.symbol.clone();

    // An issued asset's total is chain state: the block carries the signed
    // authorisation, so a journal replay must not count it a second time.
    // Only the native faucet total is journaled.
    if replay {
        if issuable {
            return Ok(format!("mint of {amount} {symbol} is chain state"));
        }
        let total = state
            .node
            .assets_mut()
            .mint(asset, amount)
            .map_err(|error| error.to_string())?;
        return Ok(format!("replayed mint of {amount} {symbol} · total {total}"));
    }

    let view_pk = hex::decode(request["address"]["view_pk"].as_str().unwrap_or_default())
        .map_err(|_| "address.view_pk is not hex")?;
    let spend_pk = hex::decode(request["address"]["spend_pk"].as_str().unwrap_or_default())
        .map_err(|_| "address.spend_pk is not hex")?;
    let address = Address { view_pk, spend_pk };

    let mut rho = [0u8; 32];
    getrandom::fill(&mut rho).map_err(|_| "the OS random number generator failed")?;
    // The counter crosses JSON as a JavaScript number on its way to the
    // portal, so it stays inside the exactly-representable range. It is a
    // domain separator, not a secret: the KEM secrets are fresh per note.
    let mut counter = [0u8; 4];
    getrandom::fill(&mut counter).map_err(|_| "the OS random number generator failed")?;
    let plaintext = NotePlaintext {
        amount,
        rho,
        asset,
    };
    let (sealed, keys) = seal(
        &MlKem768Kem,
        &Blake3Hasher,
        &address,
        u64::from(u32::from_le_bytes(counter)),
        &plaintext,
    )
    .map_err(|error| error.to_string())?;
    let commitment = plaintext
        .to_note(&keys, &Blake3Hasher)
        .commitment(&Blake3Hasher);

    // An issued asset is minted by a signed record that the node verifies and
    // the chain keeps; the native unit is a devnet faucet with a journaled
    // total and no issuance record.
    let (mints, faucet) = if issuable {
        let seeds = issuer_seeds(request)?;
        let final_mint = request["final"].as_bool().unwrap_or(false);
        let mint = Mint::authorize_with(&seeds, descriptor, amount, commitment, final_mint);
        // The sandbox applies the same rule the node does, so a bad approval
        // is a clear error here rather than a rejected block later.
        mint.approvals_valid().map_err(|error| error.to_string())?;
        (vec![hex::encode(mint.encode())], None)
    } else {
        let mut registry = state.node.assets().clone();
        registry.mint(asset, amount).map_err(|error| error.to_string())?;
        (Vec::new(), Some(registry))
    };

    let block = match state.node.handle(Request::Draft {
        notes: vec![hex::encode(commitment)],
        nullifiers: Vec::new(),
        mints,
        renounces: Vec::new(),
        amm: Vec::new(),
    }) {
        Response::Drafted { block, .. } => block,
        Response::Error(error) => return Err(error.message),
        other => return Err(format!("unexpected draft answer: {other:?}")),
    };
    match state.node.handle(Request::Submit { block }) {
        Response::Submitted { block_id } => {
            *minted = Some(serde_json::json!({
                "asset": hex::encode(asset),
                "amount": amount.to_string(),
                "commitment": hex::encode(commitment),
                "envelope": {
                    "view_ct": hex::encode(&sealed.envelope.view_ct),
                    "spend_ct": hex::encode(&sealed.envelope.spend_ct),
                    "counter": sealed.envelope.counter,
                },
                "payload": hex::encode(&sealed.payload),
            }));
            if let Some(registry) = faucet {
                *state.node.assets_mut() = registry;
            }
            let total = state.node.assets().get(&asset).map_or(0, |asset| asset.minted);
            let event = format!(
                "minted {amount} {symbol} · total {total} · note {} · block {}",
                &hex::encode(commitment)[..12],
                &block_id[..12.min(block_id.len())]
            );
            if issuable {
                // The chain is the record; there is nothing to journal.
                return Ok(event);
            }
            // The note is on chain now, so the mint stands even if the
            // journal write fails; the warning makes the durability gap
            // visible instead of pretending the mint did not happen.
            match state.record("asset", body) {
                Ok(()) => Ok(event),
                Err(error) => Ok(format!("{event} · warning: {error}")),
            }
        }
        Response::Error(error) => Err(error.message),
        other => Err(format!("unexpected submit answer: {other:?}")),
    }
}

/// Posts one JSON request to a peer's `/rpc` and returns the decoded answer.
///
/// One connection per call keeps the client dependency-free: a peer is a plain
/// HTTP/1.1 node (`Connection: close`), and every sync request is idempotent.
fn peer_rpc(peer: &str, request: &str) -> Result<serde_json::Value, String> {
    let rest = peer
        .strip_prefix("http://")
        .ok_or_else(|| format!("peer {peer:?} is not an http:// URL"))?
        .trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>()
                .map_err(|_| format!("peer {peer:?} has an invalid port"))?,
        ),
        None => (rest, 80),
    };
    let addr = format!("{host}:{port}");
    let mut stream =
        TcpStream::connect(&addr).map_err(|error| format!("connect {addr}: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| error.to_string())?;
    let head = format!(
        "POST /rpc HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        request.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(request.as_bytes()))
        .map_err(|error| format!("write {addr}: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("read {addr}: {error}"))?;
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("peer {addr} sent no response body"))?;
    if !head.starts_with("HTTP/1.1 200") {
        return Err(format!(
            "peer {addr} answered {}",
            head.lines().next().unwrap_or_default()
        ));
    }
    serde_json::from_str(body).map_err(|error| format!("peer {addr} sent malformed JSON: {error}"))
}

/// One follower pass against one peer: copies every block above the local tip.
///
/// This is the devnet's linear sync, not the fork-aware sequencer in
/// `drypt-consensus`: a peer is trusted to be ahead, and each block is applied
/// by the node exactly as a submitted block is, so a bad one is rejected and
/// changes nothing.
fn sync_once(peer: &str, state: &Mutex<ServeState>) -> Result<u64, String> {
    let status = peer_rpc(peer, "{\"method\":\"status\"}")?;
    let peer_height = status["status"]["height"]
        .as_u64()
        .ok_or_else(|| format!("peer {peer} status has no height"))?;
    // One lock per batch instead of one per block: fetch the range first,
    // then submit it under a single guard.
    const BATCH: u64 = 32;
    let mut synced = 0;
    loop {
        let local = state
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?
            .node
            .ledger()
            .header()
            .height;
        if local >= peer_height {
            return Ok(synced);
        }
        let mut batch = Vec::new();
        for height in local + 1..=(local + BATCH).min(peer_height) {
            let view = peer_rpc(
                peer,
                &format!("{{\"method\":\"block\",\"params\":{{\"height\":{height}}}}}"),
            )?;
            let encoded = view["block"]["encoded"]
                .as_str()
                .ok_or_else(|| format!("peer {peer} has no block at height {height}"))?;
            batch.push((height, encoded.to_owned()));
        }
        let mut guard = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
        for (height, encoded) in batch {
            let submit = format!(
                "{{\"method\":\"submit\",\"params\":{{\"block\":\"{encoded}\"}}}}"
            );
            let answer: serde_json::Value =
                serde_json::from_str(&guard.node.handle_json(&submit))
                    .map_err(|error| error.to_string())?;
            if let Some(error) = answer.get("error") {
                return Err(format!(
                    "block {height} rejected: {}",
                    error["message"].as_str().unwrap_or("unknown error")
                ));
            }
            synced += 1;
        }
    }
}

/// Follows peers in the background: one pass per peer per tick. An error is
/// reported only when it changes, so a down peer does not spam the log.
fn spawn_peer_sync(peers: Vec<String>, state: Arc<Mutex<ServeState>>) {
    std::thread::spawn(move || {
        let mut last_error: Vec<Option<String>> = vec![None; peers.len()];
        loop {
            for (index, peer) in peers.iter().enumerate() {
                match sync_once(peer, &state) {
                    Ok(0) => last_error[index] = None,
                    Ok(count) => {
                        last_error[index] = None;
                        println!("drypt · synced {count} block(s) from {peer}");
                    }
                    Err(error) => {
                        if last_error[index].as_deref() != Some(error.as_str()) {
                            eprintln!("drypt · sync {peer}: {error}");
                            last_error[index] = Some(error);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Serves the drypt-rpc contract over HTTP until the process is stopped.
///
/// With a data directory the node's chain and the sandbox engines are
/// replayed at boot, and every accepted block or sandbox action is written
/// durably before the client hears about it.
fn run_serve(options: ServeOptions) -> Result<(), String> {
    let ServeOptions {
        addr,
        data_dir,
        peers,
        chain,
        producers,
        producer_seed,
        genesis_digest,
        p2p,
        seeds,
        cors_origins,
        price_policy,
        price_max_age_ms,
        price_max_spread_bps,
    } = options;
    let addr = addr.as_str();
    let chain_id = network_id(&Blake3Hasher, &chain);
    let listener = TcpListener::bind(addr).map_err(|error| format!("bind {addr}: {error}"))?;
    let local = listener.local_addr().map_err(|error| error.to_string())?;
    let token = std::env::var("DRYPT_SERVE_TOKEN")
        .ok()
        .filter(|token| !token.is_empty());
    check_exposure(local, token.as_deref())?;
    println!("drypt · serving the node contract on http://{local}/rpc");
    println!("  POST /rpc     the drypt-rpc JSON contract");
    println!("  POST /vault   the stable unit sandbox");
    println!("  POST /amm     the ownerless pool sandbox");
    println!("  POST /staking the stake sandbox");
    println!("  POST /asset   the fungible asset sandbox");
    println!("  POST /directory  the signed @handle directory");
    println!("  GET  /health  liveness, protocol version and chain id");
    println!("  network       {chain} · {}", hex::encode(chain_id));
    if let Some(dir) = &data_dir {
        println!("  data          {} (chain and sandboxes survive restarts)", dir.display());
    } else {
        println!("  data          in memory only (pass --data-dir PATH to persist)");
    }
    if token.is_some() {
        println!("  auth          bearer token required (DRYPT_SERVE_TOKEN is set)");
    }
    if !peers.is_empty() {
        println!("  peers         following {}", peers.join(", "));
    }
    let state = Arc::new(Mutex::new(serve_state_on(
        data_dir.as_deref(),
        token,
        chain_id,
        &producers,
        producer_seed.as_deref(),
        genesis_digest.as_deref(),
    )?));
    if let Ok(state) = state.lock() {
        println!("  genesis       {}", hex::encode(state.node.genesis_digest()));
    }
    if !cors_origins.is_empty() {
        state
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?
            .cors_origins = cors_origins;
    }
    if !price_policy.is_empty() {
        let quorum = feeder_quorum(&price_policy, price_max_age_ms, price_max_spread_bps)?;
        println!(
            "  prices        signed by a {}-of-{} feeder policy (max age {} ms, spread {} bps)",
            quorum.policy().threshold(),
            quorum.policy().keys().len(),
            price_max_age_ms,
            price_max_spread_bps
        );
        state
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?
            .price_quorum = Some(quorum);
    }
    // The peer listener is optional; the book persists beside the chain and is
    // seeded from DNS names, so a network needs no hard-coded addresses.
    let peer_listener = match &p2p {
        Some(addr) => {
            Some(TcpListener::bind(addr).map_err(|error| format!("bind p2p {addr}: {error}"))?)
        }
        None => None,
    };
    let book_path = data_dir.as_ref().map(|dir| dir.join(p2p::PEERS_FILE));
    let mut book = p2p::PeerBook::open(book_path);
    for seed in &seeds {
        let addresses = seed
            .to_socket_addrs()
            .map_err(|error| format!("resolve seed {seed:?}: {error}"))?;
        let mut any = false;
        for address in addresses {
            any = true;
            book.add(address)?;
        }
        if !any {
            return Err(format!("seed {seed:?} resolved to no addresses"));
        }
    }
    if let Some(peer_listener) = &peer_listener {
        let local = peer_listener
            .local_addr()
            .map_err(|error| error.to_string())?;
        println!(
            "  p2p           {local} · {} known peer(s)",
            book.list().len()
        );
    }
    p2p::spawn(
        peer_listener,
        Arc::clone(&state),
        Arc::new(Mutex::new(book)),
    );
    if !peers.is_empty() {
        spawn_peer_sync(peers, Arc::clone(&state));
    }
    let connections = Connections::default();
    for incoming in listener.incoming() {
        let mut stream = incoming.map_err(|error| error.to_string())?;
        let Some(slot) = connections.enter() else {
            let _ = respond(
                &mut stream,
                None,
                "503 Service Unavailable",
                "text/plain",
                "too many connections",
            );
            continue;
        };
        let state = Arc::clone(&state);
        std::thread::spawn(move || {
            let _slot = slot;
            if let Err(error) = handle_connection(stream, state) {
                eprintln!("drypt: connection: {error}");
            }
        });
    }
    Ok(())
}

/// Builds the served state: the node (durable with a data dir) plus the two
/// sandbox engines, replayed from their journal when one exists.
fn serve_state(data_dir: Option<&Path>, token: Option<String>) -> Result<ServeState, String> {
    serve_state_on(
        data_dir,
        token,
        network_id(&Blake3Hasher, "devnet"),
        &[],
        None,
        None,
    )
}

/// Opens the node's state on the network `chain_id` names, then applies the
/// network's production policy to the whole stored chain.
fn serve_state_on(
    data_dir: Option<&Path>,
    token: Option<String>,
    chain_id: [u8; 32],
    producers: &[String],
    producer_seed: Option<&str>,
    genesis_digest: Option<&str>,
) -> Result<ServeState, String> {
    let node = match data_dir {
        Some(dir) => RpcNode::open_with_chain(dir, chain_id).map_err(|error| error.to_string())?,
        None => RpcNode::new_with_chain(chain_id),
    };
    let mut node = node;
    let mut keys = Vec::with_capacity(producers.len());
    for raw in producers {
        keys.push(hex::decode(raw).map_err(|_| format!("--producer {raw:?} is not hex"))?);
    }
    node.set_producers(keys);
    if let Some(raw) = producer_seed {
        let seed: [u8; 32] = hex::decode(raw)
            .map_err(|_| "--producer-seed is not hex".to_owned())?
            .as_slice()
            .try_into()
            .map_err(|_| "--producer-seed must be 32 bytes".to_owned())?;
        node.set_producer_seed(Some(seed));
    }
    node.verify_producers()?;
    if let Some(raw) = genesis_digest {
        let expected: [u8; 32] = hex::decode(raw)
            .map_err(|_| "--genesis-digest is not hex".to_owned())?
            .as_slice()
            .try_into()
            .map_err(|_| "--genesis-digest must be 32 bytes".to_owned())?;
        node.check_genesis(expected)?;
    }
    let engine = StableEngine::new(Params::default()).map_err(|error| error.to_string())?;
    let (actions, journal) = match data_dir {
        Some(dir) => {
            let (actions, journal) = Journal::open(dir)?;
            (actions, Some(journal))
        }
        None => (Vec::new(), None),
    };
    let mut state = ServeState {
        node,
        engine,
        amm: Pools::new(),
        staking: StakeSandbox::default(),
        price: WAD,
        token,
        journal,
        marks: BTreeMap::new(),
        handles: BTreeMap::new(),
        cors_origins: Vec::new(),
        price_quorum: None,
        price_proof: None,
    };
    for (route, body) in &actions {
        match route.as_str() {
            "vault" => {
                handle_vault(&mut state, body);
            }
            "amm" => {
                handle_amm(&mut state, body);
            }
            "staking" => {
                handle_staking(&mut state, body);
            }
            "asset" => {
                handle_asset(&mut state, body, true);
            }
            "directory" => {
                handle_directory(&mut state, body, true);
            }
            other => return Err(format!("sandbox journal has unknown route {other:?}")),
        }
    }
    Ok(state)
}

/// Reads one request-head line, never buffering more than `limit` bytes.
///
/// A plain `read_line` would grow without bound while a client streams bytes
/// with no newline, so the head budget is enforced while reading, not after.
/// Returns how many bytes were read.
fn read_head_line(
    reader: &mut BufReader<TcpStream>,
    line: &mut String,
    limit: usize,
) -> Result<usize, String> {
    let mut bytes = Vec::new();
    let read = (&mut *reader)
        .take(limit as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|error| error.to_string())?;
    *line = String::from_utf8(bytes).map_err(|_| "request head is not utf-8".to_owned())?;
    Ok(read)
}

/// Most connections served at once: past this a new one is refused instead
/// of growing a thread per peer.
const MAX_CONNECTIONS: usize = 128;

/// Counts live connections so a flood cannot spawn unbounded threads.
#[derive(Clone, Default)]
struct Connections(Arc<AtomicUsize>);

impl Connections {
    /// Takes a slot, or `None` when the node is already at capacity.
    fn enter(&self) -> Option<ConnectionSlot> {
        if self.0.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            self.0.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(ConnectionSlot(Arc::clone(&self.0)))
    }
}

/// One connection's slot; released when the connection ends.
struct ConnectionSlot(Arc<AtomicUsize>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Reads one HTTP/1.1 request, answers it, then closes the connection.
fn handle_connection(stream: TcpStream, state: Arc<Mutex<ServeState>>) -> Result<(), String> {
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);

    let mut request_line = String::new();
    let mut head_bytes = read_head_line(&mut reader, &mut request_line, MAX_HEAD)?;
    if head_bytes == MAX_HEAD && !request_line.ends_with('\n') {
        return respond(
            reader.get_mut(),
            None,
            "431 Request Header Fields Too Large",
            "text/plain",
            "request head too large",
        );
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();

    let mut content_length = 0usize;
    let mut authorization: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut host: Option<String> = None;
    let mut content_type: Option<String> = None;
    loop {
        let remaining = MAX_HEAD - head_bytes.min(MAX_HEAD);
        if remaining == 0 {
            return respond(
                reader.get_mut(),
                None,
                "431 Request Header Fields Too Large",
                "text/plain",
                "request head too large",
            );
        }
        let mut line = String::new();
        let read = read_head_line(&mut reader, &mut line, remaining)?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        head_bytes += read;
        if read == remaining && !line.ends_with('\n') {
            return respond(
                reader.get_mut(),
                None,
                "431 Request Header Fields Too Large",
                "text/plain",
                "request head too large",
            );
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("authorization") {
                authorization = Some(value.trim().to_owned());
            }
            if name.eq_ignore_ascii_case("origin") {
                origin = Some(value.trim().to_owned());
            }
            if name.eq_ignore_ascii_case("host") {
                host = Some(value.trim().to_owned());
            }
            if name.eq_ignore_ascii_case("content-type") {
                content_type = Some(value.trim().to_owned());
            }
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value
                    .trim()
                    .parse()
                    .map_err(|_| "invalid content-length".to_owned())?;
            }
        }
    }
    // Only the portal's own origins (and any the operator configured) are
    // echoed; a foreign origin gets no CORS grant, and its preflight is
    // refused below.
    let cors_origins = state
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .cors_origins
        .clone();
    let cors = allowed_origin(origin.as_deref(), &cors_origins).map(str::to_owned);

    // A browser page the node does not answer to must not mutate a token-less
    // loopback node, even with a "simple" request that skips the preflight.
    // A same-origin POST (the one-origin deploy behind Caddy) has no
    // `--cors-origin` entry, so a matching Host counts as allowed too.
    if method != "OPTIONS" {
        if let Some(origin) = origin.as_deref() {
            if cors.is_none() && !same_origin(origin, host.as_deref()) {
                return respond(
                    reader.get_mut(),
                    None,
                    "403 Forbidden",
                    "text/plain",
                    "origin not allowed",
                );
            }
        }
    }
    // The API is JSON only: a cross-site HTML form or `text/plain` fetch is
    // exactly what a browser can send without a preflight, and it never names
    // `application/json`. A client that sends no Content-Type at all (curl,
    // the shell's own probes) is left alone.
    if method == "POST" {
        if let Some(content_type) = content_type.as_deref() {
            let media_type = content_type.split(';').next().unwrap_or("").trim();
            if !media_type.eq_ignore_ascii_case("application/json") {
                return respond(
                    reader.get_mut(),
                    cors.as_deref(),
                    "415 Unsupported Media Type",
                    "text/plain",
                    "content-type must be application/json",
                );
            }
        }
    }

    let protected = matches!(
        (method.as_str(), path.as_str()),
        ("POST", "/rpc")
            | ("POST", "/vault")
            | ("POST", "/amm")
            | ("POST", "/staking")
            | ("POST", "/asset")
            | ("POST", "/directory")
    );
    if protected {
        let authorized = {
            let state = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
            state.authorized(authorization.as_deref())
        };
        if !authorized {
            return respond(
                reader.get_mut(),
                cors.as_deref(),
                "401 Unauthorized",
                "text/plain",
                "unauthorized",
            );
        }
    }
    // The body is read only once the request is authorized: an unauthenticated
    // client must not be able to make the node buffer a megabyte per connection.
    if content_length > MAX_BODY {
        return respond(
            reader.get_mut(),
            None,
            "413 Payload Too Large",
            "text/plain",
            "request body too large",
        );
    }
    let mut body = vec![0u8; content_length];
    reader
        .read_exact(&mut body)
        .map_err(|error| error.to_string())?;
    let body = String::from_utf8(body).map_err(|_| "request body is not utf-8".to_owned())?;

    match (method.as_str(), path.as_str()) {
        ("OPTIONS", _) => {
            if origin.is_some() && cors.is_none() {
                respond(
                    reader.get_mut(),
                    None,
                    "403 Forbidden",
                    "text/plain",
                    "origin not allowed",
                )
            } else {
                respond(
                    reader.get_mut(),
                    cors.as_deref(),
                    "204 No Content",
                    "text/plain",
                    "",
                )
            }
        }
        ("GET", "/health") => {
            let (chain, height, last_block_at) = match state.lock() {
                Ok(state) => (
                    hex::encode(state.node.ledger().chain_id()),
                    state.node.height(),
                    state.node.tip_observed_at(),
                ),
                Err(_) => ("unavailable".to_owned(), 0, None),
            };
            // The height and the tip's arrival time make a monitor able to
            // tell "alive" from "answering but stalled": the chain has no
            // heartbeat block, so a quiet mempool is a flat height by design.
            let last_block_at = last_block_at
                .map(|at| at.to_string())
                .unwrap_or_else(|| "null".to_owned());
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &format!(
                    "{{\"status\":\"ok\",\"protocol\":\"{PROTOCOL_VERSION}\",\"api\":{API_LEVEL},\"chain_id\":\"{chain}\",\"height\":{height},\"last_block_at\":{last_block_at}}}"
                ),
            )
        }
        ("POST", "/rpc") => {
            let response = {
                let mut state = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
                state.node.handle_json(&body)
            };
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        ("POST", "/vault") => {
            let response = journaled(
                &state,
                "vault",
                &body,
                handle_vault,
                |state, error| {
                    vault_state(
                        &state.engine,
                        state.price,
                        state.price_proof.as_ref(),
                        None,
                        Some(error),
                    )
                },
            )?;
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        ("POST", "/amm") => {
            let response = journaled(&state, "amm", &body, handle_amm, |state, error| {
                amm_state(&state.amm, None, None, Some(error))
            })?;
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        ("POST", "/staking") => {
            let response = journaled(
                &state,
                "staking",
                &body,
                handle_staking,
                |state, error| staking_state(&state.staking, NATIVE_ASSET, Some(error), None),
            )?;
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        ("POST", "/asset") => {
            let response = {
                let mut state = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
                handle_asset(&mut state, &body, false)
            };
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        ("POST", "/directory") => {
            let response = {
                let mut state = state.lock().map_err(|_| "state lock poisoned".to_owned())?;
                handle_directory(&mut state, &body, false)
            };
            respond(
                reader.get_mut(),
                cors.as_deref(),
                "200 OK",
                "application/json",
                &response,
            )
        }
        _ => respond(
            reader.get_mut(),
            cors.as_deref(),
            "404 Not Found",
            "text/plain",
            "not found",
        ),
    }
}

/// Writes one response, echoing an allowed origin (never `*`), then closes.
fn respond(
    stream: &mut TcpStream,
    origin: Option<&str>,
    status: &str,
    content_type: &str,
    body: &str,
) -> Result<(), String> {
    let cors = match origin {
        Some(origin) => format!(
            "Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\nAccess-Control-Allow-Headers: content-type, authorization\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n"
        ),
        None => "Vary: Origin\r\n".to_owned(),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{cors}Connection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .map_err(|error| error.to_string())?;
    stream
        .write_all(body.as_bytes())
        .map_err(|error| error.to_string())
}

/// Measures the primitives behind the protocol. Timings are per operation on
/// this machine; sizes are exact and do not depend on the host. Run it with
/// `--release` for numbers worth quoting.
fn run_bench() -> Result<(), String> {
    let hasher = Blake3Hasher;
    let kem = MlKem768Kem;

    section("00 · environment");
    row(
        "platform",
        format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    row(
        "profile",
        if cfg!(debug_assertions) {
            "debug · timings are pessimistic, use --release"
        } else {
            "release"
        },
    );

    section("01 · ML-DSA-65 sign / verify");
    let identity = [7u8; 32];
    let verifying_key = dsa_verifying_key(&identity);
    let signature = dsa_sign(&identity, b"drypt bench");
    let sign = per_op(50, || dsa_sign(&identity, b"drypt bench"));
    let verify = per_op(200, || {
        dsa_verify(&verifying_key, b"drypt bench", &signature)
    });
    row(
        "verifying key",
        format!("{} B", count(verifying_key.len() as u128)),
    );
    row("signature", format!("{} B", count(signature.len() as u128)));
    row("sign", micros(sign));
    row("verify", micros(verify));

    section("02 · ML-KEM-768 encaps / decaps");
    let keypair = kem_keypair(&[9u8; 64]);
    let (ciphertext, _) = kem.encapsulate(&keypair.public_key).expect("encapsulate");
    let encapsulate = per_op(100, || {
        kem.encapsulate(&keypair.public_key).expect("encapsulate")
    });
    let decapsulate = per_op(100, || {
        kem.decapsulate(&keypair.seed[..], &ciphertext)
            .expect("decapsulate")
    });
    row(
        "public key",
        format!("{} B", count(keypair.public_key.len() as u128)),
    );
    row(
        "ciphertext",
        format!("{} B", count(ciphertext.len() as u128)),
    );
    row("encapsulate", micros(encapsulate));
    row("decapsulate", micros(decapsulate));

    section("03 · BLAKE3");
    let payload = [0x5au8; 1024];
    let hash = per_op(10_000, || hash_parts(b"drypt/bench/v0", &[&payload]));
    row("1 KiB hash", micros(hash));
    row(
        "throughput",
        format!("{:.1} MiB/s", 1.0 / hash.as_secs_f64() / 1024.0),
    );

    section("04 · ledger inclusion proof");
    const LEAVES: u64 = 100_000;
    let mut mmr = Mmr::new();
    for leaf in 0..LEAVES {
        mmr.append(&hasher, &leaf.to_le_bytes());
    }
    let root = mmr.root(&hasher);
    // Leaf 0 lives in the largest peak: the deepest path, so the worst case.
    let index = 0u64;
    let leaf = index.to_le_bytes();
    let proof = mmr.prove(index).expect("proof for a live leaf");
    let proof_bytes = 8 + 8 + 32 * (proof.siblings.len() + proof.peaks.len());
    let verify = per_op(500, || verify_inclusion(&hasher, root, &leaf, &proof));
    row("leaves", count(LEAVES as u128));
    row(
        "proof",
        format!(
            "{} B · {} siblings · {} peaks (worst case)",
            count(proof_bytes as u128),
            proof.siblings.len(),
            proof.peaks.len()
        ),
    );
    row("verify", micros(verify));

    section("05 · commit-reveal beacon");
    const PEERS: u8 = 128;
    let round = per_op(50, || {
        let mut beacon = Beacon::new(11);
        for peer in 0..PEERS {
            beacon
                .accept_commit([peer; 32], beacon_commitment(11, &[peer]))
                .expect("unique commit per peer");
        }
        for peer in 0..PEERS {
            beacon.reveal([peer; 32], &[peer]).expect("bound reveal");
        }
        beacon.randomness().expect("every peer revealed")
    });
    row("peers", PEERS);
    row("round", micros(round));

    Ok(())
}

/// Median-free per-operation cost: one warm-up call, then `iterations` timed
/// calls, reported as the mean.
fn per_op<T>(iterations: u32, mut op: impl FnMut() -> T) -> Duration {
    std::hint::black_box(op());
    let start = Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(op());
    }
    start.elapsed() / iterations
}

fn micros(per_op: Duration) -> String {
    format!("{:.1} µs/op", per_op.as_secs_f64() * 1e6)
}

fn section(title: &str) {
    let head = format!("── {title} ");
    let width = RULE.saturating_sub(head.chars().count());
    println!();
    println!("{head}{}", "─".repeat(width));
}

fn row(label: &str, value: impl std::fmt::Display) {
    println!("  {label:<15} {value}");
}

fn count(value: u128) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Formats a WAD fixed-point amount, trimming trailing fraction zeros.
fn wad(value: u128) -> String {
    let whole = value / WAD;
    let fraction = value % WAD;
    if fraction == 0 {
        return count(whole);
    }
    let digits = format!("{fraction:018}");
    format!("{}.{}", count(whole), digits.trim_end_matches('0'))
}

/// Formats a WAD ratio as a percentage with two decimals.
fn percent(ratio: u128) -> String {
    let hundredths = ratio / (WAD / 10_000);
    format!("{}.{:02}%", hundredths / 100, hundredths % 100)
}

fn short(node: &[u8; 32]) -> String {
    let hex: String = node.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}…{}", &hex[..8], &hex[hex.len() - 4..])
}

fn expand(phrase: &str, label: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut counter = 0u32;
    while out.len() < len {
        let counter_bytes = counter.to_le_bytes();
        out.extend_from_slice(&hash_parts(
            b"drypt/cli/seed/v0",
            &[phrase.as_bytes(), label, counter_bytes.as_slice()],
        ));
        counter += 1;
    }
    out.truncate(len);
    out
}

fn seed32(phrase: &str, label: &[u8]) -> [u8; 32] {
    expand(phrase, label, 32).try_into().expect("32-byte seed")
}

fn seed64(phrase: &str, label: &[u8]) -> [u8; 64] {
    expand(phrase, label, 64).try_into().expect("64-byte seed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_completes_for_a_fixed_phrase() {
        run_demo("test").expect("demo runs end to end");
    }

    #[test]
    fn counts_group_digits() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1_000), "1,000");
        assert_eq!(count(1_234_567), "1,234,567");
    }

    #[test]
    fn wad_math_formats_exactly() {
        assert_eq!(wad(WAD), "1");
        assert_eq!(wad(WAD + WAD / 2), "1.5");
        assert_eq!(wad(WAD / 10), "0.1");
        assert_eq!(wad(0), "0");
        assert_eq!(percent(3 * WAD / 2), "150.00%");
        assert_eq!(percent(WAD * 7 / 6), "116.66%");
    }

    #[test]
    fn secrets_compare_without_early_exit() {
        assert!(constant_time_eq(b"token", b"token"));
        assert!(!constant_time_eq(b"token", b"tokeN"));
        assert!(
            !constant_time_eq(b"token", b"token "),
            "length is no oracle"
        );
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn a_public_bind_needs_a_token() {
        let loopback: SocketAddr = "127.0.0.1:8787".parse().expect("address");
        let public: SocketAddr = "0.0.0.0:8787".parse().expect("address");
        assert!(
            check_exposure(loopback, None).is_ok(),
            "loopback is the default"
        );
        assert!(
            check_exposure(public, None).is_err(),
            "an unauthenticated public API is refused"
        );
        assert!(
            check_exposure(public, Some("token")).is_ok(),
            "a token is the gate"
        );
    }

    #[test]
    fn connections_are_capped() {
        let connections = Connections::default();
        let held: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| connections.enter().expect("slot"))
            .collect();
        assert!(
            connections.enter().is_none(),
            "past the cap a connection is refused"
        );
        drop(held);
        assert!(
            connections.enter().is_some(),
            "a finished connection frees its slot"
        );
    }

    #[test]
    fn an_unauthorized_request_is_refused_before_its_body_is_read() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(Mutex::new(
            serve_state(None, Some("secret".to_owned())).expect("state"),
        ));
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            handle_connection(stream, state).expect("connection");
        });
        let mut client = TcpStream::connect(addr).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        // The head promises a body that is never sent: a server that reads the
        // body first would block until its own timeout, one that authorizes
        // first answers immediately.
        client
            .write_all(b"POST /vault HTTP/1.1\r\nHost: drypt\r\nContent-Length: 1024\r\n\r\n")
            .expect("write");
        let mut response = String::new();
        client.read_to_string(&mut response).expect("read");
        assert!(
            response.starts_with("HTTP/1.1 401 Unauthorized"),
            "{response}"
        );
        server.join().expect("server");
    }

    /// One HTTP exchange against a fresh node on an ephemeral port.
    fn round_trip(request: &str) -> String {
        round_trip_with(request, None)
    }

    /// One HTTP exchange against a node with extra allowed origins.
    fn round_trip_cors(request: &str, cors_origins: Vec<String>) -> String {
        exchange(
            ServeState {
                node: RpcNode::new(),
                engine: StableEngine::new(Params::default()).expect("params"),
                amm: Pools::new(),
                staking: StakeSandbox::default(),
                price: WAD,
                token: None,
                journal: None,
                marks: BTreeMap::new(),
                handles: BTreeMap::new(),
                cors_origins,
                price_quorum: None,
                price_proof: None,
            },
            request,
        )
    }

    /// One HTTP exchange against a node that may require a bearer token.
    fn round_trip_with(request: &str, token: Option<&str>) -> String {
        exchange(
            ServeState {
                node: RpcNode::new(),
                engine: StableEngine::new(Params::default()).expect("params"),
                amm: Pools::new(),
                staking: StakeSandbox::default(),
                price: WAD,
                token: token.map(str::to_owned),
                journal: None,
                marks: BTreeMap::new(),
                handles: BTreeMap::new(),
                cors_origins: Vec::new(),
                price_quorum: None,
                price_proof: None,
            },
            request,
        )
    }

    /// One JSON POST against `state` on an ephemeral port.
    fn post(state: ServeState, path: &str, body: &str) -> String {
        exchange(
            state,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: drypt\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        )
    }

    /// One HTTP exchange against `state` on an ephemeral port.
    fn exchange(state: ServeState, request: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(Mutex::new(state));
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            handle_connection(stream, state).expect("connection");
        });
        let mut client = TcpStream::connect(addr).expect("connect");
        client.write_all(request.as_bytes()).expect("write");
        let mut response = String::new();
        client.read_to_string(&mut response).expect("read");
        server.join().expect("server");
        response
    }

    #[test]
    fn serve_options_defaults_to_the_env_dir_and_prefers_the_flag() {
        let none = serve_options(std::iter::empty(), None).expect("defaults");
        assert_eq!(none.addr, "127.0.0.1:8787");
        assert_eq!(none.data_dir, None);
        assert_eq!(none.peers, Vec::<String>::new());
        assert_eq!(none.chain, "devnet");
        assert_eq!(none.producers, Vec::<String>::new());
        assert_eq!(none.cors_origins, Vec::<String>::new());

        let env = Some(PathBuf::from("/from/env"));
        let from_env = serve_options(std::iter::empty(), env.clone()).expect("env");
        assert_eq!(from_env.data_dir, env);

        let args = [
            "0.0.0.0:9000",
            "--data-dir",
            "/from/flag",
            "--peer",
            "http://127.0.0.1:9001",
            "--chain-id",
            "testnet",
            "--producer",
            "abcd",
            "--producer-seed",
            "00ff",
            "--genesis-digest",
            "0011",
            "--cors-origin",
            "https://portal.drypt.network/",
        ]
        .into_iter()
        .map(String::from);
        let parsed = serve_options(args, Some(PathBuf::from("/from/env"))).expect("flag");
        assert_eq!(parsed.addr, "0.0.0.0:9000");
        assert_eq!(parsed.data_dir, Some(PathBuf::from("/from/flag")));
        assert_eq!(parsed.peers, vec!["http://127.0.0.1:9001".to_owned()]);
        assert_eq!(parsed.chain, "testnet");
        assert_eq!(parsed.producers, vec!["abcd".to_owned()]);
        assert_eq!(parsed.producer_seed.as_deref(), Some("00ff"));
        assert_eq!(parsed.genesis_digest.as_deref(), Some("0011"));
        assert_eq!(
            parsed.cors_origins,
            vec!["https://portal.drypt.network".to_owned()],
            "a configured origin is trimmed of its trailing slash"
        );

        let missing = ["--data-dir"].into_iter().map(String::from);
        assert!(serve_options(missing, None).is_err());
        let missing_peer = ["--peer"].into_iter().map(String::from);
        assert!(serve_options(missing_peer, None).is_err());
        let missing_chain = ["--chain-id"].into_iter().map(String::from);
        assert!(serve_options(missing_chain, None).is_err());
        let missing_genesis = ["--genesis-digest"].into_iter().map(String::from);
        assert!(serve_options(missing_genesis, None).is_err());
        let missing_origin = ["--cors-origin"].into_iter().map(String::from);
        assert!(serve_options(missing_origin, None).is_err());
        let unknown = ["--dat-dir", "/tmp"].into_iter().map(String::from);
        assert!(serve_options(unknown, None).is_err());

        // The allowlist is never a wildcard and never a bare host.
        assert_eq!(
            cors_origin("https://portal.drypt.network/").expect("valid"),
            "https://portal.drypt.network"
        );
        assert!(cors_origin("*").is_err());
        assert!(cors_origin("portal.drypt.network").is_err());
        assert!(cors_origin("https://two words").is_err());
        assert!(cors_origin("  ").is_err());
    }

    #[test]
    fn served_blocks_survive_a_reopen() {
        let dir = std::env::temp_dir().join(format!("drypt-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = ServeState {
            node: RpcNode::open(&dir).expect("open"),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        let raw = hex::encode(
            Ledger::new(Blake3Hasher)
                .draft(vec![[9u8; 32]], Vec::new(), Vec::new(), Vec::new())
                .expect("draft")
                .encode(),
        );
        let body = format!(r#"{{"method":"submit","params":{{"block":"{raw}"}}}}"#);
        let response = exchange(
            state,
            &format!(
                "POST /rpc HTTP/1.1\r\nHost: drypt\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(!response.contains("error"), "{response}");
        let reopened = RpcNode::open(&dir).expect("reopen");
        assert_eq!(reopened.ledger().header().height, 1);
        assert_eq!(reopened.ledger().note_count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_follows_a_peer_chain() {
        // The peer serves one block; the follower starts at genesis.
        let mut peer_node = RpcNode::new();
        let raw = match peer_node.handle(Request::Draft {
            notes: vec![hex::encode([5u8; 32])],
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        };
        let _ = peer_node.handle(Request::Submit { block: raw });

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let peer = std::thread::spawn(move || {
            let state = Arc::new(Mutex::new(ServeState {
                node: peer_node,
                engine: StableEngine::new(Params::default()).expect("params"),
                amm: Pools::new(),
                staking: StakeSandbox::default(),
                price: WAD,
                token: None,
                journal: None,
                marks: BTreeMap::new(),
                handles: BTreeMap::new(),
                cors_origins: Vec::new(),
                price_quorum: None,
                price_proof: None,
            }));
            // One pass makes exactly two requests: status, then block 1.
            for _ in 0..2 {
                let (stream, _) = listener.accept().expect("accept");
                handle_connection(stream, Arc::clone(&state)).expect("connection");
            }
        });

        let follower = Mutex::new(ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        });
        let synced = sync_once(&format!("http://{addr}"), &follower).expect("sync");
        peer.join().expect("peer");
        assert_eq!(synced, 1);
        let mut follower = follower.into_inner().expect("follower");
        assert_eq!(follower.node.ledger().header().height, 1);
        match follower.node.handle(Request::Block { height: 1 }) {
            Response::Block(Some(view)) => {
                assert_eq!(view.notes, vec![hex::encode([5u8; 32])]);
            }
            other => panic!("expected block, got {other:?}"),
        }
    }

    #[test]
    fn read_only_polls_are_not_journaled() {
        let dir = std::env::temp_dir().join(format!("drypt-journal-readonly-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let mut state = serve_state(Some(&dir), None).expect("open");
            record_if_mutating(&mut state, "asset", r#"{"action":"status"}"#).expect("status");
            record_if_mutating(&mut state, "vault", r#"{"action":"status"}"#).expect("status");
            record_if_mutating(&mut state, "amm", r#"{"action":"status"}"#).expect("status");
            record_if_mutating(&mut state, "asset", r#"{"action":"reset"}"#).expect("reset");
        }
        let journal = std::fs::read_to_string(dir.join(JOURNAL_FILE)).expect("journal");
        assert_eq!(journal.lines().count(), 1, "{journal}");
        assert!(journal.contains("reset"), "{journal}");
        assert!(!journal.contains("status"), "{journal}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_state_lock_is_held_across_the_journal_append() {
        // A writer that waits for the test's say-so: while the append is in
        // flight, another request must not be able to take the state, or two
        // requests could journal in one order and apply in the other.
        let mut state = ServeState::in_memory().expect("state");
        let (requests, queue) = std::sync::mpsc::channel::<JournalRequest>();
        state.journal = Some(Journal {
            path: PathBuf::from("held-journal"),
            writer: Some(JournalWriter { requests }),
        });
        let state = Arc::new(Mutex::new(state));
        let holder = Arc::clone(&state);
        let body = r#"{"action":"open"}"#;
        let request = std::thread::spawn(move || {
            journaled(&holder, "vault", body, handle_vault, |state, error| {
                vault_state(
                    &state.engine,
                    state.price,
                    state.price_proof.as_ref(),
                    None,
                    Some(error),
                )
            })
        });
        let (route, journaled_body, ack) = queue
            .recv_timeout(Duration::from_secs(5))
            .expect("the append reached the writer");
        assert_eq!(route, "vault");
        assert_eq!(journaled_body, body);
        assert!(
            state.try_lock().is_err(),
            "the state lock must stay held while the journal append is in flight"
        );
        ack.send(Ok(())).expect("acknowledge");
        let response = request.join().expect("thread").expect("response");
        assert!(response.contains("\"error\":null"), "{response}");
        assert!(
            state.try_lock().is_ok(),
            "the state lock is released once the append is done"
        );
    }

    /// The dispatch's sandbox path: journal the request, then run it.
    fn sandbox(state: &mut ServeState, route: &str, body: &str) -> String {
        state.record(route, body).expect("journal");
        match route {
            "vault" => handle_vault(state, body),
            "staking" => handle_staking(state, body),
            _ => handle_amm(state, body),
        }
    }

    #[test]
    fn sandbox_actions_survive_a_reopen() {
        let dir = std::env::temp_dir().join(format!("drypt-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pair = PoolKey::sole(Pair::new(NATIVE_ASSET, [1u8; 32]).expect("pair"));
        let add = serde_json::json!({
            "action": "add",
            "asset_a": hex::encode(NATIVE_ASSET),
            "asset_b": hex::encode([1u8; 32]),
            "amount_a": "1000000000000000000",
            "amount_b": "2000000000000000000",
        })
        .to_string();
        let collateral;
        let reserves;
        {
            let mut state = serve_state(Some(&dir), None).expect("open");
            sandbox(&mut state, "vault", r#"{"action":"open"}"#);
            sandbox(
                &mut state,
                "vault",
                r#"{"action":"deposit","amount":"200000000000000000000"}"#,
            );
            sandbox(&mut state, "amm", &add);
            // A failed action is journaled too; replay must reproduce it
            // without changing the engines.
            let refused = sandbox(&mut state, "vault", r#"{"action":"withdraw","amount":"1"}"#);
            assert!(refused.contains("error"), "{refused}");
            collateral = state.engine.vault(1).expect("vault").collateral;
            let pool = state.amm.get(&pair).expect("pool").pool();
            reserves = (pool.reserve_a, pool.reserve_b);
            assert!(collateral > 0);
            assert!(reserves.0 > 0 && reserves.1 > 0);
        }
        let state = serve_state(Some(&dir), None).expect("reopen");
        assert_eq!(state.engine.vault(1).expect("vault").collateral, collateral);
        let pool = state.amm.get(&pair).expect("replayed pool").pool();
        assert_eq!((pool.reserve_a, pool.reserve_b), reserves);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_staking_sandbox_freezes_funds_and_thaws() {
        let mut state = serve_state(None, None).expect("state");
        let staked = handle_staking(
            &mut state,
            r#"{"action":"stake","amount":"50000000000000000000"}"#,
        );
        assert!(!staked.contains("\"error\":\""), "{staked}");
        // Young: the record holds the amount but the account does not.
        assert!(staked.contains("\"amount\":\"50000000000000000000\""), "{staked}");
        assert!(staked.contains("\"staked\":\"0\""), "{staked}");
        assert!(staked.contains("\"earning_since\":\"32\""), "{staked}");
        assert!(staked.contains("\"unlock_height\":\"720\""), "{staked}");

        // A young stake is not in the account yet: the fee is parked, and the
        // principal cannot leave.
        let routed = handle_staking(
            &mut state,
            r#"{"action":"route","amount":"1000000000000000000"}"#,
        );
        assert!(routed.contains("\"deposited\":\"1000000000000000000\""), "{routed}");
        assert!(routed.contains("\"staked\":\"0\""), "{routed}");
        let early = handle_staking(&mut state, r#"{"action":"unstake"}"#);
        assert!(early.contains("locked until height 720"), "{early}");

        // Past the age gate the stake enters, takes the parked fee, and claims.
        let aged = handle_staking(&mut state, r#"{"action":"advance","height":32}"#);
        assert!(aged.contains("\"staked\":\"50000000000000000000\""), "{aged}");
        let claimed = handle_staking(&mut state, r#"{"action":"claim"}"#);
        assert!(claimed.contains("\"claimed\":\"1000000000000000000\""), "{claimed}");

        // The height never goes backwards, and the unbond waits for 720.
        let back = handle_staking(&mut state, r#"{"action":"advance","height":10}"#);
        assert!(back.contains("cannot go back"), "{back}");
        handle_staking(&mut state, r#"{"action":"advance","height":720}"#);
        let thawed = handle_staking(&mut state, r#"{"action":"unstake"}"#);
        assert!(thawed.contains("thawed"), "{thawed}");
        assert!(thawed.contains("\"stakes\":[]"), "{thawed}");
    }

    #[test]
    fn stake_lanes_are_per_asset_and_a_note_stakes_once_across_them() {
        let mut state = serve_state(None, None).expect("state");
        let alpha = "11".repeat(32);
        let beta = "22".repeat(32);
        let stake = |asset: &str, commitment: &str, nullifier: &str| {
            format!(
                r#"{{"action":"stake","asset":"{asset}","amount":"1000000000000000000","commitment":"{}","nullifier":"{}"}}"#,
                commitment.repeat(32),
                nullifier.repeat(32)
            )
        };

        let first = handle_staking(&mut state, &stake(&alpha, "aa", "bb"));
        assert!(!first.contains("\"error\":\""), "{first}");

        // Each lane has its own nullifier map, so the sandbox itself must
        // refuse a note already frozen in another lane.
        let again = handle_staking(&mut state, &stake(&beta, "aa", "bb"));
        assert!(again.contains("this note is already staked"), "{again}");

        // A different note in the second asset opens a second lane.
        let second = handle_staking(&mut state, &stake(&beta, "cc", "dd"));
        assert!(!second.contains("\"error\":\""), "{second}");
        assert!(second.contains("\"lanes\":[{\"asset\":\"1111"), "{second}");
        assert!(second.contains("\"asset\":\"2222"), "{second}");

        // Fees route per lane, and each lane's account holds only its own.
        for (asset, amount) in [(&alpha, 1), (&beta, 2)] {
            let routed = handle_staking(
                &mut state,
                &format!(
                    r#"{{"action":"route","asset":"{asset}","amount":"{}"}}"#,
                    amount * 1_000_000_000_000_000_000u128
                ),
            );
            assert!(routed.contains(&format!("\"deposited\":\"{}", amount)), "{routed}");
        }
        handle_staking(&mut state, r#"{"action":"advance","height":32}"#);

        for (asset, claimed) in [(&alpha, 1), (&beta, 2)] {
            let claim =
                handle_staking(&mut state, &format!(r#"{{"action":"claim","asset":"{asset}"}}"#));
            assert!(claim.contains(&format!("claimed {claimed} ")), "{claim}");
        }
        // The selected lane keeps the card's old shape; the index lists both.
        let alpha_id = node_field(&alpha, "asset").expect("asset id");
        let alpha_state = staking_state(&state.staking, alpha_id, None, None);
        assert_eq!(alpha_state.matches("\"asset\":\"").count(), 3, "{alpha_state}");
        assert!(alpha_state.contains("\"claimed\":\"1000000000000000000\""), "{alpha_state}");
    }

    #[test]
    fn a_torn_journal_tail_is_dropped() {
        use std::io::Write;

        let dir = std::env::temp_dir().join(format!("drypt-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let mut state = serve_state(Some(&dir), None).expect("open");
            sandbox(&mut state, "vault", r#"{"action":"open"}"#);
        }
        let path = dir.join(JOURNAL_FILE);
        let good = std::fs::read_to_string(&path).expect("read").len();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open journal")
            .write_all(b"{\"route\":\"vault\"")
            .expect("torn write");
        let state = serve_state(Some(&dir), None).expect("reopen");
        assert!(state.engine.vault(1).is_some());
        assert_eq!(std::fs::metadata(&path).expect("metadata").len() as usize, good);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_surface_serves_the_contract() {
        let body = r#"{"method":"status"}"#;
        let response = round_trip(&format!(
            "POST /rpc HTTP/1.1\r\nHost: drypt\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.contains("\"protocol\":\"drypt/0\""), "{response}");
        // No Origin header (a CLI client): no CORS grant is needed or sent.
        assert!(!response.contains("Access-Control-Allow-Origin"), "{response}");
        assert!(response.contains("Vary: Origin"), "{response}");
    }

    #[test]
    fn an_unterminated_head_is_capped_at_the_budget() {
        // Exactly the head budget, no newline: the server must answer 431
        // instead of buffering without bound.
        let response = round_trip(&"X".repeat(MAX_HEAD));
        assert!(
            response.starts_with("HTTP/1.1 431 Request Header Fields Too Large"),
            "{response}"
        );

        // The same budget spent on a header line after a valid request line.
        let line = "GET /health HTTP/1.1\r\n";
        let request = format!("{line}{}", "X".repeat(MAX_HEAD - line.len()));
        let response = round_trip(&request);
        assert!(
            response.starts_with("HTTP/1.1 431 Request Header Fields Too Large"),
            "{response}"
        );
    }

    #[test]
    fn http_surface_answers_health_and_unknown_routes() {
        let health = round_trip("GET /health HTTP/1.1\r\nHost: drypt\r\n\r\n");
        assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");
        assert!(health.contains("drypt/0"), "{health}");
        // A monitor can tell alive from stalled: height and tip arrival time.
        assert!(health.contains("\"height\":0"), "{health}");
        assert!(health.contains("\"last_block_at\":null"), "{health}");
        let missing = round_trip("GET /nope HTTP/1.1\r\nHost: drypt\r\n\r\n");
        assert!(missing.starts_with("HTTP/1.1 404 Not Found"), "{missing}");
    }

    #[test]
    fn cors_echoes_only_the_portal_origins() {
        for origin in [
            "http://localhost:5173",
            "http://127.0.0.1:5173",
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
        ] {
            let request = format!("GET /health HTTP/1.1\r\nHost: drypt\r\nOrigin: {origin}\r\n\r\n");
            let response = round_trip(&request);
            assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
            assert!(
                response.contains(&format!("Access-Control-Allow-Origin: {origin}")),
                "{origin}: {response}"
            );
            assert!(response.contains("Vary: Origin"), "{response}");
        }

        // A foreign origin is never echoed...
        let foreign = round_trip(
            "GET /health HTTP/1.1\r\nHost: drypt\r\nOrigin: https://evil.example\r\n\r\n",
        );
        assert!(!foreign.contains("Access-Control-Allow-Origin"), "{foreign}");

        // ...and its preflight is refused outright.
        let preflight = round_trip(
            "OPTIONS /rpc HTTP/1.1\r\nHost: drypt\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\n\r\n",
        );
        assert!(
            preflight.starts_with("HTTP/1.1 403 Forbidden"),
            "{preflight}"
        );

        // An operator-configured origin is allowed and echoed exactly as the
        // browser sent it, and its preflight succeeds.
        let configured = vec!["https://portal.drypt.network".to_owned()];
        let request = "GET /health HTTP/1.1\r\nHost: drypt\r\nOrigin: https://portal.drypt.network\r\n\r\n";
        let response = round_trip_cors(request, configured.clone());
        assert!(
            response.contains("Access-Control-Allow-Origin: https://portal.drypt.network"),
            "{response}"
        );
        let preflight = "OPTIONS /rpc HTTP/1.1\r\nHost: drypt\r\nOrigin: https://portal.drypt.network\r\nAccess-Control-Request-Method: POST\r\n\r\n";
        assert!(
            round_trip_cors(preflight, configured.clone()).starts_with("HTTP/1.1 204 No Content"),
        );
        // A near miss is still foreign.
        let near = "GET /health HTTP/1.1\r\nHost: drypt\r\nOrigin: https://portal.drypt.network.evil.example\r\n\r\n";
        assert!(!round_trip_cors(near, configured).contains("Access-Control-Allow-Origin"));

        // Clients without an Origin (curl, the shell's health probe) work.
        let curl = round_trip("GET /health HTTP/1.1\r\nHost: drypt\r\n\r\n");
        assert!(curl.starts_with("HTTP/1.1 200 OK"), "{curl}");
        assert!(!curl.contains("Access-Control-Allow-Origin"), "{curl}");
    }

    #[test]
    fn a_foreign_or_non_json_post_is_refused() {
        let body = r#"{"method":"status"}"#;
        // A cross-site page's simple `text/plain` POST never gets a preflight,
        // so the server itself must refuse it.
        for (label, content_type) in [
            ("text/plain", "text/plain"),
            ("form", "application/x-www-form-urlencoded"),
            ("multipart", "multipart/form-data; boundary=x"),
        ] {
            let request = format!(
                "POST /rpc HTTP/1.1\r\nHost: drypt\r\nOrigin: https://evil.example\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let response = round_trip(&request);
            assert!(
                response.starts_with("HTTP/1.1 403 Forbidden"),
                "{label} foreign: {response}"
            );
        }
        let text_plain = format!(
            "POST /rpc HTTP/1.1\r\nHost: drypt\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let response = round_trip(&text_plain);
        assert!(
            response.starts_with("HTTP/1.1 415 Unsupported Media Type"),
            "{response}"
        );
        // The portal's own JSON POST (with or without charset) still works.
        for content_type in ["application/json", "application/json; charset=utf-8"] {
            let request = format!(
                "POST /rpc HTTP/1.1\r\nHost: drypt\r\nOrigin: http://localhost:5173\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let response = round_trip(&request);
            assert!(
                response.starts_with("HTTP/1.1 200 OK"),
                "{content_type}: {response}"
            );
        }
        // A same-origin browser POST from the one-origin deploy: the Origin
        // matches Host even without a --cors-origin entry.
        let same_origin = format!(
            "POST /rpc HTTP/1.1\r\nHost: portal.drypt.network\r\nOrigin: https://portal.drypt.network\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let response = round_trip(&same_origin);
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        // A foreign GET is refused too, with no CORS grant.
        let foreign_get = round_trip(
            "GET /health HTTP/1.1\r\nHost: drypt\r\nOrigin: https://evil.example\r\n\r\n",
        );
        assert!(
            foreign_get.starts_with("HTTP/1.1 403 Forbidden"),
            "{foreign_get}"
        );
        assert!(!foreign_get.contains("Access-Control-Allow-Origin"), "{foreign_get}");
        // A same-origin GET from the one-origin deploy is allowed.
        let same_origin_get = round_trip(
            "GET /health HTTP/1.1\r\nHost: portal.drypt.network\r\nOrigin: https://portal.drypt.network\r\n\r\n",
        );
        assert!(same_origin_get.starts_with("HTTP/1.1 200 OK"), "{same_origin_get}");
    }

    #[test]
    fn bearer_tokens_gate_the_stateful_routes() {
        let body = r#"{"method":"status"}"#;
        let open = format!(
            "POST /rpc HTTP/1.1\r\nHost: drypt\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let token = "s3cret";

        let refused = round_trip_with(&open, Some(token));
        assert!(
            refused.starts_with("HTTP/1.1 401 Unauthorized"),
            "{refused}"
        );

        let with_wrong = format!(
            "POST /rpc HTTP/1.1\r\nHost: drypt\r\nAuthorization: Bearer nope\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let refused = round_trip_with(&with_wrong, Some(token));
        assert!(
            refused.starts_with("HTTP/1.1 401 Unauthorized"),
            "{refused}"
        );

        let with_token = format!(
            "POST /rpc HTTP/1.1\r\nHost: drypt\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let allowed = round_trip_with(&with_token, Some(token));
        assert!(allowed.starts_with("HTTP/1.1 200 OK"), "{allowed}");
        assert!(allowed.contains("\"protocol\":\"drypt/0\""), "{allowed}");

        // Liveness stays open so a supervisor can probe without the secret.
        let health = round_trip_with("GET /health HTTP/1.1\r\nHost: drypt\r\n\r\n", Some(token));
        assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");

        // A browser preflight must be told the authorization header is allowed.
        let preflight = round_trip_with(
            "OPTIONS /rpc HTTP/1.1\r\nHost: drypt\r\nOrigin: http://tauri.localhost\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type, authorization\r\n\r\n",
            Some(token),
        );
        assert!(
            preflight.starts_with("HTTP/1.1 204 No Content"),
            "{preflight}"
        );
        assert!(preflight.contains("authorization"), "{preflight}");
    }

    #[test]
    fn vault_surface_runs_the_engine() {
        let mut state = ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        let opened = handle_vault(&mut state, r#"{"action":"open"}"#);
        assert!(opened.contains("opened vault 1"), "{opened}");
        let deposited = handle_vault(
            &mut state,
            r#"{"action":"deposit","amount":"200000000000000000000"}"#,
        );
        assert!(
            deposited.contains("deposited 200 collateral"),
            "{deposited}"
        );
        let minted = handle_vault(
            &mut state,
            r#"{"action":"mint","amount":"100000000000000000000"}"#,
        );
        assert!(minted.contains("minted 100 DRIP"), "{minted}");
        assert!(
            minted.contains("\"ratio\":\"2000000000000000000\""),
            "{minted}"
        );
        let refused = handle_vault(
            &mut state,
            r#"{"action":"mint","amount":"999000000000000000000"}"#,
        );
        assert!(refused.contains("undercollateralized"), "{refused}");

        let staked = handle_vault(
            &mut state,
            r#"{"action":"stability","amount":"50000000000000000000"}"#,
        );
        assert!(staked.contains("pool holds 50 DRIP"), "{staked}");
        assert!(
            staked.contains(
                "\"pool_share\":{\"collateral\":\"0\",\"stable\":\"50000000000000000000\"}"
            ),
            "{staked}"
        );
        let unstaked = handle_vault(
            &mut state,
            r#"{"action":"unstake","amount":"20000000000000000000"}"#,
        );
        assert!(unstaked.contains("withdrew 20 DRIP"), "{unstaked}");
        let claimed = handle_vault(&mut state, r#"{"action":"claim"}"#);
        assert!(claimed.contains("no collateral to claim"), "{claimed}");
    }

    #[test]
    fn a_vault_price_is_validated_before_anything_moves() {
        let mut state = ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        // A status poll that carries a price changes nothing.
        let status = handle_vault(&mut state, r#"{"action":"status","price":"123"}"#);
        assert!(status.contains("\"error\":null"), "{status}");
        assert_eq!(state.price, WAD, "a status poll must not move the live price");
        // A malformed price is refused and leaves the price alone.
        let bad = handle_vault(&mut state, r#"{"action":"open","price":"not-a-number"}"#);
        assert!(
            bad.contains("price must be a u128 decimal string"),
            "{bad}"
        );
        assert_eq!(state.price, WAD);
        assert!(state.engine.vault(1).is_none(), "a refused request opens nothing");
        // A real action still sets it.
        let set = handle_vault(&mut state, r#"{"action":"open","price":"123"}"#);
        assert!(set.contains("opened vault 1"), "{set}");
        assert_eq!(state.price, 123);
    }

    #[test]
    fn amm_surface_runs_the_pools() {
        let mut state = ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        let native = hex::encode(NATIVE_ASSET);
        let solr = hex::encode([1u8; 32]);
        let other = hex::encode([2u8; 32]);
        let body = |value: serde_json::Value| value.to_string();

        let empty = handle_amm(&mut state, r#"{"action":"status"}"#);
        assert!(empty.contains("\"pools\":[]"), "{empty}");

        let added = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "add", "asset_a": native, "asset_b": solr,
                "amount_a": "100000000000000000000", "amount_b": "100000000000000000000",
            })),
        );
        assert!(
            added.contains("added 100 A + 100 B · 100 shares"),
            "{added}"
        );
        assert!(
            added.contains("\"price\":\"1000000000000000000\""),
            "{added}"
        );
        assert!(added.contains(&format!("\"a\":\"{native}\"")), "{added}");

        // The pair is canonical: naming the assets in the other order still
        // quotes the same pool, and side "a" is the smaller id.
        let quoted = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "quote", "asset_a": solr, "asset_b": native,
                "side": "a", "amount": "1000000000000000000",
            })),
        );
        assert!(quoted.contains("\"quote\":{"), "{quoted}");
        assert!(
            quoted.contains("\"amount_in\":\"1000000000000000000\""),
            "{quoted}"
        );
        assert!(quoted.contains("\"price_impact\":"), "{quoted}");
        assert!(
            quoted.contains("\"a\":\"100000000000000000000\""),
            "a quote moved the reserves: {quoted}"
        );

        let swapped = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "swap", "asset_a": native, "asset_b": solr,
                "side": "a", "amount": "1000000000000000000", "tolerance_bps": 0,
            })),
        );
        assert!(swapped.contains("swapped 1 A for"), "{swapped}");
        assert!(swapped.contains("(fee 0.003: 0.0025 to the pool, 0.0005 to stakers of A)"), "{swapped}");

        let refused = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "swap", "asset_a": native, "asset_b": solr,
                "side": "b", "amount": "1000000000000000000",
                "min_out": "2000000000000000000",
            })),
        );
        assert!(
            refused.contains("below the caller's minimum"),
            "{refused}"
        );

        let bad_tolerance = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "swap", "asset_a": native, "asset_b": solr,
                "side": "a", "amount": "1", "tolerance_bps": 10_001,
            })),
        );
        assert!(bad_tolerance.contains("at most 10000"), "{bad_tolerance}");

        // A second pair gets its own reserves.
        let second = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "add", "asset_a": native, "asset_b": other,
                "amount_a": "5000000000000000000", "amount_b": "20000000000000000000",
            })),
        );
        assert_eq!(second.matches("\"pair\":{").count(), 2, "{second}");

        let removed = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "remove", "asset_a": native, "asset_b": solr,
                "shares": "50000000000000000000",
            })),
        );
        assert!(removed.contains("removed shares for"), "{removed}");
        assert!(
            removed.contains("\"shares\":\"50000000000000000000\""),
            "{removed}"
        );

        let missing = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "add", "asset_a": native, "asset_b": solr, "amount_a": "1",
            })),
        );
        assert!(missing.contains("amount_b is required"), "{missing}");

        let same = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "add", "asset_a": native, "asset_b": native,
                "amount_a": "1", "amount_b": "1",
            })),
        );
        assert!(same.contains("two different assets"), "{same}");

        let unknown = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "swap", "asset_a": hex::encode([9u8; 32]), "asset_b": solr,
                "side": "a", "amount": "1",
            })),
        );
        assert!(unknown.contains("no pool for this pair"), "{unknown}");

        let reset = handle_amm(
            &mut state,
            &body(serde_json::json!({
                "action": "reset", "asset_a": native, "asset_b": solr,
            })),
        );
        assert!(reset.contains("pool reset"), "{reset}");
        assert_eq!(
            reset.matches("\"pair\":{").count(),
            1,
            "reset must be scoped to one pair: {reset}"
        );

        let unscoped = handle_amm(&mut state, r#"{"action":"reset"}"#);
        assert!(unscoped.contains("reset needs a pair"), "{unscoped}");
        assert!(
            unscoped.contains("\"pair\":{"),
            "an unscoped reset keeps the pool: {unscoped}"
        );

        let clear = handle_amm(&mut state, r#"{"action":"reset","all":true}"#);
        assert!(clear.contains("all pools reset"), "{clear}");
        assert!(clear.contains("\"pools\":[]"), "{clear}");
    }

    #[test]
    fn asset_surface_registers_and_mints() {
        let mut state = ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        let registered = handle_asset(
            &mut state,
            r#"{"action":"register","name":"Solar","symbol":"SOLR","decimals":6}"#,
            false,
        );
        assert!(registered.contains("registered SOLR"), "{registered}");
        assert!(registered.contains("\"symbol\":\"SOLR\""), "{registered}");

        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let body = serde_json::json!({
            "action": "mint",
            "asset": "native",
            "amount": "100",
            "address": {
                "view_pk": hex::encode(&view.public_key),
                "spend_pk": hex::encode(&spend.public_key),
            }
        })
        .to_string();
        let minted = handle_asset(&mut state, &body, false);
        assert!(minted.contains("\"amount\":\"100\""), "{minted}");
        assert!(minted.contains("\"commitment\":\""), "{minted}");
        assert!(minted.contains("\"minted\":\"100\""), "{minted}");
        match state.node.handle(Request::Status) {
            Response::Status(status) => assert_eq!(status.height, 1),
            other => panic!("unexpected status {other:?}"),
        }

        // Replaying the journal restores the registry but never submits again.
        let mut replayed = ServeState {
            node: RpcNode::new(),
            engine: StableEngine::new(Params::default()).expect("params"),
            amm: Pools::new(),
            staking: StakeSandbox::default(),
            price: WAD,
            token: None,
            journal: None,
            marks: BTreeMap::new(),
            handles: BTreeMap::new(),
            cors_origins: Vec::new(),
            price_quorum: None,
            price_proof: None,
        };
        let answer = handle_asset(&mut replayed, &body, true);
        assert!(answer.contains("replayed mint"), "{answer}");
        assert_eq!(
            replayed.node.assets().get(&NATIVE_ASSET).expect("native").minted,
            100
        );
        match replayed.node.handle(Request::Status) {
            Response::Status(status) => assert_eq!(status.height, 0),
            other => panic!("unexpected status {other:?}"),
        }
    }

    #[test]
    fn an_issued_asset_mints_by_signed_record_and_cannot_be_reset() {
        let dir = std::env::temp_dir().join(format!("drypt-issued-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let seed = [3u8; 32];
        let issuer = issuer_key(&dsa_verifying_key(&seed));
        let mut state = serve_state(Some(&dir), None).expect("open");

        let registered = handle_asset(
            &mut state,
            &serde_json::json!({
                "action": "register",
                "name": "Solar",
                "symbol": "SOLR",
                "decimals": 6,
                "issuer": hex::encode(issuer),
            })
            .to_string(),
            false,
        );
        assert!(registered.contains("registered SOLR"), "{registered}");
        let id = state
            .node
            .assets()
            .list()
            .find(|asset| asset.descriptor.symbol == "SOLR")
            .expect("registered")
            .id;

        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let mint_body = |seed: &str| {
            serde_json::json!({
                "action": "mint",
                "asset": hex::encode(id),
                "amount": "40",
                "issuer_seed": seed,
                "address": {
                    "view_pk": hex::encode(&view.public_key),
                    "spend_pk": hex::encode(&spend.public_key),
                },
            })
            .to_string()
        };

        // A key that is not the registered issuer is refused, and nothing is sealed.
        let wrong = handle_asset(&mut state, &mint_body(&hex::encode([9u8; 32])), false);
        assert!(wrong.contains("not a member"), "{wrong}");
        assert_eq!(state.node.assets().get(&id).expect("asset").minted, 0);

        let minted = handle_asset(&mut state, &mint_body(&hex::encode(seed)), false);
        assert!(minted.contains("\"minted\":\"40\""), "{minted}");
        assert_eq!(state.node.assets().get(&id).expect("asset").minted, 40);

        // The block log is the record: a reopen re-derives the total, and a
        // reset cannot un-mint it.
        let mut reopened = serve_state(Some(&dir), None).expect("reopen");
        assert_eq!(reopened.node.assets().get(&id).expect("asset").minted, 40);
        let reset = handle_asset(&mut reopened, r#"{"action":"reset"}"#, false);
        assert!(reset.contains("reset"), "{reset}");
        assert_eq!(reopened.node.assets().get(&id).expect("asset").minted, 40);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_renunciation_is_chain_state_and_ends_the_mint() {
        let dir = std::env::temp_dir().join(format!("drypt-renounce-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let seed = [3u8; 32];
        let issuer = issuer_key(&dsa_verifying_key(&seed));
        let mut state = serve_state(Some(&dir), None).expect("open");

        let registered = handle_asset(
            &mut state,
            &serde_json::json!({
                "action": "register",
                "name": "Solar",
                "symbol": "SOLR",
                "decimals": 6,
                "issuer": hex::encode(issuer),
            })
            .to_string(),
            false,
        );
        assert!(registered.contains("registered SOLR"), "{registered}");
        let descriptor = state
            .node
            .assets()
            .list()
            .find(|asset| asset.descriptor.symbol == "SOLR")
            .expect("registered")
            .descriptor
            .clone();
        let id = descriptor.id();

        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let mint_body = serde_json::json!({
            "action": "mint",
            "asset": hex::encode(id),
            "amount": "40",
            "issuer_seed": hex::encode(seed),
            "address": {
                "view_pk": hex::encode(&view.public_key),
                "spend_pk": hex::encode(&spend.public_key),
            },
        })
        .to_string();
        let minted = handle_asset(&mut state, &mint_body, false);
        assert!(minted.contains("\"minted\":\"40\""), "{minted}");

        let renounce_body = |record: &Renounce| {
            serde_json::json!({
                "action": "renounce",
                "asset": hex::encode(id),
                "renounce": hex::encode(record.encode()),
            })
            .to_string()
        };

        // A record for another asset is refused before it can touch this one.
        let other = Descriptor::issued("Other", "OTHR", 6, issuer).expect("descriptor");
        let wrong = handle_asset(&mut state, &renounce_body(&Renounce::authorize(&seed, other)), false);
        assert!(wrong.contains("names a different asset"), "{wrong}");

        // A foreign key cannot renounce, and the supply stays mintable.
        let forged = Renounce::authorize(&[9u8; 32], descriptor.clone());
        let refused = handle_asset(&mut state, &renounce_body(&forged), false);
        assert!(refused.contains("not a member"), "{refused}");
        assert!(!state.node.assets().get(&id).expect("asset").renounced);

        // The issuer's renunciation lands in a block.
        let done = handle_asset(
            &mut state,
            &renounce_body(&Renounce::authorize(&seed, descriptor.clone())),
            false,
        );
        assert!(done.contains("supply is fixed"), "{done}");
        assert!(state.node.assets().get(&id).expect("asset").renounced);

        // A later mint is refused, and a reopen keeps both facts: the block is
        // the record, so a restart cannot un-renounce.
        let later = handle_asset(&mut state, &mint_body, false);
        assert!(later.contains("renounced"), "{later}");
        let reopened = serve_state(Some(&dir), None).expect("reopen");
        let asset = reopened.node.assets().get(&id).expect("asset");
        assert!(asset.renounced);
        assert_eq!(asset.minted, 40);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_mint_is_never_replayed() {
        let dir = std::env::temp_dir().join(format!("drypt-mint-replay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let refused = serde_json::json!({
            "action": "mint",
            "asset": "native",
            "amount": "100",
            "address": { "view_pk": "not-hex", "spend_pk": hex::encode(&spend.public_key) },
        })
        .to_string();
        let accepted = serde_json::json!({
            "action": "mint",
            "asset": "native",
            "amount": "100",
            "address": {
                "view_pk": hex::encode(&view.public_key),
                "spend_pk": hex::encode(&spend.public_key),
            },
        })
        .to_string();

        let state = serve_state(Some(&dir), None).expect("open");
        let response = post(state, "/asset", &refused);
        assert!(response.contains("\"error\":\"address.view_pk is not hex\""), "{response}");

        // The refused mint sealed nothing, so a restart must not count it.
        let state = serve_state(Some(&dir), None).expect("reopen");
        assert_eq!(
            state.node.assets().get(&NATIVE_ASSET).expect("native").minted,
            0,
            "a failed mint was resurrected by the replay"
        );

        let response = post(state, "/asset", &accepted);
        assert!(response.contains("\"minted\":{"), "{response}");

        let mut state = serve_state(Some(&dir), None).expect("reopen after a mint");
        assert_eq!(state.node.assets().get(&NATIVE_ASSET).expect("native").minted, 100);
        match state.node.handle(Request::Status) {
            Response::Status(status) => assert_eq!(status.height, 1),
            other => panic!("unexpected status {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handle_claims_are_signed_and_unique() {
        let mut state = ServeState::in_memory().expect("state");
        let seed = [5u8; 32];
        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let claim = |handle: &str, seed: &[u8; 32], view: &[u8], spend: &[u8]| {
            let normalized = normalize_handle(handle).expect("valid handle");
            serde_json::json!({
                "action": "register",
                "handle": handle,
                "address": {
                    "view_pk": hex::encode(view),
                    "spend_pk": hex::encode(spend),
                },
                "verifying_key": hex::encode(dsa_verifying_key(seed)),
                "signature": hex::encode(dsa_sign(
                    seed,
                    &handle_claim_message(&normalized, view, spend),
                )),
            })
            .to_string()
        };

        let registered = handle_directory(&mut state, &claim("@Alice", &seed, &view.public_key, &spend.public_key), false);
        assert!(registered.contains("\"handle\":\"alice\""), "{registered}");
        assert!(registered.contains("@alice is yours"), "{registered}");

        let other_view = kem_keypair(&[11u8; 64]);

        // The same key re-registering the same address is a no-op refresh.
        let again = handle_directory(&mut state, &claim("alice", &seed, &view.public_key, &spend.public_key), false);
        assert!(again.contains("@alice is yours"), "{again}");

        // The same key cannot move a claimed name to a different address.
        let moved = handle_directory(&mut state, &claim("alice", &seed, &other_view.public_key, &spend.public_key), false);
        assert!(moved.contains("cannot be moved to another address"), "{moved}");

        // Clearing the directory is not a public action.
        let cleared = handle_directory(&mut state, r#"{"action":"reset"}"#, false);
        assert!(cleared.contains("not a public action"), "{cleared}");

        // Another key cannot take a claimed handle, even with a valid signature.
        let stolen = handle_directory(&mut state, &claim("alice", &[6u8; 32], &other_view.public_key, &spend.public_key), false);
        assert!(stolen.contains("already claimed by another key"), "{stolen}");

        // A signature over a different address does not authorize this one.
        let mut tampered: serde_json::Value =
            serde_json::from_str(&claim("bob", &seed, &view.public_key, &spend.public_key)).expect("json");
        tampered["address"]["spend_pk"] = serde_json::json!(hex::encode(&other_view.public_key));
        let refused = handle_directory(&mut state, &tampered.to_string(), false);
        assert!(refused.contains("not signed by its key"), "{refused}");

        let found = handle_directory(&mut state, r#"{"action":"lookup","handle":"@ALICE"}"#, false);
        assert!(found.contains(&hex::encode(&view.public_key)), "{found}");
        assert!(found.contains("\"entry\":{"), "{found}");

        let missing = handle_directory(&mut state, r#"{"action":"lookup","handle":"nobody"}"#, false);
        assert!(missing.contains("\"entry\":null"), "{missing}");
        assert!(missing.contains("no one has claimed @nobody"), "{missing}");
    }

    #[test]
    fn a_refused_directory_reset_can_never_wipe_on_replay() {
        let dir = std::env::temp_dir().join(format!("drypt-directory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let seed = [5u8; 32];
        let view = kem_keypair(&[7u8; 64]);
        let spend = kem_keypair(&[9u8; 64]);
        let normalized = normalize_handle("alice").expect("valid handle");
        let claim = serde_json::json!({
            "action": "register",
            "handle": "alice",
            "address": {
                "view_pk": hex::encode(&view.public_key),
                "spend_pk": hex::encode(&spend.public_key),
            },
            "verifying_key": hex::encode(dsa_verifying_key(&seed)),
            "signature": hex::encode(dsa_sign(
                &seed,
                &handle_claim_message(&normalized, &view.public_key, &spend.public_key),
            )),
        })
        .to_string();

        let mut state = serve_state(Some(&dir), None).expect("open");
        let registered = handle_directory(&mut state, &claim, false);
        assert!(registered.contains("@alice is yours"), "{registered}");

        // A stranger's reset is refused, and it is not journaled.
        let refused = handle_directory(&mut state, r#"{"action":"reset"}"#, false);
        assert!(refused.contains("not a public action"), "{refused}");
        let journal = std::fs::read_to_string(dir.join(JOURNAL_FILE)).expect("journal");
        assert!(!journal.contains("reset"), "a refused request reached the journal: {journal}");

        // A journal written by an older build may already hold that refused
        // reset (every request was journaled before dispatch), and replaying
        // it must not erase the claims.
        state
            .journal
            .as_mut()
            .expect("journal")
            .append("directory", r#"{"action":"reset"}"#)
            .expect("append");
        let reopened = serve_state(Some(&dir), None).expect("reopen");
        assert!(
            reopened.handles.contains_key("alice"),
            "a replayed reset erased the directory"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mint_mark_is_issuer_signed_and_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("drypt-mark-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let seed = [3u8; 32];
        let issuer = issuer_key(&dsa_verifying_key(&seed));
        let mut state = serve_state(Some(&dir), None).expect("open");
        handle_asset(
            &mut state,
            &serde_json::json!({
                "action": "register",
                "name": "Solar",
                "symbol": "SOLR",
                "decimals": 6,
                "issuer": hex::encode(issuer),
            })
            .to_string(),
            false,
        );
        let id = state
            .node
            .assets()
            .list()
            .find(|asset| asset.descriptor.symbol == "SOLR")
            .expect("registered")
            .id;
        let sealed = hex::encode([7u8; 32]);
        let mark = |seed: &[u8; 32]| {
            serde_json::json!({
                "action": "mark",
                "asset": hex::encode(id),
                "sealed": sealed,
                "issuer_key": hex::encode(dsa_verifying_key(seed)),
                "signature": hex::encode(dsa_sign(
                    seed,
                    &mark_message(&id, &hex::decode(&sealed).expect("hex")),
                )),
            })
            .to_string()
        };

        let wrong = handle_asset(&mut state, &mark(&[9u8; 32]), false);
        assert!(wrong.contains("not a member"), "{wrong}");
        let sealed_ok = handle_asset(&mut state, &mark(&seed), false);
        assert!(sealed_ok.contains("mint mark sealed for SOLR"), "{sealed_ok}");
        assert!(sealed_ok.contains(&sealed), "{sealed_ok}");

        // The mark is journaled metadata, so a restart rebuilds it.
        let mut reopened = serve_state(Some(&dir), None).expect("reopen");
        assert!(reopened.marks.contains_key(&id));
        let rendered = handle_asset(&mut reopened, r#"{"action":"status"}"#, false);
        assert!(rendered.contains(&sealed), "{rendered}");

        // Only an issued asset can carry an official mark.
        let native = handle_asset(
            &mut reopened,
            &serde_json::json!({
                "action": "mark", "asset": hex::encode(NATIVE_ASSET),
                "sealed": sealed, "issuer_key": hex::encode(dsa_verifying_key(&seed)),
                "signature": hex::encode([0u8; 16]),
            })
            .to_string(),
            false,
        );
        assert!(native.contains("only an issued asset"), "{native}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The two crates that need a two-thirds quorum (`drypt-asset` for
    /// issuance policies, `drypt-consensus` for finality) cannot depend on
    /// each other, so each defines the rule; this pins that they agree.
    #[test]
    fn the_issuance_and_finality_quorums_agree() {
        for size in 0..=64usize {
            assert_eq!(
                drypt_asset::quorum(size),
                drypt_consensus::quorum(size),
                "quorum size {size}"
            );
        }
    }
}
