//! Hosts, groups and identities: the data the user edits in the vault.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Default SSH port.
pub const DEFAULT_PORT: u16 = 22;
/// Terminal type sent with the PTY request unless the host overrides it.
pub const DEFAULT_TERM: &str = "xterm-256color";

/// What the Backspace key sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Backspace {
    /// DEL (0x7f), what nearly every modern system expects.
    #[default]
    Default,
    /// Ctrl+H (0x08), for older systems.
    CtrlH,
}

impl Backspace {
    /// The byte the key sends.
    pub fn byte(self) -> u8 {
        match self {
            Self::Default => 0x7f,
            Self::CtrlH => 0x08,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::CtrlH => "Ctrl+H",
        }
    }
}

/// A saved server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Host {
    pub id: Uuid,
    /// Name shown in the vault; the address is shown when it is empty.
    pub label: String,
    /// IP address or host name.
    pub address: String,
    pub port: u16,
    pub username: String,
    /// The group this host sits in.
    pub group: Option<Uuid>,
    pub tags: Vec<String>,
    pub backspace: Backspace,
    /// Key, certificate or security-key identity from the keychain.
    pub identity: Option<Uuid>,
    /// Also offer every key held by the running SSH agent.
    pub use_agent: bool,
    /// Terminal type for the PTY request (`TERM` on the server).
    pub term_type: String,
    /// Typed into the shell right after it opens. Empty means none.
    pub startup_command: String,
    /// Seconds between keep-alive messages; 0 turns them off.
    pub keepalive_secs: u32,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            label: String::new(),
            address: String::new(),
            port: DEFAULT_PORT,
            username: String::new(),
            group: None,
            tags: Vec::new(),
            backspace: Backspace::Default,
            identity: None,
            use_agent: false,
            term_type: DEFAULT_TERM.to_owned(),
            startup_command: String::new(),
            keepalive_secs: 30,
        }
    }
}

impl Host {
    /// The label, or `user@address` when no label is set.
    pub fn display_name(&self) -> String {
        if !self.label.trim().is_empty() {
            return self.label.trim().to_owned();
        }
        self.target()
    }

    /// `user@address[:port]`, as typed on an `ssh` command line.
    pub fn target(&self) -> String {
        let mut s = String::new();
        if !self.username.is_empty() {
            s.push_str(&self.username);
            s.push('@');
        }
        s.push_str(&self.address);
        if self.port != DEFAULT_PORT {
            s.push(':');
            s.push_str(&self.port.to_string());
        }
        s
    }

    /// Problems that stop a connection, in the order the editor shows them.
    pub fn validate(&self) -> Vec<&'static str> {
        let mut problems = Vec::new();
        if self.address.trim().is_empty() {
            problems.push("Enter an IP address or host name.");
        } else if self.address.trim().contains(char::is_whitespace) {
            problems.push("The address can't contain spaces.");
        }
        if self.port == 0 {
            problems.push("The port must be between 1 and 65535.");
        }
        problems
    }

    /// Whether the host matches a search string (label, address, user or tag).
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        self.label.to_lowercase().contains(&q)
            || self.address.to_lowercase().contains(&q)
            || self.username.to_lowercase().contains(&q)
            || self.tags.iter().any(|t| t.to_lowercase().contains(&q))
    }
}

/// A folder of hosts. Groups nest through `parent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub parent: Option<Uuid>,
}

/// What kind of credential an identity holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum IdentityKind {
    /// A private key (OpenSSH, PEM or PuTTY format).
    #[default]
    Key,
    /// A private key plus an OpenSSH certificate signed by a CA.
    Certificate,
    /// A hardware security key (`sk-*` key types); signing goes through the SSH agent.
    Fido2,
}

impl IdentityKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Key => "Key",
            Self::Certificate => "Certificate",
            Self::Fido2 => "FIDO2",
        }
    }
}

/// A key, certificate or security key the user can attach to hosts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Identity {
    pub id: Uuid,
    pub label: String,
    pub kind: IdentityKind,
    /// Read the private key from this file at connect time. When `None`, the key text was
    /// imported into the secret store under [`crate::SecretKey::IdentityPrivateKey`].
    pub private_key_path: Option<PathBuf>,
    /// OpenSSH certificate text (`ssh-ed25519-cert-v01@openssh.com AAAA...`). Public data.
    pub certificate: String,
    /// Public key text (`ssh-ed25519 AAAA... comment`). Required for FIDO2, where the agent
    /// holds the private half; informational otherwise.
    pub public_key: String,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            label: String::new(),
            kind: IdentityKind::Key,
            private_key_path: None,
            certificate: String::new(),
            public_key: String::new(),
        }
    }
}

/// Everything the vault file holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vault {
    /// File format version, for future migrations.
    pub version: u32,
    pub hosts: Vec<Host>,
    pub groups: Vec<Group>,
    pub identities: Vec<Identity>,
}

