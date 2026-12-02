//! sshrr-cli: the vault and SSH backend without the GUI.
//!
//! ```text
//! sshrr-cli list
//! sshrr-cli add <user@host[:port]> [--label NAME] [--group NAME] [--tag TAG]... [--password-stdin]
//! sshrr-cli remove <host>
//! sshrr-cli exec <host> <command...>
//! sshrr-cli known-hosts
//! sshrr-cli update [--check] [--pre] [--yes]
//! ```
//! `<host>` is a saved host's label, address or id, or an ad-hoc `user@host[:port]`.
//! `exec` asks on the terminal for anything the connection needs (host key, password,
//! passphrase, one-time codes) and exits with the remote command's status.
//! `update` looks for a newer release on GitHub and, unless `--check`, downloads it, checks its
//! checksum and installs it once this command exits (the way this copy was installed).

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use sshrr_core::{Host, IdentityKind, SecretKey, SecretStore, Store};
use sshrr_ssh::{AgentUse, ConnectSpec, Event, EventSink, HostKeyAnswer, HostKeyStatus, KeyMaterial, KnownHosts, PromptAnswer};

const USAGE: &str = "usage:
  sshrr-cli list
  sshrr-cli add <user@host[:port]> [--label NAME] [--group NAME] [--tag TAG]... [--password-stdin]
  sshrr-cli remove <host>
  sshrr-cli exec <host> <command...>
  sshrr-cli known-hosts
  sshrr-cli update [--check] [--pre] [--yes]
  sshrr-cli --version

<host> is a saved host's label, address or id, or user@host[:port].
Set SSHRR_CONFIG_DIR to use another vault directory.";

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("sshrr-cli: {e:#}");
            ExitCode::from(255)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode> {
    let Some(cmd) = args.first() else {
        println!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "list" => list(),
        "add" => add(rest),
        "remove" => remove(rest),
        "exec" => exec(rest),
        "update" => update(rest),
        "known-hosts" => {
            let path = sshrr_core::paths::known_hosts_file();
            print!("{}", std::fs::read_to_string(&path).unwrap_or_default());
            Ok(ExitCode::SUCCESS)
        }
        "-V" | "--version" | "version" => {
            println!("{}", sshrr_core::build_info::version_line("sshrr-cli"));
            Ok(ExitCode::SUCCESS)
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => bail!("unknown command {other:?}\n{USAGE}"),
    }
}

fn list() -> Result<ExitCode> {
    let store = Store::open_default()?;
    if store.vault.hosts.is_empty() {
        println!("(no hosts) — vault: {}", store.path().display());
    }
    for h in &store.vault.hosts {
        let group = h.group.map(|g| store.vault.group_path(g)).unwrap_or_default();
        let ident = h.identity.and_then(|i| store.vault.identity(i)).map(|i| format!(" key={}", i.label)).unwrap_or_default();
        println!("{:<24} {:<32} group={:<12} tags={}{}", h.display_name(), h.target(), group, h.tags.join(","), ident);
    }
    Ok(ExitCode::SUCCESS)
}

/// Parse `user@host[:port]` into a host.
fn parse_target(s: &str) -> Result<Host> {
    let (user, rest) = s.rsplit_once('@').map_or((None, s), |(u, r)| (Some(u), r));
    let (addr, port) = match rest.rsplit_once(':') {
        Some((a, p)) if !a.contains(':') => (a, Some(p.parse::<u16>().context("bad port")?)),
        _ => (rest, None),
    };
    let host = Host {
        address: addr.trim_matches(['[', ']']).to_owned(),
        username: user.unwrap_or_default().to_owned(),
        port: port.unwrap_or(22),
        ..Host::default()
    };
    if let Some(p) = host.validate().first() {
        bail!("{p}");
    }
    Ok(host)
}

fn add(args: &[String]) -> Result<ExitCode> {
    let target = args.first().ok_or_else(|| anyhow!("add needs user@host"))?;
    let mut host = parse_target(target)?;
    let mut store = Store::open_default()?;
    let mut password_stdin = false;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--label" => host.label = it.next().cloned().unwrap_or_default(),
            "--group" => {
                let g = it.next().cloned().unwrap_or_default();
                host.group = Some(store.vault.group_named(&g));
            }
            "--tag" => host.tags.extend(it.next().cloned()),
            "--password-stdin" => password_stdin = true,
            other => bail!("unknown option {other:?}"),
        }
    }
    if password_stdin {
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line)?;
        let secrets = SecretStore::open();
        secrets.set(SecretKey::HostPassword(host.id), line.trim_end_matches(['\r', '\n'])).map_err(|e| anyhow!(e))?;
        if !secrets.is_persistent() {
            eprintln!("warning: no system keychain; the password was not saved");
        }
    }
    println!("added {} ({})", host.display_name(), host.id);
    store.vault.upsert_host(host);
    store.save()?;
    Ok(ExitCode::SUCCESS)
}

