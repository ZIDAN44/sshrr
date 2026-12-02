//! Where releases are listed, and reading GitHub's list of them.
//!
//! The answer is untrusted: its size is capped, only tags of the form `v<semver>` count, and only
//! addresses on the project's own releases pages are kept. A file is taken only at the one
//! address its own release gives it (`<files>download/<tag>/<name>`), so a listing can't point a
//! download at another site or another release.

use semver::Version;
use serde_json::Value;

use crate::http::Http;
use crate::{Error, Result};

/// Where sshrr is published.
pub const REPO: &str = "ZIDAN44/sshrr";

/// Environment variable naming a copy of the releases served on this computer
/// (`http://127.0.0.1:8123/`), read by debug builds only: for trying the updater out.
pub const FEED_ENV: &str = "SSHRR_UPDATE_FEED";

/// The largest list read (twenty releases with their files).
const MAX_LIST: u64 = 4 << 20;

/// Where releases are listed and their files come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    /// The list of releases, newest first, as GitHub's API gives it.
    pub list: String,
    /// The start of every release page and file address taken from the list.
    pub files: String,
}

impl Feed {
    /// sshrr's releases on GitHub.
    pub fn github() -> Feed {
        Feed { list: format!("https://api.github.com/repos/{REPO}/releases?per_page=20"), files: format!("https://github.com/{REPO}/releases/") }
    }

    /// A copy served at `base` on this computer: its list at `<base>releases`, its files under
    /// `<base>`. `None` for any address not on this computer.
    pub fn local(base: &str) -> Option<Feed> {
        let base = base.trim();
        let rest = base.strip_prefix("http://")?;
        let host =
            if rest.starts_with('[') { rest.split(']').next().map(|h| format!("{h}]")) } else { rest.split(['/', ':']).next().map(str::to_owned) };
        if !matches!(host.as_deref(), Some("127.0.0.1" | "localhost" | "[::1]")) || base.contains(['\r', '\n', ' ', '@']) {
            return None;
        }
        let base = if base.ends_with('/') { base.to_owned() } else { format!("{base}/") };
        Some(Feed { list: format!("{base}releases"), files: base })
    }

    /// GitHub's feed; in a debug build, [`FEED_ENV`] may name a local copy instead.
    pub fn current() -> Feed {
        if cfg!(debug_assertions)
            && let Some(local) = std::env::var(FEED_ENV).ok().and_then(|v| Feed::local(&v))
        {
            return local;
        }
        Feed::github()
    }

    /// Whether this is a copy on this computer (plain HTTP allowed).
    pub fn is_local(&self) -> bool {
        self.files.starts_with("http://")
    }

    fn ours(&self, url: &str) -> Option<String> {
        (url.starts_with(&self.files) && url.len() < 1024 && !url.contains(['\r', '\n', ' '])).then(|| url.to_owned())
    }

    /// The one address the file `name` of the release tagged `tag` may have. `None` for a tag or
    /// name with anything but ASCII letters, digits and `._+-`, or that is `.` or `..`.
    pub fn file_address(&self, tag: &str, name: &str) -> Option<String> {
        let plain = |s: &str| {
            !s.is_empty() && s.len() <= 200 && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        };
        (plain(tag) && plain(name)).then(|| format!("{}download/{}/{}", self.files, tag.replace('+', "%2B"), name.replace('+', "%2B")))
    }
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Its size in bytes, as listed (0 when not).
    pub size: u64,
    /// GitHub's record of its SHA-256, in lowercase hex.
    pub sha256: Option<String>,
}

/// A published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    /// Its page on GitHub (or the releases page when the listing gave another).
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    /// The file whose name ends with `suffix`.
    pub fn asset_ending(&self, suffix: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name.ends_with(suffix))
    }

    /// The file called `name`.
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// A release tag as a version: `v1.2.3` and `v1.3.0-rc.1` are; anything else isn't.
pub fn tag_version(tag: &str) -> Option<Version> {
    let v = Version::parse(tag.trim().strip_prefix('v')?).ok()?;
    v.build.is_empty().then_some(v)
}

