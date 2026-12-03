# sshrr

A fast, native SSH client for Windows, Linux and macOS, written in Rust with [egui](https://github.com/emilk/egui).

- **Vault** of hosts with labels, nested groups, tags, per-host Backspace mode, terminal type, startup command and keep-alive.
- **Every common login method**: password, keyboard-interactive (one-time codes), private keys (OpenSSH, PEM, PKCS#8, PuTTY `.ppk`, encrypted or not), OpenSSH certificates, the SSH agent (ssh-agent, the Windows OpenSSH agent, Pageant) and FIDO2 security keys through the agent. Servers that need two methods (`AuthenticationMethods publickey,password`) just work.
- **Secrets in the OS keychain** (Windows Credential Manager, macOS Keychain, Secret Service on Linux) — never in the vault file.
- **Host key verification** with first-use trust, fingerprint display, and a loud warning when a key changes. Keys already in `~/.ssh/known_hosts` are trusted.
- **A real terminal**: xterm-256color and truecolor, alternate screen, mouse reporting, bracketed paste, scrollback, selection and copy, window titles, wide characters and IME — vim, htop, tmux, mc, less and friends work.
- **Tabs**, quick connect (`user@host:port` in the search box), reconnect, and a headless `sshrr-cli`.
- **Updates from GitHub releases**: sshrr tells you when a new version is out, downloads it when you say so, checks it against the release's checksums and installs it the way you installed sshrr ([docs/updates.md](docs/updates.md)).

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
