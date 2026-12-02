//! A session tab: one SSH connection, its terminal and its pending questions.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sshrr_core::{Host, IdentityKind, SecretKey, SecretStore, Vault};
use sshrr_ssh::{AgentUse, ConnectSpec, Event, HostKeyQuestion, KeyMaterial, KnownHosts, PromptQuestion, PtySpec, Remember, Session};
use sshrr_term::{TermEvent, Terminal};
use uuid::Uuid;

/// Where the connection is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Connecting(String),
    Connected,
    /// `cancelled`: the user cancelled a login prompt; not shown as a failure.
    Closed {
        error: Option<String>,
        exit_status: Option<u32>,
        cancelled: bool,
    },
}

enum UiEvent {
    Ssh(Event),
    Term(TermEvent),
}

/// An open prompt and what the user has typed so far.
pub struct OpenPrompt {
    pub question: PromptQuestion,
    pub values: Vec<String>,
    pub remember: bool,
    pub reveal: bool,
}

/// What a new tab connects to.
pub struct Target {
    pub name: String,
    pub host_id: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    pub spec: ConnectSpec,
    pub pty: PtySpec,
}

pub struct SessionTab {
    pub id: u64,
    pub host_id: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    /// Host label (fixed).
    pub name: String,
    /// Title the remote program set (OSC 0/2).
    pub remote_title: Option<String>,
    pub state: State,
    /// How the login succeeded ("password", "public key"), once it has.
    pub auth_method: Option<String>,
    pub terminal: Arc<Mutex<Terminal>>,
    session: Arc<OnceLock<Session>>,
    events: Receiver<UiEvent>,
    pub host_key: Option<HostKeyQuestion>,
    pub prompt: Option<OpenPrompt>,
    pub erase: u8,
    pub bell_at: Option<Instant>,
    /// Text the remote asked to put on the clipboard (OSC 52), for the app to copy.
    pub clipboard: Option<String>,
    /// Set when the terminal view should take keyboard focus.
    pub wants_focus: bool,
    /// The spec used, to reconnect.
    spec: ConnectSpec,
    pty: PtySpec,
    pub view: crate::terminal_view::ViewState,
}

/// Build a connect spec for a saved host from the vault and the secret store.
pub fn spec_for_host(host: &Host, vault: &Vault, secrets: &SecretStore) -> Result<(ConnectSpec, PtySpec), String> {
    if let Some(problem) = host.validate().first() {
        return Err((*problem).to_owned());
    }
    let identity = host.identity.and_then(|id| vault.identity(id));
    if host.identity.is_some() && identity.is_none() {
        return Err("The key attached to this host was deleted. Pick another one in the host editor.".into());
    }
    let mut agent = if host.use_agent { AgentUse::AnyKey } else { AgentUse::Off };
    let mut key = None;
    if let Some(ident) = identity {
        match ident.kind {
            IdentityKind::Fido2 => {
                if ident.public_key.trim().is_empty() {
                    return Err(format!("Security key \"{}\" has no public key; add its .pub file in the Keychain.", ident.label));
                }
                agent = AgentUse::OnlyKey(ident.public_key.clone());
            }
            IdentityKind::Key | IdentityKind::Certificate => {
                let private_key = match &ident.private_key_path {
                    Some(path) => std::fs::read_to_string(path).map_err(|e| format!("Could not read key file {}: {e}", path.display()))?,
                    None => secrets.get(SecretKey::IdentityPrivateKey(ident.id)).ok_or_else(|| {
                        format!(
                            "The private key of \"{}\" is not in the system keychain (it may be on another computer). Import it again.",
                            ident.label
                        )
                    })?,
                };
                let certificate =
                    (ident.kind == IdentityKind::Certificate && !ident.certificate.trim().is_empty()).then(|| ident.certificate.clone());
                key = Some(KeyMaterial {
                    label: if ident.label.is_empty() { "key".into() } else { ident.label.clone() },
                    private_key,
                    passphrase: secrets.get(SecretKey::IdentityPassphrase(ident.id)),
                    certificate,
                });
            }
        }
    }
    let spec = ConnectSpec {
        address: host.address.trim().to_owned(),
        port: host.port,
        username: if host.username.trim().is_empty() { default_username() } else { host.username.trim().to_owned() },
        password: secrets.get(SecretKey::HostPassword(host.id)),
        key,
        agent,
        keepalive: (host.keepalive_secs > 0).then(|| Duration::from_secs(u64::from(host.keepalive_secs))),
        known_hosts: known_hosts(),
        connect_timeout: Duration::from_secs(20),
    };
    let pty = PtySpec {
        term: if host.term_type.trim().is_empty() { sshrr_core::model::DEFAULT_TERM.to_owned() } else { host.term_type.trim().to_owned() },
        erase: host.backspace.byte(),
        startup_command: Some(host.startup_command.clone()).filter(|c| !c.trim().is_empty()),
        ..PtySpec::default()
    };
    Ok((spec, pty))
}

