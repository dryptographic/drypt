//! drypt-asset: the fungible asset registry and its issuance rule.
//!
//! An asset is identified by a 32-byte id derived from its descriptor, so any
//! client can recompute it and no registry operator can rename an asset under
//! the same id. The native unit is the all-zero id and is always present.
//!
//! A descriptor commits to a **policy**: a set of ML-DSA-65 key commitments and
//! a threshold, never weaker than a two-thirds quorum of that set. A [`Mint`] is
//! therefore an authorisation, not a faucet claim: [`Registry::apply_mint`]
//! checks that every verifying key revealed in the record hashes to a member of
//! the descriptor's policy, that the approvals are distinct and each signed
//! exactly `(asset id, amount, note commitment)`, and that they reach the
//! threshold. Without a policy a descriptor is display metadata only: nothing
//! can be minted against it.
//!
//! The descriptor may also fix a **supply cap** and a **per-record limit**.
//! Both are part of the asset id, so neither can be changed quietly: a new cap
//! is a new asset.
//!
//! The registry tracks **minted** amounts, not circulating supply: shielding
//! hides amounts, so a supply figure would need a range proof or a public burn.
//! Minting is checked and atomic: a failure leaves the registry unchanged.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use drypt_crypto::{dsa_sign, dsa_verify, dsa_verifying_key, hash_parts};

/// A 32-byte asset identifier.
pub type AssetId = [u8; 32];

/// A commitment to an issuer's ML-DSA-65 verifying key.
pub type IssuerKey = [u8; 32];

/// The native unit. Its id is all zero, so a note's zero asset field is native.
pub const NATIVE_ASSET: AssetId = [0u8; 32];

/// Domain for descriptor-derived ids.
pub const DOMAIN_ASSET_ID: &[u8] = b"drypt/asset/id/v0";
/// Domain for the issuer commitment (a hash of the verifying key).
pub const DOMAIN_ISSUER: &[u8] = b"drypt/asset/issuer/v0";
/// Domain for the bytes an issuer signs.
pub const DOMAIN_MINT: &[u8] = b"drypt/asset/mint/v0";
/// Domain for an issuer's signature over a sealed mint mark.
pub const DOMAIN_MARK: &[u8] = b"drypt/asset/mark/v0";
/// Domain for the bytes an issuer signs to renounce the mint for good.
pub const DOMAIN_RENOUNCE: &[u8] = b"drypt/asset/renounce/v0";

/// Longest accepted display name.
pub const MAX_NAME: usize = 48;
/// Longest accepted ticker.
pub const MAX_SYMBOL: usize = 12;
/// Largest accepted display precision.
pub const MAX_DECIMALS: u8 = 18;
/// Most keys one issuance policy may hold.
///
/// A mint carries one ML-DSA-65 approval per signing key (3.3 KiB each), so the
/// set is bounded to keep a block's issuance section a sane size.
pub const MAX_POLICY_KEYS: usize = 16;

/// Number of distinct keys that form a quorum: strictly more than two thirds.
///
/// This is the same rule consensus finality uses for its validator set
/// (`drypt_consensus::finality::quorum`). The two crates cannot depend on each
/// other, so `drypt-cli` holds a test that the two definitions agree.
pub const fn quorum(size: usize) -> usize {
    size.saturating_mul(2) / 3 + 1
}

/// The keys that may authorise issuance, and how many must agree.
///
/// Keys are commitments ([`issuer_key`]), sorted and free of duplicates, so a
/// policy has one canonical encoding whatever order it was built from. The
/// threshold is never below [`quorum`]: a policy may be stricter than two
/// thirds, never weaker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    keys: Vec<IssuerKey>,
    threshold: u8,
}

impl Policy {
    /// A policy over `keys` with the two-thirds quorum as its threshold.
    pub fn new(keys: impl IntoIterator<Item = IssuerKey>) -> Result<Self, AssetError> {
        let policy = Self::collect(keys)?;
        let threshold = quorum(policy.keys.len());
        Ok(Self {
            keys: policy.keys,
            threshold: threshold as u8,
        })
    }

    /// A policy over `keys` requiring exactly `threshold` approvals.
    ///
    /// Refused below the two-thirds quorum: a monetary policy may raise its
    /// bar, not lower it.
    pub fn with_threshold(
        keys: impl IntoIterator<Item = IssuerKey>,
        threshold: usize,
    ) -> Result<Self, AssetError> {
        let policy = Self::collect(keys)?;
        let floor = quorum(policy.keys.len());
        if threshold < floor {
            return Err(AssetError::MalformedPolicy("threshold is below the quorum"));
        }
        if threshold > policy.keys.len() {
            return Err(AssetError::MalformedPolicy("threshold exceeds the key count"));
        }
        Ok(Self {
            keys: policy.keys,
            threshold: threshold as u8,
        })
    }

    /// One key: the shape every single-seed issuer already had.
    pub fn single(key: IssuerKey) -> Self {
        Self {
            keys: vec![key],
            threshold: 1,
        }
    }

    fn collect(keys: impl IntoIterator<Item = IssuerKey>) -> Result<Self, AssetError> {
        let mut keys: Vec<IssuerKey> = keys.into_iter().collect();
        if keys.is_empty() {
            return Err(AssetError::MalformedPolicy("the policy has no keys"));
        }
        if keys.len() > MAX_POLICY_KEYS {
            return Err(AssetError::MalformedPolicy("the policy holds too many keys"));
        }
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        if keys.len() != before {
            return Err(AssetError::MalformedPolicy("the policy repeats a key"));
        }
        Ok(Self {
            keys,
            threshold: 0,
        })
    }

    /// The member key commitments, sorted.
    pub fn keys(&self) -> &[IssuerKey] {
        &self.keys
    }

    /// How many approvals a mint needs.
    pub fn threshold(&self) -> usize {
        usize::from(self.threshold)
    }

    /// Whether `key` is a member.
    pub fn contains(&self, key: &IssuerKey) -> bool {
        self.keys.binary_search(key).is_ok()
    }

    /// Canonical encoding: the count, each key, then the threshold.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.keys.len() * 32);
        out.push(self.keys.len() as u8);
        for key in &self.keys {
            out.extend_from_slice(key);
        }
        out.push(self.threshold);
        out
    }

    /// Decodes the canonical encoding, re-validating the policy.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let policy = Self::read(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(policy)
    }

    fn read(cursor: &mut Cursor<'_>) -> Result<Self, AssetError> {
        let count = usize::from(cursor.u8()?);
        if count == 0 || count > MAX_POLICY_KEYS {
            return Err(AssetError::MalformedPolicy("the policy key count is out of range"));
        }
        let mut keys = Vec::with_capacity(count);
        for _ in 0..count {
            keys.push(cursor.node()?);
        }
        let threshold = usize::from(cursor.u8()?);
        Self::with_threshold(keys, threshold)
    }
}

