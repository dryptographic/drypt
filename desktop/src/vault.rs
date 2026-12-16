//! The desktop vault: one master key in the OS keychain that seals the
//! portal's custody document.
//!
//! The key never enters `settings.json` and never leaves this process: the
//! portal asks the shell to seal and open its document, so the webview holds
//! only ciphertext while the vault is locked. Sealed tokens are
//! `nonce || ciphertext` in hex, ChaCha20-Poly1305 with the master key.

use std::sync::Mutex;

use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, KeyInit},
};
use crate::keychain::{KeyringStore, SecretError, SecretStore};
use serde::Serialize;
use thiserror::Error;

/// Keychain entry name of the master key, under `org.drypt.desktop`.
pub const MASTER_KEY: &str = "vault.master";

/// Nonce length of ChaCha20-Poly1305, prepended to every sealed token.
const NONCE_LEN: usize = 12;
/// Master key length in bytes.
const KEY_LEN: usize = 32;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("the vault is locked")]
    Locked,
    #[error("the vault has no master key yet")]
    Uninitialized,
    #[error("the vault already has a master key")]
    AlreadyInitialized,
    #[error("the master key is not 32 bytes of hex")]
    Key,
    #[error("the sealed document is malformed")]
    Token,
    #[error("this key does not open the document")]
    WrongKey,
    #[error("the OS random number generator failed: {0}")]
    Random(String),
    #[error("keychain: {0}")]
    Secret(#[from] SecretError),
}

/// What the portal renders: whether a master key exists at rest, and whether
/// this session holds it in memory.
#[derive(Serialize)]
pub struct VaultStatus {
    pub initialized: bool,
    pub unlocked: bool,
}

pub struct Vault<S: SecretStore = KeyringStore> {
    secrets: S,
    key: Mutex<Option<String>>,
}

impl<S: SecretStore> Vault<S> {
    pub fn new(secrets: S) -> Self {
        Self {
            secrets,
            key: Mutex::new(None),
        }
    }

    pub fn status(&self) -> Result<VaultStatus, VaultError> {
        Ok(VaultStatus {
            initialized: self.secrets.get(MASTER_KEY)?.is_some(),
            unlocked: self.key.lock().unwrap().is_some(),
        })
    }

    /// Creates the master key on first run and leaves the vault unlocked.
    pub fn init(&self) -> Result<VaultStatus, VaultError> {
        if self.secrets.get(MASTER_KEY)?.is_some() {
            return Err(VaultError::AlreadyInitialized);
        }
        let mut key = [0u8; KEY_LEN];
        getrandom::fill(&mut key).map_err(|error| VaultError::Random(error.to_string()))?;
        let encoded = hex::encode(key);
        self.secrets.set(MASTER_KEY, &encoded)?;
        *self.key.lock().unwrap() = Some(encoded);
        self.status()
    }

    /// Reads the master key from the keychain into this session.
    pub fn unlock(&self) -> Result<VaultStatus, VaultError> {
        let key = self
            .secrets
            .get(MASTER_KEY)?
            .ok_or(VaultError::Uninitialized)?;
        *self.key.lock().unwrap() = Some(key);
        self.status()
    }

    /// Drops the in-memory key; the keychain copy stays.
    pub fn lock(&self) -> Result<VaultStatus, VaultError> {
        *self.key.lock().unwrap() = None;
        self.status()
    }

    /// Erases the master key at rest and drops the session copy: every sealed
    /// document becomes unrecoverable. This is the one destructive vault
    /// operation, kept here so the webview never addresses the key by name.
    pub fn forget(&self) -> Result<VaultStatus, VaultError> {
        self.secrets.delete(MASTER_KEY)?;
        *self.key.lock().unwrap() = None;
        self.status()
    }