/// The newest release above `current`; pre-releases only with `pre`.
pub fn newest<'a>(releases: &'a [Release], current: &Version, pre: bool) -> Option<&'a Release> {
    releases.iter().filter(|r| r.version > *current && (pre || r.version.pre.is_empty())).max_by(|a, b| a.version.cmp(&b.version))
}

/// What a conditional listing found.
#[derive(Debug)]
pub enum Listing {
    /// The releases, and the `ETag` to ask with next time.
    Changed(Vec<Release>, Option<String>),
    /// Nothing new since the `ETag` given (GitHub doesn't count this against its quota).
    Unchanged,
}

/// The recent releases, unless unchanged since `etag`.
pub(crate) fn list(http: &Http, feed: &Feed, etag: Option<&str>) -> Result<Listing> {
    let mut headers = vec![("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28")];
    if let Some(tag) = etag.filter(|t| t.len() < 200 && t.is_ascii() && !t.contains(['\r', '\n'])) {
        headers.push(("If-None-Match", tag));
    }
    let answer = http.get(&feed.list, &headers, MAX_LIST)?;
    match answer.status {
        304 => return Ok(Listing::Unchanged),
        200 => {}
        // GitHub answers 403 or 429 when the anonymous quota (60 an hour per address) ran out.
        403 | 429 => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            return Err(Error::Later(rate_limited(answer.header("x-ratelimit-reset"), now)));
        }
        s => return Err(Error::Network(format!("The release list answered HTTP {s}."))),
    }
    let etag = answer.header("ETag").filter(|t| t.len() < 200).map(str::to_owned);
    Ok(Listing::Changed(parse(feed, &String::from_utf8_lossy(&answer.body))?, etag))
}

/// What to say when GitHub's quota ran out: `reset` is its `x-ratelimit-reset` header (the Unix
/// time it refills).
pub fn rate_limited(reset: Option<&str>, now: u64) -> String {
    let fallback = "GitHub is limiting update checks from this network for now; sshrr tries again later.".to_owned();
    let Some(at) = reset.and_then(|r| r.trim().parse::<u64>().ok()).filter(|at| *at > now) else { return fallback };
    let minutes = (at - now).div_ceil(60);
    if minutes > 24 * 60 {
        return fallback;
    }
    format!("GitHub is limiting update checks from this network for now; try again in {minutes} minute{}.", if minutes == 1 { "" } else { "s" })
}

