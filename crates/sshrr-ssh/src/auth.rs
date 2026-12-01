//! Logging in: agent, key, certificate, password and keyboard-interactive, in that order,
//! following whatever methods the server says are still open (so two-factor setups like
//! `AuthenticationMethods publickey,keyboard-interactive` work).

use std::sync::Arc;

use russh::MethodKind;
use russh::MethodSet;
use russh::client::{AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{Certificate, PrivateKey, PrivateKeyWithHashAlg, PublicKey};
use tokio::sync::oneshot;

use crate::client::Client;
use crate::{AgentUse, ConnectSpec, Event, EventSink, KeyMaterial, PromptAnswer, PromptField, PromptKind, PromptQuestion, Remember, SshError};

/// Give up after this many wrong passwords or passphrases, like `ssh` does.
const MAX_ATTEMPTS: usize = 3;

/// Methods the server still accepts. `None` until the server has said.
struct Methods(Option<MethodSet>);

impl Methods {
    fn allows(&self, kind: MethodKind) -> bool {
        self.0.as_ref().is_none_or(|m| m.contains(&kind))
    }

    fn describe(&self) -> String {
        match &self.0 {
            Some(m) if !m.is_empty() => {
                let names: Vec<&str> = m.iter().map(<&str>::from).collect();
                format!("the server accepts: {}", names.join(", "))
            }
            _ => "the server accepts no further methods".to_owned(),
        }
    }
}

enum Step {
    Done,
    /// Not accepted (or partially accepted); keep going with what the server allows.
    Continue,
}

pub(crate) struct Login<'a> {
    pub handle: &'a mut Handle<Client>,
    pub spec: &'a ConnectSpec,
    pub events: &'a EventSink,
    methods: Methods,
    pub method_used: String,
}

impl<'a> Login<'a> {
    pub fn new(handle: &'a mut Handle<Client>, spec: &'a ConnectSpec, events: &'a EventSink) -> Self {
        Self { handle, spec, events, methods: Methods(None), method_used: String::new() }
    }

    fn status(&self, text: impl Into<String>) {
        (self.events)(Event::Status(text.into()));
    }

    fn record(&mut self, result: AuthResult, method: &str) -> Step {
        match result {
            AuthResult::Success => {
                self.method_used = method.to_owned();
                Step::Done
            }
            AuthResult::Failure { remaining_methods, partial_success } => {
                if partial_success {
                    self.status(format!("{method} accepted; the server wants another method"));
                }
                self.methods = Methods(Some(remaining_methods));
                Step::Continue
            }
        }
    }

    /// Run the whole login. `Ok(())` means authenticated.
    pub async fn run(&mut self) -> Result<(), SshError> {
        let user = self.spec.username.clone();
        // "none" tells us which methods the server offers (and lets open servers in).
        let probe = self.handle.authenticate_none(user.clone()).await?;
        if let Step::Done = self.record(probe, "none") {
            return Ok(());
        }

        if self.spec.agent != AgentUse::Off && self.methods.allows(MethodKind::PublicKey) {
            match self.agent(&user).await {
                Ok(Step::Done) => return Ok(()),
                Ok(Step::Continue) => {}
                // An agent problem is not fatal while other methods remain.
                Err(e) => self.status(format!("SSH agent: {e}")),
            }
        }

        if let Some(key) = self.spec.key.clone()
            && self.methods.allows(MethodKind::PublicKey)
            && let Step::Done = self.key(&user, &key).await?
        {
            return Ok(());
        }

        let password_possible =
            self.methods.allows(MethodKind::Password) || (self.methods.allows(MethodKind::KeyboardInteractive) && self.spec.password.is_some());
        if password_possible && let Step::Done = self.password(&user).await? {
            return Ok(());
        }

        if self.methods.allows(MethodKind::KeyboardInteractive)
            && let Step::Done = self.keyboard_interactive(&user, None).await?
        {
            return Ok(());
        }

        Err(SshError::Auth(format!("no method worked for {user}; {}", self.methods.describe())))
    }

