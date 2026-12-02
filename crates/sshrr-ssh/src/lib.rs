//! sshrr-ssh: SSH connections for sshrr, on top of `russh`.
//!
//! A connection is described by a [`ConnectSpec`]. [`Session::spawn`] runs an interactive
//! shell on a tokio runtime; [`exec`] runs one command and collects its output. Both report
//! progress and ask questions (host keys, passwords, passphrases, keyboard-interactive
//! prompts) through an [`EventSink`], so the GUI and the CLI can answer them their own way.
//! Nothing here depends on egui.

mod agent;
mod auth;
mod client;
mod session;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;

pub use session::{ExecOutput, Session, exec};

/// Everything needed to reach and log in to a server.
#[derive(Clone, Default)]
pub struct ConnectSpec {
    pub address: String,
    pub port: u16,
    pub username: String,
    /// Password to try first; the user is asked when it is missing or wrong.
    pub password: Option<String>,
    /// Private key (and optional certificate) to offer.
    pub key: Option<KeyMaterial>,
    pub agent: AgentUse,
    /// Send a keep-alive this often; `None` turns them off.
    pub keepalive: Option<Duration>,
    pub known_hosts: KnownHosts,
    /// Give up on TCP connect plus key exchange after this long.
    pub connect_timeout: Duration,
}

impl std::fmt::Debug for ConnectSpec {
    // Hand-written so passwords and keys never reach a log line.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectSpec")
            .field("address", &self.address)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<set>"))
            .field("key", &self.key.as_ref().map(|k| &k.label))
            .field("agent", &self.agent)
            .finish_non_exhaustive()
    }
}

/// A private key to authenticate with.
#[derive(Clone, Default)]
pub struct KeyMaterial {
    /// Shown in prompts ("Passphrase for <label>").
    pub label: String,
    /// The private key file's text (OpenSSH, PEM, PKCS#8 or PuTTY `.ppk`).
    pub private_key: String,
    /// Passphrase to try first; the user is asked when it is missing or wrong.
    pub passphrase: Option<String>,
    /// OpenSSH certificate for the key; when set, certificate authentication is used.
    pub certificate: Option<String>,
}

/// Whether and how to use a running SSH agent (ssh-agent, the Windows OpenSSH agent, Pageant).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AgentUse {
    #[default]
    Off,
    /// Offer every key the agent holds.
    AnyKey,
    /// Offer only this public key (OpenSSH text). Used for FIDO2 security keys, whose private
    /// half never leaves the authenticator: the agent asks for the touch and signs.
    OnlyKey(String),
}

/// Where host keys are checked and saved.
#[derive(Debug, Clone, Default)]
pub struct KnownHosts {
    /// Checked, and written when the user trusts a new key.
    pub file: PathBuf,
    /// Also checked, never written (the user's `~/.ssh/known_hosts`).
    pub read_only: Vec<PathBuf>,
}

/// Terminal settings for the PTY request.
#[derive(Debug, Clone)]
pub struct PtySpec {
    pub term: String,
    pub cols: u32,
    pub rows: u32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// The erase character (what Backspace sends): 0x7f or 0x08.
    pub erase: u8,
    /// Typed into the shell once it opens (a newline is added).
    pub startup_command: Option<String>,
}

impl Default for PtySpec {
    fn default() -> Self {
        Self { term: "xterm-256color".into(), cols: 80, rows: 24, pixel_width: 0, pixel_height: 0, erase: 0x7f, startup_command: None }
    }
}

