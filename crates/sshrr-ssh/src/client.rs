//! The russh client handler: host key verification.

use std::path::Path;
use std::sync::{Arc, Mutex};

use russh::keys::{PublicKey, PublicKeyOrCertificate, known_hosts};
use tokio::sync::oneshot;

use crate::{Event, EventSink, HostKeyAnswer, HostKeyQuestion, HostKeyStatus, KnownHosts, fingerprint};

pub(crate) struct Client {
    pub host: String,
    pub port: u16,
    pub known_hosts: KnownHosts,
    pub events: EventSink,
    /// Why the host key was refused, read after `connect` fails.
    pub rejection: Arc<Mutex<Option<String>>>,
}

impl Client {
    fn reject(&self, why: String) -> Result<bool, russh::Error> {
        if let Ok(mut slot) = self.rejection.lock() {
            *slot = Some(why);
        }
        Ok(false)
    }

    /// Look the key up in every known-hosts file. `Ok(true)`: trusted. `Ok(false)`: unknown.
    fn lookup(&self, key: &PublicKey) -> Result<bool, HostKeyStatus> {
        let files = std::iter::once(self.known_hosts.file.as_path()).chain(self.known_hosts.read_only.iter().map(|p| p.as_path()));
        let mut trusted = false;
        for file in files {
            match check_file(&self.host, self.port, key, file) {
                Ok(true) => trusted = true,
                Ok(false) => {}
                Err(line) => return Err(HostKeyStatus::Changed { file: file.to_path_buf(), line }),
            }
        }
        Ok(trusted)
    }
}

/// `Err(line)` when the file records a different key of the same type.
fn check_file(host: &str, port: u16, key: &PublicKey, file: &Path) -> Result<bool, usize> {
    if !file.exists() {
        return Ok(false);
    }
    match known_hosts::check_known_hosts_path(host, port, key, file) {
        Ok(found) => Ok(found),
        Err(russh::keys::Error::KeyChanged { line }) => Err(line),
        Err(e) => {
            log::warn!("could not read {}: {e}", file.display());
            Ok(false)
        }
    }
}

impl russh::client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, server_key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        // A host certificate is judged by its key: sshrr has no @cert-authority support yet.
        let key = match server_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::new(cert.public_key().clone(), ""),
        };
        let status = match self.lookup(&key) {
            Ok(true) => return Ok(true),
            Ok(false) => HostKeyStatus::Unknown,
            Err(changed) => changed,
        };

        let (reply, answer) = oneshot::channel();
        (self.events)(Event::HostKey(HostKeyQuestion {
            host: self.host.clone(),
            port: self.port,
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint(&key),
            status: status.clone(),
            reply,
        }));
        match answer.await.unwrap_or(HostKeyAnswer::Reject) {
            HostKeyAnswer::Reject => {
                let why = match status {
                    HostKeyStatus::Unknown => "the host key was not trusted".to_owned(),
                    HostKeyStatus::Changed { file, line } => {
                        format!("the host key changed (recorded in {} line {line})", file.display())
                    }
                };
                self.reject(why)
            }
            HostKeyAnswer::AcceptOnce => Ok(true),
            HostKeyAnswer::AcceptAndSave => {
                if let HostKeyStatus::Changed { file, line } = &status
                    && file == &self.known_hosts.file
                    && let Err(e) = remove_line(file, *line)
                {
                    log::warn!("could not remove the old host key: {e}");
                }
                if let Err(e) = known_hosts::learn_known_hosts_path(&self.host, self.port, &key, &self.known_hosts.file) {
                    log::warn!("could not save the host key: {e}");
                }
                Ok(true)
            }
        }
    }
}

/// Remove 1-based line `line` from a known-hosts file (replacing a changed key).
fn remove_line(file: &Path, line: usize) -> std::io::Result<()> {
    let text = std::fs::read_to_string(file)?;
    let kept: Vec<&str> = text.lines().enumerate().filter(|(i, _)| i + 1 != line).map(|(_, l)| l).collect();
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    std::fs::write(file, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_line_drops_only_that_line() {
        let dir = std::env::temp_dir().join(format!("sshrr-kh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("known_hosts");
        std::fs::write(&file, "a\nb\nc\n").expect("write");
        remove_line(&file, 2).expect("remove");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "a\nc\n");
        let _ = std::fs::remove_dir_all(dir);
    }
}