/// The per-record bound on issuance.
///
/// A cap bounds the supply; this bounds one record, so a single compromised
/// quorum cannot take the whole cap at once. Time-based rate limits are a
/// block-level rule (the ledger knows the height, a descriptor does not) and
/// are deliberately not part of an asset's identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IssuanceRule {
    /// The cap is the only limit.
    #[default]
    Open,
    /// One record mints at most `limit` base units.
    PerMint { limit: u64 },
}

impl IssuanceRule {
    fn tag(&self) -> u8 {
        match self {
            Self::Open => 0,
            Self::PerMint { .. } => 1,
        }
    }

    fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.tag());
        if let Self::PerMint { limit } = self {
            out.extend_from_slice(&limit.to_le_bytes());
        }
    }

    fn read(cursor: &mut Cursor<'_>) -> Result<Self, AssetError> {
        match cursor.u8()? {
            0 => Ok(Self::Open),
            1 => {
                let limit = cursor.u64()?;
                if limit == 0 {
                    return Err(AssetError::Malformed("the per-mint limit is zero"));
                }
                Ok(Self::PerMint { limit })
            }
            _ => Err(AssetError::Malformed("issuance rule tag is not 0 or 1")),
        }
    }
}

/// Why a descriptor, mint or registry operation was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetError {
    EmptyName,
    NameTooLong,
    EmptySymbol,
    SymbolTooLong,
    SymbolNotAscii,
    DecimalsTooLarge,
    Duplicate(AssetId),
    Unknown(AssetId),
    /// The asset has no issuer, so no mint can be authorised against it.
    NotIssuable(AssetId),
    /// A key in the record does not hash to a member of the descriptor's policy.
    WrongIssuer(AssetId),
    /// An approval's signature does not cover this mint.
    BadSignature(AssetId),
    /// Two approvals name the same key, so one signer counted twice.
    DuplicateSigner(AssetId),
    /// Fewer valid approvals than the policy's threshold.
    NotEnoughSignatures { have: usize, need: usize },
    /// The policy is empty, oversized, repeats a key, or its threshold is out
    /// of range.
    MalformedPolicy(&'static str),
    /// The mint would raise the supply above the descriptor's cap.
    CapExceeded(AssetId),
    /// The mint is larger than the descriptor's per-record limit.
    MintTooLarge { limit: u64 },
    /// This note commitment was already minted once.
    ReplayedMint([u8; 32]),
    /// The mint's note commitment is not created by the block carrying it.
    UnbackedMint([u8; 32]),
    ZeroAmount,
    SupplyOverflow,
    /// The asset has an issuer, so only a signed record can mint it.
    IssuerGated(AssetId),
    /// The issuer renounced the mint: the supply can never grow again.
    Renounced(AssetId),
    /// The record does not name the asset its descriptor derives.
    MintAssetMismatch(AssetId),
    /// The record is not canonical.
    Malformed(&'static str),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("asset name is empty"),
            Self::NameTooLong => write!(f, "asset name is longer than {MAX_NAME} characters"),
            Self::EmptySymbol => f.write_str("asset symbol is empty"),
            Self::SymbolTooLong => write!(f, "asset symbol is longer than {MAX_SYMBOL} characters"),
            Self::SymbolNotAscii => f.write_str("asset symbol must be ASCII letters and digits"),
            Self::DecimalsTooLarge => write!(f, "decimals must be at most {MAX_DECIMALS}"),
            Self::Duplicate(id) => write!(f, "asset {} is already registered", hex32(id)),
            Self::Unknown(id) => write!(f, "asset {} is not registered", hex32(id)),
            Self::NotIssuable(id) => write!(f, "asset {} has no issuer", hex32(id)),
            Self::WrongIssuer(id) => {
                write!(f, "the record's key is not a member of asset {}'s policy", hex32(id))
            }
            Self::BadSignature(id) => {
                write!(f, "the record has an invalid approval for asset {}", hex32(id))
            }
            Self::DuplicateSigner(id) => {
                write!(f, "the record names one signer twice for asset {}", hex32(id))
            }
            Self::NotEnoughSignatures { have, need } => {
                write!(f, "{have} valid approvals, but the policy needs {need}")
            }
            Self::MalformedPolicy(reason) => write!(f, "malformed policy: {reason}"),
            Self::CapExceeded(id) => {
                write!(f, "asset {} is at its supply cap", hex32(id))
            }
            Self::MintTooLarge { limit } => {
                write!(f, "the mint is larger than the per-record limit {limit}")
            }
            Self::ReplayedMint(commitment) => {
                write!(f, "note {} was already minted", hex32(commitment))
            }
            Self::UnbackedMint(commitment) => {
                write!(f, "note {} is not created by this block", hex32(commitment))
            }
            Self::ZeroAmount => f.write_str("mint amount is zero"),
            Self::SupplyOverflow => f.write_str("minted amount would overflow"),
            Self::IssuerGated(id) => {
                write!(f, "asset {} is issuer-gated: mint it with a signed record", hex32(id))
            }
            Self::Renounced(id) => {
                write!(f, "asset {} is renounced: its supply is fixed", hex32(id))
            }
            Self::MintAssetMismatch(id) => {
                write!(f, "the mint's descriptor is not asset {}", hex32(id))
            }
            Self::Malformed(reason) => write!(f, "malformed record: {reason}"),
        }
    }
}

impl std::error::Error for AssetError {}

fn hex32(node: &[u8; 32]) -> String {
    node.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The issuer commitment for an ML-DSA-65 verifying key.
///
/// A descriptor stores this 32-byte hash, not the ~2 KiB key: the key is
/// revealed once per mint, where it can be checked against the commitment.
pub fn issuer_key(verifying_key: &[u8]) -> IssuerKey {
    hash_parts(DOMAIN_ISSUER, &[verifying_key])
}

/// The exact bytes an issuer signs to publish a sealed mark for `asset`.
///
/// The sealed image is committed by its hash, so the signature covers the
/// bytes without carrying them twice.
pub fn mark_message(asset: &AssetId, sealed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DOMAIN_MARK.len() + 32 + 32);
    out.extend_from_slice(DOMAIN_MARK);
    out.extend_from_slice(asset);
    out.extend_from_slice(&hash_parts(b"drypt/asset/mark/sealed/v0", &[sealed]));
    out
}

/// What an asset is called, who may issue it, and how much. The id is derived
/// from exactly these fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    /// The issuance policy, when this asset has one. An asset without one is
    /// display metadata only and cannot be minted under the issuance rule.
    pub policy: Option<Policy>,
    /// The most this asset can ever mint, when fixed. `None` is unbounded.
    pub cap: Option<u128>,
    /// The per-record issuance bound.
    pub rule: IssuanceRule,
}

impl Descriptor {
    /// Validates and builds an issuerless descriptor.
    pub fn new(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
    ) -> Result<Self, AssetError> {
        Self::build(name, symbol, decimals, None)
    }

    /// Validates and builds a descriptor governed by one key.
    pub fn issued(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
        issuer: IssuerKey,
    ) -> Result<Self, AssetError> {
        Self::issued_by(name, symbol, decimals, Policy::single(issuer))
    }

