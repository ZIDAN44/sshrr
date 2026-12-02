//! Where sshrr keeps its files.

use std::path::PathBuf;
use std::sync::OnceLock;

static OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Use `dir` for every sshrr file for the rest of the process (tests, portable installs).
/// Only the first call has an effect; returns whether it did.
pub fn set_config_dir(dir: impl Into<PathBuf>) -> bool {
    OVERRIDE.set(dir.into()).is_ok()
}

/// Environment variable that moves every sshrr file to another directory (tests, portable use).
pub const CONFIG_DIR_ENV: &str = "SSHRR_CONFIG_DIR";

/// The directory holding `vault.json` and `known_hosts`.
///
/// [`set_config_dir`] wins, then [`CONFIG_DIR_ENV`]. Otherwise
/// `%APPDATA%\sshrr\sshrr\config` on Windows, `~/Library/Application Support/dev.sshrr.sshrr`
/// on macOS, `$XDG_CONFIG_HOME/sshrr` on Linux.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = OVERRIDE.get() {
        return dir.clone();
    }
    if let Some(dir) = std::env::var_os(CONFIG_DIR_ENV).filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    directories::ProjectDirs::from("dev", "sshrr", "sshrr").map(|d| d.config_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from(".sshrr"))
}

/// Where downloaded updates wait to be installed: a cache folder, not the (on Windows, roaming)
/// config folder. Under the config folder when that was moved ([`set_config_dir`],
/// [`CONFIG_DIR_ENV`]), so tests and portable use stay in one place.
///
/// `%LOCALAPPDATA%\sshrr\sshrr\cache\updates` on Windows, `~/Library/Caches/dev.sshrr.sshrr/updates`
/// on macOS, `$XDG_CACHE_HOME/sshrr/updates` on Linux.
pub fn updates_dir() -> PathBuf {
    let moved = OVERRIDE.get().is_some() || std::env::var_os(CONFIG_DIR_ENV).is_some_and(|d| !d.is_empty());
    let cache = if moved { None } else { directories::ProjectDirs::from("dev", "sshrr", "sshrr").map(|d| d.cache_dir().to_path_buf()) };
    cache.unwrap_or_else(|| config_dir().join("cache")).join("updates")
}

/// The vault file.
pub fn vault_file() -> PathBuf {
    config_dir().join("vault.json")
}

/// Host keys sshrr has accepted. sshrr writes only this file.
pub fn known_hosts_file() -> PathBuf {
    config_dir().join("known_hosts")
}

/// The user's OpenSSH `~/.ssh/known_hosts`, read (never written) so hosts already trusted by
/// `ssh` are trusted here too.
pub fn openssh_known_hosts_file() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().join(".ssh").join("known_hosts"))
}

/// The user's `~/.ssh` directory, where the key file picker starts.
pub fn openssh_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().join(".ssh"))
}
