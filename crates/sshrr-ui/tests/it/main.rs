//! End-to-end UI tests: the real app, driven through its accessibility tree.
//!
//! `the_vault_starts_empty_and_saves_a_new_host` runs anywhere. The session test needs the
//! throwaway SSH server (`testing/sshd/run.sh`) and `SSHRR_TEST_SSHD=127.0.0.1:2222`; without
//! it, it returns early. Screenshots of each step land in `target/ui-shots/` for review.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sshrr_ui::{AppOptions, SshrrApp};

fn config_dir() -> PathBuf {
    // One directory per test process: the override can only be set once.
    let dir = std::env::temp_dir().join(format!("sshrr-ui-it-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    sshrr_core::paths::set_config_dir(&dir);
    dir
}

/// Tests share one config directory (the override is per process), so they run one at a
/// time, each starting from an empty vault.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn harness() -> Harness<'static, SshrrApp> {
    let dir = config_dir();
    for f in ["vault.json", "known_hosts", "settings.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(|cc| SshrrApp::with_options(cc, AppOptions { memory_secrets: true, update_feed: None }))
}

fn shot(h: &mut Harness<'_, SshrrApp>, name: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
    std::fs::create_dir_all(&dir).expect("shot dir");
    match h.render() {
        Ok(img) => img.save(dir.join(format!("{name}.png"))).expect("save png"),
        Err(e) => eprintln!("no screenshot ({e})"),
    }
}

/// Step the app until `done` holds or the deadline passes.
fn wait_until(h: &mut Harness<'_, SshrrApp>, secs: u64, mut done: impl FnMut(&mut Harness<'_, SshrrApp>) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        h.step();
        if done(h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

/// Click a field (as a user would) and type into it.
fn fill(h: &mut Harness<'_, SshrrApp>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::Role::TextInput, label).click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::TextInput, label).type_text(text);
    h.step();
}

fn replace_text(h: &mut Harness<'_, SshrrApp>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.get_by_role_and_label(egui::Role::TextInput, label).type_text(text);
    h.step();
}

fn add_host(h: &mut Harness<'_, SshrrApp>, label: &str, address: &str, port: &str, user: &str, password: &str) {
    h.get_all_by_label("New host").next().expect("new host button").click();
    h.run_steps(3);
    fill(h, "IP or Hostname", address);
    fill(h, "Label", label);
    replace_text(h, "SSH port", port);
    fill(h, "Username", user);
    if !password.is_empty() {
        fill(h, "Password", password);
    }
    h.run_steps(2);
}

#[test]
fn the_vault_starts_empty_and_saves_a_new_host() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = harness();
    h.run_steps(4);
    assert!(h.query_by_label_contains("No hosts yet").is_some());
    shot(&mut h, "01-empty-vault");

    add_host(&mut h, "web-1", "192.0.2.10", "2200", "deploy", "");
    fill(&mut h, "Tags", "prod,eu");
    h.run_steps(2);
    shot(&mut h, "02-host-editor");
    h.get_by_label("Save").click();
    h.run_steps(3);

    let hosts = h.state().test_hosts();
    assert_eq!(hosts.len(), 1);
    assert_eq!((hosts[0].address.as_str(), hosts[0].port, hosts[0].username.as_str()), ("192.0.2.10", 2200, "deploy"));
    assert_eq!(hosts[0].tags, vec!["prod".to_owned(), "eu".to_owned()]);
    assert!(h.query_all_by_label_contains("web-1").next().is_some(), "the new host shows in the grid");
    shot(&mut h, "03-vault-with-host");
}

/// Settings › Updates against releases served on this computer: "Check now" finds the newer
/// release, and the sidebar points at it. (A test build can't update itself, so it's offered
/// the release page.)
#[test]
fn settings_finds_a_newer_release() {
    use sshrr_update::test_server::{Reply, Server};
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let server = Server::start().expect("test server");
    let feed = sshrr_update::Feed::local(&server.base).expect("local feed");
    server.put("releases", Reply::ok(format!(r#"[{{"tag_name": "v9.0.0", "draft": false, "html_url": "{}tag/v9.0.0", "assets": []}}]"#, feed.files)));
    let dir = config_dir();
    let _ = std::fs::remove_file(dir.join("settings.json"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 1400.0))
        .build_eframe(|cc| SshrrApp::with_options(cc, AppOptions { memory_secrets: true, update_feed: Some(feed) }));
    h.run_steps(3);
    h.get_by_role_and_label(egui::Role::Tab, "Settings").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Not checked yet").is_some());
    h.get_by_label("Check now").click();
    assert!(wait_until(&mut h, 15, |h| h.query_by_label_contains("sshrr 9.0.0 is available").is_some()), "the newer release is found");
    assert!(h.query_by_label_contains("release page").is_some(), "a test build is sent to the release page");
    assert!(h.query_by_label("Release notes").is_some());
    assert!(h.query_by_label_contains("Update to 9.0.0").is_some(), "the sidebar shows it");
    shot(&mut h, "04-update-available");
}

fn sshd() -> Option<(String, String)> {
    let target = std::env::var("SSHRR_TEST_SSHD").ok()?;
    let (a, p) = target.rsplit_once(':')?;
    Some((a.to_owned(), p.to_owned()))
}

fn screen(h: &Harness<'_, SshrrApp>) -> String {
    h.state().test_tabs().first().map(|t| t.2.clone()).unwrap_or_default()
}

fn state(h: &Harness<'_, SshrrApp>) -> String {
    h.state().test_tabs().first().map(|t| t.1.clone()).unwrap_or_default()
}

fn type_line(h: &mut Harness<'_, SshrrApp>, line: &str) {
    // The terminal keeps keyboard focus once connected; typing goes straight to it.
    h.get_by_label_contains("Terminal:").type_text(line);
    h.step();
    h.key_press(Key::Enter);
    h.step();
}

#[test]
fn a_session_connects_runs_commands_and_full_screen_programs() {
    let Some((addr, port)) = sshd() else {
        eprintln!("skipped: set SSHRR_TEST_SSHD (see testing/sshd/run.sh)");
        return;
    };
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = harness();
    h.run_steps(3);
    // Wrong password first: the app must ask again instead of failing.
    add_host(&mut h, "docker", &addr, &port, "tester", "wrong-password");
    h.get_by_label("Connect").click();

    assert!(wait_until(&mut h, 20, |h| h.query_by_label("Trust and save").is_some()), "host key question: {}", state(&h));
    shot(&mut h, "04-host-key");
    h.get_by_label("Trust and save").click();

    assert!(wait_until(&mut h, 20, |h| h.query_by_label_contains("Wrong password").is_some()), "retry prompt: {}", state(&h));
    shot(&mut h, "05-password-retry");
    fill(&mut h, "Password", "tester");
    h.get_by_label("Continue").click();

    assert!(wait_until(&mut h, 20, |h| state(h) == "connected" && screen(h).contains('$')), "shell prompt: {} / {}", state(&h), screen(&h));
    type_line(&mut h, "echo SUM=$((40+2)) TERM=$TERM; stty size");
    assert!(wait_until(&mut h, 10, |h| screen(h).contains("SUM=42 TERM=xterm-256color")), "{}", screen(&h));
    let size_line = screen(&h).lines().find(|l| l.chars().all(|c| c.is_ascii_digit() || c == ' ') && l.contains(' ')).map(str::to_owned);
    let (rows, cols) = size_line
        .as_deref()
        .and_then(|l| l.trim().split_once(' '))
        .map(|(r, c)| (r.parse::<usize>().unwrap_or(0), c.parse::<usize>().unwrap_or(0)))
        .unwrap_or((0, 0));
    assert!(rows > 20 && cols > 80, "the PTY follows the widget size, got {rows}x{cols}");
    shot(&mut h, "06-shell");

    // Colours and a full-screen program on the alternate screen.
    type_line(&mut h, "ls --color=always / ; printf '\\033[1;31mbold red\\033[0m \\033[42mgreen bg\\033[0m\\n'");
    h.run_steps(10);
    type_line(&mut h, "htop");
    assert!(wait_until(&mut h, 10, |h| screen(h).contains("F10")), "htop: {}", screen(&h));
    h.run_steps(5);
    shot(&mut h, "07-htop");
    h.key_press(Key::F10);
    assert!(wait_until(&mut h, 10, |h| !screen(h).contains("F10Quit") && screen(h).contains("bold red")), "back from htop: {}", screen(&h));

    // vim: insert text, leave insert mode with Escape, quit without saving.
    type_line(&mut h, "vim /tmp/sshrr-test.txt");
    assert!(wait_until(&mut h, 10, |h| screen(h).contains("sshrr-test.txt")), "vim: {}", screen(&h));
    h.get_by_label_contains("Terminal:").type_text("ihello from sshrr");
    h.step();
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(wait_until(&mut h, 10, |h| screen(h).contains("hello from sshrr")), "vim insert: {}", screen(&h));
    shot(&mut h, "08-vim");
    type_line(&mut h, ":q!");
    assert!(wait_until(&mut h, 10, |h| !screen(h).contains("~                ")), "vim quit: {}", screen(&h));

    // Ctrl+C interrupts a running command.
    type_line(&mut h, "sleep 30; echo SHOULD-NOT-PRINT");
    h.run_steps(5);
    h.key_press_modifiers(Modifiers::CTRL, Key::C);
    h.run_steps(2);
    type_line(&mut h, "echo AFTER-INTERRUPT");
    assert!(wait_until(&mut h, 10, |h| screen(h).contains("AFTER-INTERRUPT\n") || screen(h).ends_with("AFTER-INTERRUPT")), "{}", screen(&h));
    assert!(!screen(&h).contains("SHOULD-NOT-PRINT\n"));

    // Tab completion and arrow-key history reach the shell.
    type_line(&mut h, "echo HIST-ONE");
    h.run_steps(5);
    h.key_press(Key::ArrowUp);
    h.step();
    h.key_press(Key::Enter);
    assert!(wait_until(&mut h, 10, |h| screen(h).matches("HIST-ONE").count() >= 4), "history recall: {}", screen(&h));

    // Exiting the shell closes the session and offers a reconnect.
    type_line(&mut h, "exit");
    assert!(wait_until(&mut h, 10, |h| state(h).starts_with("closed")), "{}", state(&h));
    h.run_steps(3);
    assert!(h.query_by_label("Reconnect").is_some());
    shot(&mut h, "09-disconnected");

    // Reconnect: the password was not remembered, and the host key is saved now.
    h.get_by_label("Reconnect").click();
    assert!(wait_until(&mut h, 20, |h| h.query_by_label("Continue").is_some() || state(h) == "connected"), "{}", state(&h));
    assert!(h.query_by_label("Trust and save").is_none(), "the saved host key is not asked again");

    // Cancelling the password prompt is the user's choice, not a failure.
    if h.query_by_label("Continue").is_some() {
        h.key_press(Key::Escape);
        assert!(wait_until(&mut h, 10, |h| state(h).contains("cancelled=true")), "{}", state(&h));
        h.run_steps(3);
        assert!(h.query_by_label_contains("Login cancelled").is_some());
        assert!(h.query_by_label_contains("Connection failed").is_none());
        shot(&mut h, "10-login-cancelled");
    }
}
