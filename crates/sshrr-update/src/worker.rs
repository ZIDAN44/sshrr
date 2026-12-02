//! The app's updater: a thread that checks for releases (soon after start, then every few
//! hours, unless turned off), downloads one when the user asks, and installs it when sshrr
//! closes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::feed::{self, Listing};
use crate::{Feed, Kind, Offer, Progress, Version};

/// How long after start the first automatic check waits.
const FIRST_CHECK: Duration = Duration::from_secs(20);
/// How often automatic checks run, give or take [`JITTER`].
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const JITTER: u64 = 30 * 60;
/// The wait after a failed check, doubling with each failure, at most [`EVERY`].
const RETRY: Duration = Duration::from_secs(10 * 60);

/// The note left as an install starts, read at the next start to tell how it went.
const MARKER: &str = "installing.txt";
/// How long after an install started its outcome is still told.
const OUTCOME_FOR: u64 = 24 * 60 * 60;
/// How long an install may take: an older version started meanwhile doesn't call it failed.
const INSTALL_TIME: u64 = 5 * 60;

/// What the updater is doing, for the app to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not checked yet.
    Idle,
    Checking,
    /// The newest release is this one.
    UpToDate,
    /// A newer release; nothing downloaded yet.
    Available(Offer),
    Downloading(Offer),
    /// Downloaded and checked: installs when sshrr closes.
    Ready(Offer),
    /// The last check or download failed (the text says why); `offer` is what was being fetched.
    Failed {
        error: String,
        offer: Option<Offer>,
    },
}

/// How the last update the updater started went, told once at the next start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Updated(String),
    NotInstalled { version: String, log: PathBuf },
}

/// What the updater works with.
#[derive(Clone, Debug)]
pub struct Config {
    pub feed: Feed,
    /// This build's version ([`crate::current_version`]).
    pub current: Version,
    /// How this copy was installed ([`crate::kind::detect`]).
    pub kind: Result<Kind, String>,
    /// Where downloads go ([`sshrr_core::paths::updates_dir`]).
    pub dir: PathBuf,
    /// The release keys ([`crate::sums::KEYS`]).
    pub keys: &'static [&'static str],
    /// Check on a schedule (the app's setting, and not [`crate::NO_AUTO_UPDATE_ENV`]).
    pub auto: bool,
    /// Offer pre-releases.
    pub pre: bool,
}

impl Config {
    /// The app's updater: GitHub's feed (or a local one in debug builds), this build, this copy.
    pub fn for_app(auto: bool, pre: bool) -> Config {
        Config {
            feed: Feed::current(),
            current: crate::current_version(),
            kind: crate::kind::detect(),
            dir: sshrr_core::paths::updates_dir(),
            keys: crate::sums::KEYS,
            auto: auto && !crate::auto_update_disabled(),
            pre,
        }
    }
}

#[derive(Default)]
struct Requests {
    check: bool,
    download: bool,
}

struct Shared {
    config: Mutex<Config>,
    status: Mutex<Status>,
    requests: Mutex<Requests>,
    wake: Condvar,
    stop: AtomicBool,
    started: AtomicBool,
    progress: Progress,
    repaint: Box<dyn Fn() + Send + Sync>,
}

/// The app's updater; dropping it stops its thread.
pub struct Updater {
    shared: Arc<Shared>,
}