    /// Validates and builds a descriptor governed by `policy`.
    pub fn issued_by(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
        policy: Policy,
    ) -> Result<Self, AssetError> {
        Self::build(name, symbol, decimals, Some(policy))
    }

    /// Fixes the supply cap. Zero is a valid cap: it mints nothing, ever.
    pub fn with_cap(mut self, cap: u128) -> Self {
        self.cap = Some(cap);
        self
    }

    /// Fixes the per-record rule. A zero limit is refused.
    pub fn with_rule(mut self, rule: IssuanceRule) -> Result<Self, AssetError> {
        if matches!(rule, IssuanceRule::PerMint { limit: 0 }) {
            return Err(AssetError::Malformed("the per-mint limit is zero"));
        }
        self.rule = rule;
        Ok(self)
    }

    fn build(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
        policy: Option<Policy>,
    ) -> Result<Self, AssetError> {
        let name = name.into();
        let symbol = symbol.into();
        if name.trim().is_empty() {
            return Err(AssetError::EmptyName);
        }
        if name.chars().count() > MAX_NAME {
            return Err(AssetError::NameTooLong);
        }
        if symbol.is_empty() {
            return Err(AssetError::EmptySymbol);
        }
        if symbol.chars().count() > MAX_SYMBOL {
            return Err(AssetError::SymbolTooLong);
        }
        if !symbol.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(AssetError::SymbolNotAscii);
        }
        if decimals > MAX_DECIMALS {
            return Err(AssetError::DecimalsTooLarge);
        }
        Ok(Self {
            name,
            symbol,
            decimals,
            policy,
            cap: None,
            rule: IssuanceRule::Open,
        })
    }

    /// Canonical, length-prefixed encoding. Concatenation is unambiguous.
    pub fn encode(&self) -> Vec<u8> {
        let policy = self.policy.as_ref().map_or(0, |policy| policy.encode().len());
        let mut out = Vec::with_capacity(
            8 + self.name.len() + self.symbol.len() + policy + 17 + 9,
        );
        out.push(self.decimals);
        out.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        out.extend_from_slice(self.name.as_bytes());
        out.extend_from_slice(&(self.symbol.len() as u16).to_le_bytes());
        out.extend_from_slice(self.symbol.as_bytes());
        match &self.policy {
            Some(policy) => {
                out.push(1);
                out.extend_from_slice(&policy.encode());
            }
            None => out.push(0),
        }
        match self.cap {
            Some(cap) => {
                out.push(1);
                out.extend_from_slice(&cap.to_le_bytes());
            }
            None => out.push(0),
        }
        self.rule.encode(&mut out);
        out
    }

    /// Decodes the canonical encoding, re-validating every field.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let decimals = cursor.u8()?;
        let name = cursor.string()?;
        let symbol = cursor.string()?;
        let policy = match cursor.u8()? {
            0 => None,
            1 => Some(Policy::read(&mut cursor)?),
            _ => return Err(AssetError::Malformed("policy tag is not 0 or 1")),
        };
        let cap = match cursor.u8()? {
            0 => None,
            1 => Some(cursor.u128()?),
            _ => return Err(AssetError::Malformed("cap tag is not 0 or 1")),
        };
        let rule = IssuanceRule::read(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(Self {
            cap,
            rule,
            ..Self::build(name, symbol, decimals, policy)?
        })
    }

    /// The asset id: domain-separated BLAKE3 over the canonical encoding.
    pub fn id(&self) -> AssetId {
        hash_parts(DOMAIN_ASSET_ID, &[&self.encode()])
    }
}

/// One registered asset and the amount minted through the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub id: AssetId,
    pub descriptor: Descriptor,
    pub minted: u128,
    /// The issuer ended the mint: no later record can raise `minted`.
    pub renounced: bool,
}

impl Asset {
    /// The amount still mintable under the descriptor's cap.
    pub fn remaining(&self) -> Option<u128> {
        self.descriptor
            .cap
            .map(|cap| cap.saturating_sub(self.minted))
    }
}

/// One signer's approval of a record: the ML-DSA-65 verifying key and its
/// signature over the record's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub key: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Approval {
    /// Signs `message` with an ML-DSA-65 seed.
    pub fn sign(seed: &[u8; 32], message: &[u8]) -> Self {
        Self {
            key: dsa_verifying_key(seed),
            signature: dsa_sign(seed, message),
        }
    }

    /// The commitment of this approval's key.
    pub fn commitment(&self) -> IssuerKey {
        issuer_key(&self.key)
    }

    /// Whether the signature verifies for this key and message.
    pub fn signed(&self, message: &[u8]) -> bool {
        dsa_verify(&self.key, message, &self.signature)
    }
}

/// Collects one approval per seed, sorted by key commitment.
///
/// The order is canonical, so two callers holding the same seeds build the same
/// record whatever order they pass them in.
fn approvals(seeds: &[[u8; 32]], message: &[u8]) -> Vec<Approval> {
    let mut approvals: Vec<Approval> = seeds
        .iter()
        .map(|seed| Approval::sign(seed, message))
        .collect();
    approvals.sort_by_key(Approval::commitment);
    approvals
}

/// Checks a record's approvals against a policy.
///
/// Every key must be a member, no key may appear twice, every signature must
/// verify over `message`, and the valid approvals must reach the threshold.
fn check_approvals(
    asset: &AssetId,
    policy: &Policy,
    approvals: &[Approval],
    message: &[u8],
) -> Result<(), AssetError> {
    if approvals.len() > policy.keys().len() {
        return Err(AssetError::Malformed("more approvals than policy keys"));
    }
    let mut seen = BTreeSet::new();
    for approval in approvals {
        let commitment = approval.commitment();
        if !policy.contains(&commitment) {
            return Err(AssetError::WrongIssuer(*asset));
        }
        if !seen.insert(commitment) {
            return Err(AssetError::DuplicateSigner(*asset));
        }
        if !approval.signed(message) {
            return Err(AssetError::BadSignature(*asset));
        }
    }
    if seen.len() < policy.threshold() {
        return Err(AssetError::NotEnoughSignatures {
            have: seen.len(),
            need: policy.threshold(),
        });
    }
    Ok(())
}

/// Reads a canonical approval list: strictly increasing key commitments.
fn read_approvals(cursor: &mut Cursor<'_>) -> Result<Vec<Approval>, AssetError> {
    let count = usize::from(cursor.u16()?);
    if count > MAX_POLICY_KEYS {
        return Err(AssetError::Malformed("too many approvals"));
    }
    let mut approvals: Vec<Approval> = Vec::with_capacity(count);
    for _ in 0..count {
        let approval = Approval {
            key: cursor.bytes()?,
            signature: cursor.bytes()?,
        };
        if let Some(previous) = approvals.last() {
            if previous.commitment() >= approval.commitment() {
                return Err(AssetError::Malformed("approvals are not canonically ordered"));
            }
        }
        approvals.push(approval);
    }
    Ok(approvals)
}