/// Something the connection reports or needs answered.
#[derive(Debug)]
pub enum Event {
    /// Progress text ("Connecting…", "Authenticating…").
    Status(String),
    /// The server's host key is not trusted yet, or changed. Must be answered.
    HostKey(HostKeyQuestion),
    /// The connection needs input from the user. Must be answered.
    Prompt(PromptQuestion),
    /// Logged in.
    Authenticated { method: String },
    /// The interactive shell is open and the terminal may type.
    ShellOpened,
    /// The user ticked "remember" on a prompt and the answer worked: store it.
    Remember(Remember),
    /// The connection ended. `error` is set when it ended because something failed;
    /// `cancelled` when the user cancelled a login prompt (then `error` is `None`).
    Closed { error: Option<String>, exit_status: Option<u32>, cancelled: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remember {
    Password(String),
    Passphrase(String),
}

/// Why a host key needs a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    /// Never seen.
    Unknown,
    /// A different key of the same type is recorded: possibly an attack.
    Changed { file: PathBuf, line: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyAnswer {
    Reject,
    /// Trust for this connection only.
    AcceptOnce,
    /// Trust and record in the known-hosts file.
    AcceptAndSave,
}

#[derive(Debug)]
pub struct HostKeyQuestion {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    /// `SHA256:...`, as `ssh` prints it.
    pub fingerprint: String,
    pub status: HostKeyStatus,
    pub reply: oneshot::Sender<HostKeyAnswer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    Password,
    Passphrase,
    /// Server-driven questions (one-time codes and the like).
    KeyboardInteractive,
}

#[derive(Debug, Clone)]
pub struct PromptField {
    pub label: String,
    /// Whether the answer may be shown while typed.
    pub echo: bool,
}

#[derive(Debug)]
pub struct PromptQuestion {
    pub kind: PromptKind,
    pub title: String,
    pub instructions: String,
    pub fields: Vec<PromptField>,
    /// Shown when an earlier answer was wrong.
    pub error: Option<String>,
    /// `None` cancels the login.
    pub reply: oneshot::Sender<Option<PromptAnswer>>,
}

#[derive(Debug, Clone, Default)]
pub struct PromptAnswer {
    pub values: Vec<String>,
    /// Save the answer (password or passphrase prompts) once it is accepted.
    pub remember: bool,
}

/// Receives [`Event`]s. Called from the tokio runtime; must not block.
pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;

/// Receives everything the remote side prints. Called from the tokio runtime.
pub type OutputSink = Box<dyn FnMut(&[u8]) + Send>;

/// Why a connection failed.
#[derive(Debug, thiserror::Error)]
pub enum SshError {
    #[error("could not connect to {target}: {reason}")]
    Connect { target: String, reason: String },
    #[error("timed out connecting to {0}")]
    Timeout(String),
    #[error("host key rejected: {0}")]
    HostKey(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("login cancelled")]
    Cancelled,
    #[error("{0}")]
    Protocol(String),
}

impl From<russh::Error> for SshError {
    fn from(e: russh::Error) -> Self {
        Self::Protocol(e.to_string())
    }
}

/// `SHA256:` fingerprint of a public key, as OpenSSH prints it.
pub fn fingerprint(key: &russh::keys::PublicKey) -> String {
    key.fingerprint(russh::keys::HashAlg::Sha256).to_string()
}

/// Parse a private key and report its type and public half, to check a key before saving it.
pub fn inspect_private_key(text: &str, passphrase: Option<&str>) -> Result<(String, String), String> {
    let key = russh::keys::decode_secret_key(text, passphrase).map_err(|e| match e {
        russh::keys::Error::KeyIsEncrypted => "The key is encrypted: enter its passphrase.".to_owned(),
        other => format!("Not a usable private key: {other}"),
    })?;
    let public = key.public_key().to_openssh().map_err(|e| e.to_string())?;
    Ok((key.algorithm().to_string(), public))
}

/// Whether a private key needs a passphrase.
pub fn key_is_encrypted(text: &str) -> bool {
    matches!(russh::keys::decode_secret_key(text, None), Err(russh::keys::Error::KeyIsEncrypted))
}

/// Check that text is an OpenSSH certificate.
pub fn inspect_certificate(text: &str) -> Result<String, String> {
    let cert = russh::keys::Certificate::from_openssh(text.trim()).map_err(|e| format!("Not an OpenSSH certificate: {e}"))?;
    Ok(format!("{} certificate, key ID \"{}\", principals: {}", cert.algorithm(), cert.key_id(), cert.valid_principals().join(", ")))
}

/// Check that text is an OpenSSH public key and return its fingerprint.
pub fn inspect_public_key(text: &str) -> Result<String, String> {
    let key = russh::keys::PublicKey::from_openssh(text.trim()).map_err(|e| format!("Not an OpenSSH public key: {e}"))?;
    Ok(format!("{} {}", key.algorithm(), fingerprint(&key)))
}
