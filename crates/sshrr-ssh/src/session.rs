//! Interactive shells and one-off commands.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::{ChannelMsg, Disconnect, Pty};
use tokio::sync::mpsc;

use crate::auth::Login;
use crate::client::Client;
use crate::{ConnectSpec, Event, EventSink, OutputSink, PtySpec, SshError};

/// Commands from the front end to a running session.
#[derive(Debug)]
enum Command {
    Input(Vec<u8>),
    Resize { cols: u32, rows: u32, pixel_width: u32, pixel_height: u32 },
    Close,
}

/// A running interactive session. Dropping it does not close the connection; call
/// [`Session::close`].
#[derive(Debug, Clone)]
pub struct Session {
    commands: mpsc::UnboundedSender<Command>,
}

impl Session {
    /// Connect, log in, open a PTY shell and pump data until either side closes.
    /// Progress and questions go to `events`; remote output goes to `output`.
    pub fn spawn(runtime: &tokio::runtime::Handle, spec: ConnectSpec, pty: PtySpec, events: EventSink, output: OutputSink) -> Self {
        let (commands, rx) = mpsc::unbounded_channel();
        let events2 = events.clone();
        runtime.spawn(async move {
            let (error, exit_status, cancelled) = match run_shell(spec, pty, &events2, output, rx).await {
                Ok(status) => (None, status, false),
                Err(SshError::Cancelled) => (None, None, true),
                Err(e) => (Some(e.to_string()), None, false),
            };
            events2(Event::Closed { error, exit_status, cancelled });
        });
        Self { commands }
    }

    /// Send keystrokes (or pasted text) to the remote shell.
    pub fn send(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.commands.send(Command::Input(bytes));
        }
    }

    /// Tell the server the terminal changed size.
    pub fn resize(&self, cols: u32, rows: u32, pixel_width: u32, pixel_height: u32) {
        let _ = self.commands.send(Command::Resize { cols, rows, pixel_width, pixel_height });
    }

    /// Close the shell and disconnect.
    pub fn close(&self) {
        let _ = self.commands.send(Command::Close);
    }

    /// Whether the session task has ended.
    pub fn is_closed(&self) -> bool {
        self.commands.is_closed()
    }
}

/// Connect and authenticate.
pub(crate) async fn connect(spec: &ConnectSpec, events: &EventSink) -> Result<Handle<Client>, SshError> {
    let target = format!("{}:{}", spec.address, spec.port);
    events(Event::Status(format!("Connecting to {target}…")));
    let config = Arc::new(client::Config {
        keepalive_interval: spec.keepalive,
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    });
    let rejection = Arc::new(Mutex::new(None));
    let handler = Client {
        host: spec.address.clone(),
        port: spec.port,
        known_hosts: spec.known_hosts.clone(),
        events: events.clone(),
        rejection: rejection.clone(),
    };
    let timeout = if spec.connect_timeout.is_zero() { Duration::from_secs(20) } else { spec.connect_timeout };
    // The timeout covers TCP connect and key exchange, but not the time the user spends
    // reading a host key prompt: that wait happens inside the handler, so it is excluded by
    // racing the connect against the timer only until the first prompt appears. Simpler and
    // good enough: allow a generous extra window when a prompt is open.
    let connecting = client::connect(config, (spec.address.as_str(), spec.port), handler);
    let mut handle = match tokio::time::timeout(timeout + Duration::from_secs(300), connecting).await {
        Err(_) => return Err(SshError::Timeout(target)),
        Ok(Err(e)) => {
            if let Some(why) = rejection.lock().ok().and_then(|mut r| r.take()) {
                return Err(SshError::HostKey(why));
            }
            return Err(SshError::Connect { target, reason: e.to_string() });
        }
        Ok(Ok(h)) => h,
    };

    events(Event::Status("Authenticating…".into()));
    let mut login = Login::new(&mut handle, spec, events);
    login.run().await?;
    let method = std::mem::take(&mut login.method_used);
    events(Event::Authenticated { method });
    Ok(handle)
}

async fn run_shell(
    spec: ConnectSpec,
    pty: PtySpec,
    events: &EventSink,
    mut output: OutputSink,
    mut commands: mpsc::UnboundedReceiver<Command>,
) -> Result<Option<u32>, SshError> {
    let handle = connect(&spec, events).await?;
    events(Event::Status("Opening shell…".into()));
    let mut channel = handle.channel_open_session().await?;

    // Use the newest size the front end sent while we were logging in; keep early keystrokes.
    let (mut cols, mut rows, mut pw, mut ph) = (pty.cols, pty.rows, pty.pixel_width, pty.pixel_height);
    let mut early_input = Vec::new();
    while let Ok(cmd) = commands.try_recv() {
        match cmd {
            Command::Resize { cols: c, rows: r, pixel_width, pixel_height } => (cols, rows, pw, ph) = (c, r, pixel_width, pixel_height),
            Command::Input(bytes) => early_input.extend(bytes),
            Command::Close => {
                let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
                return Ok(None);
            }
        }
    }
    let modes = [(Pty::VERASE, u32::from(pty.erase)), (Pty::IUTF8, 1)];
    channel.request_pty(false, &pty.term, cols.max(1), rows.max(1), pw, ph, &modes).await?;
    channel.request_shell(false).await?;
    events(Event::ShellOpened);
    if let Some(cmd) = pty.startup_command.as_deref().filter(|c| !c.trim().is_empty()) {
        let mut line = cmd.as_bytes().to_vec();
        line.push(b'\r');
        channel.data_bytes(line).await?;
    }
    if !early_input.is_empty() {
        channel.data_bytes(early_input).await?;
    }

    let mut exit_status = None;
    loop {
        tokio::select! {
            msg = channel.wait() => match msg {
                Some(ChannelMsg::Data { data }) => output(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => output(&data),
                Some(ChannelMsg::ExitStatus { exit_status: s }) => exit_status = Some(s),
                Some(ChannelMsg::ExitSignal { signal_name, error_message, .. }) => {
                    let text = format!("\r\n[process killed by signal {signal_name:?}{}]\r\n",
                        if error_message.is_empty() { String::new() } else { format!(": {error_message}") });
                    output(text.as_bytes());
                }
                Some(ChannelMsg::Eof) => {}
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            },
            cmd = commands.recv() => match cmd {
                Some(Command::Input(bytes)) => channel.data_bytes(bytes).await?,
                Some(Command::Resize { cols, rows, pixel_width, pixel_height }) => {
                    channel.window_change(cols.max(1), rows.max(1), pixel_width, pixel_height).await?;
                }
                Some(Command::Close) | None => {
                    let _ = channel.close().await;
                    break;
                }
            },
        }
    }
    let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    Ok(exit_status)
}

/// What a one-off command printed and how it exited.
#[derive(Debug, Clone, Default)]
pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_status: Option<u32>,
}

/// Connect, run `command` without a PTY and collect its output.
pub async fn exec(spec: &ConnectSpec, command: &str, events: &EventSink) -> Result<ExecOutput, SshError> {
    let handle = connect(spec, events).await?;
    let mut channel = handle.channel_open_session().await?;
    channel.exec(true, command).await?;
    let mut out = ExecOutput::default();
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => out.stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, .. } => out.stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => out.exit_status = Some(exit_status),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    Ok(out)
}
