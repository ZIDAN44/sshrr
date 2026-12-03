# sshrr

[![CI](https://github.com/ZIDAN44/sshrr/actions/workflows/ci.yml/badge.svg)](https://github.com/ZIDAN44/sshrr/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ZIDAN44/sshrr?include_prereleases&sort=semver)](https://github.com/ZIDAN44/sshrr/releases)
[![Licence: MIT or Apache-2.0](https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue)](#licence)

A fast, native SSH client for Windows, macOS, Linux and FreeBSD. Keep your hosts and keys in
one vault, log in with whatever your servers ask for, and work in a full terminal that runs vim,
tmux and htop. Written in Rust with [egui](https://github.com/emilk/egui); no web view.

![The hosts vault: hosts sorted into groups, with tags and a search box that also connects to user@host:port](docs/images/vault.png)

## Features

- **Vault** of hosts with labels, nested groups and tags. Each host can set its own port, user,
  Backspace key, terminal type, startup command and keep-alive.
- **Every common way to log in**: passwords; keyboard-interactive prompts for one-time codes;
  private keys in OpenSSH, PEM, PKCS#8 or PuTTY `.ppk` format, encrypted or not; OpenSSH
  certificates; the SSH agent (ssh-agent, the Windows OpenSSH agent, Pageant); and FIDO2 security
  keys through the agent. Servers that ask for two methods (`AuthenticationMethods
  publickey,password`) work too.
- **Secrets in the system keychain** (Windows Credential Manager, macOS Keychain, Secret Service
  on Linux), never in the vault file.
- **Host key checks**: a new server's fingerprint is shown before you trust it, and a changed key
  is flagged as a possible attack, with refusing as the default. Keys already in
  `~/.ssh/known_hosts` are trusted; sshrr never writes to `~/.ssh`.
- **A full terminal**: xterm-256color and truecolor, the alternate screen, mouse reporting,
  bracketed paste, scrollback, selection and copy, window titles, wide characters and IME input.
  A remote program can't read your clipboard.
- **Tabs**, quick connect (type `user@host:port` in the search box), reconnect with Enter, and
  keyboard shortcuts for everything.
- **Updates from GitHub releases**: sshrr tells you when a new version is out, downloads it when
  you say so, checks it against the release's signed checksums and installs it the way you
  installed sshrr ([docs/updates.md](docs/updates.md)).
- **`sshrr-cli`** for scripts: list, add and remove hosts, run commands, manage known hosts and
  update.

| Editing a host | htop in a session |
|---|---|
| ![The host editor beside the vault: address, label, group, tags, Backspace key, port and credentials](docs/images/host-editor.png) | ![A terminal tab running htop on a server, with the connection status bar below](docs/images/terminal.png) |

Not there yet: file transfer (SFTP) and local terminal tabs.

## Install

Each [release on GitHub](https://github.com/ZIDAN44/sshrr/releases) has:

| Platform | File | Notes |
|---|---|---|
| Windows x64 / ARM64 | `sshrr-<version>-windows-<arch>.msi` | Installer for your account only (no administrator rights): Start menu entry, optional desktop shortcut, and `sshrr-cli` on your PATH. Upgrades keep your folder; uninstalling leaves your hosts and saved passwords alone. Silent: `msiexec /i sshrr-….msi /qn`. |
| Windows x64 / ARM64 | `sshrr-<version>-windows-<arch>.zip` | Portable: unzip and run `sshrr.exe`. |
| macOS (Apple silicon and Intel) | `sshrr-<version>-macos-universal.dmg` | Drag sshrr to Applications. Not notarized yet: the first time, right-click › Open. `…-macos-universal.tar.gz` has `sshrr-cli` alone. |
| Debian, Ubuntu | `sshrr-<version>-linux-<arch>.deb` | `sudo apt install ./sshrr-*.deb` |
| Fedora, openSUSE, RHEL | `sshrr-<version>-linux-<arch>.rpm` | `sudo dnf install ./sshrr-*.rpm` |
| Arch Linux | `sshrr-<version>-linux-<arch>.pkg.tar.zst` | `sudo pacman -U sshrr-*.pkg.tar.zst` |
| Any Linux (sandboxed) | `sshrr-<version>-linux-<arch>.flatpak` | `flatpak install --user sshrr-*.flatpak`. Sees `~/.ssh` read-only and your SSH agent; its vault lives in `~/.var/app/dev.sshrr.sshrr`. |
| Any Linux | `sshrr-<version>-linux-<arch>.AppImage` | `chmod +x` and run; `./sshrr-*.AppImage cli …` runs `sshrr-cli`. |
| Any Linux | `sshrr-<version>-linux-<arch>.tar.gz` | `bin/` and `share/`, to copy under `/usr/local` or `~/.local`. |
| FreeBSD x86_64 | `sshrr-<version>-freebsd-x86_64.tar.gz` | `pkg install libxkbcommon wayland libX11 libXcursor libXi libxcb mesa-libs vulkan-loader`, then `tar -xzf … --strip-components 1 -C /usr/local`. |
| Nix | `flake.nix` | `nix run github:ZIDAN44/sshrr`, or `nix profile install`. |

Linux files come for x86_64 and aarch64; riscv64 gets the deb, rpm, tar.gz and Arch package (no
AppImage or Flatpak). The Linux packages need glibc 2.35 or newer (riscv64: 2.39), and the FreeBSD
build is made on FreeBSD 15.1. The Windows and macOS files are not code-signed yet, so SmartScreen
and Gatekeeper ask on first run.

`SHA256SUMS.txt` lists every file's checksum, and each file has a build provenance attestation:
`gh attestation verify <file> --repo ZIDAN44/sshrr`.

To update, keep **Settings › Updates › Check for updates automatically** on (or run
`sshrr-cli update`). The MSI, the zip, the macOS app, the AppImage, the deb, rpm and Arch packages,
the Linux tarball and the Flatpak bundle update in place; Nix and FreeBSD copies update the way
they were installed. [docs/updates.md](docs/updates.md) explains what is checked and trusted.

There is no browser version: SSH needs raw TCP connections, which web pages cannot open.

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

1. **New host** (Ctrl+Shift+N): enter the address, a label, the port and the user name. Type a password to save it in the system keychain, or leave it empty to be asked at connect time.
2. Attach a key with **Key, Certificate, FIDO2** under Credentials, or tick **Also try keys from the SSH agent**.
3. Double-click a host (or press **Connect** in the editor). The first time, check the server's fingerprint and choose **Trust and save**.

In the terminal: select with the mouse, then **Ctrl+C** copies (with nothing selected Ctrl+C interrupts the program); **Ctrl+V** or **Ctrl+Shift+V** pastes; **Shift+PageUp/PageDown** scroll back; **Shift+drag** selects inside programs that use the mouse; **Ctrl+=** and **Ctrl+-** change the font size; **Ctrl+Tab** switches tabs; **Ctrl+Shift+K** finds a host or quick-connects; right-click for Copy / Paste / Select all. Settings lists every shortcut.

FIDO2 keys: the private key never leaves the authenticator, so sshrr signs through your SSH agent. Add the key with `ssh-add ~/.ssh/id_ed25519_sk` and import its `.pub` file as a FIDO2 identity.

### Command line

```powershell
sshrr-cli list
sshrr-cli exec web-1 uptime
sshrr-cli exec admin@10.0.0.5:2222 "df -h"
sshrr-cli update --check
sshrr-cli --version
```

`SSHRR_CONFIG_DIR` moves the vault, known hosts, settings, saved window position and downloaded updates to another directory. `SSHRR_NO_AUTO_UPDATE=1` turns off the scheduled update checks.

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

`cargo deny check` checks dependency licences and advisories (`deny.toml`).

To build the release packages locally (they land in `dist/release/`):

```sh
packaging/linux/package.sh                 # tar.gz, deb, rpm, AppImage (needs nfpm: packaging/linux/install-nfpm.sh)
packaging/linux/flatpak-bundle.sh          # .flatpak from the tar.gz (needs flatpak-builder)
packaging/arch/package.sh dist/release/sshrr-<version>-linux-x86_64.tar.gz   # Arch package (needs makepkg)
packaging/freebsd/package.sh               # on FreeBSD
packaging/macos/package.sh                 # universal .dmg and sshrr-cli .tar.gz
nix build                                  # the flake
```

```powershell
./packaging/windows/package.ps1            # .msi and portable .zip (-Arch arm64 for ARM64; needs WiX 5, see the script)
```

Pushing a tag `v<version>` that matches `Cargo.toml` runs `.github/workflows/release.yml`, which builds every package, writes `SHA256SUMS.txt` (signed with the project's release key, see [docs/updates.md](docs/updates.md)) and attaches them to a draft release. Copies of sshrr see the release once a maintainer publishes it.

The UI tests save a screenshot of each step to `target/ui-shots/`. `testing/wsl/sshd.sh` starts a similar throwaway server inside WSL on 127.0.0.1:2223 (see the script for usage).

`cargo xtask screenshots` renders the pictures in this README and the repository's social preview
into `docs/images/`, from a made-up vault (documentation-only addresses). With the test server
running and `SSHRR_TEST_SSHD` set, it also takes the terminal picture.

## Contributing

Bug reports and pull requests are welcome on [GitHub](https://github.com/ZIDAN44/sshrr/issues).
A pull request should do one thing, pass the checks above, and add a line to the top section of
[CHANGELOG.md](CHANGELOG.md) when users will notice the change. [AGENTS.md](AGENTS.md) has the
project's rules, which apply to people as much as to coding agents.

Please report security problems privately, as [SECURITY.md](SECURITY.md) explains, not in a
public issue.

## Changes

[CHANGELOG.md](CHANGELOG.md) lists what changed in each release.

## Licence

sshrr is licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at
your option. Unless you say otherwise, any contribution you submit for inclusion in sshrr is
licensed the same way, without any additional terms or conditions.
