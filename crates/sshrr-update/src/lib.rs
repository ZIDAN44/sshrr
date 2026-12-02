//! Updates from sshrr's GitHub releases, for the app and `sshrr-cli update`.
//!
//! 1. [`check`] lists the recent releases ([`Feed`], GitHub's API) and picks the newest one
//!    above this build ([`feed::newest`]); stable releases only unless pre-releases are asked for.
//! 2. [`kind::detect`] works out how this copy was installed (the MSI, the portable zip, the
//!    macOS app, the AppImage, a deb, rpm or Arch package, the Linux tarball, the Flatpak), which
//!    picks the release file that updates it. A copy the updater can't replace (built from
//!    source, Nix, a folder this user can't write) gets the release page instead, and the reason.
//! 3. [`download`] fetches that file into [`sshrr_core::paths::updates_dir`], carrying on from
//!    an interrupted download, and keeps it only if its SHA-256 is the one the release records
//!    ([`sums::expected_sum`]): GitHub's own digest of the file, or the release's
//!    `SHA256SUMS.txt`. Once sshrr is built with the project's public keys ([`sums::KEYS`]), only
//!    a `SHA256SUMS.txt` signed with one of them (minisign) for that very release counts.
//! 4. [`install::helper`] starts a small detached script that waits for sshrr to exit, installs
//!    the file the way this copy was installed, and optionally starts the new version.
//!
//! [`Updater`] runs steps 1 to 3 on a thread of its own for the app. Nothing here touches the
//! vault, the keychain or `~/.ssh`.

pub mod download;
pub mod feed;
mod http;
pub mod install;
pub mod kind;
pub mod sums;
#[cfg(feature = "test-server")]
#[doc(hidden)]
pub mod test_server;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub use download::Progress;
pub use feed::{Asset, Feed, Release};
pub use kind::{Kind, Package};
pub use semver::Version;
pub use worker::{Config, Outcome, Status, Updater};

/// What went wrong while checking for or fetching an update. The text is shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The network or the server failed; trying again later may work.
    #[error("{0}")]
    Network(String),
    /// GitHub's hourly quota for anonymous requests ran out.
    #[error("{0}")]
    Later(String),
    /// What came back can't be trusted or used (bad checksum, missing signature, odd answer):
    /// nothing is installed.
    #[error("{0}")]
    Refused(String),
    /// A local file couldn't be read or written.
    #[error("{0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Environment variable that turns the automatic checks off (packagers, managed machines).
/// "Check now" and `sshrr-cli update` still work.
pub const NO_AUTO_UPDATE_ENV: &str = "SSHRR_NO_AUTO_UPDATE";

/// Environment variable naming the version this build pretends to be (debug builds only), to try
/// the updater against real releases.
pub const PRETEND_VERSION_ENV: &str = "SSHRR_UPDATE_PRETEND_VERSION";

/// The version this build is: its own, or in a debug build [`PRETEND_VERSION_ENV`].
pub fn current_version() -> Version {
    if cfg!(debug_assertions)
        && let Some(v) = std::env::var(PRETEND_VERSION_ENV).ok().and_then(|v| Version::parse(v.trim()).ok())
    {
        return v;
    }
    Version::parse(sshrr_core::build_info::VERSION).unwrap_or_else(|_| Version::new(0, 0, 0))
}

/// Whether automatic checks were turned off with [`NO_AUTO_UPDATE_ENV`].
pub fn auto_update_disabled() -> bool {
    std::env::var_os(NO_AUTO_UPDATE_ENV).is_some_and(|v| !v.is_empty() && v != "0")
}

/// A newer release, and what this copy can do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The release's version, without the `v`.
    pub version: Version,
    /// The release's tag (`v1.2.3`).
    pub tag: String,
    /// The release's page, for its notes and the files to download by hand.
    pub page: String,
    /// The file that updates this copy in place, when there is one.
    pub asset: Option<Asset>,
    /// Why there's no file to update with (how this copy was installed, or the release lacks it).
    pub manual: Option<String>,
    /// The release's `SHA256SUMS.txt` and its signature, when it has them.
    pub sums: Option<Asset>,
    pub sums_sig: Option<Asset>,
}

impl Offer {
    /// What `release` offers a copy installed as `kind` (or that can't update itself, and why).
    pub fn new(release: &Release, kind: std::result::Result<&Kind, &str>) -> Offer {
        let (asset, manual) = match kind {
            Ok(kind) => match kind.suffix().and_then(|s| release.asset_ending(&s)) {
                Some(a) => (Some(a.clone()), None),
                None => (None, Some(format!("{} has no {} to update this copy with.", release.tag, kind.describe()))),
            },
            Err(why) => (None, Some(why.to_owned())),
        };
        Offer {
            version: release.version.clone(),
            tag: release.tag.clone(),
            page: release.page.clone(),
            asset,
            manual,
            sums: release.asset(sums::SUMS).cloned(),
            sums_sig: release.asset(sums::SUMS_SIG).cloned(),
        }
    }
}

/// The newest release above `current` (pre-releases only with `pre`), as offered to a copy
/// installed as `kind`. `Ok(None)` when this copy is up to date.
pub fn check(feed: &Feed, current: &Version, kind: std::result::Result<&Kind, &str>, pre: bool) -> Result<Option<Offer>> {
    let http = http::Http::for_feed(feed);
    let releases = match feed::list(&http, feed, None)? {
        feed::Listing::Changed(list, _) => list,
        feed::Listing::Unchanged => Vec::new(),
    };
    Ok(feed::newest(&releases, current, pre).map(|r| Offer::new(r, kind)))
}

/// Fetch `offer`'s file into `dir` and check it against the release's record, held to `keys`
/// ([`sums::KEYS`] in sshrr). The path of the checked file; `None` when `stop` was set (what came
/// so far is kept and carried on from next time).
pub fn download(feed: &Feed, keys: &[&str], offer: &Offer, dir: &Path, progress: &Progress, stop: &AtomicBool) -> Result<Option<PathBuf>> {
    let asset = offer.asset.as_ref().ok_or_else(|| Error::Refused(offer.manual.clone().unwrap_or_else(|| "There is nothing to download.".into())))?;
    let http = http::Http::for_feed(feed);
    let expected = sums::expected_sum(&http, keys, offer, asset)?;
    download::fetch(&http, asset, &expected, dir, progress, stop)
}