pub fn known_hosts() -> KnownHosts {
    KnownHosts { file: sshrr_core::paths::known_hosts_file(), read_only: sshrr_core::paths::openssh_known_hosts_file().into_iter().collect() }
}

/// The local user name, used when a host has no user name set (like `ssh` does).
pub fn default_username() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "root".into())
}

impl SessionTab {
    pub fn open(id: u64, target: Target, runtime: &tokio::runtime::Handle, ctx: &egui::Context) -> Self {
        let Target { name, host_id, identity_id, spec, pty } = target;
        let terminal = Arc::new(Mutex::new(Terminal::new(pty.cols as usize, pty.rows as usize, crate::theme::terminal_palette(), Arc::new(|_| {}))));
        let (tx, rx) = mpsc::channel();
        let mut tab = Self {
            id,
            host_id,
            identity_id,
            name,
            remote_title: None,
            state: State::Connecting("Starting…".into()),
            auth_method: None,
            terminal,
            session: Arc::new(OnceLock::new()),
            events: rx,
            host_key: None,
            prompt: None,
            erase: pty.erase,
            bell_at: None,
            clipboard: None,
            wants_focus: true,
            spec,
            pty,
            view: Default::default(),
        };
        tab.start(tx, runtime, ctx);
        tab
    }

    fn start(&mut self, tx: Sender<UiEvent>, runtime: &tokio::runtime::Handle, ctx: &egui::Context) {
        let session_slot = Arc::new(OnceLock::<Session>::new());
        // Terminal replies (cursor reports, device attributes) go straight back to the server;
        // everything else is handled on the UI thread.
        let term_sink = {
            let slot = session_slot.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            Arc::new(move |ev: TermEvent| match ev {
                TermEvent::Write(bytes) => {
                    if let Some(s) = slot.get() {
                        s.send(bytes);
                    }
                }
                other => {
                    let _ = tx.send(UiEvent::Term(other));
                    ctx.request_repaint();
                }
            })
        };
        let (cols, rows) = {
            let old = self.terminal.lock().map(|t| (t.cols(), t.rows())).unwrap_or((80, 24));
            (old.0.max(2), old.1.max(1))
        };
        self.terminal = Arc::new(Mutex::new(Terminal::new(cols, rows, crate::theme::terminal_palette(), term_sink)));
        let mut pty = self.pty.clone();
        pty.cols = cols as u32;
        pty.rows = rows as u32;

        let events = {
            let ctx = ctx.clone();
            Arc::new(move |e: Event| {
                let _ = tx.send(UiEvent::Ssh(e));
                ctx.request_repaint();
            })
        };
        let output = {
            let terminal = self.terminal.clone();
            let ctx = ctx.clone();
            Box::new(move |bytes: &[u8]| {
                if let Ok(mut t) = terminal.lock() {
                    t.feed(bytes);
                }
                ctx.request_repaint();
            })
        };
        let session = Session::spawn(runtime, self.spec.clone(), pty, events, output);
        let _ = session_slot.set(session);
        self.session = session_slot;
        self.state = State::Connecting("Connecting…".into());
    }