/// The releases in a listing from `feed`, newest first as listed; drafts and other tags left out.
pub fn parse(feed: &Feed, body: &str) -> Result<Vec<Release>> {
    let v: Value = serde_json::from_str(body).map_err(|e| Error::Refused(format!("The release list can't be read: {e}")))?;
    let list = v.as_array().ok_or_else(|| Error::Refused("The release list isn't a list of releases.".into()))?;
    let text = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let mut out = Vec::new();
    for r in list.iter().take(50) {
        if r.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let tag = text(r, "tag_name");
        let Some(version) = tag_version(&tag) else { continue };
        let page = feed.ours(&text(r, "html_url")).unwrap_or_else(|| feed.files.trim_end_matches('/').to_owned());
        let listed: &[Value] = r.get("assets").and_then(Value::as_array).map_or(&[], Vec::as_slice);
        let assets = listed
            .iter()
            .take(100)
            .filter_map(|a| {
                let name = text(a, "name");
                let url = feed.file_address(&tag, &name).filter(|own| *own == text(a, "browser_download_url"))?;
                // GitHub records each file's SHA-256 as `"digest": "sha256:<hex>"`.
                let sha256 = text(a, "digest").strip_prefix("sha256:").filter(|h| crate::sums::is_sha256(h)).map(str::to_ascii_lowercase);
                let size = a.get("size").and_then(Value::as_u64).unwrap_or(0);
                Some(Asset { name, url, size, sha256 })
            })
            .collect();
        out.push(Release { tag, version, page, assets });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn only_v_semver_tags_are_releases() {
        assert_eq!(tag_version("v1.2.3"), Some(v("1.2.3")));
        assert_eq!(tag_version("v1.3.0-rc.1"), Some(v("1.3.0-rc.1")));
        for bad in ["1.2.3", "v1.2", "release-1", "", "v1.2.3+build", "vx.y.z"] {
            assert_eq!(tag_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_newest_release_above_this_one_is_picked() {
        let r = |tag: &str| Release { tag: tag.into(), version: tag_version(tag).unwrap(), page: String::new(), assets: vec![] };
        let list = [r("v0.3.0-rc.1"), r("v0.2.1"), r("v0.2.0"), r("v0.1.0")];
        assert_eq!(newest(&list, &v("0.1.0"), false).map(|r| r.tag.as_str()), Some("v0.2.1"));
        assert_eq!(newest(&list, &v("0.1.0"), true).map(|r| r.tag.as_str()), Some("v0.3.0-rc.1"));
        assert_eq!(newest(&list, &v("0.2.1"), false), None, "up to date");
        // A pre-release of this version is older than the release itself.
        assert_eq!(newest(&list, &v("0.3.0"), true), None);
        assert_eq!(newest(&list, &v("0.3.0-beta.2"), true).map(|r| r.tag.as_str()), Some("v0.3.0-rc.1"));
    }

    /// A listing as GitHub writes it: drafts and other tags left out, and nothing but the
    /// project's own release files kept, each only at its own release's address.
    #[test]
    fn releases_are_read_from_githubs_answer() {
        let base = "https://github.com/ZIDAN44/sshrr/releases/download";
        let body = format!(
            r#"[
          {{"tag_name": "v0.3.0", "draft": true, "html_url": "https://github.com/ZIDAN44/sshrr/releases/tag/v0.3.0", "assets": []}},
          {{"tag_name": "v0.2.0", "draft": false, "html_url": "https://github.com/ZIDAN44/sshrr/releases/tag/v0.2.0",
           "assets": [
             {{"name": "sshrr-0.2.0-windows-x64.msi", "size": 9, "digest": "sha256:{h}", "browser_download_url": "{base}/v0.2.0/sshrr-0.2.0-windows-x64.msi"}},
             {{"name": "sshrr-0.2.0-macos-universal.dmg", "browser_download_url": "https://evil.example/sshrr.dmg"}},
             {{"name": "sshrr-0.2.0-linux-x86_64.AppImage", "browser_download_url": "{base}/v0.1.0/sshrr-0.2.0-linux-x86_64.AppImage"}},
             {{"name": "..", "browser_download_url": "{base}/v0.2.0/.."}}
           ]}},
          {{"tag_name": "nightly", "draft": false, "html_url": "https://github.com/ZIDAN44/sshrr/releases/tag/nightly", "assets": []}},
          {{"tag_name": "v0.1.0", "draft": false, "html_url": "https://evil.example/", "assets": []}}
        ]"#,
            h = "AB".repeat(32)
        );
        let list = parse(&Feed::github(), &body).unwrap();
        assert_eq!(list.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(), ["v0.2.0", "v0.1.0"]);
        let names: Vec<&str> = list[0].assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["sshrr-0.2.0-windows-x64.msi"], "files elsewhere are never kept");
        assert_eq!(list[0].assets[0].sha256.as_deref(), Some("ab".repeat(32).as_str()));
        assert_eq!(list[1].page, "https://github.com/ZIDAN44/sshrr/releases", "a page elsewhere isn't offered");
        assert!(parse(&Feed::github(), r#"{"message": "Not Found"}"#).is_err());
        assert!(parse(&Feed::github(), "not json").is_err());
    }

    #[test]
    fn a_local_feed_is_only_on_this_computer() {
        assert_eq!(Feed::local("http://127.0.0.1:8123").map(|f| f.list), Some("http://127.0.0.1:8123/releases".into()));
        assert!(Feed::local("http://[::1]:8123/").is_some());
        assert!(Feed::local("http://localhost/").is_some());
        for far in ["http://example.com/", "http://127.0.0.1.example.com/", "https://127.0.0.1/", "http://user@127.0.0.1/", "ftp://127.0.0.1/"] {
            assert_eq!(Feed::local(far), None, "{far}");
        }
    }

    #[test]
    fn rate_limit_says_when_to_try_again() {
        assert!(rate_limited(Some("1060"), 1000).contains("1 minute"));
        assert!(rate_limited(Some("4600"), 1000).contains("60 minutes"));
        assert!(!rate_limited(Some("junk"), 1000).contains("minute"));
        assert!(!rate_limited(Some("500"), 1000).contains("minute"), "a time already past");
    }
}
