//! The updater against releases served on this computer: listing, picking, downloading
//! (resumed, checked, signed) and, end to end, installing the portable zip (Windows) or the
//! tarball (Linux) over a copy in a temporary folder.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use sshrr_update::test_server::{Reply, Server};
use sshrr_update::{Config, Feed, Kind, Offer, Progress, Status, Updater, Version, sums};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sshrr-update-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

/// A release file: its name, its bytes, and whether GitHub records its digest.
type File<'a> = (&'a str, &'a [u8], bool);
/// A release: its tag, whether it's a pre-release, and its files.
type Rel<'a> = (&'a str, bool, &'a [File<'a>]);

/// A release listing for `feed`.
fn listing(feed: &Feed, releases: &[Rel]) -> String {
    let rel: Vec<String> = releases
        .iter()
        .map(|(tag, pre, files)| {
            let assets: Vec<String> = files
                .iter()
                .map(|(name, bytes, digest)| {
                    let digest = if *digest { format!(r#""digest": "sha256:{}","#, sums::sha256_hex(bytes)) } else { String::new() };
                    format!(
                        r#"{{"name": "{name}", "size": {}, {digest} "browser_download_url": "{}"}}"#,
                        bytes.len(),
                        feed.file_address(tag, name).unwrap()
                    )
                })
                .collect();
            format!(
                r#"{{"tag_name": "{tag}", "draft": false, "prerelease": {pre}, "html_url": "{}tag/{tag}", "assets": [{}]}}"#,
                feed.files,
                assets.join(",")
            )
        })
        .collect();
    format!("[{}]", rel.join(","))
}

fn serve(server: &Server, feed: &Feed, releases: &[Rel]) {
    server.put("releases", Reply { etag: Some("\"list-1\"".into()), ..Reply::ok(listing(feed, releases)) });
    for (tag, _, files) in releases {
        for (name, bytes, _) in *files {
            server.put(&format!("download/{tag}/{name}"), Reply::ok(bytes.to_vec()));
        }
    }
}

fn local() -> (Server, Feed) {
    let server = Server::start().unwrap();
    let feed = Feed::local(&server.base).unwrap();
    (server, feed)
}

fn payload(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

const MSI: &str = "-windows-x64.msi";

#[test]
fn the_newest_release_is_offered_with_this_copys_file() {
    let (server, feed) = local();
    let msi = payload(1000);
    serve(
        &server,
        &feed,
        &[
            ("v0.4.0-rc.1", true, &[("sshrr-0.4.0-rc.1-windows-x64.msi", &msi, true)]),
            ("v0.3.0", false, &[("sshrr-0.3.0-windows-x64.msi", &msi, true), ("sshrr-0.3.0-linux-x86_64.tar.gz", &msi, true)]),
            ("v0.2.0", false, &[]),
        ],
    );
    let kind = Kind::Msi { exe: PathBuf::from("sshrr.exe") };
    let offer = sshrr_update::check(&feed, &v("0.2.0"), Ok(&kind), false).unwrap().unwrap();
    assert_eq!(offer.tag, "v0.3.0");
    if kind.suffix().as_deref() == Some(MSI) {
        assert_eq!(offer.asset.as_ref().map(|a| a.name.as_str()), Some("sshrr-0.3.0-windows-x64.msi"));
    }
    let pre = sshrr_update::check(&feed, &v("0.2.0"), Ok(&kind), true).unwrap().unwrap();
    assert_eq!(pre.tag, "v0.4.0-rc.1", "pre-releases when asked for");
    assert_eq!(sshrr_update::check(&feed, &v("0.3.0"), Ok(&kind), false).unwrap(), None, "up to date");
    // A copy that can't update itself gets the page and the reason.
    let manual = sshrr_update::check(&feed, &v("0.2.0"), Err("built from source"), false).unwrap().unwrap();
    assert!(manual.asset.is_none() && manual.manual.as_deref() == Some("built from source") && manual.page.ends_with("tag/v0.3.0"));
}

fn offer_for(server: &Server, feed: &Feed, name: &str, bytes: &[u8], digest: bool, extra: &[File]) -> Offer {
    let mut files: Vec<File> = vec![(name, bytes, digest)];
    files.extend_from_slice(extra);
    serve(server, feed, &[("v9.0.0", false, &files)]);
    let releases = sshrr_update::feed::parse(feed, &listing(feed, &[("v9.0.0", false, &files)])).unwrap();
    let mut offer = Offer::new(&releases[0], Err("-"));
    offer.asset = releases[0].asset(name).cloned();
    offer
}

#[test]
fn a_download_is_kept_only_when_its_checksum_matches() {
    let (server, feed) = local();
    let dir = scratch("checksum");
    let bytes = payload(300_000);
    let offer = offer_for(&server, &feed, "sshrr-9.0.0-windows-x64.msi", &bytes, true, &[]);
    let (progress, stop) = (Progress::default(), AtomicBool::new(false));
    let file = sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop).unwrap().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(progress.get(), (bytes.len() as u64, bytes.len() as u64));
    // Downloaded already: taken as it is, nothing fetched again.
    let before = server.requests();
    sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop).unwrap().unwrap();
    assert_eq!(server.requests(), before);

    // The server swaps the file: refused and deleted.
    let dir = scratch("checksum-bad");
    server.put("download/v9.0.0/sshrr-9.0.0-windows-x64.msi", Reply::ok(payload(299_999).into_iter().chain([1]).collect::<Vec<u8>>()));
    let err = sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop).unwrap_err();
    assert!(matches!(err, sshrr_update::Error::Refused(_)), "{err}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing kept");
}

