# sshrr

A fast, native SSH client for Windows, Linux and macOS, written in Rust with [egui](https://github.com/emilk/egui).

- **Vault** of hosts with labels, nested groups, tags, per-host Backspace mode, terminal type, startup command and keep-alive.
- **Every common login method**: password, keyboard-interactive (one-time codes), private keys (OpenSSH, PEM, PKCS#8, PuTTY `.ppk`, encrypted or not), OpenSSH certificates, the SSH agent (ssh-agent, the Windows OpenSSH agent, Pageant) and FIDO2 security keys through the agent. Servers that need two methods (`AuthenticationMethods publickey,password`) just work.
- **Secrets in the OS keychain** (Windows Credential Manager, macOS Keychain, Secret Service on Linux) — never in the vault file.
- **Host key verification** with first-use trust, fingerprint display, and a loud warning when a key changes. Keys already in `~/.ssh/known_hosts` are trusted.
- **A real terminal**: xterm-256color and truecolor, alternate screen, mouse reporting, bracketed paste, scrollback, selection and copy, window titles, wide characters and IME — vim, htop, tmux, mc, less and friends work.
- **Tabs**, quick connect (`user@host:port` in the search box), reconnect, and a headless `sshrr-cli`.

## Build and run

Needs Rust 1.95 or newer.

```powershell
cargo run --release -p sshrr
```

On Linux install the windowing dev packages first (Debian/Ubuntu):

```sh
sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev pkg-config
```

## Using it

1. **+ New Host**: enter the address, a label, the port and the user name. Type a password to save it in the system keychain, or leave it empty to be asked at connect time.
2. Attach a key with **Key, Certificate, FIDO2** under Credentials, or tick **Also try keys from the SSH agent**.
3. Double-click a host (or press **Connect** in the editor). The first time, check the server's fingerprint and choose **Trust and save**.

In the terminal: select with the mouse, then **Ctrl+C** copies (with nothing selected Ctrl+C interrupts the program); **Ctrl+V** or **Ctrl+Shift+V** pastes; **Shift+PageUp/PageDown** scroll back; **Shift+drag** selects inside programs that use the mouse; **Ctrl+Tab** switches tabs; right-click for Copy / Paste / Select all.

FIDO2 keys: the private key never leaves the authenticator, so sshrr signs through your SSH agent. Add the key with `ssh-add ~/.ssh/id_ed25519_sk` and import its `.pub` file as a FIDO2 identity.

### Command line

```powershell
sshrr-cli list
sshrr-cli exec web-1 uptime
sshrr-cli exec admin@10.0.0.5:2222 "df -h"
```

`SSHRR_CONFIG_DIR` moves the vault, known hosts and settings to another directory.

## Development

See [AGENTS.md](AGENTS.md) for the layout, rules and checks. In short:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration and UI tests run against a throwaway OpenSSH server in Docker:

```sh
testing/sshd/run.sh            # or: powershell -File testing/sshd/run.ps1
SSHRR_TEST_SSHD=127.0.0.1:2222 SSHRR_TEST_KEYS=target/test-sshd cargo test --workspace
testing/sshd/run.sh stop
```

The UI tests save a screenshot of each step to `target/ui-shots/`.
