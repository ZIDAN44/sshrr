//! Loading and saving the vault file.

use std::io;
use std::path::{Path, PathBuf};

use crate::model::Vault;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("could not write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} is not a valid vault file: {source}")]
    Parse { path: PathBuf, source: serde_json::Error },
}

/// The vault and the file it lives in.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
    pub vault: Vault,
}

impl Store {
    /// Open the vault at `path`. A missing file is an empty vault.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let path = path.into();
        let vault = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|source| StoreError::Parse { path: path.clone(), source })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vault { version: Vault::VERSION, ..Vault::default() },
            Err(source) => return Err(StoreError::Read { path, source }),
        };
        Ok(Self { path, vault })
    }

    /// Open the vault in the default location (see [`crate::paths::vault_file`]).
    pub fn open_default() -> Result<Self, StoreError> {
        Self::open(crate::paths::vault_file())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write the vault. Writes a sibling temp file and renames it over the old one, so a crash
    /// mid-write never leaves a truncated vault.
    pub fn save(&mut self) -> Result<(), StoreError> {
        self.vault.version = Vault::VERSION;
        let write_err = |source| StoreError::Write { path: self.path.clone(), source };
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(write_err)?;
        }
        let text = serde_json::to_string_pretty(&self.vault).map_err(|e| write_err(io::Error::other(e)))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(write_err)?;
        std::fs::rename(&tmp, &self.path).map_err(write_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Host;

    #[test]
    fn a_saved_vault_reopens_with_the_same_hosts() {
        let dir = std::env::temp_dir().join(format!("sshrr-store-{}", uuid::Uuid::new_v4()));
        let path = dir.join("vault.json");
        let mut store = Store::open(&path).expect("open empty");
        assert!(store.vault.hosts.is_empty());
        store.vault.upsert_host(Host { address: "10.0.0.5".into(), username: "root".into(), ..Host::default() });
        store.save().expect("save");

        let reopened = Store::open(&path).expect("reopen");
        assert_eq!(reopened.vault.hosts, store.vault.hosts);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_corrupt_file_is_an_error_not_an_empty_vault() {
        let dir = std::env::temp_dir().join(format!("sshrr-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("vault.json");
        std::fs::write(&path, "{ not json").expect("write");
        assert!(matches!(Store::open(&path), Err(StoreError::Parse { .. })));
        let _ = std::fs::remove_dir_all(dir);
    }
}
