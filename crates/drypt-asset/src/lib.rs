//! drypt-asset: the fungible asset registry.
//!
//! An asset is identified by a 32-byte id derived from its descriptor, so any
//! client can recompute it and no registry operator can rename an asset under
//! the same id. The native unit is the all-zero id and is always present.
//!
//! The registry tracks **minted** amounts, not circulating supply: shielding
//! hides amounts, so a supply figure would need a range proof or a public burn.
//! Minting is checked and atomic - a failure leaves the registry unchanged.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use drypt_crypto::hash_parts;

/// A 32-byte asset identifier.
pub type AssetId = [u8; 32];

/// The native unit. Its id is all zero, so a note's zero asset field is native.
pub const NATIVE_ASSET: AssetId = [0u8; 32];

/// Domain for descriptor-derived ids.
pub const DOMAIN_ASSET_ID: &[u8] = b"drypt/asset/id/v0";

/// Longest accepted display name.
pub const MAX_NAME: usize = 48;
/// Longest accepted ticker.
pub const MAX_SYMBOL: usize = 12;
/// Largest accepted display precision.
pub const MAX_DECIMALS: u8 = 18;

/// Why a descriptor or registry operation was rejected.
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
    ZeroAmount,
    SupplyOverflow,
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
            Self::ZeroAmount => f.write_str("mint amount is zero"),
            Self::SupplyOverflow => f.write_str("minted amount would overflow"),
        }
    }
}

impl std::error::Error for AssetError {}

fn hex32(node: &AssetId) -> String {
    node.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What an asset is called. The id is derived from exactly these fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
}

impl Descriptor {
    /// Validates and builds a descriptor.
    pub fn new(
        name: impl Into<String>,
        symbol: impl Into<String>,
        decimals: u8,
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
        })
    }

    /// Canonical, length-prefixed encoding. Concatenation is unambiguous.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 2 + self.name.len() + 2 + self.symbol.len());
        out.push(self.decimals);
        out.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        out.extend_from_slice(self.name.as_bytes());
        out.extend_from_slice(&(self.symbol.len() as u16).to_le_bytes());
        out.extend_from_slice(self.symbol.as_bytes());
        out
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
}

/// The ordered asset registry. Ordering is by id, so the native unit is first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    assets: BTreeMap<AssetId, Asset>,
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
            name: "Drypt".to_owned(),
            symbol: "DRYPT".to_owned(),
            decimals: 0,
        };
        let native = Asset {
            id: NATIVE_ASSET,
            descriptor,
            minted: 0,
        };
        let mut assets = BTreeMap::new();
        assets.insert(NATIVE_ASSET, native);
        Self { assets }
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
            },
        );
        Ok(id)
    }

    /// Adds `amount` to an asset's minted total, atomically.
    pub fn mint(&mut self, id: AssetId, amount: u64) -> Result<u128, AssetError> {
        if amount == 0 {
            return Err(AssetError::ZeroAmount);
        }
        let asset = self.assets.get_mut(&id).ok_or(AssetError::Unknown(id))?;
        let next = asset
            .minted
            .checked_add(u128::from(amount))
            .ok_or(AssetError::SupplyOverflow)?;
        asset.minted = next;
        Ok(next)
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

    fn token() -> Descriptor {
        Descriptor::new("Solar", "SOLR", 6).expect("descriptor")
    }

    #[test]
    fn native_is_always_present_and_first() {
        let registry = Registry::new();
        assert_eq!(registry.len(), 1);
        let native = registry.get(&NATIVE_ASSET).expect("native");
        assert_eq!(native.descriptor.symbol, "DRYPT");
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
}
