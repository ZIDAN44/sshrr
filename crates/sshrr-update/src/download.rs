//! Fetching a release file: into `<name>.part` first, carried on from where an interrupted try
//! stopped (an HTTP range request), and renamed to its own name only once its SHA-256 is the
//! expected one. A file that doesn't match is deleted, never kept.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::http::Http;
use crate::{Asset, Error, Result};

/// The largest file accepted.
const MAX_FILE: u64 = 400 << 20;

/// How far a download got, for a progress bar (shared with the thread doing it).
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    /// Bytes so far and in all (0 when not known).
    pub fn get(&self) -> (u64, u64) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
}

/// Whether `name` is a plain file name (no folders, nothing hidden).
pub fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

/// Fetch `asset` into `dir` and check it against `expected`. `None` when `stop` was set.
pub(crate) fn fetch(http: &Http, asset: &Asset, expected: &str, dir: &Path, progress: &Progress, stop: &AtomicBool) -> Result<Option<PathBuf>> {
    if !plain_name(&asset.name) {
        return Err(Error::Refused(format!("{:?} isn't a file name sshrr downloads to.", asset.name)));
    }
    let io = |what: &str, e: std::io::Error| Error::Io(format!("Could not {what} in {}: {e}", dir.display()));
    std::fs::create_dir_all(dir).map_err(|e| io("make the downloads folder", e))?;
    let dest = dir.join(&asset.name);
    progress.total.store(asset.size, Ordering::Relaxed);
    // Downloaded before (an earlier run, or another copy of sshrr): taken as it is if it checks out.
    if dest.is_file() {
        if crate::sums::sha256_file(&dest).is_ok_and(|s| s == expected) {
            progress.done.store(asset.size, Ordering::Relaxed);
            return Ok(Some(dest));
        }
        std::fs::remove_file(&dest).map_err(|e| io("remove an old download", e))?;
    }
    let part = dir.join(format!("{}.part", asset.name));
    // A network failure is tried twice more, each time from where it stopped.
    let mut tries = 0;
    loop {
        match resume(http, &asset.url, &part, asset.size, progress, stop) {
            Ok(true) => break,
            Ok(false) => return Ok(None),
            Err(Error::Network(e)) if tries < 2 && !stop.load(Ordering::Relaxed) => {
                log::info!("updates: download interrupted ({e}); carrying on");
                tries += 1;
            }
            Err(e) => return Err(e),
        }
    }
    let got = crate::sums::sha256_file(&part).map_err(|e| io("read the download", e))?;
    if got != expected {
        let _ = std::fs::remove_file(&part);
        return Err(Error::Refused(format!("{} didn't match the release's checksum and was deleted; nothing was installed.", asset.name)));
    }
    std::fs::rename(&part, &dest).map_err(|e| io("keep the download", e))?;
    Ok(Some(dest))
}

/// One request for the rest of `url` into `part`. `Ok(false)` when stopped.
fn resume(http: &Http, url: &str, part: &Path, size: u64, progress: &Progress, stop: &AtomicBool) -> Result<bool> {
    let io = |e: std::io::Error| Error::Io(format!("Could not write {}: {e}", part.display()));
    let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    // A part as long as the file, or longer, is checked as it is (or started over).
    if size > 0 && have >= size {
        if have == size {
            progress.done.store(have, Ordering::Relaxed);
            return Ok(true);
        }
        std::fs::remove_file(part).map_err(io)?;
        return resume(http, url, part, size, progress, stop);
    }
    let mut resp = http.stream(url, have, MAX_FILE)?;
    let mut file = match resp.status {
        206 if have > 0 => {
            // Only the range asked for is appended; anything else starts over.
            if resp.header("Content-Range").and_then(content_range_start) != Some(have) {
                return Err(Error::Network("The update server sent the wrong part of the file.".into()));
            }
            std::fs::OpenOptions::new().append(true).open(part).map_err(io)?
        }
        200 => std::fs::File::create(part).map_err(io)?,
        // The part is longer than the file (it changed on the server): start over.
        416 => {
            std::fs::remove_file(part).map_err(io)?;
            return Err(Error::Network("The download changed on the server; starting over.".into()));
        }
        s => return Err(Error::Network(format!("The download answered HTTP {s}."))),
    };
    let mut done = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    progress.done.store(done, Ordering::Relaxed);
    let mut buf = vec![0u8; 64 << 10];
    loop {
        if stop.load(Ordering::Relaxed) {
            file.flush().map_err(io)?;
            return Ok(false);
        }
        let n = resp.body.read(&mut buf).map_err(|e| Error::Network(format!("The download was cut off: {e}")))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > MAX_FILE || (size > 0 && done > size) {
            drop(file);
            let _ = std::fs::remove_file(part);
            return Err(Error::Refused("The download is bigger than the release says; it was deleted.".into()));
        }
        file.write_all(&buf[..n]).map_err(io)?;
        progress.done.store(done, Ordering::Relaxed);
    }
    file.sync_all().map_err(io)?;
    if size > 0 && done < size {
        return Err(Error::Network("The download ended early.".into()));
    }
    Ok(true)
}

/// The first byte a `Content-Range: bytes <first>-<last>/<size>` header gives.
pub fn content_range_start(v: &str) -> Option<u64> {
    let range = v.trim().strip_prefix("bytes ")?;
    let (span, _) = range.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let (first, last) = (first.parse::<u64>().ok()?, last.parse::<u64>().ok()?);
    (first <= last).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_ranges_are_read_strictly() {
        assert_eq!(content_range_start("bytes 100-199/200"), Some(100));
        assert_eq!(content_range_start("bytes 100-199/*"), Some(100));
        for bad in ["bytes */200", "bytes 200-100/300", "100-199/200", "bytes a-b/c", ""] {
            assert_eq!(content_range_start(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_plain_file_names_are_downloaded_to() {
        assert!(plain_name("sshrr-0.2.0-windows-x64.msi"));
        for bad in ["..", "../x", "a/b", "a\\b", ".hidden", "", "c:x"] {
            assert!(!plain_name(bad), "{bad}");
        }
    }
}
