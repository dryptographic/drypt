//! Wasm-facing facade over the drypt node and wallet.
//!
//! The portal and the Tauri shell speak one JSON contract (`drypt-rpc`);
//! this crate exposes it as a single string-in, string-out entry point so
//! the browser wallet and the desktop app run identical logic. The wallet
//! facade keeps keys in the page: the node only ever sees commitments and
//! nullifiers. The bindings are gated to `wasm32`; both facades are
//! host-testable.

#![forbid(unsafe_code)]

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, KeyInit},
};
use drypt_asset::{Descriptor, IssuanceRule, Mint, Policy, Renounce, issuer_key, mark_message};
use drypt_crypto::{DSA_SEED_LEN, NotePlaintext, dsa_sign, dsa_verify, dsa_verifying_key};
use drypt_node::Node;
use drypt_note::{Address, Envelope, Node as NoteNode};
use drypt_rpc::{handle_claim_message, normalize_handle, receive_card_message};
use drypt_wallet::{Wallet, WatchWallet};
use serde_json::{Value, json};
use zeroize::Zeroizing;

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
///
/// It can be locked: the keys are dropped and every call refuses until a new
/// wallet is built from the phrase.
pub struct DryptWallet {
    wallet: Option<Wallet>,
}

impl DryptWallet {
    /// Expands `phrase` into the wallet's view and spend keys.
    pub fn new(phrase: &str) -> Self {
        Self {
            wallet: Some(Wallet::from_phrase(phrase)),
        }
    }

    /// Drops the keys. Every later call refuses until a new wallet is built.
    pub fn lock(&mut self) {
        self.wallet = None;
    }

    pub fn is_locked(&self) -> bool {
        self.wallet.is_none()
    }

    fn wallet(&self) -> Result<&Wallet, String> {
        self.wallet
            .as_ref()
            .ok_or_else(|| "the wallet is locked".to_owned())
    }

    /// The public address, as `{"view_pk":hex,"spend_pk":hex}`.
    pub fn address(&self) -> String {
        let Ok(wallet) = self.wallet() else {
            return json!({ "error": "the wallet is locked" }).to_string();
        };
        let address = wallet.address();
        json!({
            "view_pk": hex::encode(address.view_pk),
            "spend_pk": hex::encode(address.spend_pk),
        })
        .to_string()
    }