fn find_host(store: &Store, name: &str) -> Option<Host> {
    store
        .vault
        .hosts
        .iter()
        .find(|h| h.id.to_string() == name || h.label.eq_ignore_ascii_case(name) || h.address == name || h.target() == name)
        .cloned()
}

fn remove(args: &[String]) -> Result<ExitCode> {
    let name = args.first().ok_or_else(|| anyhow!("remove needs a host"))?;
    let mut store = Store::open_default()?;
    let host = find_host(&store, name).ok_or_else(|| anyhow!("no saved host {name:?}"))?;
    store.vault.remove_host(host.id);
    let _ = SecretStore::open().delete(SecretKey::HostPassword(host.id));
    store.save()?;
    println!("removed {}", host.display_name());
    Ok(ExitCode::SUCCESS)
}

fn spec_for(store: &Store, secrets: &SecretStore, host: &Host) -> Result<ConnectSpec> {
    let mut agent = if host.use_agent { AgentUse::AnyKey } else { AgentUse::Off };
    let mut key = None;
    if let Some(ident) = host.identity.and_then(|id| store.vault.identity(id)) {
        if ident.kind == IdentityKind::Fido2 {
            agent = AgentUse::OnlyKey(ident.public_key.clone());
        } else {
            let text = match &ident.private_key_path {
                Some(p) => std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?,
                None => secrets.get(SecretKey::IdentityPrivateKey(ident.id)).ok_or_else(|| anyhow!("key {} is not in the keychain", ident.label))?,
            };
            key = Some(KeyMaterial {
                label: ident.label.clone(),
                private_key: text,
                passphrase: secrets.get(SecretKey::IdentityPassphrase(ident.id)),
                certificate: (ident.kind == IdentityKind::Certificate).then(|| ident.certificate.clone()),
            });
        }
    }
    Ok(ConnectSpec {
        address: host.address.clone(),
        port: host.port,
        username: if host.username.is_empty() {
            std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "root".into())
        } else {
            host.username.clone()
        },
        password: secrets.get(SecretKey::HostPassword(host.id)),
        key,
        agent,
        keepalive: Some(Duration::from_secs(30)),
        known_hosts: KnownHosts {
            file: sshrr_core::paths::known_hosts_file(),
            read_only: sshrr_core::paths::openssh_known_hosts_file().into_iter().collect(),
        },
        connect_timeout: Duration::from_secs(20),
    })
}

/// Read a line from the terminal. (Input is echoed: the CLI is meant for scripts and tests;
/// use the GUI or a saved password for interactive secrets.)
fn read_line(prompt: &str) -> Option<String> {
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        // Windows PowerShell may prefix piped input with a byte-order mark.
        Ok(_) => Some(line.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']).to_owned()),
    }
}

fn terminal_events() -> EventSink {
    Arc::new(|event| match event {
        Event::Status(s) => log::info!("{s}"),
        Event::HostKey(q) => {
            // Answer on a plain thread: the prompt blocks on stdin.
            std::thread::spawn(move || {
                match &q.status {
                    HostKeyStatus::Unknown => eprintln!("The authenticity of host {}:{} can't be established.", q.host, q.port),
                    HostKeyStatus::Changed { file, line } => {
                        eprintln!("WARNING: the host key of {}:{} CHANGED (recorded in {} line {line}).", q.host, q.port, file.display())
                    }
                }
                eprintln!("{} key fingerprint is {}.", q.algorithm, q.fingerprint);
                let reply = read_line("Trust it? [yes/no/once]: ").map(|r| r.trim().to_lowercase());
                let answer = match reply.as_deref() {
                    Some("yes" | "y") => HostKeyAnswer::AcceptAndSave,
                    Some("once") => HostKeyAnswer::AcceptOnce,
                    other => {
                        log::debug!("host key answer {other:?}");
                        HostKeyAnswer::Reject
                    }
                };
                let _ = q.reply.send(answer);
            });
        }
        Event::Prompt(q) => {
            std::thread::spawn(move || {
                eprintln!("{}", q.title);
                if !q.instructions.is_empty() {
                    eprintln!("{}", q.instructions);
                }
                if let Some(e) = &q.error {
                    eprintln!("{e}");
                }
                let mut values = Vec::new();
                for f in &q.fields {
                    match read_line(&format!("{}: ", f.label.trim_end_matches(':'))) {
                        Some(v) => values.push(v),
                        None => {
                            let _ = q.reply.send(None);
                            return;
                        }
                    }
                }
                let _ = q.reply.send(Some(PromptAnswer { values, remember: false }));
            });
        }
        Event::Authenticated { method } => log::info!("authenticated with {method}"),
        _ => {}
    })
}

