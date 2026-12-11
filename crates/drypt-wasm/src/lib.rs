//! Wasm-facing facade over the drypt node and wallet.
//!
//! The portal and the Tauri shell speak one JSON contract (`drypt-rpc`);
//! this crate exposes it as a single string-in, string-out entry point so
//! the browser wallet and the desktop app run identical logic. The wallet
//! facade keeps keys in the page: the node only ever sees commitments and
//! nullifiers. The bindings are gated to `wasm32`; both facades are
//! host-testable.

#![forbid(unsafe_code)]

use drypt_asset::{Descriptor, Mint, issuer_key};
use drypt_crypto::{DSA_SEED_LEN, NotePlaintext, dsa_verifying_key};
use drypt_node::Node;
use drypt_note::{Address, Envelope, Node as NoteNode};
use drypt_wallet::Wallet;
use serde_json::{Value, json};

/// A node handle suitable for embedding in a webview.
#[derive(Debug)]
pub struct DryptNode {
    node: Node,
}

impl Default for DryptNode {
    fn default() -> Self {
        Self::new()
    }
}

impl DryptNode {
    pub fn new() -> Self {
        Self { node: Node::new() }
    }

    /// Handles one JSON request and returns one JSON response.
    pub fn handle(&mut self, request: &str) -> String {
        self.node.handle_json(request)
    }
}

/// A wallet handle: keys derived from a phrase, never leaving this process.
pub struct DryptWallet {
    wallet: Wallet,
}

impl DryptWallet {
    /// Expands `phrase` into the wallet's view and spend keys.
    pub fn new(phrase: &str) -> Self {
        Self {
            wallet: Wallet::from_phrase(phrase),
        }
    }

    /// The public address, as `{"view_pk":hex,"spend_pk":hex}`.
    pub fn address(&self) -> String {
        let address = self.wallet.address();
        json!({
            "view_pk": hex::encode(address.view_pk),
            "spend_pk": hex::encode(address.spend_pk),
        })
        .to_string()
    }

    /// Opens a sealed note and derives its spend.
    ///
    /// Request: `{"envelope":{"view_ct":hex,"spend_ct":hex,"counter":n},
    /// "payload":hex}` where `n` fits a JavaScript number (at most 2^53-1).
    /// Answer: `{"note":{"amount":n,"rho":hex,
    /// "asset":hex,"commitment":hex,"nullifier":hex,"owner":hex}}` or
    /// `{"error":message}`.
    pub fn open_note(&self, request: &str) -> String {
        match self.open_note_inner(request) {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    fn open_note_inner(&self, request: &str) -> Result<String, String> {
        let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let sealed = sealed_note(&request)?;
        let spend = self
            .wallet
            .spend(&sealed)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "note": {
                "amount": spend.note.amount.to_string(),
                "rho": hex::encode(spend.note.rho),
                "asset": hex::encode(spend.note.asset),
                "owner": hex::encode(spend.note.owner),
                "commitment": hex::encode(spend.commitment),
                "nullifier": hex::encode(spend.nullifier),
            }
        })
        .to_string())
    }

    /// Seals an output note to a recipient address.
    ///
    /// Request: `{"address":{"view_pk":hex,"spend_pk":hex},"counter":n,
    /// "amount":"n","rho":hex,"asset":hex}` where `n` fits a JavaScript
    /// number (at most 2^53-1). Answer:
    /// `{"output":{"envelope":{...},"payload":hex,"commitment":hex}}` or
    /// `{"error":message}`.
    pub fn seal_note(&self, request: &str) -> String {
        match self.seal_note_inner(request) {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    fn seal_note_inner(&self, request: &str) -> Result<String, String> {
        let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let address = Address {
            view_pk: bytes(&request["address"]["view_pk"], "address.view_pk")?,
            spend_pk: bytes(&request["address"]["spend_pk"], "address.spend_pk")?,
        };
        let counter = safe_counter(&request["counter"], "counter")?;
        let amount = request["amount"]
            .as_str()
            .ok_or_else(|| "amount must be a decimal string".to_owned())?
            .parse::<u64>()
            .map_err(|_| "amount must be a u64 decimal string".to_owned())?;
        let plaintext = NotePlaintext {
            amount,
            rho: node(&request["rho"], "rho")?,
            asset: node(&request["asset"], "asset")?,
        };
        let (sealed, note) = self
            .wallet
            .seal_output(&address, counter, &plaintext)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "output": {
                "envelope": envelope_json(&sealed.envelope),
                "payload": hex::encode(&sealed.payload),
                "commitment": hex::encode(note.commitment(&drypt_crypto::Blake3Hasher)),
            }
        })
        .to_string())
    }
}