impl Vault {
    pub const VERSION: u32 = 1;

    pub fn host(&self, id: Uuid) -> Option<&Host> {
        self.hosts.iter().find(|h| h.id == id)
    }

    pub fn group(&self, id: Uuid) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn identity(&self, id: Uuid) -> Option<&Identity> {
        self.identities.iter().find(|i| i.id == id)
    }

    /// Insert or replace a host by id.
    pub fn upsert_host(&mut self, host: Host) {
        match self.hosts.iter_mut().find(|h| h.id == host.id) {
            Some(existing) => *existing = host,
            None => self.hosts.push(host),
        }
    }

    pub fn upsert_identity(&mut self, identity: Identity) {
        match self.identities.iter_mut().find(|i| i.id == identity.id) {
            Some(existing) => *existing = identity,
            None => self.identities.push(identity),
        }
    }

    pub fn remove_host(&mut self, id: Uuid) -> Option<Host> {
        let index = self.hosts.iter().position(|h| h.id == id)?;
        Some(self.hosts.remove(index))
    }

    /// Remove an identity and detach it from every host that used it.
    pub fn remove_identity(&mut self, id: Uuid) -> Option<Identity> {
        let index = self.identities.iter().position(|i| i.id == id)?;
        for host in &mut self.hosts {
            if host.identity == Some(id) {
                host.identity = None;
            }
        }
        Some(self.identities.remove(index))
    }

    /// Find a group by name (case-insensitive) or create it at the top level.
    pub fn group_named(&mut self, name: &str) -> Uuid {
        let name = name.trim();
        if let Some(g) = self.groups.iter().find(|g| g.name.eq_ignore_ascii_case(name)) {
            return g.id;
        }
        let id = Uuid::new_v4();
        self.groups.push(Group { id, name: name.to_owned(), parent: None });
        id
    }

    /// Remove a group: its hosts and child groups move up to its parent.
    pub fn remove_group(&mut self, id: Uuid) {
        let Some(index) = self.groups.iter().position(|g| g.id == id) else {
            return;
        };
        let parent = self.groups.remove(index).parent;
        for host in &mut self.hosts {
            if host.group == Some(id) {
                host.group = parent;
            }
        }
        for group in &mut self.groups {
            if group.parent == Some(id) {
                group.parent = parent;
            }
        }
    }

    /// `Parent / Child` path of a group, for display.
    pub fn group_path(&self, id: Uuid) -> String {
        let mut parts = Vec::new();
        let mut current = Some(id);
        // Bounded walk: a hand-edited file could contain a parent cycle.
        for _ in 0..32 {
            let Some(g) = current.and_then(|id| self.group(id)) else { break };
            parts.push(g.name.as_str());
            current = g.parent;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// All distinct tags in use, sorted.
    pub fn all_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self.hosts.iter().flat_map(|h| h.tags.iter().cloned()).collect();
        tags.sort_by_key(|t| t.to_lowercase());
        tags.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        tags
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_group_moves_its_hosts_and_children_to_the_parent() {
        let mut v = Vault::default();
        let top = v.group_named("Prod");
        let mid = Uuid::new_v4();
        v.groups.push(Group { id: mid, name: "Web".into(), parent: Some(top) });
        let leaf = Uuid::new_v4();
        v.groups.push(Group { id: leaf, name: "EU".into(), parent: Some(mid) });
        let host = Host { group: Some(mid), ..Host::default() };
        let host_id = host.id;
        v.upsert_host(host);

        v.remove_group(mid);

        assert_eq!(v.host(host_id).and_then(|h| h.group), Some(top));
        assert_eq!(v.group(leaf).and_then(|g| g.parent), Some(top));
    }

    #[test]
    fn group_path_survives_a_parent_cycle() {
        let mut v = Vault::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        v.groups.push(Group { id: a, name: "A".into(), parent: Some(b) });
        v.groups.push(Group { id: b, name: "B".into(), parent: Some(a) });
        assert!(!v.group_path(a).is_empty());
    }

    #[test]
    fn removing_an_identity_detaches_it_from_hosts() {
        let mut v = Vault::default();
        let ident = Identity::default();
        let ident_id = ident.id;
        v.upsert_identity(ident);
        let host = Host { identity: Some(ident_id), ..Host::default() };
        let host_id = host.id;
        v.upsert_host(host);
        v.remove_identity(ident_id);
        assert!(v.host(host_id).is_some_and(|h| h.identity.is_none()));
    }

    #[test]
    fn older_files_without_new_fields_still_load() {
        let json = r#"{"hosts":[{"id":"6f1c1c2e-3b5c-4b0e-9a57-0c1d2e3f4a5b","address":"example.org"}]}"#;
        let v: Vault = serde_json::from_str(json).expect("parse");
        assert_eq!(v.hosts[0].port, DEFAULT_PORT);
        assert_eq!(v.hosts[0].term_type, DEFAULT_TERM);
    }
}