fn exec(args: &[String]) -> Result<ExitCode> {
    let (name, command) = args.split_first().ok_or_else(|| anyhow!("exec needs a host and a command"))?;
    if command.is_empty() {
        bail!("exec needs a command");
    }
    let store = Store::open_default()?;
    let secrets = SecretStore::open();
    let host = match find_host(&store, name) {
        Some(h) => h,
        None => parse_target(name)?,
    };
    let spec = spec_for(&store, &secrets, &host)?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let out = runtime.block_on(sshrr_ssh::exec(&spec, &command.join(" "), &terminal_events()))?;
    std::io::stdout().write_all(&out.stdout)?;
    std::io::stderr().write_all(&out.stderr)?;
    Ok(ExitCode::from(out.exit_status.map(|s| s.min(255) as u8).unwrap_or(255)))
}

/// `update [--check] [--pre] [--yes]`: the newest release, downloaded, checked and installed.
fn update(args: &[String]) -> Result<ExitCode> {
    let (mut check_only, mut pre, mut yes) = (false, false, false);
    for a in args {
        match a.as_str() {
            "--check" => check_only = true,
            "--pre" => pre = true,
            "--yes" | "-y" => yes = true,
            other => bail!("unknown option {other:?} for update\n{USAGE}"),
        }
    }
    let feed = sshrr_update::Feed::current();
    let current = sshrr_update::current_version();
    let kind = sshrr_update::kind::detect();
    match &kind {
        Ok(k) => println!("sshrr {current}, installed from the {}.", k.describe()),
        Err(why) => println!("sshrr {current}. {why}"),
    }
    let Some(offer) = sshrr_update::check(&feed, &current, kind.as_ref().map_err(String::as_str), pre)? else {
        println!("This is the newest {}release.", if pre { "" } else { "stable " });
        return Ok(ExitCode::SUCCESS);
    };
    println!("sshrr {} is available: {}", offer.version, offer.page);
    if check_only {
        return Ok(ExitCode::SUCCESS);
    }
    let (Ok(kind), Some(asset)) = (&kind, &offer.asset) else {
        println!("{} Download it from the release page.", offer.manual.as_deref().unwrap_or_default());
        return Ok(ExitCode::from(1));
    };
    println!("{}", kind.how().replace("when sshrr closes", "when this command exits"));
    if !yes && !read_line(&format!("Download and install sshrr {}? [y/N] ", offer.version)).is_some_and(|a| a.trim().eq_ignore_ascii_case("y")) {
        println!("Not updated.");
        return Ok(ExitCode::from(1));
    }
    let dir = sshrr_core::paths::updates_dir();
    let progress = Arc::new(sshrr_update::Progress::default());
    let stop = std::sync::atomic::AtomicBool::new(false);
    let shown = Arc::clone(&progress);
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let finished = Arc::clone(&done);
    let name = asset.name.clone();
    let ticker = std::thread::spawn(move || {
        while !finished.load(std::sync::atomic::Ordering::Relaxed) {
            let (got, total) = shown.get();
            if let Some(percent) = (got * 100).checked_div(total) {
                eprint!("\rDownloading {name}: {percent:>3}% of {:.1} MB", total as f64 / 1_048_576.0);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    let fetched = sshrr_update::download(&feed, sshrr_update::sums::KEYS, &offer, &dir, &progress, &stop);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = ticker.join();
    eprintln!();
    let file = fetched?.ok_or_else(|| anyhow!("the download stopped"))?;
    println!("Downloaded {} and checked it against the release's checksum.", asset.name);
    let log = dir.join("install.log");
    sshrr_update::install::helper(kind, &file, std::process::id(), false, &log).map_err(|e| anyhow!(e))?;
    println!("sshrr {} installs as this command exits (close the sshrr app first). Log: {}", offer.version, log.display());
    Ok(ExitCode::SUCCESS)
}