impl core::fmt::Debug for DryptWallet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DryptWallet").finish_non_exhaustive()
    }
}

/// The issuer commitment for a signing seed.
///
/// The seed is the issuer's secret and never leaves the page: the portal sends
/// only the commitment to a node, and keeps the seed for the mint it signs.
/// Returns `{"verifying_key":hex,"issuer":hex}` or `{"error":message}`.
pub fn issuer_commitment(seed: &str) -> String {
    match issuer_commitment_inner(seed) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

/// The signed mint record for one note commitment.
///
/// The seed is the issuer's secret and never leaves the page: the record is
/// built here and the node receives only its canonical bytes. Request:
/// `{"seed":hex,"descriptor":{"name","symbol","decimals","issuer"},"amount":"n",
/// "commitment":hex}` where `issuer` is the descriptor's issuer commitment.
/// Answer: `{"mint":hex,"asset":hex,"issuer_key":hex}` or `{"error":message}`.
pub fn sign_mint(request: &str) -> String {
    match sign_mint_inner(request) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn sign_mint_inner(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
    let seed: [u8; DSA_SEED_LEN] = bytes(&request["seed"], "seed")?
        .as_slice()
        .try_into()
        .map_err(|_| "seed must be 32 bytes".to_owned())?;
    let name = request["descriptor"]["name"]
        .as_str()
        .ok_or_else(|| "descriptor.name must be a string".to_owned())?;
    let symbol = request["descriptor"]["symbol"]
        .as_str()
        .ok_or_else(|| "descriptor.symbol must be a string".to_owned())?;
    let decimals = request["descriptor"]["decimals"]
        .as_u64()
        .ok_or_else(|| "descriptor.decimals must be an unsigned integer".to_owned())?;
    let decimals = u8::try_from(decimals)
        .map_err(|_| "descriptor.decimals must fit in a byte".to_owned())?;
    let issuer = node(&request["descriptor"]["issuer"], "descriptor.issuer")?;
    let descriptor = Descriptor::issued(name, symbol, decimals, issuer)
        .map_err(|error| error.to_string())?;
    if issuer_key(&dsa_verifying_key(&seed)) != issuer {
        return Err("the seed is not the issuer of this asset".to_owned());
    }
    let amount = request["amount"]
        .as_str()
        .ok_or_else(|| "amount must be a decimal string".to_owned())?
        .parse::<u64>()
        .map_err(|_| "amount must be a u64 decimal string".to_owned())?;
    let commitment = node(&request["commitment"], "commitment")?;
    let mint = Mint::authorize(&seed, descriptor, amount, commitment);
    Ok(json!({
        "mint": hex::encode(mint.encode()),
        "asset": hex::encode(mint.asset),
        "issuer_key": hex::encode(&mint.issuer_key),
    })
    .to_string())
}

fn issuer_commitment_inner(seed: &str) -> Result<String, String> {
    let bytes = hex::decode(seed).map_err(|_| "seed is not hex".to_owned())?;
    let seed: [u8; DSA_SEED_LEN] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| "seed must be 32 bytes".to_owned())?;
    let verifying_key = dsa_verifying_key(&seed);
    Ok(json!({
        "verifying_key": hex::encode(&verifying_key),
        "issuer": hex::encode(issuer_key(&verifying_key)),
    })
    .to_string())
}

fn envelope_json(envelope: &Envelope) -> Value {
    json!({
        "view_ct": hex::encode(&envelope.view_ct),
        "spend_ct": hex::encode(&envelope.spend_ct),
        "counter": envelope.counter,
    })
}

fn sealed_note(request: &Value) -> Result<drypt_crypto::SealedNote, String> {
    Ok(drypt_crypto::SealedNote {
        envelope: Envelope {
            view_ct: bytes(&request["envelope"]["view_ct"], "envelope.view_ct")?,
            spend_ct: bytes(&request["envelope"]["spend_ct"], "envelope.spend_ct")?,
            counter: safe_counter(&request["envelope"]["counter"], "envelope.counter")?,
        },
        payload: bytes(&request["payload"], "payload")?,
    })
}

/// Largest integer a JavaScript client holds exactly.
const MAX_SAFE_COUNTER: u64 = (1 << 53) - 1;

/// Reads a note counter, which crosses JSON as a JavaScript number.
fn safe_counter(value: &Value, path: &str) -> Result<u64, String> {
    let counter = value
        .as_u64()
        .ok_or_else(|| format!("{path} must be an unsigned integer"))?;
    if counter > MAX_SAFE_COUNTER {
        return Err(format!(
            "{path} must be at most {MAX_SAFE_COUNTER}: it crosses JSON as a number"
        ));
    }
    Ok(counter)
}

fn bytes(value: &Value, path: &str) -> Result<Vec<u8>, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| format!("{path} must be a hex string"))?;
    hex::decode(raw).map_err(|_| format!("{path} is not hex"))
}