    async fn agent(&mut self, user: &str) -> Result<Step, String> {
        self.status("Trying keys from the SSH agent…");
        let mut agent = crate::agent::connect().await?;
        let identities = agent.request_identities().await.map_err(|e| e.to_string())?;
        let wanted = match &self.spec.agent {
            AgentUse::OnlyKey(text) => Some(PublicKey::from_openssh(text.trim()).map_err(|e| format!("bad public key: {e}"))?),
            _ => None,
        };
        let mut offered = 0;
        for identity in identities {
            let public = identity.public_key().into_owned();
            if wanted.as_ref().is_some_and(|w| w.key_data() != public.key_data()) {
                continue;
            }
            offered += 1;
            let hash = self.rsa_hash(&public).await;
            let result = match identity {
                russh::keys::agent::AgentIdentity::Certificate { certificate, .. } => {
                    self.handle.authenticate_certificate_with(user.to_owned(), certificate, hash, &mut agent).await
                }
                russh::keys::agent::AgentIdentity::PublicKey { key, .. } => {
                    self.handle.authenticate_publickey_with(user.to_owned(), key, hash, &mut agent).await
                }
            };
            match result {
                Ok(r) => {
                    if let Step::Done = self.record(r, "SSH agent") {
                        return Ok(Step::Done);
                    }
                    if !self.methods.allows(MethodKind::PublicKey) {
                        break;
                    }
                }
                Err(e) => self.status(format!("SSH agent could not sign: {e}")),
            }
        }
        if wanted.is_some() && offered == 0 {
            return Err("the agent does not hold this security key; add it with `ssh-add -K` or `ssh-add <key>`".to_owned());
        }
        Ok(Step::Continue)
    }

    async fn rsa_hash(&self, key: &PublicKey) -> Option<russh::keys::HashAlg> {
        if matches!(key.algorithm(), russh::keys::Algorithm::Rsa { .. }) {
            self.handle.best_supported_rsa_hash().await.ok().flatten().flatten()
        } else {
            None
        }
    }

    async fn key(&mut self, user: &str, material: &KeyMaterial) -> Result<Step, SshError> {
        let Some((key, remembered)) = self.decode_key(material).await? else {
            return Ok(Step::Continue);
        };
        let key = Arc::new(key);
        let step = if let Some(cert_text) = material.certificate.as_deref().filter(|c| !c.trim().is_empty()) {
            let cert = Certificate::from_openssh(cert_text.trim()).map_err(|e| SshError::Auth(format!("bad certificate: {e}")))?;
            self.status("Authenticating with certificate…");
            let r = self.handle.authenticate_openssh_cert(user.to_owned(), key, cert).await?;
            self.record(r, "certificate")
        } else {
            self.status(format!("Authenticating with key {}…", material.label));
            let hash = self.rsa_hash(key.public_key()).await;
            let r = self.handle.authenticate_publickey(user.to_owned(), PrivateKeyWithHashAlg::new(key, hash)).await?;
            self.record(r, "public key")
        };
        if let (Step::Done, Some(passphrase)) = (&step, remembered) {
            (self.events)(Event::Remember(Remember::Passphrase(passphrase)));
        }
        if let Step::Continue = step {
            self.status(format!("The server did not accept key {}", material.label));
        }
        Ok(step)
    }

    /// Decode the key, asking for the passphrase when needed. Returns the passphrase the user
    /// asked to remember, if any. `None` when the user skipped the key.
    async fn decode_key(&self, material: &KeyMaterial) -> Result<Option<(PrivateKey, Option<String>)>, SshError> {
        let mut passphrase = material.passphrase.clone();
        let mut remember = false;
        let mut error = None;
        for _ in 0..=MAX_ATTEMPTS {
            match russh::keys::decode_secret_key(&material.private_key, passphrase.as_deref()) {
                Ok(key) => return Ok(Some((key, passphrase.filter(|_| remember)))),
                Err(russh::keys::Error::KeyIsEncrypted) => {}
                Err(e) if passphrase.is_none() => return Err(SshError::Auth(format!("key {} can't be read: {e}", material.label))),
                Err(_) => error = Some("Wrong passphrase.".to_owned()),
            }
            let answer = ask(
                self.events,
                PromptKind::Passphrase,
                format!("Passphrase for key {}", material.label),
                String::new(),
                vec![PromptField { label: "Passphrase".into(), echo: false }],
                error.take(),
            )
            .await?;
            remember = answer.remember;
            passphrase = answer.values.into_iter().next();
        }
        Err(SshError::Auth(format!("wrong passphrase for key {}", material.label)))
    }

