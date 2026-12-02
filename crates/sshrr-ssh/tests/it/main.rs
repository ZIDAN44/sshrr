//! Integration tests against a real OpenSSH server.
//!
//! Start the throwaway server with `testing/sshd/run.sh`, then run
//! `SSHRR_TEST_SSHD=127.0.0.1:2222 SSHRR_TEST_KEYS=target/test-sshd cargo test -p sshrr-ssh`.
//! Without those variables every test here returns early (and says so on stderr).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshrr_ssh::{
    AgentUse, ConnectSpec, Event, EventSink, HostKeyAnswer, HostKeyStatus, KeyMaterial, KnownHosts, PromptAnswer, PromptKind, PtySpec, Remember,
    Session, SshError, exec,
};

struct Server {
    address: String,
    port: u16,
    keys: PathBuf,
}

fn server() -> Option<Server> {
    let target = std::env::var("SSHRR_TEST_SSHD").ok()?;
    let keys = std::env::var("SSHRR_TEST_KEYS").ok()?;
    let (address, port) = target.rsplit_once(':')?;
    let mut keys = PathBuf::from(keys);
    if keys.is_relative() {
        // Tests run from the crate directory; the variable is usually relative to the workspace.
        keys = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(keys);
    }
    Some(Server { address: address.to_owned(), port: port.parse().ok()?, keys })
}

macro_rules! need_server {
    () => {
        match server() {
            Some(s) => s,
            None => {
                eprintln!("skipped: set SSHRR_TEST_SSHD and SSHRR_TEST_KEYS (see testing/sshd/run.sh)");
                return;
            }
        }
    };
}

fn temp_known_hosts() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("sshrr-it-{}-{n}", std::process::id())).join("known_hosts")
}

fn spec(s: &Server, user: &str) -> ConnectSpec {
    let file = temp_known_hosts();
    let _ = std::fs::remove_file(&file);
    ConnectSpec {
        address: s.address.clone(),
        port: s.port,
        username: user.to_owned(),
        known_hosts: KnownHosts { file, read_only: Vec::new() },
        connect_timeout: Duration::from_secs(10),
        ..ConnectSpec::default()
    }
}

fn key(s: &Server, name: &str) -> KeyMaterial {
    let text = std::fs::read_to_string(s.keys.join(name)).expect("test key");
    KeyMaterial { label: name.to_owned(), private_key: text, ..KeyMaterial::default() }
}

/// Answers questions like a scripted user and records what happened.
#[derive(Default)]
struct Script {
    host_key: Option<HostKeyAnswer>,
    answers: VecDeque<PromptAnswer>,
    prompts: Vec<(PromptKind, Option<String>)>,
    host_key_status: Vec<HostKeyStatus>,
    remembered: Vec<Remember>,
    authenticated: Option<String>,
}

fn sink(script: &Arc<Mutex<Script>>) -> EventSink {
    let script = script.clone();
    Arc::new(move |event| {
        let mut s = script.lock().expect("lock");
        match event {
            Event::HostKey(q) => {
                s.host_key_status.push(q.status.clone());
                let _ = q.reply.send(s.host_key.unwrap_or(HostKeyAnswer::AcceptAndSave));
            }
            Event::Prompt(q) => {
                s.prompts.push((q.kind, q.error.clone()));
                let _ = q.reply.send(s.answers.pop_front());
            }
            Event::Remember(r) => s.remembered.push(r),
            Event::Authenticated { method } => s.authenticated = Some(method),
            _ => {}
        }
    })
}

fn answer(text: &str) -> PromptAnswer {
    PromptAnswer { values: vec![text.to_owned()], remember: false }
}

async fn run(spec: &ConnectSpec, script: &Arc<Mutex<Script>>, cmd: &str) -> Result<String, SshError> {
    let out = exec(spec, cmd, &sink(script)).await?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[tokio::test]
async fn password_login_runs_a_command() {
    let s = need_server!();
    let mut sp = spec(&s, "tester");
    sp.password = Some("tester".into());
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "tester");
    assert_eq!(script.lock().expect("lock").host_key_status, vec![HostKeyStatus::Unknown]);
}

#[tokio::test]
async fn a_wrong_password_is_asked_again_and_remembered_on_request() {
    let s = need_server!();
    let mut sp = spec(&s, "tester");
    sp.password = Some("wrong".into());
    let script = Arc::new(Mutex::new(Script::default()));
    script.lock().expect("lock").answers.push_back(PromptAnswer { values: vec!["tester".into()], remember: true });
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "tester");
    let s = script.lock().expect("lock");
    assert_eq!(s.prompts.len(), 1);
    assert!(s.prompts[0].1.is_some(), "the retry prompt explains the first password was wrong");
    assert_eq!(s.remembered, vec![Remember::Password("tester".into())]);
}

#[tokio::test]
async fn cancelling_the_password_prompt_cancels_the_login() {
    let s = need_server!();
    let sp = spec(&s, "tester");
    let script = Arc::new(Mutex::new(Script::default()));
    assert!(matches!(run(&sp, &script, "true").await, Err(SshError::Cancelled)));
}