/// A mint authorisation: the policy's signed word that `amount` of `asset`
/// backs the note commitment `commitment`.
///
/// The record is self-contained: it carries the descriptor (so a node can
/// rebuild its registry from the chain alone) and one approval per signer (so
/// each key can be checked against the descriptor's policy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mint {
    pub descriptor: Descriptor,
    pub asset: AssetId,
    pub amount: u64,
    pub commitment: [u8; 32],
    /// Distinct approvals, sorted by key commitment.
    pub approvals: Vec<Approval>,
    /// This mint ends the supply: the asset is renounced in the same block.
    /// The flag is signed, so an approval for an ordinary mint can never be
    /// replayed as a final one.
    pub final_mint: bool,
}

impl Mint {
    /// The exact bytes the issuer signs. Fixed-width fields, so unambiguous.
    pub fn message(
        asset: &AssetId,
        amount: u64,
        commitment: &[u8; 32],
        final_mint: bool,
    ) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_MINT.len() + 32 + 8 + 32 + 1);
        out.extend_from_slice(DOMAIN_MINT);
        out.extend_from_slice(asset);
        out.extend_from_slice(&amount.to_le_bytes());
        out.extend_from_slice(commitment);
        out.push(u8::from(final_mint));
        out
    }

    /// Signs a mint with one ML-DSA-65 seed, deriving its verifying key.
    ///
    /// The seed is the signer's secret; the registry only ever sees the
    /// resulting [record](Self).
    pub fn authorize(
        seed: &[u8; 32],
        descriptor: Descriptor,
        amount: u64,
        commitment: [u8; 32],
    ) -> Self {
        Self::authorize_with(
            std::slice::from_ref(seed),
            descriptor,
            amount,
            commitment,
            false,
        )
    }

    /// Signs a mint with every seed given, one approval each.
    ///
    /// Approvals are sorted by key commitment, so the record is canonical.
    /// With `final_mint` the record also ends the supply when it is applied.
    pub fn authorize_with(
        seeds: &[[u8; 32]],
        descriptor: Descriptor,
        amount: u64,
        commitment: [u8; 32],
        final_mint: bool,
    ) -> Self {
        let asset = descriptor.id();
        let message = Self::message(&asset, amount, &commitment, final_mint);
        Self {
            descriptor,
            asset,
            amount,
            commitment,
            approvals: approvals(seeds, &message),
            final_mint,
        }
    }

    /// Checks the approvals against the descriptor's policy and this record's
    /// fields.
    pub fn approvals_valid(&self) -> Result<(), AssetError> {
        let policy = self
            .descriptor
            .policy
            .as_ref()
            .ok_or(AssetError::NotIssuable(self.asset))?;
        check_approvals(
            &self.asset,
            policy,
            &self.approvals,
            &Self::message(&self.asset, self.amount, &self.commitment, self.final_mint),
        )
    }

    /// Whether every approval's signature verifies for the claimed fields.
    ///
    /// This says nothing about policy membership or the threshold: that is
    /// [`Self::approvals_valid`].
    pub fn signed(&self) -> bool {
        let message = Self::message(&self.asset, self.amount, &self.commitment, self.final_mint);
        !self.approvals.is_empty() && self.approvals.iter().all(|a| a.signed(&message))
    }

    /// Canonical encoding: the descriptor, the fixed fields, then the
    /// approvals.
    pub fn encode(&self) -> Vec<u8> {
        let descriptor = self.descriptor.encode();
        let approvals: usize = self
            .approvals
            .iter()
            .map(|approval| 8 + approval.key.len() + approval.signature.len())
            .sum();
        let mut out = Vec::with_capacity(2 + descriptor.len() + 32 + 8 + 32 + 2 + approvals);
        out.extend_from_slice(&(descriptor.len() as u16).to_le_bytes());
        out.extend_from_slice(&descriptor);
        out.extend_from_slice(&self.asset);
        out.extend_from_slice(&self.amount.to_le_bytes());
        out.extend_from_slice(&self.commitment);
        out.push(u8::from(self.final_mint));
        out.extend_from_slice(&(self.approvals.len() as u16).to_le_bytes());
        for approval in &self.approvals {
            out.extend_from_slice(&(approval.key.len() as u32).to_le_bytes());
            out.extend_from_slice(&approval.key);
            out.extend_from_slice(&(approval.signature.len() as u32).to_le_bytes());
            out.extend_from_slice(&approval.signature);
        }
        out
    }

    /// Decodes the canonical encoding, rejecting anything non-canonical.
    ///
    /// Approvals must be ordered by strictly increasing key commitment: a
    /// record has exactly one encoding.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let descriptor = Descriptor::decode(cursor.take_u16()?)?;
        let asset = cursor.node()?;
        let amount = cursor.u64()?;
        let commitment = cursor.node()?;
        let final_mint = match cursor.u8()? {
            0 => false,
            1 => true,
            _ => return Err(AssetError::Malformed("final flag is not 0 or 1")),
        };
        let approvals = read_approvals(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(Self {
            descriptor,
            asset,
            amount,
            commitment,
            approvals,
            final_mint,
        })
    }
}

/// A renunciation: the issuer's signed word that `asset` will never mint
/// again.
///
/// Like [`Mint`] it carries the descriptor and the verifying key, so a node
/// replaying the chain can check it without trusting anything outside the
/// record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renounce {
    pub descriptor: Descriptor,
    pub asset: AssetId,
    /// Distinct approvals, sorted by key commitment.
    pub approvals: Vec<Approval>,
}

impl Renounce {
    /// The exact bytes the issuer signs: the domain and the asset id.
    pub fn message(asset: &AssetId) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_RENOUNCE.len() + 32);
        out.extend_from_slice(DOMAIN_RENOUNCE);
        out.extend_from_slice(asset);
        out
    }

    /// Signs the renunciation with one ML-DSA-65 seed.
    pub fn authorize(seed: &[u8; 32], descriptor: Descriptor) -> Self {
        Self::authorize_with(std::slice::from_ref(seed), descriptor)
    }

    /// Signs the renunciation with every seed given, one approval each.
    pub fn authorize_with(seeds: &[[u8; 32]], descriptor: Descriptor) -> Self {
        let asset = descriptor.id();
        let approvals = approvals(seeds, &Self::message(&asset));
        Self {
            descriptor,
            asset,
            approvals,
        }
    }

    /// Checks the approvals against the descriptor's policy and this record's
    /// asset.
    pub fn approvals_valid(&self) -> Result<(), AssetError> {
        let policy = self
            .descriptor
            .policy
            .as_ref()
            .ok_or(AssetError::NotIssuable(self.asset))?;
        check_approvals(
            &self.asset,
            policy,
            &self.approvals,
            &Self::message(&self.asset),
        )
    }

    /// Whether every approval's signature verifies for the claimed asset.
    pub fn signed(&self) -> bool {
        let message = Self::message(&self.asset);
        !self.approvals.is_empty() && self.approvals.iter().all(|a| a.signed(&message))
    }

    /// Canonical encoding: descriptor, asset, then the approvals.
    pub fn encode(&self) -> Vec<u8> {
        let descriptor = self.descriptor.encode();
        let approvals: usize = self
            .approvals
            .iter()
            .map(|approval| 8 + approval.key.len() + approval.signature.len())
            .sum();
        let mut out = Vec::with_capacity(2 + descriptor.len() + 32 + 2 + approvals);
        out.extend_from_slice(&(descriptor.len() as u16).to_le_bytes());
        out.extend_from_slice(&descriptor);
        out.extend_from_slice(&self.asset);
        out.extend_from_slice(&(self.approvals.len() as u16).to_le_bytes());
        for approval in &self.approvals {
            out.extend_from_slice(&(approval.key.len() as u32).to_le_bytes());
            out.extend_from_slice(&approval.key);
            out.extend_from_slice(&(approval.signature.len() as u32).to_le_bytes());
            out.extend_from_slice(&approval.signature);
        }
        out
    }

    /// Decodes the canonical encoding, rejecting anything non-canonical.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let descriptor = Descriptor::decode(cursor.take_u16()?)?;
        let asset = cursor.node()?;
        let approvals = read_approvals(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(Self {
            descriptor,
            asset,
            approvals,
        })
    }
}