    async fn password(&mut self, user: &str) -> Result<Step, SshError> {
        let mut password = self.spec.password.clone();
        let mut remember = false;
        let mut error: Option<String> = None;
        let target = format!("{user}@{}", self.spec.address);
        for _ in 0..MAX_ATTEMPTS {
            let pw = match password.take() {
                Some(p) => p,
                None => {
                    if !self.methods.allows(MethodKind::Password) {
                        // Only keyboard-interactive is left: let the server word its own prompts.
                        return Ok(Step::Continue);
                    }
                    let answer = ask(
                        self.events,
                        PromptKind::Password,
                        format!("Password for {target}"),
                        String::new(),
                        vec![PromptField { label: "Password".into(), echo: false }],
                        error.take(),
                    )
                    .await?;
                    remember = answer.remember;
                    answer.values.into_iter().next().unwrap_or_default()
                }
            };
            self.status("Authenticating with password…");
            let step = if self.methods.allows(MethodKind::Password) {
                let r = self.handle.authenticate_password(user.to_owned(), pw.clone()).await?;
                self.record(r, "password")
            } else {
                self.keyboard_interactive(user, Some(&pw)).await?
            };
            match step {
                Step::Done => {
                    if remember {
                        (self.events)(Event::Remember(Remember::Password(pw)));
                    }
                    return Ok(Step::Done);
                }
                Step::Continue => {
                    if !self.methods.allows(MethodKind::Password) && !self.methods.allows(MethodKind::KeyboardInteractive) {
                        return Ok(Step::Continue);
                    }
                    error = Some("Wrong password, or the server refused it.".into());
                }
            }
        }
        Ok(Step::Continue)
    }

    /// Keyboard-interactive. With `password`, a lone hidden prompt is answered with it (how
    /// most servers ask for a password this way); anything else goes to the user.
    async fn keyboard_interactive(&mut self, user: &str, password: Option<&str>) -> Result<Step, SshError> {
        self.status("Authenticating (keyboard-interactive)…");
        let mut response = self.handle.authenticate_keyboard_interactive_start(user.to_owned(), None).await?;
        let mut used_password = false;
        // Servers can send any number of rounds; cap them so a broken server can't loop us.
        for _ in 0..16 {
            match response {
                KeyboardInteractiveAuthResponse::Success => {
                    self.method_used = "keyboard-interactive".into();
                    return Ok(Step::Done);
                }
                KeyboardInteractiveAuthResponse::Failure { remaining_methods, partial_success } => {
                    let r = AuthResult::Failure { remaining_methods, partial_success };
                    return Ok(self.record(r, "keyboard-interactive"));
                }
                KeyboardInteractiveAuthResponse::InfoRequest { name, instructions, prompts } => {
                    let answers = if prompts.is_empty() {
                        Vec::new()
                    } else if let (Some(pw), false, [only]) = (password, used_password, prompts.as_slice())
                        && !only.echo
                    {
                        used_password = true;
                        vec![pw.to_owned()]
                    } else {
                        let title = if name.trim().is_empty() { format!("{user}@{}", self.spec.address) } else { name };
                        let fields = prompts.iter().map(|p| PromptField { label: p.prompt.trim().to_owned(), echo: p.echo }).collect();
                        ask(self.events, PromptKind::KeyboardInteractive, title, instructions, fields, None).await?.values
                    };
                    response = self.handle.authenticate_keyboard_interactive_respond(answers).await?;
                }
            }
        }
        Err(SshError::Auth("the server kept asking keyboard-interactive questions".into()))
    }
}

/// Ask the front end a question and wait for the answer. Closing the prompt cancels the login.
async fn ask(
    events: &EventSink,
    kind: PromptKind,
    title: String,
    instructions: String,
    fields: Vec<PromptField>,
    error: Option<String>,
) -> Result<PromptAnswer, SshError> {
    let (reply, answer) = oneshot::channel();
    events(Event::Prompt(PromptQuestion { kind, title, instructions, fields, error, reply }));
    match answer.await {
        Ok(Some(mut a)) => {
            a.values.resize(a.values.len().max(1), String::new());
            Ok(a)
        }
        _ => Err(SshError::Cancelled),
    }
}
