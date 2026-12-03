# Changelog

All notable changes to sshrr are documented in this file, newest first.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and sshrr
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may change anything.

The top section is always the next release, named after the version in `Cargo.toml`; it is
released as it stands when that version is tagged, and its section becomes the release's notes
on GitHub. The release date is the one GitHub shows.

## [0.1.0]

The first release.

### Added

- **Hosts vault**: hosts with labels, nested groups and tags, and per-host settings for the port,
  user, Backspace key, terminal type, startup command and keep-alive. Search the vault, or type
  `user@host:port` to connect without saving.
- **Every common way to log in**:
  - passwords, and keyboard-interactive prompts for one-time codes;
  - private keys in OpenSSH, PEM, PKCS#8 and PuTTY `.ppk` formats, encrypted or not;
  - OpenSSH certificates;
  - the SSH agent: ssh-agent, the Windows OpenSSH agent and Pageant;
  - FIDO2 security keys, through the agent.

  Servers that ask for two methods (`AuthenticationMethods publickey,password`) work too.
- **Secrets in the system keychain**: passwords, passphrases and imported keys go to Windows
  Credential Manager, the macOS Keychain or the Secret Service on Linux, never into the vault file.
- **Host key checks**: a new server's fingerprint is shown before you trust it. A changed key is
  shown as a possible attack, and refusing is the default. Keys already in `~/.ssh/known_hosts`
  are trusted; sshrr never writes to `~/.ssh`.
- **A full terminal** that runs vim, htop, tmux, mc and less:
  - xterm-256color and truecolor, mouse reporting, bracketed paste and the alternate screen;
  - scrollback, selection and copy;
  - window titles, wide characters and IME input.

  A remote program can't read your clipboard, and a paste can't type control sequences.
- **Tabs** with status shown in words as well as colour, reconnect with Enter, and keyboard
  shortcuts for everything. The full list is under Settings.
- **Updates from GitHub releases**: sshrr says when a new version is out and downloads it only
  when you ask. It installs it the way you installed sshrr: MSI, zip, macOS app, AppImage, deb,
  rpm, Arch package, tarball or Flatpak. A download is installed only if its checksum is in the
  release's `SHA256SUMS.txt`, signed with the project's release key. See
  [docs/updates.md](docs/updates.md).
- **`sshrr-cli`**, for scripts: `list`, `add`, `remove`, `exec`, `known-hosts` and `update`.
- **Packages**:
  - Windows: a per-user MSI (no administrator rights) and a portable zip, for x64 and ARM64.
  - macOS: a universal disk image.
  - Linux: deb, rpm, Arch, AppImage, Flatpak and a tarball, for x86_64 and aarch64. riscv64 gets
    the deb, rpm, Arch package and tarball.
  - FreeBSD: a tarball for x86_64.
  - Nix: a flake.

  Every file has a build provenance attestation.

[0.1.0]: https://github.com/ZIDAN44/sshrr/releases/tag/v0.1.0
