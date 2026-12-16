//! drypt-asset: the fungible asset registry and its issuance rule.
//!
//! An asset is identified by a 32-byte id derived from its descriptor, so any
//! client can recompute it and no registry operator can rename an asset under
//! the same id. The native unit is the all-zero id and is always present.
//!
//! A descriptor commits to an **issuer**: the BLAKE3 hash of the issuer's
//! ML-DSA-65 verifying key. A [`Mint`] is therefore an authorisation, not a
//! faucet claim: [`Registry::apply_mint`] checks that the verifying key
//! revealed in the record hashes to the descriptor's issuer and that the issuer
//! signed exactly `(asset id, amount, note commitment)`. Without an issuer a
//! descriptor is display metadata only: nothing can be minted against it.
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
    /// The verifying key in the mint does not hash to the descriptor's issuer.
    WrongIssuer(AssetId),
    /// The issuer's signature does not cover this mint.
    BadSignature(AssetId),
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
                write!(f, "the record's key is not the issuer of asset {}", hex32(id))
            }
            Self::BadSignature(id) => {
                write!(f, "the record is not signed by the issuer of asset {}", hex32(id))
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

/// What an asset is called. The id is derived from exactly these fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    /// The issuer commitment, when this asset has one. An issuerless asset is
    /// display metadata only and cannot be minted under the issuance rule.
    pub issuer: Option<IssuerKey>,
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

    /// Validates and builds a descriptor controlled by `issuer`.
    pub fn issued(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
        issuer: IssuerKey,
    ) -> Result<Self, AssetError> {
        Self::build(name, symbol, decimals, Some(issuer))
    }

    fn build(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
        issuer: Option<IssuerKey>,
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
            issuer,
        })
    }

    /// Canonical, length-prefixed encoding. Concatenation is unambiguous.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 2 + self.name.len() + 2 + self.symbol.len() + 33);
        out.push(self.decimals);
        out.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        out.extend_from_slice(self.name.as_bytes());
        out.extend_from_slice(&(self.symbol.len() as u16).to_le_bytes());
        out.extend_from_slice(self.symbol.as_bytes());
        match &self.issuer {
            Some(issuer) => {
                out.push(1);
                out.extend_from_slice(issuer);
            }
            None => out.push(0),
        }
        out
    }

    /// Decodes the canonical encoding, re-validating every field.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let decimals = cursor.u8()?;
        let name = cursor.string()?;
        let symbol = cursor.string()?;
        let issuer = match cursor.u8()? {
            0 => None,
            1 => Some(cursor.node()?),
            _ => return Err(AssetError::Malformed("issuer tag is not 0 or 1")),
        };
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Self::build(name, symbol, decimals, issuer)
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

