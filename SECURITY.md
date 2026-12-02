# Security policy

sshrr holds the keys to your servers, so security reports get priority.

## Reporting a vulnerability

Please report security problems privately, through the repository's **Security** tab ›
**Advisories** › **Report a vulnerability** on GitHub. Don't open a public issue or pull request
for a vulnerability until a fix is released.

Useful to include:

- the version line from `sshrr --version`, `sshrr-cli --version` or Settings › About, and the platform;
- what an attacker can do, and what they need (a malicious server, a crafted vault or key file, a
  program running in the remote terminal, local access…);
- steps that reproduce it.

We'll acknowledge the report, keep you updated while we work on a fix, and credit you in the
advisory unless you'd rather not be named.

## Supported versions

Fixes go into `main` and ship in the next release. Older releases don't get backported fixes;
sshrr offers the new release under Settings › Updates (see [docs/updates.md](docs/updates.md)).

## Scope

In scope, for example:

- a password, passphrase or private key written anywhere outside the system keychain (the vault
  file, logs, crash output, screenshots);
- connecting without verifying the host key, or a changed host key that isn't flagged;
- a server or remote program reading the local clipboard, injecting input through a paste, or
  otherwise escaping the terminal;
- sshrr changing files under `~/.ssh`;
- the updater installing a file that isn't the release's own: one from another site or release,
  one whose checksum doesn't match, or (once sshrr has a release key) one whose checksums aren't
  signed with it for that release;
- a vulnerable dependency that sshrr actually uses (`cargo deny check` runs in CI).