    /// The view key, as `{"view_key":hex}`.
    ///
    /// It is what a watch-only surface needs: enough to recognise incoming
    /// notes, never enough to spend them. Answer: `{"view_key":hex}` or
    /// `{"error":message}` when the wallet is locked.
    pub fn view_key(&self) -> String {
        let Ok(wallet) = self.wallet() else {
            return json!({ "error": "the wallet is locked" }).to_string();
        };
        json!({ "view_key": hex::encode(wallet.view_key().as_slice()) }).to_string()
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
        let wallet = self.wallet()?;
        let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let sealed = sealed_note(&request)?;
        let spend = wallet.spend(&sealed).map_err(|error| error.to_string())?;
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

    /// Signs an @handle claim for this wallet's address.
    ///
    /// Request: `{"handle":"@name"}`. Answer: `{"handle":"name",
    /// "address":{"view_pk":hex,"spend_pk":hex},"verifying_key":hex,
    /// "signature":hex}` or `{"error":message}`. The phrase never leaves the
    /// page; only the public claim is returned.
    pub fn handle_claim(&self, request: &str) -> String {
        match self.handle_claim_inner(request) {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    fn handle_claim_inner(&self, request: &str) -> Result<String, String> {
        let request: Value =
            serde_json::from_str(request).map_err(|error| error.to_string())?;
        let raw = request["handle"]
            .as_str()
            .ok_or_else(|| "handle is required".to_owned())?;
        let handle = normalize_handle(raw).ok_or_else(|| {
            "a handle is 3-20 characters: a letter first, then letters, digits or _".to_owned()
        })?;
        let wallet = self.wallet()?;
        let address = wallet.address();
        let (verifying_key, signature) = wallet.sign_handle(&handle_claim_message(
            &handle,
            &address.view_pk,
            &address.spend_pk,
        ));
        Ok(json!({
            "handle": handle,
            "address": {
                "view_pk": hex::encode(address.view_pk),
                "spend_pk": hex::encode(address.spend_pk),
            },
            "verifying_key": hex::encode(verifying_key),
            "signature": hex::encode(signature),
        })
        .to_string())
    }

    /// Signs a receive card for this wallet's address.
    ///
    /// Request: `{"handle":"@name","issued":n}`; `handle` is optional and
    /// `issued` is seconds since the epoch (at most 2^53-1). Answer:
    /// `{"card":{"address":{"view_pk":hex,"spend_pk":hex},"handle":name|null,
    /// "issued":n},"verifying_key":hex,"signature":hex}` or
    /// `{"error":message}`. The card proves the sender reached the real owner
    /// of the address without either key ever leaving the page.
    pub fn sign_receive(&self, request: &str) -> String {
        match self.sign_receive_inner(request) {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    fn sign_receive_inner(&self, request: &str) -> Result<String, String> {
        let wallet = self.wallet()?;
        let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let handle = match request.get("handle") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let raw = value
                    .as_str()
                    .ok_or_else(|| "handle must be a string".to_owned())?;
                Some(normalize_handle(raw).ok_or_else(|| {
                    "a handle is 3-20 characters: a letter first, then letters, digits or _"
                        .to_owned()
                })?)
            }
        };
        let issued = safe_counter(&request["issued"], "issued")?;
        let address = wallet.address();
        let message = receive_card_message(&address.view_pk, &address.spend_pk, handle.as_deref(), issued);
        let (verifying_key, signature) = wallet.sign_receive(&message);
        Ok(json!({
            "card": {
                "address": {
                    "view_pk": hex::encode(address.view_pk),
                    "spend_pk": hex::encode(address.spend_pk),
                },
                "handle": handle,
                "issued": issued,
            },
            "verifying_key": hex::encode(verifying_key),
            "signature": hex::encode(signature),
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
            .wallet()?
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

/// A watch-only handle: one view key and the address it follows.
///
/// It reads what arrives and does nothing else: there is no spend or sign
/// path, so a page that only holds a view key cannot reveal a nullifier.
/// It can be locked like [`DryptWallet`]: the key is dropped and every call
/// refuses until a new watch is built.
pub struct DryptWatch {
    watch: Option<WatchWallet>,
}

impl DryptWatch {
    /// Follows `address` with `view_key`.
    ///
    /// `view_key` is 64 bytes of hex; `address` is
    /// `{"view_pk":hex,"spend_pk":hex}`. Both are checked here so a malformed
    /// pair is refused once instead of failing on every scan.
    pub fn new(view_key: &str, address: &str) -> Result<Self, String> {
        let raw = hex::decode(view_key).map_err(|_| "view_key is not hex".to_owned())?;
        let view_key: [u8; 64] = raw
            .as_slice()
            .try_into()
            .map_err(|_| "view_key must be 64 bytes".to_owned())?;
        let address: Value =
            serde_json::from_str(address).map_err(|error| format!("address: {error}"))?;
        let address = Address {
            view_pk: bytes(&address["view_pk"], "address.view_pk")?,
            spend_pk: bytes(&address["spend_pk"], "address.spend_pk")?,
        };
        if address.view_pk.is_empty() || address.spend_pk.is_empty() {
            return Err("address keys must not be empty".to_owned());
        }
        Ok(Self {
            watch: Some(WatchWallet::from_view_key(view_key, address)),
        })
    }

    /// Drops the view key. Every later call refuses until a new watch is built.
    pub fn lock(&mut self) {
        self.watch = None;
    }

    pub fn is_locked(&self) -> bool {
        self.watch.is_none()
    }

    fn watch(&self) -> Result<&WatchWallet, String> {
        self.watch
            .as_ref()
            .ok_or_else(|| "the watch is locked".to_owned())
    }

    /// The followed address, as `{"view_pk":hex,"spend_pk":hex}`.
    pub fn address(&self) -> String {
        match self.watch() {
            Ok(watch) => address_json(&watch.address()),
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    /// Reads a sealed note with the view key alone.
    ///
    /// Request: `{"envelope":{"view_ct":hex,"spend_ct":hex,"counter":n},
    /// "payload":hex}`. Answer: `{"note":{"amount":"n","rho":hex,"asset":hex,
    /// "view_pk":hex,"spend_pk":hex}}` for a note addressed here,
    /// `{"note":null}` for anyone else's, or `{"error":message}`. The keys are
    /// the watched address: the plaintext itself carries only amount, `rho`
    /// and asset.
    pub fn open_note(&self, request: &str) -> String {
        match self.open_note_inner(request) {
            Ok(answer) => answer,
            Err(error) => json!({ "error": error }).to_string(),
        }
    }

    fn open_note_inner(&self, request: &str) -> Result<String, String> {
        let watch = self.watch()?;
        let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
        let sealed = sealed_note(&request)?;
        let Some(plaintext) = watch.scan(&sealed).map_err(|error| error.to_string())? else {
            return Ok(json!({ "note": null }).to_string());
        };
        let address = watch.address();
        Ok(json!({
            "note": {
                "amount": plaintext.amount.to_string(),
                "rho": hex::encode(plaintext.rho),
                "asset": hex::encode(plaintext.asset),
                "view_pk": hex::encode(address.view_pk),
                "spend_pk": hex::encode(address.spend_pk),
            }
        })
        .to_string())
    }
}

impl core::fmt::Debug for DryptWatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DryptWatch").finish_non_exhaustive()
    }
}

fn address_json(address: &Address) -> String {
    json!({
        "view_pk": hex::encode(&address.view_pk),
        "spend_pk": hex::encode(&address.spend_pk),
    })
    .to_string()
}

/// Checks a signed receive card and returns what it promises.
///
/// `card` is `{"address":{"view_pk":hex,"spend_pk":hex},"handle":name|null,
/// "issued":n,"verifying_key":hex,"signature":hex}`. The message is rebuilt
/// here from the card's own fields, so a card whose address, handle or issue
/// time was edited no longer verifies. Answer: `{"address":{...},
/// "handle":name|null,"issued":n}` or `{"error":message}`.
pub fn verify_receive(card: &str) -> String {
    match verify_receive_inner(card) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn verify_receive_inner(card: &str) -> Result<String, String> {
    let card: Value = serde_json::from_str(card).map_err(|error| error.to_string())?;
    let fields = card
        .as_object()
        .ok_or_else(|| "card must be an object".to_owned())?;
    if let Some(unknown) = fields.keys().find(|key| {
        !matches!(
            key.as_str(),
            "address" | "handle" | "issued" | "verifying_key" | "signature"
        )
    }) {
        return Err(format!("unknown card field: {unknown}"));
    }
    let address = card["address"]
        .as_object()
        .ok_or_else(|| "address must be an object".to_owned())?;
    if let Some(unknown) = address
        .keys()
        .find(|key| !matches!(key.as_str(), "view_pk" | "spend_pk"))
    {
        return Err(format!("unknown address field: {unknown}"));
    }
    let view_pk = bytes(&card["address"]["view_pk"], "address.view_pk")?;
    let spend_pk = bytes(&card["address"]["spend_pk"], "address.spend_pk")?;
    if view_pk.is_empty() || spend_pk.is_empty() {
        return Err("address keys must not be empty".to_owned());
    }
    let handle = match card.get("handle") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let handle = value
                .as_str()
                .ok_or_else(|| "handle must be a string".to_owned())?;
            if normalize_handle(handle).as_deref() != Some(handle) {
                return Err("handle is not in its canonical spelling".to_owned());
            }
            Some(handle.to_owned())
        }
    };
    let issued = safe_counter(&card["issued"], "issued")?;
    let verifying_key = bytes(&card["verifying_key"], "verifying_key")?;
    let signature = bytes(&card["signature"], "signature")?;
    let message = receive_card_message(&view_pk, &spend_pk, handle.as_deref(), issued);
    if !dsa_verify(&verifying_key, &message, &signature) {
        return Err("the card's signature does not match its address".to_owned());
    }
    Ok(json!({
        "address": {
            "view_pk": hex::encode(view_pk),
            "spend_pk": hex::encode(spend_pk),
        },
        "handle": handle,
        "issued": issued,
    })
    .to_string())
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
/// The seeds are the signers' secrets and never leave the page: the record is
/// built here and the node receives only its canonical bytes. Request:
/// `{"seed":hex | "seeds":[hex],"descriptor":{"name","symbol","decimals",
/// "policy":[hex],"threshold":n,"cap":"n","mint_limit":"n"},"amount":"n",
/// "commitment":hex}`. Answer: `{"mint":hex,"asset":hex,
/// "approvals":[{"key":hex,"signature":hex}]}` or `{"error":message}`.
pub fn sign_mint(request: &str) -> String {
    match sign_mint_inner(request) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

/// The signing seed a request carries.
fn seed_of(request: &Value) -> Result<[u8; DSA_SEED_LEN], String> {
    bytes(&request["seed"], "seed")?
        .as_slice()
        .try_into()
        .map_err(|_| "seed must be 32 bytes".to_owned())
}

/// The issued descriptor a request carries, or why it is not one.
fn descriptor_of(request: &Value) -> Result<Descriptor, String> {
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
    // A single `issuer` is the one-key shorthand; `policy` names every member.
    let keys: Vec<[u8; 32]> = match request["descriptor"]["policy"].as_array() {
        Some(list) => list
            .iter()
            .map(|value| node(value, "descriptor.policy entry"))
            .collect::<Result<_, _>>()?,
        None => match request["descriptor"]["issuer"].as_str() {
            Some(_) => vec![node(&request["descriptor"]["issuer"], "descriptor.issuer")?],
            None => Vec::new(),
        },
    };
    let mut descriptor = if keys.is_empty() {
        Descriptor::new(name, symbol, decimals)
    } else {
        let policy = match request["descriptor"]["threshold"].as_u64() {
            Some(threshold) => {
                let threshold = usize::try_from(threshold)
                    .map_err(|_| "descriptor.threshold is too large".to_owned())?;
                Policy::with_threshold(keys, threshold)
            }
            None => Policy::new(keys),
        }
        .map_err(|error| error.to_string())?;
        Descriptor::issued_by(name, symbol, decimals, policy)
    }
    .map_err(|error| error.to_string())?;
    if let Some(raw) = request["descriptor"]["cap"].as_str() {
        let cap = raw
            .parse::<u128>()
            .map_err(|_| "descriptor.cap must be a u128 decimal string".to_owned())?;
        descriptor = descriptor.with_cap(cap);
    }
    if let Some(raw) = request["descriptor"]["mint_limit"].as_str() {
        let limit = raw
            .parse::<u64>()
            .map_err(|_| "descriptor.mint_limit must be a u64 decimal string".to_owned())?;
        descriptor = descriptor
            .with_rule(IssuanceRule::PerMint { limit })
            .map_err(|error| error.to_string())?;
    }
    Ok(descriptor)
}

/// Every signing seed a request carries: `seed` (one) or `seeds` (many).
fn seeds_of(request: &Value) -> Result<Vec<[u8; DSA_SEED_LEN]>, String> {
    let mut seeds = Vec::new();
    if request["seed"].is_string() {
        seeds.push(seed_of(request)?);
    }
    if let Some(list) = request["seeds"].as_array() {
        for value in list {
            let raw = value
                .as_str()
                .ok_or_else(|| "seeds entries must be hex strings".to_owned())?;
            let bytes = hex::decode(raw).map_err(|_| "seed is not hex".to_owned())?;
            seeds.push(
                bytes
                    .as_slice()
                    .try_into()
                    .map_err(|_| "seed must be 32 bytes".to_owned())?,
            );
        }
    }
    if seeds.is_empty() {
        return Err("seed is required".to_owned());
    }
    Ok(seeds)
}

fn sign_mint_inner(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
    let seeds = seeds_of(&request)?;
    let descriptor = descriptor_of(&request)?;
    let amount = request["amount"]
        .as_str()
        .ok_or_else(|| "amount must be a decimal string".to_owned())?
        .parse::<u64>()
        .map_err(|_| "amount must be a u64 decimal string".to_owned())?;
    let commitment = node(&request["commitment"], "commitment")?;
    let final_mint = request["final"].as_bool().unwrap_or(false);
    let mint = Mint::authorize_with(&seeds, descriptor, amount, commitment, final_mint);
    // The page applies the policy rule too, so it never hands the node a record
    // it already knows is short of the threshold.
    mint.approvals_valid().map_err(|error| error.to_string())?;
    Ok(json!({
        "mint": hex::encode(mint.encode()),
        "asset": hex::encode(mint.asset),
        "approvals": mint
            .approvals
            .iter()
            .map(|approval| json!({
                "key": hex::encode(&approval.key),
                "signature": hex::encode(&approval.signature),
            }))
            .collect::<Vec<_>>(),
    })
    .to_string())
}

/// Signs the end of an asset's mint.
///
/// Request: `{"seed":hex | "seeds":[hex],"descriptor":{"name","symbol",
/// "decimals","policy":[hex],"threshold":n}}`. Answer: `{"renounce":hex,
/// "asset":hex,"approvals":[{"key":hex,"signature":hex}]}` or
/// `{"error":message}`. The record is chain state; the seeds never leave the
/// page.
pub fn sign_renounce(request: &str) -> String {
    match sign_renounce_inner(request) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn sign_renounce_inner(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
    let seeds = seeds_of(&request)?;
    let descriptor = descriptor_of(&request)?;
    let renounce = Renounce::authorize_with(&seeds, descriptor);
    renounce.approvals_valid().map_err(|error| error.to_string())?;
    Ok(json!({
        "renounce": hex::encode(renounce.encode()),
        "asset": hex::encode(renounce.asset),
        "approvals": renounce
            .approvals
            .iter()
            .map(|approval| json!({
                "key": hex::encode(&approval.key),
                "signature": hex::encode(&approval.signature),
            }))
            .collect::<Vec<_>>(),
    })
    .to_string())
}

/// Encodes 32 bytes of entropy (hex) as a 24-word recovery phrase.
///
/// Entropy comes from the page's CSPRNG and never leaves it; this only turns
/// it into words. Answer: `{"phrase":...}` or `{"error":message}`.
pub fn new_phrase(entropy: &str) -> String {
    match new_phrase_inner(entropy) {
        Ok(phrase) => json!({ "phrase": phrase }).to_string(),
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn new_phrase_inner(entropy: &str) -> Result<String, String> {
    let bytes = hex::decode(entropy).map_err(|_| "entropy is not hex".to_owned())?;
    let entropy: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "entropy must be 32 bytes".to_owned())?;
    Ok(drypt_wallet::words::phrase(&entropy))
}

/// Checks a typed phrase: `{"ok":true}` or `{"ok":false,"reason":...}`.
///
/// Advisory only: any text derives a wallet, so a phrase that fails still
/// works; it just cannot be guaranteed free of typos.
pub fn check_phrase(phrase: &str) -> String {
    match drypt_wallet::words::check(phrase) {
        None => json!({ "ok": true }).to_string(),
        Some(reason) => json!({ "ok": false, "reason": reason }).to_string(),
    }
}

/// Length of a vault key and of the ChaCha20-Poly1305 nonce.
pub const VAULT_KEY_LEN: usize = 32;
pub const VAULT_NONCE_LEN: usize = 12;

/// Derives the 32-byte vault key from a passphrase with Argon2id.
///
/// `m` is memory in KiB, `t` passes, `p` lanes; `salt` is hex (at least 8
/// bytes). Answer: `{"key":hex}` or `{"error":message}`.
pub fn vault_key(passphrase: &str, salt: &str, m: u32, t: u32, p: u32) -> String {
    match vault_key_inner(passphrase, salt, m, t, p) {
        Ok(key) => json!({ "key": hex::encode(key.as_slice()) }).to_string(),
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn vault_key_inner(
    passphrase: &str,
    salt: &str,
    m: u32,
    t: u32,
    p: u32,
) -> Result<Zeroizing<[u8; VAULT_KEY_LEN]>, String> {
    if passphrase.is_empty() {
        return Err("passphrase must not be empty".to_owned());
    }
    let salt = hex::decode(salt).map_err(|_| "salt is not hex".to_owned())?;
    if salt.len() < 8 {
        return Err("salt must be at least 8 bytes".to_owned());
    }
    let params = Params::new(m, t, p, Some(VAULT_KEY_LEN)).map_err(|error| error.to_string())?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; VAULT_KEY_LEN]);
    argon
        .hash_password_into(passphrase.as_bytes(), &salt, key.as_mut())
        .map_err(|error| error.to_string())?;
    Ok(key)
}

fn vault_cipher(key: &str) -> Result<ChaCha20Poly1305, String> {
    let key = hex::decode(key).map_err(|_| "key is not hex".to_owned())?;
    ChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| format!("key must be {VAULT_KEY_LEN} bytes"))
}

fn vault_nonce(nonce: &str) -> Result<Nonce, String> {
    let nonce = hex::decode(nonce).map_err(|_| "nonce is not hex".to_owned())?;
    if nonce.len() != VAULT_NONCE_LEN {
        return Err(format!("nonce must be {VAULT_NONCE_LEN} bytes"));
    }
    Ok(*Nonce::from_slice(&nonce))
}

/// Seals `plaintext` with ChaCha20-Poly1305. Answer: `{"sealed":hex}`.
pub fn vault_seal(key: &str, nonce: &str, plaintext: &str) -> String {
    match vault_cipher(key).and_then(|cipher| {
        cipher
            .encrypt(&vault_nonce(nonce)?, plaintext.as_bytes())
            .map_err(|_| "sealing failed".to_owned())
    }) {
        Ok(sealed) => json!({ "sealed": hex::encode(sealed) }).to_string(),
        Err(error) => json!({ "error": error }).to_string(),
    }
}

/// Opens a sealed document. Answer: `{"opened":text}` or `{"error":message}`.
pub fn vault_open(key: &str, nonce: &str, ciphertext: &str) -> String {
    match vault_open_inner(key, nonce, ciphertext) {
        Ok(opened) => json!({ "opened": opened }).to_string(),
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn vault_open_inner(key: &str, nonce: &str, ciphertext: &str) -> Result<String, String> {
    let cipher = vault_cipher(key)?;
    let nonce = vault_nonce(nonce)?;
    let ciphertext = hex::decode(ciphertext).map_err(|_| "ciphertext is not hex".to_owned())?;
    let opened = cipher
        .decrypt(&nonce, ciphertext.as_slice())
        .map_err(|_| "the key does not open this document".to_owned())?;
    String::from_utf8(opened).map_err(|_| "the document is not UTF-8".to_owned())
}

/// The issuer's signature over a sealed mint mark.
///
/// Request: `{"seed":hex,"asset":hex,"sealed":hex}`. The seed is the
/// issuer's secret and stays in the page; the node receives only the sealed
/// image, the verifying key and this signature. Answer: `{"asset":hex,
/// "issuer_key":hex,"signature":hex}` or `{"error":message}`.
pub fn sign_mark(request: &str) -> String {
    match sign_mark_inner(request) {
        Ok(answer) => answer,
        Err(error) => json!({ "error": error }).to_string(),
    }
}

fn sign_mark_inner(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|error| error.to_string())?;
    let seed: [u8; DSA_SEED_LEN] = bytes(&request["seed"], "seed")?
        .as_slice()
        .try_into()
        .map_err(|_| "seed must be 32 bytes".to_owned())?;
    let asset = node(&request["asset"], "asset")?;
    let sealed = bytes(&request["sealed"], "sealed")?;
    if sealed.is_empty() {
        return Err("sealed is empty".to_owned());
    }
    let signature = dsa_sign(&seed, &mark_message(&asset, &sealed));
    Ok(json!({
        "asset": hex::encode(asset),
        "issuer_key": hex::encode(dsa_verifying_key(&seed)),
        "signature": hex::encode(signature),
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
    use super::{DryptNode, DryptWallet, DryptWatch};
    use wasm_bindgen::prelude::*;

    /// Checks a signed receive card in the page.
    #[wasm_bindgen]
    pub fn verify_receive(card: &str) -> String {
        super::verify_receive(card)
    }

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

    /// The issuer's signature over a sealed mint mark, built in the page.
    #[wasm_bindgen]
    pub fn sign_mark(request: &str) -> String {
        super::sign_mark(request)
    }

    /// The issuer's renunciation of an asset's mint, built in the page.
    #[wasm_bindgen]
    pub fn sign_renounce(request: &str) -> String {
        super::sign_renounce(request)
    }

    /// Derives a vault key from a passphrase (Argon2id) in the page.
    #[wasm_bindgen]
    pub fn vault_key(passphrase: &str, salt: &str, m: u32, t: u32, p: u32) -> String {
        super::vault_key(passphrase, salt, m, t, p)
    }

    /// Turns 32 bytes of entropy into a 24-word recovery phrase.
    #[wasm_bindgen]
    pub fn new_phrase(entropy: &str) -> String {
        super::new_phrase(entropy)
    }

    /// Checks a typed recovery phrase, without deriving keys from it.
    #[wasm_bindgen]
    pub fn check_phrase(phrase: &str) -> String {
        super::check_phrase(phrase)
    }

    /// Seals a document with a vault key (ChaCha20-Poly1305).
    #[wasm_bindgen]
    pub fn vault_seal(key: &str, nonce: &str, plaintext: &str) -> String {
        super::vault_seal(key, nonce, plaintext)
    }

    /// Opens a sealed document with a vault key.
    #[wasm_bindgen]
    pub fn vault_open(key: &str, nonce: &str, ciphertext: &str) -> String {
        super::vault_open(key, nonce, ciphertext)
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

        /// The view key, for a watch-only surface.
        pub fn view_key(&self) -> String {
            self.inner.view_key()
        }

        pub fn open_note(&self, request: &str) -> String {
            self.inner.open_note(request)
        }

        pub fn seal_note(&self, request: &str) -> String {
            self.inner.seal_note(request)
        }

        /// Signs an @handle claim for this wallet's address.
        pub fn handle_claim(&self, request: &str) -> String {
            self.inner.handle_claim(request)
        }

        /// Signs a receive card for this wallet's address.
        pub fn sign_receive(&self, request: &str) -> String {
            self.inner.sign_receive(request)
        }

        /// Drops the keys: every later call refuses until a new wallet is
        /// built from the phrase.
        pub fn lock(&mut self) {
            self.inner.lock();
        }
    }

    /// The watch-only handle the portal instantiates from a view key.
    #[wasm_bindgen]
    pub struct WasmWatch {
        inner: DryptWatch,
    }

    #[wasm_bindgen]
    impl WasmWatch {
        /// Follows an address with a 64-byte hex view key. Throws when either
        /// is malformed.
        #[wasm_bindgen(constructor)]
        pub fn new(view_key: &str, address: &str) -> Result<WasmWatch, JsValue> {
            DryptWatch::new(view_key, address)
                .map(|inner| Self { inner })
                .map_err(|error| JsValue::from_str(&error))
        }

        pub fn address(&self) -> String {
            self.inner.address()
        }

        pub fn open_note(&self, request: &str) -> String {
            self.inner.open_note(request)
        }

        /// Drops the view key: every later call refuses until a new watch is
        /// built.
        pub fn lock(&mut self) {
            self.inner.lock();
        }

        pub fn is_locked(&self) -> bool {
            self.inner.is_locked()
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
        assert!(listed.contains("\"symbol\":\"drypt\""), "{listed}");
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
            hex::encode(&record.approvals[0].key),
            answer["approvals"][0]["key"].as_str().expect("key")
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

    #[test]
    fn the_vault_seals_and_reopens_a_document() {
        let key: Value =
            serde_json::from_str(&vault_key("correct horse", "0011223344556677", 8192, 1, 1))
                .expect("key");
        let key = key["key"].as_str().expect("hex key");
        assert_eq!(key.len(), VAULT_KEY_LEN * 2);

        let nonce = "000102030405060708090a0b";
        let document = r#"{"notes":[],"tracked":[]}"#;
        let sealed: Value = serde_json::from_str(&vault_seal(key, nonce, document)).expect("seal");
        assert!(sealed.get("error").is_none(), "{sealed}");
        let opened: Value =
            serde_json::from_str(&vault_open(key, nonce, sealed["sealed"].as_str().unwrap()))
                .expect("open");
        assert_eq!(opened["opened"], document);
    }

    #[test]
    fn a_wrong_key_or_nonce_does_not_open() {
        let key = |phrase: &str| -> String {
            let answer: Value =
                serde_json::from_str(&vault_key(phrase, "0011223344556677", 8192, 1, 1))
                    .expect("key");
            answer["key"].as_str().expect("hex key").to_owned()
        };
        let good = key("good");
        let nonce = "000102030405060708090a0b";
        let sealed: Value = serde_json::from_str(&vault_seal(&good, nonce, "secret")).expect("seal");
        let sealed = sealed["sealed"].as_str().expect("hex");

        let wrong_key: Value =
            serde_json::from_str(&vault_open(&key("bad"), nonce, sealed)).expect("open");
        assert!(wrong_key.get("error").is_some(), "{wrong_key}");

        let wrong_nonce: Value =
            serde_json::from_str(&vault_open(&good, "0b0a09080706050403020100", sealed))
                .expect("open");
        assert!(wrong_nonce.get("error").is_some(), "{wrong_nonce}");
    }

    #[test]
    fn the_vault_refuses_bad_inputs() {
        let key: Value =
            serde_json::from_str(&vault_key("", "0011223344556677", 8192, 1, 1)).expect("key");
        assert!(key.get("error").is_some(), "{key}");
        let key: Value = serde_json::from_str(&vault_key("x", "00", 8192, 1, 1)).expect("key");
        assert!(key.get("error").is_some(), "{key}");
        let sealed: Value = serde_json::from_str(&vault_seal("zz", "00", "x")).expect("seal");
        assert!(sealed.get("error").is_some(), "{sealed}");
    }

    #[test]
    fn a_locked_wallet_is_unusable() {
        let mut wallet = DryptWallet::new("lock test");
        assert!(!wallet.is_locked());
        wallet.lock();
        assert!(wallet.is_locked());
        let address: Value = serde_json::from_str(&wallet.address()).expect("address");
        assert!(address.get("error").is_some(), "{address}");
        let opened: Value = serde_json::from_str(&wallet.open_note("{}")).expect("answer");
        assert_eq!(opened["error"], "the wallet is locked");
    }

    #[test]
    fn a_handle_claim_is_signed_for_the_wallet_address() {
        let wallet = DryptWallet::new("handle test");
        let answer: Value =
            serde_json::from_str(&wallet.handle_claim(r#"{"handle":"@Alice"}"#)).expect("answer");
        assert!(answer.get("error").is_none(), "{answer}");
        assert_eq!(answer["handle"], "alice");
        let address: Value = serde_json::from_str(&wallet.address()).expect("address");
        assert_eq!(answer["address"], address);

        let view = hex::decode(address["view_pk"].as_str().expect("view")).expect("hex");
        let spend = hex::decode(address["spend_pk"].as_str().expect("spend")).expect("hex");
        let message = handle_claim_message("alice", &view, &spend);
        let verifying_key = hex::decode(answer["verifying_key"].as_str().expect("key")).expect("hex");
        let signature = hex::decode(answer["signature"].as_str().expect("sig")).expect("hex");
        assert!(drypt_crypto::dsa_verify(&verifying_key, &message, &signature));

        // The signature covers the name, not just the address.
        let renamed = handle_claim_message("bob", &view, &spend);
        assert!(!drypt_crypto::dsa_verify(&verifying_key, &renamed, &signature));

        for bad in [r#"{}"#, r#"{"handle":"a"}"#, r#"{"handle":"a b"}"#] {
            let answer: Value = serde_json::from_str(&wallet.handle_claim(bad)).expect("answer");
            assert!(answer.get("error").is_some(), "{bad} -> {answer}");
        }
    }

    #[test]
    fn a_mark_is_signed_by_the_issuer() {
        let seed = [5u8; DSA_SEED_LEN];
        let asset = [7u8; 32];
        let sealed = hex::encode([9u8; 40]);
        let request = json!({
            "seed": hex::encode(seed),
            "asset": hex::encode(asset),
            "sealed": sealed,
        })
        .to_string();
        let answer: Value = serde_json::from_str(&sign_mark(&request)).expect("answer");
        assert!(answer.get("error").is_none(), "{answer}");
        assert_eq!(answer["issuer_key"], hex::encode(dsa_verifying_key(&seed)));
        assert!(drypt_crypto::dsa_verify(
            &dsa_verifying_key(&seed),
            &mark_message(&asset, &hex::decode(&sealed).expect("hex")),
            &hex::decode(answer["signature"].as_str().expect("signature")).expect("hex"),
        ));

        // A different asset is a different message.
        assert!(!drypt_crypto::dsa_verify(
            &dsa_verifying_key(&seed),
            &mark_message(&[8u8; 32], &hex::decode(&sealed).expect("hex")),
            &hex::decode(answer["signature"].as_str().expect("signature")).expect("hex"),
        ));
        let empty: Value =
            serde_json::from_str(&sign_mark(&json!({"seed": hex::encode(seed), "asset": hex::encode(asset), "sealed": ""}).to_string()))
                .expect("answer");
        assert!(empty.get("error").is_some(), "{empty}");
    }

    #[test]
    fn a_watch_reads_notes_for_its_address_and_no_others() {
        let wallet = DryptWallet::new("watch facade");
        let view_key: Value = serde_json::from_str(&wallet.view_key()).expect("view key");
        let view_key = view_key["view_key"].as_str().expect("hex").to_owned();
        assert_eq!(view_key.len(), 128);
        let address = wallet.address();

        let seal = |wallet: &DryptWallet, to: &str| -> Value {
            let request = json!({
                "address": serde_json::from_str::<Value>(to).expect("address"),
                "counter": 1,
                "amount": "700",
                "rho": hex::encode([4u8; 32]),
                "asset": hex::encode([0u8; 32]),
            })
            .to_string();
            serde_json::from_str(&wallet.seal_note(&request)).expect("seal")
        };
        let sealed = seal(&wallet, &address);
        let open = json!({
            "envelope": sealed["output"]["envelope"],
            "payload": sealed["output"]["payload"],
        })
        .to_string();

        let watch = DryptWatch::new(&view_key, &address).expect("watch");
        assert_eq!(watch.address(), address);
        let note: Value = serde_json::from_str(&watch.open_note(&open)).expect("open");
        assert_eq!(note["note"]["amount"], "700");
        assert_eq!(note["note"]["rho"], hex::encode([4u8; 32]));
        assert_eq!(note["note"]["view_pk"], serde_json::from_str::<Value>(&address).expect("address")["view_pk"]);

        // Someone else's note is a null answer, not an error.
        let stranger = DryptWallet::new("someone else");
        let foreign = seal(&stranger, &stranger.address());
        let foreign = json!({
            "envelope": foreign["output"]["envelope"],
            "payload": foreign["output"]["payload"],
        })
        .to_string();
        assert_eq!(watch.open_note(&foreign), r#"{"note":null}"#);

        // A locked watch refuses every call.
        let mut watch = watch;
        watch.lock();
        assert!(watch.is_locked());
        let locked: Value = serde_json::from_str(&watch.open_note(&open)).expect("answer");
        assert!(locked.get("error").is_some(), "{locked}");

        // Malformed keys or addresses are refused at construction.
        assert!(DryptWatch::new("zz", &address).is_err());
        assert!(DryptWatch::new(&view_key[..126], &address).is_err());
        assert!(DryptWatch::new(&view_key, r#"{"view_pk":"00"}"#).is_err());
        assert!(DryptWatch::new(&view_key, r#"{"view_pk":"","spend_pk":"00"}"#).is_err());
    }

    #[test]
    fn a_receive_card_round_trips_and_a_tampered_one_is_refused() {
        let wallet = DryptWallet::new("card facade");
        let request = json!({ "handle": "@Alice", "issued": 1_700_000_000 }).to_string();
        let answer: Value = serde_json::from_str(&wallet.sign_receive(&request)).expect("answer");
        assert!(answer.get("error").is_none(), "{answer}");
        // The handle is normalized in the card, not the raw spelling.
        assert_eq!(answer["card"]["handle"], "alice");
        assert_eq!(answer["card"]["issued"], 1_700_000_000u64);

        let card = json!({
            "address": answer["card"]["address"],
            "handle": answer["card"]["handle"],
            "issued": answer["card"]["issued"],
            "verifying_key": answer["verifying_key"],
            "signature": answer["signature"],
        })
        .to_string();
        let verified: Value = serde_json::from_str(&verify_receive(&card)).expect("verified");
        assert!(verified.get("error").is_none(), "{verified}");
        assert_eq!(verified["address"], answer["card"]["address"]);
        assert_eq!(verified["handle"], "alice");

        // An edited address, handle, issue time or signature is refused.
        for tampered in [
            card.replace(
                answer["card"]["address"]["view_pk"].as_str().expect("view"),
                &hex::encode([9u8; 32]),
            ),
            card.replace("\"alice\"", "\"bob\""),
            card.replace("1700000000", "1700000001"),
            card.replace(
                answer["signature"].as_str().expect("signature"),
                &hex::encode([0u8; 32]),
            ),
        ] {
            let refused: Value = serde_json::from_str(&verify_receive(&tampered)).expect("answer");
            assert!(refused.get("error").is_some(), "{tampered} -> {refused}");
        }

        // Unknown fields and a missing signature are refused, not ignored.
        let extra = card.replace('{', r#"{"extra":1,"#);
        let refused: Value = serde_json::from_str(&verify_receive(&extra)).expect("answer");
        assert!(refused.get("error").is_some(), "{refused}");
        let missing: Value = serde_json::from_str(&verify_receive(
            r#"{"address":{"view_pk":"00","spend_pk":"00"},"issued":0}"#,
        ))
        .expect("answer");
        assert!(missing.get("error").is_some(), "{missing}");

        // A locked wallet cannot sign a card.
        let mut wallet = wallet;
        wallet.lock();
        let locked: Value = serde_json::from_str(&wallet.sign_receive(&request)).expect("answer");
        assert!(locked.get("error").is_some(), "{locked}");
    }
}