    fn cipher(&self) -> Result<ChaCha20Poly1305, VaultError> {
        let key = self.key.lock().unwrap();
        let key = key.as_ref().ok_or(VaultError::Locked)?;
        let bytes = hex::decode(key).map_err(|_| VaultError::Key)?;
        ChaCha20Poly1305::new_from_slice(&bytes).map_err(|_| VaultError::Key)
    }

    /// Seals a document: `hex(nonce || ciphertext)`.
    pub fn seal(&self, plaintext: &str) -> Result<String, VaultError> {
        let cipher = self.cipher()?;
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|error| VaultError::Random(error.to_string()))?;
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), plaintext.as_bytes())
            .map_err(|_| VaultError::Token)?;
        Ok(hex::encode([nonce.as_slice(), sealed.as_slice()].concat()))
    }

    /// Opens a token produced by [`Vault::seal`].
    pub fn open(&self, token: &str) -> Result<String, VaultError> {
        let cipher = self.cipher()?;
        let raw = hex::decode(token).map_err(|_| VaultError::Token)?;
        if raw.len() <= NONCE_LEN {
            return Err(VaultError::Token);
        }
        let (nonce, sealed) = raw.split_at(NONCE_LEN);
        let opened = cipher
            .decrypt(Nonce::from_slice(nonce), sealed)
            .map_err(|_| VaultError::WrongKey)?;
        String::from_utf8(opened).map_err(|_| VaultError::Token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::MemoryStore;

    #[test]
    fn init_seal_lock_unlock_round_trip() {
        let vault = Vault::new(MemoryStore::default());
        assert!(!vault.status().unwrap().initialized);
        assert!(matches!(vault.unlock(), Err(VaultError::Uninitialized)));

        let status = vault.init().unwrap();
        assert!(status.initialized && status.unlocked);

        let sealed = vault.seal("{\"notes\":[]}").unwrap();
        assert_eq!(vault.open(&sealed).unwrap(), "{\"notes\":[]}");

        let status = vault.lock().unwrap();
        assert!(status.initialized && !status.unlocked);
        assert!(matches!(vault.seal("x"), Err(VaultError::Locked)));
        assert!(matches!(vault.open(&sealed), Err(VaultError::Locked)));

        let status = vault.unlock().unwrap();
        assert!(status.unlocked);
        assert_eq!(vault.open(&sealed).unwrap(), "{\"notes\":[]}");
    }

    #[test]
    fn init_is_not_repeated() {
        let vault = Vault::new(MemoryStore::default());
        vault.init().unwrap();
        assert!(matches!(vault.init(), Err(VaultError::AlreadyInitialized)));
    }

    #[test]
    fn a_wrong_key_does_not_open() {
        let vault = Vault::new(MemoryStore::default());
        vault.init().unwrap();
        let sealed = vault.seal("secret").unwrap();

        let other = Vault::new(MemoryStore::default());
        other.init().unwrap();
        assert!(matches!(other.open(&sealed), Err(VaultError::WrongKey)));
        assert!(matches!(other.open("zz"), Err(VaultError::Token)));
        assert!(matches!(other.open("00"), Err(VaultError::Token)));
    }

    #[test]
    fn forget_erases_the_master_key() {
        let vault = Vault::new(MemoryStore::default());
        vault.init().unwrap();
        let status = vault.forget().unwrap();
        assert!(!status.initialized && !status.unlocked);
        assert!(vault.secrets.get(MASTER_KEY).unwrap().is_none());
        assert!(matches!(vault.unlock(), Err(VaultError::Uninitialized)));
    }

    #[test]
    fn the_master_key_lives_in_the_keychain_not_in_settings() {
        let store = MemoryStore::default();
        let vault = Vault::new(store);
        vault.init().unwrap();
        assert!(vault.secrets.get(MASTER_KEY).unwrap().is_some());
        vault.lock().unwrap();
        // Locking drops the session copy but not the keychain entry.
        assert!(vault.secrets.get(MASTER_KEY).unwrap().is_some());
    }
}