#[test]
fn a_cut_off_download_carries_on_where_it_stopped() {
    let (server, feed) = local();
    let dir = scratch("resume");
    let bytes = payload(500_000);
    let offer = offer_for(&server, &feed, "sshrr-9.0.0-linux-x86_64.tar.gz", &bytes, true, &[]);
    // Every answer stops 100 kB in: three tries (each carrying on from the last) fall short.
    server.put("download/v9.0.0/sshrr-9.0.0-linux-x86_64.tar.gz", Reply { cut_at: Some(100_000), ..Reply::ok(bytes.clone()) });
    let (progress, stop) = (Progress::default(), AtomicBool::new(false));
    let first = sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop);
    assert!(first.is_err(), "every try was cut off");
    let part = std::fs::metadata(dir.join("sshrr-9.0.0-linux-x86_64.tar.gz.part")).unwrap().len();
    assert!(part > 0 && part < bytes.len() as u64);
    server.put("download/v9.0.0/sshrr-9.0.0-linux-x86_64.tar.gz", Reply::ok(bytes.clone()));
    let file = sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop).unwrap().unwrap();
    assert_eq!(std::fs::read(file).unwrap(), bytes);
    assert!(server.ranges().iter().any(|r| r.starts_with("bytes=") && r != "bytes=0-"), "{:?}", server.ranges());
}

#[test]
fn without_githubs_digest_the_checksums_file_decides() {
    let (server, feed) = local();
    let dir = scratch("sums");
    let bytes = payload(10_000);
    let name = "sshrr-9.0.0-macos-universal.dmg";
    let list = format!("{}  {name}\n", sums::sha256_hex(&bytes));
    let offer = offer_for(&server, &feed, name, &bytes, false, &[(sums::SUMS, list.as_bytes(), true)]);
    let (progress, stop) = (Progress::default(), AtomicBool::new(false));
    assert!(sshrr_update::download(&feed, &[], &offer, &dir, &progress, &stop).unwrap().is_some());
    let wrong = format!("{}  {name}\n", sums::sha256_hex(b"other"));
    let offer = offer_for(&server, &feed, name, &bytes, false, &[(sums::SUMS, wrong.as_bytes(), true)]);
    assert!(sshrr_update::download(&feed, &[], &offer, &scratch("sums-bad"), &progress, &stop).is_err());
    let offer = offer_for(&server, &feed, name, &bytes, false, &[]);
    assert!(sshrr_update::download(&feed, &[], &offer, &scratch("sums-none"), &progress, &stop).is_err(), "nothing to check against");
}

/// With a release key, only checksums signed by it for this release are taken; GitHub's digest
/// alone isn't enough.
#[test]
fn with_a_key_only_signed_checksums_count() {
    let (server, feed) = local();
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let public = kp.pk.to_base64();
    let keys: &[&str] = &[&public];
    let bytes = payload(10_000);
    let name = "sshrr-9.0.0-windows-x64.zip";
    let list = format!("{}  {name}\n", sums::sha256_hex(&bytes));
    let sign = |comment: &str| minisign::sign(Some(&kp.pk), &kp.sk, list.as_bytes(), Some(comment), None).unwrap().into_string();
    let (progress, stop) = (Progress::default(), AtomicBool::new(false));

    let unsigned = offer_for(&server, &feed, name, &bytes, true, &[(sums::SUMS, list.as_bytes(), true)]);
    assert!(sshrr_update::download(&feed, keys, &unsigned, &scratch("sig-none"), &progress, &stop).is_err());

    let other_release = sign("sshrr v8.0.0");
    let replayed =
        offer_for(&server, &feed, name, &bytes, true, &[(sums::SUMS, list.as_bytes(), true), (sums::SUMS_SIG, other_release.as_bytes(), true)]);
    assert!(sshrr_update::download(&feed, keys, &replayed, &scratch("sig-replay"), &progress, &stop).is_err());

    let good = sign("sshrr v9.0.0");
    let signed = offer_for(&server, &feed, name, &bytes, true, &[(sums::SUMS, list.as_bytes(), true), (sums::SUMS_SIG, good.as_bytes(), true)]);
    assert!(sshrr_update::download(&feed, keys, &signed, &scratch("sig-good"), &progress, &stop).unwrap().is_some());
}

