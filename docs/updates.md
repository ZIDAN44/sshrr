# Updates

sshrr updates itself from its [GitHub releases](https://github.com/ZIDAN44/sshrr/releases). The
code is in `crates/sshrr-update`; the app shows it under **Settings › Updates**, and
`sshrr-cli update` does the same from a terminal.

## What happens

1. **Check.** About 20 seconds after start, and then every six hours or so, sshrr asks GitHub's
   API for the recent releases. It sends nothing but the request itself (no IDs, no host
   names). Drafts are skipped, and only `v<semver>` tags count. Pre-releases are offered only
   when **Include pre-releases** is on (`sshrr-cli update --pre`). Repeated checks send the
   last answer's `ETag`, so they don't count against GitHub's hourly limit.
2. **Offer.** When there is a newer release, the sidebar shows **Update to X**. The Settings
   card shows the version, a **Release notes** link and, when this copy can update itself,
   **Download update**. Nothing is downloaded until you click it.
3. **Download.** The file goes to the cache folder (`paths::updates_dir()`). An interrupted
   download carries on where it stopped. The file is kept only if its SHA-256 matches the
   release's record (see below); otherwise it is deleted.
4. **Install.** The update installs when sshrr closes, or right away with **Restart to
   update**. A small detached script waits for sshrr to exit, installs the file the same way
   this copy was installed, and starts sshrr again if you asked for that. Its output goes to
   `install.log` beside the download. At the next start sshrr tells you whether the update
   took.

| This copy came from | sshrr recognises it by | It updates with |
|---|---|---|
| Windows `.msi` | the folder the MSI recorded (`HKCU\Software\sshrr`, `InstallDir`) | the new `.msi`, per user, no administrator prompt |
| Windows `.zip` | `portable.txt` beside `sshrr.exe` | the new `.zip`, unpacked over the folder |
| macOS `.dmg` | running from `sshrr.app` in a folder you can write | `sshrr.app` from the new `.dmg` |
| `.AppImage` | `APPIMAGE`, running from inside that image | the new `.AppImage`, renamed over the old one |
| `.deb`, `.rpm`, Arch | `/usr/bin/sshrr` owned by `dpkg`, `rpm` or `pacman` | the new package; the system asks for your password (`pkexec`) |
| Linux `.tar.gz` | `bin/sshrr` beside `share/applications/sshrr.desktop`, in a folder you can write | the new tarball, unpacked over it |
| Flatpak bundle | the Flatpak sandbox | the new `.flatpak`, opened in your software installer |

Some copies don't update themselves: one built from source, one installed with Nix, the
FreeBSD tarball (it unpacks into `/usr/local`), or one in a folder you can't write. These get
the release page and the reason instead.

## What is trusted

GitHub's HTTPS answer decides which releases exist. A file is downloaded only from the release
that lists it, and only from `https://github.com/ZIDAN44/sshrr/releases/download/<tag>/<name>`.
Redirects must stay on HTTPS.

The SHA-256 a download must have comes from GitHub's own record of the file (the asset's
`digest`). When GitHub has none, it comes from the release's `SHA256SUMS.txt`, which
`.github/workflows/release.yml` writes.

sshrr is built with the project's minisign public key in `sums::KEYS` (key ID
`204A2FEE1A5585D9`), so it also requires
`SHA256SUMS.txt.minisig`: a signature by that key whose trusted comment is `sshrr <tag>`. The
file must be listed in those signed checksums. Then a release uploaded by someone who has
access to the repository but not the key isn't installed. A signature from an older release
can't be reused, because the trusted comment names the release it was made for.

Copies built before the key was added (0.1.0) only hold downloads to GitHub's record. They
require signatures from the first update that carries the key.

## Setting up the release key

The key `204A2FEE1A5585D9` was made this way on 2026-12-03. These steps are for making a
replacement. They need [minisign](https://jedisct1.github.io/minisign/) (`winget install
jedisct1.minisign` on Windows).

```sh
minisign -G -W -p sshrr-release.pub -s sshrr-release.key   # -W: no password; GitHub's secret store protects it
```

1. Add the whole of `sshrr-release.key` as the repository secret `SSHRR_MINISIGN_KEY`. Keep an
   offline copy, then delete the local file.
2. Put the second line of `sshrr-release.pub` into `KEYS` in
   `crates/sshrr-update/src/sums.rs`. Commit it, and say in the commit which key it is.
3. From then on, the release workflow's **Sign the checksums** step signs every release. The
   step fails if `KEYS` is set but the secret is missing, because the updater would refuse an
   unsigned release.

To replace a key, add the new one to `KEYS` beside the old one and release. Remove the old key
one release later, once copies that only know the old key have updated.

## Trying it out

Debug builds read two environment variables that release builds ignore:

- `SSHRR_UPDATE_FEED=http://127.0.0.1:8123/` lists releases from `<base>releases` and fetches
  files from `<base>download/<tag>/<name>`, as GitHub lays them out. Only addresses on this
  computer are accepted.
- `SSHRR_UPDATE_PRETEND_VERSION=0.0.1` makes the build count as an older version.

`SSHRR_NO_AUTO_UPDATE=1` turns off the scheduled checks in any build, for example for
packagers or managed machines. **Check now** and `sshrr-cli update` still work.

The tests in `crates/sshrr-update/tests/it` serve releases from a local server. They cover
picking a release, resuming a download, a wrong checksum, signed and replayed checksums, and a
full install over a portable copy (Windows) or a tarball (Linux).