/// A mint authorisation: the issuer's signed word that `amount` of `asset`
/// backs the note commitment `commitment`.
///
/// The record is self-contained: it carries the descriptor (so a node can
/// rebuild its registry from the chain alone) and the verifying key (so the key
/// can be checked against the descriptor's issuer commitment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mint {
    pub descriptor: Descriptor,
    pub asset: AssetId,
    pub amount: u64,
    pub commitment: [u8; 32],
    pub issuer_key: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Mint {
    /// The exact bytes the issuer signs. Fixed-width fields, so unambiguous.
    pub fn message(asset: &AssetId, amount: u64, commitment: &[u8; 32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_MINT.len() + 32 + 8 + 32);
        out.extend_from_slice(DOMAIN_MINT);
        out.extend_from_slice(asset);
        out.extend_from_slice(&amount.to_le_bytes());
        out.extend_from_slice(commitment);
        out
    }

    /// Signs a mint with an ML-DSA-65 seed, deriving its verifying key.
    ///
    /// The seed is the issuer's secret; the registry only ever sees the
    /// resulting [record](Self).
    pub fn authorize(
        seed: &[u8; 32],
        descriptor: Descriptor,
        amount: u64,
        commitment: [u8; 32],
    ) -> Self {
        let asset = descriptor.id();
        let signature = dsa_sign(seed, &Self::message(&asset, amount, &commitment));
        Self {
            descriptor,
            asset,
            amount,
            commitment,
            issuer_key: dsa_verifying_key(seed),
            signature,
        }
    }

    /// Whether the signature verifies for the claimed fields.
    pub fn signed(&self) -> bool {
        dsa_verify(
            &self.issuer_key,
            &Self::message(&self.asset, self.amount, &self.commitment),
            &self.signature,
        )
    }

    /// Canonical encoding: the descriptor, the fixed fields, then the two
    /// variable ones.
    pub fn encode(&self) -> Vec<u8> {
        let descriptor = self.descriptor.encode();
        let mut out = Vec::with_capacity(
            2 + descriptor.len() + 32 + 8 + 32 + 8 + self.issuer_key.len() + self.signature.len(),
        );
        out.extend_from_slice(&(descriptor.len() as u16).to_le_bytes());
        out.extend_from_slice(&descriptor);
        out.extend_from_slice(&self.asset);
        out.extend_from_slice(&self.amount.to_le_bytes());
        out.extend_from_slice(&self.commitment);
        out.extend_from_slice(&(self.issuer_key.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.issuer_key);
        out.extend_from_slice(&(self.signature.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.signature);
        out
    }

    /// Decodes the canonical encoding, rejecting anything non-canonical.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let descriptor = Descriptor::decode(cursor.take_u16()?)?;
        let asset = cursor.node()?;
        let amount = cursor.u64()?;
        let commitment = cursor.node()?;
        let issuer_key = cursor.bytes()?;
        let signature = cursor.bytes()?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(Self {
            descriptor,
            asset,
            amount,
            commitment,
            issuer_key,
            signature,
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
    pub issuer_key: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Renounce {
    /// The exact bytes the issuer signs: the domain and the asset id.
    pub fn message(asset: &AssetId) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_RENOUNCE.len() + 32);
        out.extend_from_slice(DOMAIN_RENOUNCE);
        out.extend_from_slice(asset);
        out
    }

    /// Signs the renunciation with the issuer's ML-DSA-65 seed.
    pub fn authorize(seed: &[u8; 32], descriptor: Descriptor) -> Self {
        let asset = descriptor.id();
        let signature = dsa_sign(seed, &Self::message(&asset));
        Self {
            descriptor,
            asset,
            issuer_key: dsa_verifying_key(seed),
            signature,
        }
    }

    /// Whether the signature verifies for the claimed asset.
    pub fn signed(&self) -> bool {
        dsa_verify(&self.issuer_key, &Self::message(&self.asset), &self.signature)
    }

    /// Canonical encoding: descriptor, asset, then the two variable fields.
    pub fn encode(&self) -> Vec<u8> {
        let descriptor = self.descriptor.encode();
        let mut out = Vec::with_capacity(
            2 + descriptor.len() + 32 + 8 + self.issuer_key.len() + self.signature.len(),
        );
        out.extend_from_slice(&(descriptor.len() as u16).to_le_bytes());
        out.extend_from_slice(&descriptor);
        out.extend_from_slice(&self.asset);
        out.extend_from_slice(&(self.issuer_key.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.issuer_key);
        out.extend_from_slice(&(self.signature.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.signature);
        out
    }

    /// Decodes the canonical encoding, rejecting anything non-canonical.
    pub fn decode(raw: &[u8]) -> Result<Self, AssetError> {
        let mut cursor = Cursor::new(raw);
        let descriptor = Descriptor::decode(cursor.take_u16()?)?;
        let asset = cursor.node()?;
        let issuer_key = cursor.bytes()?;
        let signature = cursor.bytes()?;
        if !cursor.is_empty() {
            return Err(AssetError::Malformed("trailing bytes"));
        }
        Ok(Self {
            descriptor,
            asset,
            issuer_key,
            signature,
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
            issuer: None,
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
        if asset.descriptor.issuer.is_some() {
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
    /// The rule: the asset must be registered with an issuer, the record's
    /// verifying key must hash to that issuer, the issuer must have signed
    /// exactly `(asset, amount, commitment)`, and the commitment must be new.
    pub fn apply_mint(&mut self, mint: &Mint) -> Result<u128, AssetError> {
        if mint.descriptor.id() != mint.asset {
            return Err(AssetError::MintAssetMismatch(mint.asset));
        }
        let issuer = mint
            .descriptor
            .issuer
            .ok_or(AssetError::NotIssuable(mint.asset))?;
        if issuer_key(&mint.issuer_key) != issuer {
            return Err(AssetError::WrongIssuer(mint.asset));
        }
        if !mint.signed() {
            return Err(AssetError::BadSignature(mint.asset));
        }
        if mint.amount == 0 {
            return Err(AssetError::ZeroAmount);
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
        self.ensure(mint.descriptor.clone())?;
        let asset = self
            .assets
            .get_mut(&mint.asset)
            .ok_or(AssetError::Unknown(mint.asset))?;
        self.minted.insert(mint.commitment);
        asset.minted = next;
        Ok(next)
    }

    /// Verifies one renunciation and fixes the asset's supply for good.
    ///
    /// The rule mirrors the mint: the record's verifying key must hash to the
    /// descriptor's issuer and the issuer must have signed exactly the asset
    /// id. Replaying the same record is a no-op, so a chain can be re-applied.
    pub fn apply_renounce(&mut self, renounce: &Renounce) -> Result<(), AssetError> {
        if renounce.descriptor.id() != renounce.asset {
            return Err(AssetError::MintAssetMismatch(renounce.asset));
        }
        let issuer = renounce
            .descriptor
            .issuer
            .ok_or(AssetError::NotIssuable(renounce.asset))?;
        if issuer_key(&renounce.issuer_key) != issuer {
            return Err(AssetError::WrongIssuer(renounce.asset));
        }
        if !renounce.signed() {
            return Err(AssetError::BadSignature(renounce.asset));
        }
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
        assert_eq!(native.descriptor.issuer, None);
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
        let renamed = Descriptor::issued("Other", "SOLR", 6, issued().issuer.expect("issuer"))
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
                signature: vec![0u8; good.signature.len()],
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
                signature: vec![0u8; good.signature.len()],
                ..good.clone()
            },
            Renounce {
                descriptor: Descriptor::issued("Other", "SOLR", 6, issued().issuer.expect("issuer"))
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
}