fn wait_for(updater: &Updater, what: &str, done: impl Fn(&Status) -> bool) -> Status {
    let start = Instant::now();
    loop {
        let s = updater.status();
        if done(&s) {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "waiting for {what}; status {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The app's updater: checked on request, downloaded on request, and on close installed over a
/// copy in a temporary folder, once the program it waits for has exited.
#[test]
fn the_updater_installs_over_this_copy_when_it_closes() {
    let Some((kind, root, archive_name, archive)) = fake_install() else {
        eprintln!("skipped: no install kind to try on this system");
        return;
    };
    let (server, feed) = local();
    serve(&server, &feed, &[("v9.0.0", false, &[(&archive_name, &archive, true)])]);
    let dir = scratch("updater-downloads");
    let config = Config { feed, current: v("0.1.0"), kind: Ok(kind), dir: dir.clone(), keys: &[], auto: false, pre: false };
    let updater = Updater::start(config, || {});
    updater.check_now();
    let found = wait_for(&updater, "the check", |s| !matches!(s, Status::Idle | Status::Checking));
    assert!(matches!(&found, Status::Available(o) if o.asset.is_some()), "{found:?}");
    updater.download();
    wait_for(&updater, "the download", |s| matches!(s, Status::Ready(_)));

    // Stands in for sshrr: the helper waits for it to exit before touching anything.
    let mut running = stand_in();
    assert!(updater.install_after(false, running.id()).unwrap());
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(std::fs::read(root.join(EXE)).unwrap(), b"old", "nothing replaced while it runs");
    running.kill().unwrap();
    let _ = running.wait();
    let start = Instant::now();
    while std::fs::read(root.join(EXE)).unwrap() != b"new" {
        let log = std::fs::read_to_string(dir.join("install.log")).unwrap_or_default();
        assert!(start.elapsed() < Duration::from_secs(60), "not installed; install.log:\n{log}");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(root.join("extra.txt").is_file(), "the release's other files came too");
}

#[cfg(windows)]
const EXE: &str = "sshrr.exe";
#[cfg(not(windows))]
const EXE: &str = "bin/sshrr";

/// A copy "installed" in a temporary folder, and the release file that updates it.
#[cfg(windows)]
fn fake_install() -> Option<(Kind, PathBuf, String, Vec<u8>)> {
    let root = scratch("portable");
    std::fs::write(root.join("sshrr.exe"), b"old").unwrap();
    std::fs::write(root.join("portable.txt"), b"").unwrap();
    let build = scratch("portable-zip");
    let top = build.join("sshrr-9.0.0-windows-x64");
    std::fs::create_dir_all(&top).unwrap();
    std::fs::write(top.join("sshrr.exe"), b"new").unwrap();
    std::fs::write(top.join("extra.txt"), b"x").unwrap();
    std::fs::write(top.join("portable.txt"), b"").unwrap();
    let zip = build.join("out.zip");
    run_ok(
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Compress-Archive -Path $env:SRC -DestinationPath $env:DST"])
            .env("SRC", &top)
            .env("DST", &zip),
    );
    let name = format!("sshrr-9.0.0{}", Kind::Portable { dir: root.clone() }.suffix()?);
    Some((Kind::Portable { dir: root.clone() }, root, name, std::fs::read(zip).unwrap()))
}

#[cfg(target_os = "linux")]
fn fake_install() -> Option<(Kind, PathBuf, String, Vec<u8>)> {
    let root = scratch("tarball").join("sshrr-0.1.0-linux");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin/sshrr"), b"old").unwrap();
    let build = scratch("tarball-src");
    let top = build.join("sshrr-9.0.0-linux");
    std::fs::create_dir_all(top.join("bin")).unwrap();
    std::fs::write(top.join("bin/sshrr"), b"new").unwrap();
    std::fs::write(top.join("extra.txt"), b"x").unwrap();
    run_ok(std::process::Command::new("chmod").args(["755"]).arg(top.join("bin/sshrr")));
    let tar = build.join("out.tar.gz");
    run_ok(std::process::Command::new("tar").arg("-C").arg(&build).arg("-czf").arg(&tar).arg("sshrr-9.0.0-linux"));
    let kind = Kind::Tarball { root: root.clone() };
    let name = format!("sshrr-9.0.0{}", kind.suffix()?);
    Some((kind, root, name, std::fs::read(tar).unwrap()))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn fake_install() -> Option<(Kind, PathBuf, String, Vec<u8>)> {
    None
}

#[cfg(any(windows, target_os = "linux"))]
fn run_ok(cmd: &mut std::process::Command) {
    let status = cmd.status().unwrap();
    assert!(status.success(), "{cmd:?}: {status}");
}

/// A process that runs until killed.
fn stand_in() -> std::process::Child {
    #[cfg(windows)]
    let child = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "Start-Sleep -Seconds 120"]).spawn();
    #[cfg(not(windows))]
    let child = std::process::Command::new("sleep").arg("120").spawn();
    child.unwrap()
}