struct Cursor<'a> {
    raw: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(raw: &'a [u8]) -> Self {
        Self { raw, offset: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], AssetError> {
        let end = self
            .offset
            .checked_add(n)
            .ok_or(AssetError::Malformed("length overflows"))?;
        let slice = self
            .raw
            .get(self.offset..end)
            .ok_or(AssetError::Malformed("truncated"))?;
        self.offset = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, AssetError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, AssetError> {
        let bytes = self.take(2)?;
        let mut out = [0u8; 2];
        out.copy_from_slice(bytes);
        Ok(u16::from_le_bytes(out))
    }

    fn take_u16(&mut self) -> Result<&'a [u8], AssetError> {
        let len = self.u16()? as usize;
        self.take(len)
    }

    fn string(&mut self) -> Result<String, AssetError> {
        let bytes = self.take_u16()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| AssetError::Malformed("string is not utf-8"))
    }

    fn u32(&mut self) -> Result<u32, AssetError> {
        let bytes = self.take(4)?;
        let mut out = [0u8; 4];
        out.copy_from_slice(bytes);
        Ok(u32::from_le_bytes(out))
    }

    fn u64(&mut self) -> Result<u64, AssetError> {
        let bytes = self.take(8)?;
        let mut out = [0u8; 8];
        out.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(out))
    }

    fn u128(&mut self) -> Result<u128, AssetError> {
        let bytes = self.take(16)?;
        let mut out = [0u8; 16];
        out.copy_from_slice(bytes);
        Ok(u128::from_le_bytes(out))
    }

    fn node(&mut self) -> Result<[u8; 32], AssetError> {
        let bytes = self.take(32)?;
        let mut out = [0u8; 32];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    fn bytes(&mut self) -> Result<Vec<u8>, AssetError> {
        let len = self.u32()? as usize;
        Ok(self.take(len)?.to_vec())
    }

    fn is_empty(&self) -> bool {
        self.offset == self.raw.len()
    }
}

