//! sshrr-core: the host vault model, its on-disk store and the secret store.
//!
//! Nothing in this crate talks to the network or draws UI. Hosts, groups and identities are
//! plain data saved as JSON in the user's config directory; passwords, passphrases and
//! imported private keys live in the operating system's credential store (see [`secrets`]).

pub mod build_info;
pub mod model;
pub mod paths;
pub mod secrets;
pub mod store;

pub use model::{Backspace, Group, Host, Identity, IdentityKind, Vault};
pub use secrets::{SecretKey, SecretStore};
pub use store::{Store, StoreError};