impl Updater {
    /// Start the updater's thread; `repaint` is called whenever its status changes.
    pub fn start(config: Config, repaint: impl Fn() + Send + Sync + 'static) -> Updater {
        let shared = Arc::new(Shared {
            config: Mutex::new(config),
            status: Mutex::new(Status::Idle),
            requests: Mutex::new(Requests::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            started: AtomicBool::new(false),
            progress: Progress::default(),
            repaint: Box::new(repaint),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new().name("sshrr-update".into()).spawn(move || run(&worker));
        if let Err(e) = spawned {
            set(&shared, Status::Failed { error: format!("The updater couldn't start: {e}"), offer: None });
        }
        Updater { shared }
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    /// Bytes downloaded so far and in all.
    pub fn progress(&self) -> (u64, u64) {
        self.shared.progress.get()
    }

    /// How this copy was installed, or why it can't update itself.
    pub fn kind(&self) -> Result<Kind, String> {
        lock(&self.shared.config).kind.clone()
    }

    pub fn version(&self) -> Version {
        lock(&self.shared.config).current.clone()
    }

    /// Check now (the "Check now" button), whatever the schedule.
    pub fn check_now(&self) {
        self.request(|r| r.check = true);
    }

    /// Download the release on offer.
    pub fn download(&self) {
        self.request(|r| r.download = true);
    }

    /// Turn the schedule on or off, and pre-releases.
    pub fn configure(&self, auto: bool, pre: bool) {
        {
            let mut c = lock(&self.shared.config);
            let auto = auto && !crate::auto_update_disabled();
            if c.auto == auto && c.pre == pre {
                return;
            }
            c.auto = auto;
            c.pre = pre;
        }
        self.shared.wake.notify_all();
    }

    fn request(&self, f: impl FnOnce(&mut Requests)) {
        f(&mut lock(&self.shared.requests));
        self.shared.wake.notify_all();
    }

    /// How the last update started from here went, once (at the first call after it).
    pub fn outcome(&self) -> Option<Outcome> {
        let (dir, current) = {
            let c = lock(&self.shared.config);
            (c.dir.clone(), c.current.clone())
        };
        outcome(&dir, &current, now())
    }

    /// sshrr is closing: install what's ready once it has exited, starting it again with
    /// `restart`. `Ok(true)` when an install was started.
    pub fn install_on_exit(&self, restart: bool) -> Result<bool, String> {
        self.install_after(restart, std::process::id())
    }

    /// [`Updater::install_on_exit`] once process `pid` has ended.
    #[doc(hidden)]
    pub fn install_after(&self, restart: bool, pid: u32) -> Result<bool, String> {
        let Status::Ready(offer) = self.status() else { return Ok(false) };
        let (kind, dir) = {
            let c = lock(&self.shared.config);
            (c.kind.clone(), c.dir.clone())
        };
        let (Ok(kind), Some(asset)) = (kind, offer.asset.as_ref()) else { return Ok(false) };
        if self.shared.started.swap(true, Ordering::SeqCst) {
            return Ok(false);
        }
        let file = dir.join(&asset.name);
        let marker = format!("{}\n{}\n", offer.version, now());
        if let Err(e) = std::fs::write(dir.join(MARKER), marker) {
            log::warn!("updates: couldn't note the update: {e}");
        }
        let result = crate::install::helper(&kind, &file, pid, restart && kind.can_restart(), &dir.join("install.log"));
        if result.is_err() {
            self.shared.started.store(false, Ordering::SeqCst);
            let _ = std::fs::remove_file(dir.join(MARKER));
        } else {
            // Nothing more is fetched into the folder the installer is reading.
            self.shared.stop.store(true, Ordering::SeqCst);
            self.shared.wake.notify_all();
        }
        result.map(|()| true)
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set(shared: &Shared, status: Status) {
    *lock(&shared.status) = status;
    (shared.repaint)();
}

fn run(shared: &Shared) {
    let mut etag: Option<String> = None;
    let mut failed = 0u32;
    let mut next = Instant::now() + FIRST_CHECK;
    loop {
        // Wait for a request, the next scheduled check, or the end.
        let (check, download) = {
            let mut req = lock(&shared.requests);
            loop {
                if shared.stop.load(Ordering::SeqCst) {
                    return;
                }
                let auto = lock(&shared.config).auto;
                let due = auto && Instant::now() >= next;
                if req.check || req.download || due {
                    let r = (req.check || due, req.download);
                    *req = Requests::default();
                    break r;
                }
                let wait = if auto { next.saturating_duration_since(Instant::now()) } else { EVERY };
                req = shared.wake.wait_timeout(req, wait).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
            }
        };
        if check {
            match check_once(shared, &mut etag) {
                Ok(()) => failed = 0,
                Err(e) => {
                    failed = failed.saturating_add(1);
                    // Asked whole next time: an ETag would say "unchanged" and hide the failure.
                    etag = None;
                    let mut status = lock(&shared.status);
                    // What's downloaded (or downloading) stays on offer.
                    if !matches!(*status, Status::Ready(_) | Status::Downloading(_)) {
                        let offer = match &*status {
                            Status::Available(o) => Some(o.clone()),
                            Status::Failed { offer, .. } => offer.clone(),
                            _ => None,
                        };
                        *status = Status::Failed { error: e.to_string(), offer };
                        drop(status);
                        (shared.repaint)();
                    }
                }
            }
            next = Instant::now() + if failed > 0 { retry_wait(failed) } else { next_wait(seed()) };
        }
        if download {
            let offer = match lock(&shared.status).clone() {
                Status::Available(o) | Status::Failed { offer: Some(o), .. } => Some(o),
                _ => None,
            };
            if let Some(o) = offer {
                fetch(shared, &o);
            }
        }
    }
}

/// One look at the releases.
fn check_once(shared: &Shared, etag: &mut Option<String>) -> crate::Result<()> {
    let config = lock(&shared.config).clone();
    let before = lock(&shared.status).clone();
    // Ready or downloading: that stays, unless a newer release came out meanwhile.
    let busy = matches!(before, Status::Ready(_) | Status::Downloading(_));
    if !busy {
        set(shared, Status::Checking);
    }
    let http = crate::http::Http::for_feed(&config.feed);
    let releases = match feed::list(&http, &config.feed, etag.as_deref())? {
        Listing::Changed(list, tag) => {
            *etag = tag;
            list
        }
        // Unchanged: what was found before still holds.
        Listing::Unchanged => {
            if !busy {
                set(shared, if matches!(before, Status::Idle | Status::Checking | Status::Failed { .. }) { Status::UpToDate } else { before });
            }
            return Ok(());
        }
    };
    let Some(release) = feed::newest(&releases, &config.current, config.pre) else {
        if !busy {
            set(shared, Status::UpToDate);
        }
        return Ok(());
    };
    let offer = Offer::new(release, config.kind.as_ref().map_err(String::as_str));
    match &before {
        Status::Ready(o) | Status::Downloading(o) if o.version >= offer.version => set(shared, before),
        _ => set(shared, Status::Available(offer)),
    }
    Ok(())
}

fn fetch(shared: &Shared, offer: &Offer) {
    if offer.asset.is_none() {
        return;
    }
    let config = lock(&shared.config).clone();
    shared.progress.done.store(0, Ordering::Relaxed);
    set(shared, Status::Downloading(offer.clone()));
    match crate::download(&config.feed, config.keys, offer, &config.dir, &shared.progress, &shared.stop) {
        Ok(Some(file)) => {
            // Anything older waiting there goes.
            if let Ok(list) = std::fs::read_dir(&config.dir) {
                for e in list.flatten().filter(|e| e.path() != file && e.file_name() != MARKER && e.file_name() != "install.log") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            set(shared, Status::Ready(offer.clone()));
        }
        Ok(None) => {}
        Err(e) => set(shared, Status::Failed { error: e.to_string(), offer: Some(offer.clone()) }),
    }
}

/// How the install noted in `dir` went, as this build (`current`) sees it, once. An older version
/// started while the install may still be running says nothing and leaves the note.
fn outcome(dir: &std::path::Path, current: &Version, now: u64) -> Option<Outcome> {
    let path = dir.join(MARKER);
    let text = std::fs::read_to_string(&path).ok()?;
    let mut lines = text.lines().map(str::trim);
    let parsed = lines.next().and_then(|v| Version::parse(v).ok()).zip(lines.next().and_then(|a| a.parse::<u64>().ok()));
    let Some((version, at)) = parsed else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    let age = now.saturating_sub(at);
    let said = if age > OUTCOME_FOR {
        None
    } else if version == *current {
        Some(Outcome::Updated(version.to_string()))
    } else if age < INSTALL_TIME {
        return None;
    } else {
        Some(Outcome::NotInstalled { version: version.to_string(), log: dir.join("install.log") })
    };
    let _ = std::fs::remove_file(&path);
    said
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn seed() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    u64::from(t) ^ u64::from(std::process::id()).rotate_left(17)
}

/// [`EVERY`], give or take [`JITTER`], so copies don't all ask at once.
fn next_wait(seed: u64) -> Duration {
    Duration::from_secs((EVERY.as_secs() + seed % (2 * JITTER + 1)).saturating_sub(JITTER))
}

fn retry_wait(failed: u32) -> Duration {
    RETRY.saturating_mul(1 << failed.saturating_sub(1).min(6)).min(EVERY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_spread_out_and_back_off() {
        let waits: Vec<Duration> = (0..5).map(|s| next_wait(s * 977)).collect();
        assert!(waits.iter().all(|w| *w >= EVERY - Duration::from_secs(JITTER) && *w <= EVERY + Duration::from_secs(JITTER)));
        assert!(retry_wait(2) > retry_wait(1));
        assert!(retry_wait(30) <= EVERY);
    }

    #[test]
    fn an_install_is_told_once() {
        let dir = std::env::temp_dir().join(format!("sshrr-outcome-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = |s: &str| Version::parse(s).unwrap();
        std::fs::write(dir.join(MARKER), "0.2.0\n1000\n").unwrap();
        assert_eq!(outcome(&dir, &v("0.2.0"), 1100), Some(Outcome::Updated("0.2.0".into())));
        assert_eq!(outcome(&dir, &v("0.2.0"), 1100), None, "told once");
        std::fs::write(dir.join(MARKER), "0.2.0\n1000\n").unwrap();
        assert_eq!(outcome(&dir, &v("0.1.0"), 1100), None, "the install may still be running");
        assert!(matches!(outcome(&dir, &v("0.1.0"), 1000 + INSTALL_TIME), Some(Outcome::NotInstalled { .. })), "the note was kept");
        std::fs::write(dir.join(MARKER), "0.2.0\n1000\n").unwrap();
        assert_eq!(outcome(&dir, &v("0.1.0"), 1000 + OUTCOME_FOR + 1), None, "too long ago");
        let _ = std::fs::remove_dir_all(dir);
    }
}
