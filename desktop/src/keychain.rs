//! OS keychain access for secrets the shell holds on the user's behalf.
//!
//! Secrets (provider keys, connector tokens) never live in `settings.json`:
//! they go to the platform keychain under [`SERVICE`], addressed by name. The
//! [`SecretStore`] trait keeps the shell testable without touching the user's
//! real keychain.

#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::Mutex;

use keyring::Entry;
use thiserror::Error;

/// Keychain service the desktop entries live under.
pub const SERVICE: &str = "org.drypt.desktop";

/// Longest accepted secret name.
const MAX_NAME: usize = 128;

/// Why a secret could not be read or written.
#[derive(Debug, Error)]
pub enum SecretError {
    #[error("secret name must be 1-{MAX_NAME} characters of letters, digits, '.', '-' or '_'")]
    Name,
    #[error("secret must not be empty")]
    Empty,
    #[error("keychain: {0}")]
    Keyring(#[from] keyring::Error),
}

/// Named secrets held outside the app's files.
pub trait SecretStore {
    fn set(&self, name: &str, secret: &str) -> Result<(), SecretError>;
    fn get(&self, name: &str) -> Result<Option<String>, SecretError>;
    fn delete(&self, name: &str) -> Result<(), SecretError>;
}

/// The real store: macOS Keychain, Windows Credential Manager, or the Secret
/// Service, depending on the platform.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyringStore;

impl KeyringStore {
    pub fn new() -> Self {
        Self
    }
}

fn entry(name: &str) -> Result<Entry, SecretError> {
    validate_name(name)?;
    Ok(Entry::new(SERVICE, name)?)
}

fn validate_name(name: &str) -> Result<(), SecretError> {
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if valid { Ok(()) } else { Err(SecretError::Name) }
}

impl SecretStore for KeyringStore {
    fn set(&self, name: &str, secret: &str) -> Result<(), SecretError> {
        if secret.is_empty() {
            return Err(SecretError::Empty);
        }
        entry(name)?.set_password(secret)?;
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        match entry(name)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// In-memory store for tests and headless runs.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct MemoryStore {
    secrets: Mutex<BTreeMap<String, String>>,
}

#[cfg(test)]
impl SecretStore for MemoryStore {
    fn set(&self, name: &str, secret: &str) -> Result<(), SecretError> {
        validate_name(name)?;
        if secret.is_empty() {
            return Err(SecretError::Empty);
        }
        self.secrets
            .lock()
            .unwrap()
            .insert(name.to_owned(), secret.to_owned());
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        validate_name(name)?;
        Ok(self.secrets.lock().unwrap().get(name).cloned())
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        validate_name(name)?;
        self.secrets.lock().unwrap().remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_round_trip_and_delete() {
        let store = MemoryStore::default();
        assert_eq!(store.get("provider-key").unwrap(), None);
        store.set("provider-key", "sk-secret").unwrap();
        assert_eq!(store.get("provider-key").unwrap().as_deref(), Some("sk-secret"));
        store.delete("provider-key").unwrap();
        assert_eq!(store.get("provider-key").unwrap(), None);
        store.delete("provider-key").unwrap();
    }

    #[test]
    fn empty_secrets_are_refused() {
        let store = MemoryStore::default();
        assert!(matches!(store.set("key", ""), Err(SecretError::Empty)));
        assert_eq!(store.get("key").unwrap(), None);
    }

    #[test]
    fn names_are_validated() {
        for good in ["key", "provider.api-key_1", &"a".repeat(MAX_NAME)] {
            assert!(validate_name(good).is_ok(), "{good:?} should be valid");
        }
        for bad in ["", "with space", "line\nbreak", "sl/ash", &"a".repeat(MAX_NAME + 1)] {
            assert!(validate_name(bad).is_err(), "{bad:?} should be invalid");
        }
    }
}