/// The ordered asset registry. Ordering is by id, so the native unit is first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    assets: BTreeMap<AssetId, Asset>,
    /// Note commitments already minted, so one authorisation cannot be
    /// replayed into a second mint.
    minted: BTreeSet<[u8; 32]>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    /// A fresh registry holding only the native unit.
    pub fn new() -> Self {
        let descriptor = Descriptor {
            name: "drypt".to_owned(),
            symbol: "drypt".to_owned(),
            decimals: 0,
            policy: None,
            cap: None,
            rule: IssuanceRule::Open,
        };
        let native = Asset {
            id: NATIVE_ASSET,
            descriptor,
            minted: 0,
            renounced: false,
        };
        let mut assets = BTreeMap::new();
        assets.insert(NATIVE_ASSET, native);
        Self {
            assets,
            minted: BTreeSet::new(),
        }
    }

    /// Registers a descriptor. The id is derived, never supplied by the caller.
    pub fn register(&mut self, descriptor: Descriptor) -> Result<AssetId, AssetError> {
        let id = descriptor.id();
        if self.assets.contains_key(&id) {
            return Err(AssetError::Duplicate(id));
        }
        self.assets.insert(
            id,
            Asset {
                id,
                descriptor,
                minted: 0,
                renounced: false,
            },
        );
        Ok(id)
    }

    /// Registers a descriptor if its id is new, and returns the id.
    ///
    /// Idempotent by identity: replaying the same descriptor is a no-op, but a
    /// different descriptor can never claim an id that already exists.
    pub fn ensure(&mut self, descriptor: Descriptor) -> Result<AssetId, AssetError> {
        let id = descriptor.id();
        match self.assets.get(&id) {
            Some(asset) if asset.descriptor == descriptor => Ok(id),
            Some(_) => Err(AssetError::Duplicate(id)),
            None => self.register(descriptor),
        }
    }

    /// Adds `amount` to an asset's minted total, atomically.
    ///
    /// This is the devnet faucet path for issuerless assets (the native unit):
    /// it proves nothing. An issued asset is minted by [`Self::apply_mint`],
    /// never here.
    pub fn mint(&mut self, id: AssetId, amount: u64) -> Result<u128, AssetError> {
        if amount == 0 {
            return Err(AssetError::ZeroAmount);
        }
        let asset = self.assets.get_mut(&id).ok_or(AssetError::Unknown(id))?;
        if asset.descriptor.policy.is_some() {
            return Err(AssetError::IssuerGated(id));
        }
        let next = asset
            .minted
            .checked_add(u128::from(amount))
            .ok_or(AssetError::SupplyOverflow)?;
        asset.minted = next;
        Ok(next)
    }

    /// Verifies one mint authorisation and accumulates it, atomically.
    ///
    /// The rule: the asset must be registered with a policy, the record's
    /// approvals must be distinct members of it signing exactly
    /// `(asset, amount, commitment)` up to its threshold, the amount must be
    /// within the per-record limit and the cap, and the commitment must be new.
    pub fn apply_mint(&mut self, mint: &Mint) -> Result<u128, AssetError> {
        if mint.descriptor.id() != mint.asset {
            return Err(AssetError::MintAssetMismatch(mint.asset));
        }
        mint.approvals_valid()?;
        if mint.amount == 0 {
            return Err(AssetError::ZeroAmount);
        }
        if let IssuanceRule::PerMint { limit } = mint.descriptor.rule {
            if mint.amount > limit {
                return Err(AssetError::MintTooLarge { limit });
            }
        }
        if self.minted.contains(&mint.commitment) {
            return Err(AssetError::ReplayedMint(mint.commitment));
        }
        // A renounced issuer signed the end of the mint: later records cannot
        // raise the supply, however well signed they are.
        if self.assets.get(&mint.asset).is_some_and(|asset| asset.renounced) {
            return Err(AssetError::Renounced(mint.asset));
        }
        // Check the new total before registering anything, so a failure leaves
        // the registry exactly as it was.
        let current = self.assets.get(&mint.asset).map_or(0, |asset| asset.minted);
        let next = current
            .checked_add(u128::from(mint.amount))
            .ok_or(AssetError::SupplyOverflow)?;
        // The cap is the record's descriptor's, which is the registered one: an
        // asset id is the hash of its descriptor, so a different cap would be a
        // different asset.
        if mint.descriptor.cap.is_some_and(|cap| next > cap) {
            return Err(AssetError::CapExceeded(mint.asset));
        }
        self.ensure(mint.descriptor.clone())?;
        let asset = self
            .assets
            .get_mut(&mint.asset)
            .ok_or(AssetError::Unknown(mint.asset))?;
        self.minted.insert(mint.commitment);
        asset.minted = next;
        // A final mint ends the supply in the same block that raises it: no
        // window in which the authority is still live.
        if mint.final_mint {
            asset.renounced = true;
        }
        Ok(next)
    }

    /// Verifies one renunciation and fixes the asset's supply for good.
    ///
    /// The rule mirrors the mint: the record's approvals must be distinct
    /// members of the descriptor's policy signing exactly the asset id, up to
    /// its threshold. Replaying the same record is a no-op, so a chain can be
    /// re-applied.
    pub fn apply_renounce(&mut self, renounce: &Renounce) -> Result<(), AssetError> {
        if renounce.descriptor.id() != renounce.asset {
            return Err(AssetError::MintAssetMismatch(renounce.asset));
        }
        renounce.approvals_valid()?;
        let asset = self
            .assets
            .get(&renounce.asset)
            .ok_or(AssetError::Unknown(renounce.asset))?;
        if asset.descriptor != renounce.descriptor {
            return Err(AssetError::MintAssetMismatch(renounce.asset));
        }
        self.assets
            .get_mut(&renounce.asset)
            .expect("checked above")
            .renounced = true;
        Ok(())
    }

    pub fn get(&self, id: &AssetId) -> Option<&Asset> {
        self.assets.get(id)
    }

    pub fn list(&self) -> impl Iterator<Item = &Asset> {
        self.assets.values()
    }

    pub fn len(&self) -> usize {
        self.assets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assets.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::DSA_SEED_LEN;

    fn token() -> Descriptor {
        Descriptor::new("Solar", "SOLR", 6).expect("descriptor")
    }

    const ISSUER_SEED: [u8; DSA_SEED_LEN] = [7u8; DSA_SEED_LEN];

    fn issued() -> Descriptor {
        let issuer = issuer_key(&dsa_verifying_key(&ISSUER_SEED));
        Descriptor::issued("Solar", "SOLR", 6, issuer).expect("issued")
    }

    #[test]
    fn native_is_always_present_and_first() {
        let registry = Registry::new();
        assert_eq!(registry.len(), 1);
        let native = registry.get(&NATIVE_ASSET).expect("native");
        assert_eq!(native.descriptor.name, "drypt");
        assert_eq!(native.descriptor.symbol, "drypt");
        assert_eq!(native.descriptor.policy, None);
        assert_eq!(native.descriptor.cap, None);
        assert_eq!(native.descriptor.rule, IssuanceRule::Open);
        assert_eq!(native.minted, 0);
        assert_eq!(registry.list().next(), Some(native));
    }

    #[test]
    fn descriptor_ids_are_deterministic_and_field_sensitive() {
        let a = token();
        assert_eq!(a.id(), token().id());

        let renamed = Descriptor::new("Solar", "SOLR", 6).expect("same");
        assert_eq!(a.id(), renamed.id());

        for other in [
            Descriptor::new("Solar2", "SOLR", 6).expect("name"),
            Descriptor::new("Solar", "SLR", 6).expect("symbol"),
            Descriptor::new("Solar", "SOLR", 8).expect("decimals"),
            issued(),
        ] {
            assert_ne!(a.id(), other.id());
        }
        assert_ne!(a.id(), NATIVE_ASSET);
    }

    #[test]
    fn malformed_descriptors_are_rejected() {
        assert_eq!(Descriptor::new("", "X", 0), Err(AssetError::EmptyName));
        assert_eq!(Descriptor::new("   ", "X", 0), Err(AssetError::EmptyName));
        assert_eq!(
            Descriptor::new("x".repeat(MAX_NAME + 1), "X", 0),
            Err(AssetError::NameTooLong)
        );
        assert_eq!(Descriptor::new("Name", "", 0), Err(AssetError::EmptySymbol));
        assert_eq!(
            Descriptor::new("Name", "X".repeat(MAX_SYMBOL + 1), 0),
            Err(AssetError::SymbolTooLong)
        );
        assert_eq!(
            Descriptor::new("Name", "X-Y", 0),
            Err(AssetError::SymbolNotAscii)
        );
        assert_eq!(
            Descriptor::new("Name", "X", MAX_DECIMALS + 1),
            Err(AssetError::DecimalsTooLarge)
        );
    }

    #[test]
    fn registration_rejects_duplicates() {
        let mut registry = Registry::new();
        let id = registry.register(token()).expect("register");
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.register(token()), Err(AssetError::Duplicate(id)));
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn ensure_is_idempotent_by_identity() {
        let mut registry = Registry::new();
        let id = registry.ensure(issued()).expect("ensure");
        assert_eq!(registry.ensure(issued()), Ok(id));
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn minting_accumulates_and_unknown_assets_fail() {
        let mut registry = Registry::new();
        let id = registry.register(token()).expect("register");
        assert_eq!(registry.mint(id, 10), Ok(10));
        assert_eq!(registry.mint(id, 5), Ok(15));
        assert_eq!(registry.get(&id).expect("asset").minted, 15);
        assert_eq!(registry.mint([9u8; 32], 1), Err(AssetError::Unknown([9u8; 32])));
        assert_eq!(registry.mint(id, 0), Err(AssetError::ZeroAmount));
    }

    #[test]
    fn overflow_is_rejected_without_mutating() {
        let mut registry = Registry::new();
        let id = registry.register(token()).expect("register");
        registry.mint(id, u64::MAX).expect("first");
        registry.mint(id, u64::MAX).expect("second");
        let before = registry.get(&id).expect("asset").minted;
        assert_eq!(before, u128::from(u64::MAX) * 2);
        // u128 cannot overflow from u64 additions here, but the atomic path is
        // still exercised: an unknown asset and a zero leave the registry intact.
        let snapshot = registry.clone();
        assert!(registry.mint([1u8; 32], 1).is_err());
        assert_eq!(registry, snapshot);
    }

    #[test]
    fn a_signed_mint_accumulates() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 100, [1u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Ok(100));
        assert_eq!(registry.get(&id).expect("asset").minted, 100);

        // A second mint for a different note accumulates.
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 5, [2u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Ok(105));
    }

    #[test]
    fn a_mint_carries_its_descriptor() {
        // A node that only has the chain can rebuild the registry: the record
        // registers the asset it mints.
        let mut registry = Registry::new();
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 7, [1u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Ok(7));
        let asset = registry.get(&mint.asset).expect("registered by the mint");
        assert_eq!(asset.descriptor, issued());
        assert_eq!(asset.minted, 7);
    }

    #[test]
    fn issuerless_assets_cannot_be_minted_by_record() {
        let mut registry = Registry::new();
        let id = registry.register(token()).expect("register");
        let mint = Mint::authorize(&ISSUER_SEED, token(), 1, [1u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Err(AssetError::NotIssuable(id)));
        assert_eq!(registry.get(&id).expect("asset").minted, 0);
    }

    #[test]
    fn a_foreign_key_cannot_mint() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let thief = [9u8; DSA_SEED_LEN];
        let mint = Mint::authorize(&thief, issued(), 1, [1u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Err(AssetError::WrongIssuer(id)));
        assert_eq!(registry.get(&id).expect("asset").minted, 0);
    }

    #[test]
    fn a_tampered_mint_is_rejected() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let good = Mint::authorize(&ISSUER_SEED, issued(), 1, [1u8; 32]);
        let renamed = Descriptor::issued(
            "Other",
            "SOLR",
            6,
            issued().policy.expect("policy").keys()[0],
        )
        .expect("descriptor");
        for tampered in [
            Mint {
                amount: 2,
                ..good.clone()
            },
            Mint {
                commitment: [2u8; 32],
                ..good.clone()
            },
            // The descriptor no longer derives the claimed id.
            Mint {
                descriptor: renamed,
                ..good.clone()
            },
            Mint {
                asset: [3u8; 32],
                ..good.clone()
            },
            Mint {
                approvals: vec![Approval {
                    signature: vec![0u8; good.approvals[0].signature.len()],
                    ..good.approvals[0].clone()
                }],
                ..good.clone()
            },
        ] {
            assert!(registry.apply_mint(&tampered).is_err(), "{tampered:?}");
        }
        assert_eq!(registry.get(&id).expect("asset").minted, 0);
    }

    #[test]
    fn one_authorisation_mints_once() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 10, [1u8; 32]);
        registry.apply_mint(&mint).expect("first");
        assert_eq!(
            registry.apply_mint(&mint),
            Err(AssetError::ReplayedMint([1u8; 32]))
        );
        assert_eq!(registry.get(&id).expect("asset").minted, 10);
    }

    #[test]
    fn a_renunciation_is_signed_by_the_issuer_and_fixes_the_supply() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let first = Mint::authorize(&ISSUER_SEED, issued(), 10, [1u8; 32]);
        assert_eq!(registry.apply_mint(&first), Ok(10));

        let renounce = Renounce::authorize(&ISSUER_SEED, issued());
        assert_eq!(registry.apply_renounce(&renounce), Ok(()));
        assert!(registry.get(&id).expect("asset").renounced);

        // Any later mint is refused, even a perfectly signed one.
        let later = Mint::authorize(&ISSUER_SEED, issued(), 1, [2u8; 32]);
        assert_eq!(registry.apply_mint(&later), Err(AssetError::Renounced(id)));
        assert_eq!(registry.get(&id).expect("asset").minted, 10);

        // Replaying the renunciation is a no-op, so a chain re-applies cleanly.
        assert_eq!(registry.apply_renounce(&renounce), Ok(()));
    }

    #[test]
    fn a_foreign_key_cannot_renounce() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let thief = [9u8; DSA_SEED_LEN];
        let forged = Renounce::authorize(&thief, issued());
        assert_eq!(registry.apply_renounce(&forged), Err(AssetError::WrongIssuer(id)));
        assert!(!registry.get(&id).expect("asset").renounced);
        // The supply is still mintable by the real issuer.
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 1, [1u8; 32]);
        assert_eq!(registry.apply_mint(&mint), Ok(1));
    }

    #[test]
    fn a_tampered_renunciation_is_rejected() {
        let mut registry = Registry::new();
        let id = registry.register(issued()).expect("register");
        let good = Renounce::authorize(&ISSUER_SEED, issued());
        for tampered in [
            Renounce {
                asset: [3u8; 32],
                ..good.clone()
            },
            Renounce {
                approvals: vec![Approval {
                    signature: vec![0u8; good.approvals[0].signature.len()],
                    ..good.approvals[0].clone()
                }],
                ..good.clone()
            },
            Renounce {
                descriptor: Descriptor::issued(
                    "Other",
                    "SOLR",
                    6,
                    issued().policy.expect("policy").keys()[0],
                )
                .expect("descriptor"),
                ..good.clone()
            },
        ] {
            assert!(registry.apply_renounce(&tampered).is_err(), "{tampered:?}");
        }
        assert!(!registry.get(&id).expect("asset").renounced);
    }

    #[test]
    fn renounce_records_round_trip_and_reject_non_canonical_input() {
        let record = Renounce::authorize(&ISSUER_SEED, issued());
        let raw = record.encode();
        assert_eq!(Renounce::decode(&raw).expect("decode"), record);
        for cut in 0..raw.len() {
            assert!(Renounce::decode(&raw[..cut]).is_err(), "prefix {cut}");
        }
        let mut longer = raw;
        longer.push(0);
        assert!(Renounce::decode(&longer).is_err());
    }

    #[test]
    fn mint_records_round_trip_and_reject_non_canonical_input() {
        let mint = Mint::authorize(&ISSUER_SEED, issued(), 77, [5u8; 32]);
        let raw = mint.encode();
        assert_eq!(Mint::decode(&raw).expect("decode"), mint);

        for cut in 0..raw.len() {
            assert!(Mint::decode(&raw[..cut]).is_err(), "prefix {cut}");
        }
        let mut longer = raw;
        longer.push(0);
        assert!(Mint::decode(&longer).is_err());
    }

    const SEEDS: [[u8; 32]; 4] = [[1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]];

    fn policy_of(seeds: &[[u8; 32]]) -> Policy {
        Policy::new(seeds.iter().map(|seed| issuer_key(&dsa_verifying_key(seed)))).expect("policy")
    }

    fn governed() -> Descriptor {
        Descriptor::issued_by("Solar", "SOLR", 6, policy_of(&SEEDS)).expect("governed")
    }

    #[test]
    fn policy_threshold_is_a_two_thirds_quorum() {
        assert_eq!(quorum(1), 1);
        assert_eq!(quorum(2), 2);
        assert_eq!(quorum(3), 3);
        assert_eq!(quorum(4), 3);
        assert_eq!(quorum(6), 5);
        assert_eq!(quorum(7), 5);
        assert_eq!(quorum(MAX_POLICY_KEYS), 11);
        assert_eq!(policy_of(&SEEDS).threshold(), 3);
    }

    #[test]
    fn a_policy_is_canonical_and_rejects_bad_sets() {
        let forward = policy_of(&SEEDS);
        let mut reversed = SEEDS;
        reversed.reverse();
        assert_eq!(policy_of(&reversed), forward, "the order is not part of the policy");
        assert_eq!(Policy::decode(&forward.encode()).expect("decode"), forward);

        assert_eq!(
            Policy::new([]),
            Err(AssetError::MalformedPolicy("the policy has no keys"))
        );
        let repeated = [SEEDS[0], SEEDS[0]];
        assert_eq!(
            Policy::new(repeated.map(|seed| issuer_key(&dsa_verifying_key(&seed)))),
            Err(AssetError::MalformedPolicy("the policy repeats a key"))
        );
        // A policy may be stricter than the quorum, never weaker.
        let keys = policy_of(&SEEDS).keys().to_vec();
        assert!(Policy::with_threshold(keys.clone(), 2).is_err());
        assert_eq!(
            Policy::with_threshold(keys.clone(), 4).expect("unanimous").threshold(),
            4
        );
    }

    #[test]
    fn a_quorum_of_the_policy_authorises_a_mint() {
        let mut registry = Registry::new();
        let id = registry.register(governed()).expect("register");

        let short = Mint::authorize_with(&SEEDS[..2], governed(), 10, [1u8; 32], false);
        assert_eq!(
            registry.apply_mint(&short),
            Err(AssetError::NotEnoughSignatures { have: 2, need: 3 })
        );

        let enough = Mint::authorize_with(&SEEDS[..3], governed(), 10, [1u8; 32], false);
        assert_eq!(registry.apply_mint(&enough), Ok(10));
        assert_eq!(registry.get(&id).expect("asset").minted, 10);
    }

    #[test]
    fn a_signer_counts_once_and_must_be_a_member() {
        let mut registry = Registry::new();
        let id = registry.register(governed()).expect("register");
        let twice = Mint::authorize_with(&[SEEDS[0], SEEDS[0], SEEDS[1]], governed(), 1, [1u8; 32], false);
        assert_eq!(
            registry.apply_mint(&twice),
            Err(AssetError::DuplicateSigner(id))
        );
        let outsider = Mint::authorize_with(&[[9u8; 32]], governed(), 1, [1u8; 32], false);
        assert_eq!(
            registry.apply_mint(&outsider),
            Err(AssetError::WrongIssuer(id))
        );
        assert_eq!(registry.get(&id).expect("asset").minted, 0);
    }

    #[test]
    fn the_cap_bounds_the_supply() {
        let mut registry = Registry::new();
        let capped = governed().with_cap(10);
        let id = registry.register(capped.clone()).expect("register");
        assert_eq!(registry.get(&id).expect("asset").remaining(), Some(10));

        let first = Mint::authorize_with(&SEEDS[..3], capped.clone(), 10, [1u8; 32], false);
        assert_eq!(registry.apply_mint(&first), Ok(10));
        assert_eq!(registry.get(&id).expect("asset").remaining(), Some(0));

        let over = Mint::authorize_with(&SEEDS[..3], capped, 1, [2u8; 32], false);
        assert_eq!(registry.apply_mint(&over), Err(AssetError::CapExceeded(id)));
        assert_eq!(registry.get(&id).expect("asset").minted, 10);
    }

    #[test]
    fn the_per_mint_rule_bounds_one_record() {
        let mut registry = Registry::new();
        let ruled = governed()
            .with_rule(IssuanceRule::PerMint { limit: 5 })
            .expect("rule");
        let id = registry.register(ruled.clone()).expect("register");
        let too_large = Mint::authorize_with(&SEEDS[..3], ruled.clone(), 6, [1u8; 32], false);
        assert_eq!(
            registry.apply_mint(&too_large),
            Err(AssetError::MintTooLarge { limit: 5 })
        );
        let fits = Mint::authorize_with(&SEEDS[..3], ruled, 5, [1u8; 32], false);
        assert_eq!(registry.apply_mint(&fits), Ok(5));
        assert_eq!(registry.get(&id).expect("asset").minted, 5);

        assert!(governed().with_rule(IssuanceRule::PerMint { limit: 0 }).is_err());
    }

    #[test]
    fn the_policy_cap_and_rule_are_part_of_the_asset_id() {
        let base = governed();
        let capped = base.clone().with_cap(10);
        let ruled = base
            .clone()
            .with_rule(IssuanceRule::PerMint { limit: 5 })
            .expect("rule");
        let other = Descriptor::issued_by("Solar", "SOLR", 6, policy_of(&SEEDS[..3]))
            .expect("governed");
        let ids = [base.id(), capped.id(), ruled.id(), other.id()];
        for (index, id) in ids.iter().enumerate() {
            assert!(!ids[..index].contains(id), "id {index} repeats an earlier one");
        }
        assert_eq!(
            Descriptor::decode(&capped.encode()).expect("decode"),
            capped
        );
    }

    #[test]
    fn a_final_mint_ends_the_supply_in_the_same_block() {
        let mut registry = Registry::new();
        let id = registry.register(governed()).expect("register");
        let last = Mint::authorize_with(&SEEDS[..3], governed(), 10, [1u8; 32], true);
        assert_eq!(registry.apply_mint(&last), Ok(10));
        assert!(registry.get(&id).expect("asset").renounced);

        // A later mint is refused even though it is perfectly signed.
        let later = Mint::authorize_with(&SEEDS[..3], governed(), 1, [2u8; 32], false);
        assert_eq!(registry.apply_mint(&later), Err(AssetError::Renounced(id)));

        // The flag is signed: flipping it on an ordinary record breaks the
        // signature, so no approval can be replayed as a renunciation.
        let mut tampered = Mint::authorize_with(&SEEDS[..3], governed(), 2, [3u8; 32], false);
        tampered.final_mint = true;
        assert_eq!(registry.apply_mint(&tampered), Err(AssetError::BadSignature(id)));
    }

    #[test]
    fn a_renunciation_needs_the_quorum_too() {
        let mut registry = Registry::new();
        let id = registry.register(governed()).expect("register");
        let short = Renounce::authorize_with(&SEEDS[..2], governed());
        assert!(registry.apply_renounce(&short).is_err());
        assert!(!registry.get(&id).expect("asset").renounced);
        let enough = Renounce::authorize_with(&SEEDS[..3], governed());
        assert_eq!(registry.apply_renounce(&enough), Ok(()));
        assert!(registry.get(&id).expect("asset").renounced);
        assert_eq!(registry.apply_renounce(&enough), Ok(()), "replay is a no-op");
    }

    #[test]
    fn approvals_round_trip_in_canonical_order() {
        let mint = Mint::authorize_with(&SEEDS[..3], governed(), 9, [4u8; 32], false);
        let commitments: Vec<_> = mint.approvals.iter().map(Approval::commitment).collect();
        let mut sorted = commitments.clone();
        sorted.sort_unstable();
        assert_eq!(commitments, sorted);
        assert_eq!(Mint::decode(&mint.encode()).expect("decode"), mint);

        // Decode refuses a record whose approvals are out of order.
        let mut shuffled = mint.clone();
        shuffled.approvals.reverse();
        assert!(Mint::decode(&shuffled.encode()).is_err());
    }
}