    /// Reconnect a closed tab with the same settings, keeping the old output on screen above.
    pub fn reconnect(&mut self, runtime: &tokio::runtime::Handle, ctx: &egui::Context, spec: Option<ConnectSpec>) {
        if let Some(spec) = spec {
            self.spec = spec;
        }
        let (tx, rx) = mpsc::channel();
        self.events = rx;
        self.host_key = None;
        self.prompt = None;
        self.remote_title = None;
        self.auth_method = None;
        self.start(tx, runtime, ctx);
        self.wants_focus = true;
    }

    /// `user@host:port` this tab connects to.
    pub fn target(&self) -> String {
        let port = if self.spec.port == 22 { String::new() } else { format!(":{}", self.spec.port) };
        format!("{}@{}{port}", self.spec.username, self.spec.address)
    }

    pub fn title(&self) -> String {
        match &self.remote_title {
            Some(t) if !t.trim().is_empty() => t.clone(),
            _ => self.name.clone(),
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.get()
    }

    /// Send bytes typed by the user.
    pub fn send(&self, bytes: Vec<u8>) {
        if self.state == State::Connected
            && let Some(s) = self.session.get()
        {
            s.send(bytes);
        }
    }

    pub fn close(&self) {
        if let Some(s) = self.session.get() {
            s.close();
        }
    }

    /// Handle everything that arrived since last frame. Returns secrets to store.
    pub fn poll(&mut self, secrets: &SecretStore) -> Vec<String> {
        let mut notes = Vec::new();
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                UiEvent::Ssh(Event::Status(s)) => {
                    if !matches!(self.state, State::Closed { .. }) {
                        self.state = State::Connecting(s);
                    }
                }
                UiEvent::Ssh(Event::HostKey(q)) => self.host_key = Some(q),
                UiEvent::Ssh(Event::Prompt(q)) => {
                    let n = q.fields.len().max(1);
                    self.prompt = Some(OpenPrompt { question: q, values: vec![String::new(); n], remember: false, reveal: false });
                }
                UiEvent::Ssh(Event::Authenticated { method }) => {
                    self.state = State::Connecting(format!("Logged in with {method}, opening shell…"));
                    self.auth_method = Some(method);
                }
                UiEvent::Ssh(Event::ShellOpened) => {
                    self.state = State::Connected;
                    self.wants_focus = true;
                }
                UiEvent::Ssh(Event::Remember(r)) => {
                    let (key, what) = match r {
                        Remember::Password(p) => (self.host_id.map(|id| (SecretKey::HostPassword(id), p)), "password"),
                        Remember::Passphrase(p) => (self.identity_id.map(|id| (SecretKey::IdentityPassphrase(id), p)), "passphrase"),
                    };
                    if let Some((key, value)) = key {
                        match secrets.set(key, &value) {
                            Ok(()) if secrets.is_persistent() => notes.push(format!("Saved the {what} in the system keychain.")),
                            Ok(()) => notes.push(format!("The {what} is remembered until sshrr closes (no system keychain).")),
                            Err(e) => notes.push(format!("Could not save the {what}: {e}")),
                        }
                    }
                }
                UiEvent::Ssh(Event::Closed { error, exit_status, cancelled }) => {
                    self.host_key = None;
                    self.prompt = None;
                    self.state = State::Closed { error, exit_status, cancelled };
                }
                UiEvent::Term(TermEvent::Title(t)) => self.remote_title = t,
                UiEvent::Term(TermEvent::Bell) => self.bell_at = Some(Instant::now()),
                UiEvent::Term(TermEvent::Clipboard(text)) => self.clipboard = Some(text),
                UiEvent::Term(TermEvent::Write(_)) => {}
            }
        }
        notes
    }
}