fn node(value: &Value, path: &str) -> Result<NoteNode, String> {
    let raw = bytes(value, path)?;
    <[u8; 32]>::try_from(raw.as_slice()).map_err(|_| format!("{path} must be 32 bytes"))
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::{DryptNode, DryptWallet};
    use wasm_bindgen::prelude::*;

    /// The issuer commitment for a signing seed, derived in the page.
    #[wasm_bindgen]
    pub fn issuer_commitment(seed: &str) -> String {
        super::issuer_commitment(seed)
    }

    /// The signed mint record for one note commitment, built in the page.
    #[wasm_bindgen]
    pub fn sign_mint(request: &str) -> String {
        super::sign_mint(request)
    }

    /// The object the portal and the Tauri webview instantiate.
    #[wasm_bindgen]
    pub struct WasmNode {
        inner: DryptNode,
    }

    #[wasm_bindgen]
    impl WasmNode {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                inner: DryptNode::new(),
            }
        }

        /// Handles one JSON request and returns one JSON response.
        pub fn handle(&mut self, request: &str) -> String {
            self.inner.handle(request)
        }
    }

    /// The wallet the portal's Wallet screen instantiates from a phrase.
    #[wasm_bindgen]
    pub struct WasmWallet {
        inner: DryptWallet,
    }

    #[wasm_bindgen]
    impl WasmWallet {
        #[wasm_bindgen(constructor)]
        pub fn new(phrase: &str) -> Self {
            Self {
                inner: DryptWallet::new(phrase),
            }
        }

        pub fn address(&self) -> String {
            self.inner.address()
        }

        pub fn open_note(&self, request: &str) -> String {
            self.inner.open_note(request)
        }

        pub fn seal_note(&self, request: &str) -> String {
            self.inner.seal_note(request)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_speaks_the_contract() {
        let mut node = DryptNode::new();
        let response = node.handle(r#"{"method":"status"}"#);
        assert!(response.contains("\"protocol\":\"drypt/0\""), "{response}");
        assert!(response.contains("\"height\":0"), "{response}");
    }

    #[test]
    fn unknown_note_is_null_not_an_error() {
        let mut node = DryptNode::new();
        assert_eq!(
            node.handle(
                r#"{"method":"note","params":{"commitment":"0000000000000000000000000000000000000000000000000000000000000000"}}"#
            ),
            r#"{"note":null}"#
        );
    }

    #[test]
    fn asset_registry_speaks_the_contract() {
        let mut node = DryptNode::new();
        let listed = node.handle(r#"{"method":"assets"}"#);
        assert!(listed.contains("\"symbol\":\"DRYPT\""), "{listed}");
        assert!(
            listed.contains("\"id\":\"0000000000000000000000000000000000000000000000000000000000000000\""),
            "{listed}"
        );

        let native = node.handle(
            r#"{"method":"asset","params":{"id":"0000000000000000000000000000000000000000000000000000000000000000"}}"#,
        );
        assert!(native.contains("\"asset\":{"), "{native}");
        assert_eq!(
            node.handle(
                r#"{"method":"asset","params":{"id":"0909090909090909090909090909090909090909090909090909090909090909"}}"#
            ),
            r#"{"asset":null}"#
        );
    }

    #[test]
    fn issuer_commitment_matches_the_asset_rule() {
        let seed = [3u8; DSA_SEED_LEN];
        let answer: Value =
            serde_json::from_str(&issuer_commitment(&hex::encode(seed))).expect("answer");
        let verifying_key = dsa_verifying_key(&seed);
        assert_eq!(answer["verifying_key"], hex::encode(&verifying_key));
        assert_eq!(answer["issuer"], hex::encode(issuer_key(&verifying_key)));

        // A different seed is a different issuer.
        let other: Value =
            serde_json::from_str(&issuer_commitment(&hex::encode([4u8; DSA_SEED_LEN])))
                .expect("answer");
        assert_ne!(answer["issuer"], other["issuer"]);

        for bad in ["zz", "00"] {
            let answer: Value = serde_json::from_str(&issuer_commitment(bad)).expect("answer");
            assert!(answer.get("error").is_some(), "{bad} -> {answer}");
        }
    }

    #[test]
    fn a_mint_is_signed_in_the_page() {
        let seed = [5u8; DSA_SEED_LEN];
        let issuer = issuer_key(&dsa_verifying_key(&seed));
        let request = json!({
            "seed": hex::encode(seed),
            "descriptor": {
                "name": "Solar",
                "symbol": "SOLR",
                "decimals": 0,
                "issuer": hex::encode(issuer),
            },
            "amount": "40",
            "commitment": hex::encode([7u8; 32]),
        })
        .to_string();
        let answer: Value = serde_json::from_str(&sign_mint(&request)).expect("answer");
        assert!(answer.get("error").is_none(), "{answer}");

        let raw = hex::decode(answer["mint"].as_str().expect("mint")).expect("hex");
        let record = Mint::decode(&raw).expect("record");
        assert!(record.signed());
        assert_eq!(record.amount, 40);
        assert_eq!(record.commitment, [7u8; 32]);
        assert_eq!(hex::encode(record.asset), answer["asset"].as_str().expect("asset"));
        assert_eq!(
            hex::encode(&record.issuer_key),
            answer["issuer_key"].as_str().expect("issuer_key")
        );

        // A different seed is a different issuer and cannot sign for this asset.
        let wrong = request.replace(
            &hex::encode(seed),
            &hex::encode([6u8; DSA_SEED_LEN]),
        );
        let answer: Value = serde_json::from_str(&sign_mint(&wrong)).expect("answer");
        assert!(answer.get("error").is_some(), "{answer}");
    }

    #[test]
    fn malformed_json_is_a_structured_parse_error() {
        let mut node = DryptNode::new();
        let response = node.handle("{");
        assert!(response.contains("\"error\""), "{response}");
        assert!(response.contains("-32700"), "{response}");
    }

    #[test]
    fn malformed_block_hex_is_rejected() {
        let mut node = DryptNode::new();
        let response = node.handle(r#"{"method":"submit","params":{"block":"zz"}}"#);
        assert!(response.contains("\"error\""), "{response}");
    }

    #[test]
    fn a_wallet_seals_and_reopens_its_own_note() {
        let wallet = DryptWallet::new("facade test");
        let address: Value = serde_json::from_str(&wallet.address()).expect("address");
        let request = json!({
            "address": address,
            "counter": 1,
            "amount": "1000",
            "rho": hex::encode([4u8; 32]),
            "asset": hex::encode([0u8; 32]),
        })
        .to_string();
        let sealed: Value = serde_json::from_str(&wallet.seal_note(&request)).expect("seal");
        assert!(sealed.get("error").is_none(), "{sealed}");

        let open = json!({
            "envelope": sealed["output"]["envelope"],
            "payload": sealed["output"]["payload"],
        })
        .to_string();
        let opened: Value = serde_json::from_str(&wallet.open_note(&open)).expect("open");
        assert_eq!(opened["note"]["amount"], "1000");
        assert_eq!(opened["note"]["commitment"], sealed["output"]["commitment"]);
        assert_eq!(opened["note"]["rho"], hex::encode([4u8; 32]));

        // A different wallet cannot open it.
        let stranger = DryptWallet::new("someone else");
        let refused: Value = serde_json::from_str(&stranger.open_note(&open)).expect("answer");
        assert!(refused.get("error").is_some(), "{refused}");
    }

    #[test]
    fn malformed_wallet_requests_answer_with_an_error() {
        let wallet = DryptWallet::new("errors");
        for request in [
            "{",
            r#"{"envelope":{"view_ct":"zz","spend_ct":"00","counter":0},"payload":"00"}"#,
            r#"{"envelope":{"view_ct":"00","spend_ct":"00","counter":0}}"#,
            // A counter past 2^53 would arrive rounded: refuse it at the edge.
            r#"{"envelope":{"view_ct":"00","spend_ct":"00","counter":9007199254740993},"payload":"00"}"#,
        ] {
            let answer: Value = serde_json::from_str(&wallet.open_note(request)).expect("answer");
            assert!(answer.get("error").is_some(), "{request} -> {answer}");
        }
        for request in [
            "{",
            r#"{"address":{"view_pk":"00","spend_pk":"00"},"counter":0,"amount":"1","rho":"00","asset":"00"}"#,
            r#"{"address":{"view_pk":"00","spend_pk":"00"},"counter":0,"amount":1,"rho":"00","asset":"00"}"#,
            r#"{"address":{"view_pk":"00","spend_pk":"00"},"counter":9007199254740993,"amount":"1","rho":"00","asset":"00"}"#,
        ] {
            let answer: Value = serde_json::from_str(&wallet.seal_note(request)).expect("answer");
            assert!(answer.get("error").is_some(), "{request} -> {answer}");
        }
    }
}