#[tokio::test]
async fn a_saved_host_key_is_trusted_next_time_and_a_changed_one_is_caught() {
    let s = need_server!();
    let mut sp = spec(&s, "tester");
    sp.password = Some("tester".into());
    let script = Arc::new(Mutex::new(Script::default()));
    run(&sp, &script, "true").await.expect("first");
    run(&sp, &script, "true").await.expect("second");
    assert_eq!(script.lock().expect("lock").host_key_status.len(), 1, "no second question once saved");

    // Record a different ed25519 key for the host: the next connect must flag it.
    let line = std::fs::read_to_string(&sp.known_hosts.file).expect("known_hosts");
    let host_field = line.split_whitespace().next().expect("host field").to_owned();
    let other = std::fs::read_to_string(s.keys.join("ca.pub")).expect("ca.pub");
    let other_key: Vec<&str> = other.split_whitespace().take(2).collect();
    std::fs::write(&sp.known_hosts.file, format!("{host_field} {} {}\n", other_key[0], other_key[1])).expect("write");
    let script = Arc::new(Mutex::new(Script { host_key: Some(HostKeyAnswer::Reject), ..Script::default() }));
    let err = run(&sp, &script, "true").await.expect_err("changed key rejected");
    assert!(matches!(err, SshError::HostKey(_)), "{err}");
    assert!(matches!(script.lock().expect("lock").host_key_status[..], [HostKeyStatus::Changed { .. }]));
}

#[tokio::test]
async fn key_login_works_and_needs_no_prompt() {
    let s = need_server!();
    let mut sp = spec(&s, "keyuser");
    sp.key = Some(key(&s, "id_ed25519"));
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "keyuser");
    assert!(script.lock().expect("lock").prompts.is_empty());
}

#[tokio::test]
async fn an_encrypted_key_asks_for_its_passphrase() {
    let s = need_server!();
    let mut sp = spec(&s, "keyuser");
    sp.key = Some(key(&s, "id_rsa_enc"));
    let script = Arc::new(Mutex::new(Script::default()));
    {
        let mut sc = script.lock().expect("lock");
        sc.answers.push_back(answer("not-it"));
        sc.answers.push_back(PromptAnswer { values: vec!["testpass".into()], remember: true });
    }
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "keyuser");
    let sc = script.lock().expect("lock");
    assert!(sc.prompts.iter().all(|(k, _)| *k == PromptKind::Passphrase));
    assert!(sc.prompts[1].1.is_some(), "second prompt says the first passphrase was wrong");
    assert_eq!(sc.remembered, vec![Remember::Passphrase("testpass".into())]);
}

#[tokio::test]
async fn certificate_login_works() {
    let s = need_server!();
    let mut sp = spec(&s, "certuser");
    let mut k = key(&s, "id_cert");
    k.certificate = Some(std::fs::read_to_string(s.keys.join("id_cert-cert.pub")).expect("cert"));
    sp.key = Some(k);
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "certuser");
    assert_eq!(script.lock().expect("lock").authenticated.as_deref(), Some("certificate"));
}

#[tokio::test]
async fn a_server_wanting_key_and_password_gets_both() {
    let s = need_server!();
    let mut sp = spec(&s, "twofa");
    sp.key = Some(key(&s, "id_ed25519"));
    sp.password = Some("twofa".into());
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "twofa");
}

#[tokio::test]
async fn keyboard_interactive_only_servers_get_the_server_prompts() {
    let s = need_server!();
    let sp = spec(&s, "kionly");
    let script = Arc::new(Mutex::new(Script::default()));
    script.lock().expect("lock").answers.push_back(answer("kionly"));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "kionly");
    assert_eq!(script.lock().expect("lock").prompts[0].0, PromptKind::KeyboardInteractive);
}

#[tokio::test]
async fn a_stored_password_answers_keyboard_interactive_too() {
    let s = need_server!();
    let mut sp = spec(&s, "kionly");
    sp.password = Some("kionly".into());
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "kionly");
    assert!(script.lock().expect("lock").prompts.is_empty());
}

#[tokio::test]
async fn a_missing_agent_does_not_block_password_login() {
    let s = need_server!();
    let mut sp = spec(&s, "tester");
    sp.password = Some("tester".into());
    sp.agent = AgentUse::AnyKey;
    let script = Arc::new(Mutex::new(Script::default()));
    assert_eq!(run(&sp, &script, "whoami").await.expect("exec"), "tester");
}

#[tokio::test]
async fn the_interactive_shell_gets_a_pty_that_follows_resizes() {
    let s = need_server!();
    let mut sp = spec(&s, "tester");
    sp.password = Some("tester".into());
    let script = Arc::new(Mutex::new(Script::default()));
    let output = Arc::new(Mutex::new(Vec::<u8>::new()));
    let out2 = output.clone();
    let closed = Arc::new(Mutex::new(None));
    let closed2 = closed.clone();
    let inner = sink(&script);
    let events: EventSink = Arc::new(move |e| match e {
        Event::Closed { error, exit_status, .. } => *closed2.lock().expect("lock") = Some((error, exit_status)),
        other => inner(other),
    });
    let rt = tokio::runtime::Handle::current();
    let pty = PtySpec { cols: 100, rows: 30, ..PtySpec::default() };
    let session = Session::spawn(&rt, sp, pty, events, Box::new(move |d| out2.lock().expect("lock").extend_from_slice(d)));
    session.send(b"echo TERM=$TERM SIZE=$(stty size)\r".to_vec());
    // Resize only once the shell has answered; a resize sent while logging in just becomes
    // the PTY's starting size.
    for _ in 0..100 {
        if String::from_utf8_lossy(&output.lock().expect("lock")).contains("SIZE=30") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    session.resize(120, 40, 0, 0);
    session.send(b"echo AFTER=$(stty size)\r".to_vec());
    session.send(b"exit 7\r".to_vec());
    for _ in 0..100 {
        if closed.lock().expect("lock").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let text = String::from_utf8_lossy(&output.lock().expect("lock")).to_string();
    assert!(text.contains("TERM=xterm-256color SIZE=30 100"), "{text}");
    assert!(text.contains("AFTER=40 120"), "{text}");
    assert_eq!(*closed.lock().expect("lock"), Some((None, Some(7))));
}
