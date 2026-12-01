//! Passwords, passphrases and imported private keys.
//!
//! Secrets never go into `vault.json`. They live in the operating system's credential store
//! (Windows Credential Manager, macOS Keychain, the Secret Service on Linux). When that store
//! is unavailable — a Linux box without a keyring daemon, say — [`SecretStore::open`] falls
//! back to memory and reports it, so the UI can tell the user nothing will be remembered.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

/// Service name under which every sshrr secret is filed in the OS store.
const SERVICE: &str = "sshrr";

/// Which secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKey {
    HostPassword(Uuid),
    IdentityPassphrase(Uuid),
    IdentityPrivateKey(Uuid),
}

impl SecretKey {
    fn account(self) -> String {
        match self {
            Self::HostPassword(id) => format!("host:{id}:password"),
            Self::IdentityPassphrase(id) => format!("identity:{id}:passphrase"),
            Self::IdentityPrivateKey(id) => format!("identity:{id}:private-key"),
        }
    }
}

#[derive(Debug, Clone)]
enum Backend {
    Os,
    Memory(Arc<Mutex<HashMap<SecretKey, String>>>),
}

/// Handle to the secret store. Cheap to clone; clones share the same backend.
#[derive(Debug, Clone)]
pub struct SecretStore {
    backend: Backend,
    /// Why the OS store could not be used, when it couldn't.
    fallback_reason: Option<String>,
}

impl SecretStore {
    /// Use the OS credential store, or memory if it can't be opened.
    pub fn open() -> Self {
        match keyring::Entry::store_status() {
            Ok(()) => Self { backend: Backend::Os, fallback_reason: None },
            Err(e) => {
                log::warn!("OS credential store unavailable, secrets will not be saved: {e}");
                Self { backend: Backend::Memory(Arc::default()), fallback_reason: Some(e.to_string()) }
            }
        }
    }

    /// A store that only keeps secrets in memory (tests, the CLI's `--no-keyring`).
    pub fn memory() -> Self {
        Self { backend: Backend::Memory(Arc::default()), fallback_reason: None }
    }

    /// Why secrets are kept in memory only, if they are because the OS store failed.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    pub fn is_persistent(&self) -> bool {
        matches!(self.backend, Backend::Os)
    }

    /// Read a secret. Missing secrets and store errors both read as `None`; errors are logged.
    pub fn get(&self, key: SecretKey) -> Option<String> {
        match &self.backend {
            Backend::Memory(map) => map.lock().ok().and_then(|m| m.get(&key).cloned()),
            Backend::Os => match keyring::Entry::new(SERVICE, &key.account()).and_then(|e| e.get_password()) {
                Ok(s) => Some(s),
                Err(keyring::Error::NoEntry) => None,
                Err(e) => {
                    log::warn!("could not read secret {}: {e}", key.account());
                    None
                }
            },
        }
    }

    /// Store a secret; an empty value deletes it.
    pub fn set(&self, key: SecretKey, value: &str) -> Result<(), String> {
        if value.is_empty() {
            return self.delete(key);
        }
        match &self.backend {
            Backend::Memory(map) => {
                if let Ok(mut m) = map.lock() {
                    m.insert(key, value.to_owned());
                }
                Ok(())
            }
            Backend::Os => keyring::Entry::new(SERVICE, &key.account()).and_then(|e| e.set_password(value)).map_err(|e| e.to_string()),
        }
    }

    pub fn delete(&self, key: SecretKey) -> Result<(), String> {
        match &self.backend {
            Backend::Memory(map) => {
                if let Ok(mut m) = map.lock() {
                    m.remove(&key);
                }
                Ok(())
            }
            Backend::Os => match keyring::Entry::new(SERVICE, &key.account()).and_then(|e| e.delete_credential()) {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    pub fn has(&self, key: SecretKey) -> bool {
        self.get(key).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_an_empty_secret_deletes_it() {
        let store = SecretStore::memory();
        let key = SecretKey::HostPassword(Uuid::new_v4());
        store.set(key, "hunter2").expect("set");
        assert!(store.has(key));
        store.set(key, "").expect("clear");
        assert!(!store.has(key));
    }

    #[test]
    fn secrets_of_different_kinds_do_not_collide() {
        let id = Uuid::new_v4();
        let store = SecretStore::memory();
        store.set(SecretKey::IdentityPassphrase(id), "a").expect("set");
        assert!(store.get(SecretKey::IdentityPrivateKey(id)).is_none());
        assert_ne!(SecretKey::HostPassword(id).account(), SecretKey::IdentityPassphrase(id).account());
    }
}
