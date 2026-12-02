//! Bake the git commit into the build, for `--version` and the Settings page (see `build_info`).
//!
//! `SSHRR_BUILD_SHA` wins (release packaging sets it); otherwise `git rev-parse` in the checkout.
//! A source tree without git (a crates.io or tarball build) simply has no commit.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=SSHRR_BUILD_SHA");
    let git_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.git");
    // A new commit moves the branch ref (or packed-refs); a checkout moves HEAD.
    for f in ["HEAD", "packed-refs"] {
        println!("cargo:rerun-if-changed={}", git_dir.join(f).display());
    }
    if let Ok(head) = std::fs::read_to_string(git_dir.join("HEAD"))
        && let Some(r) = head.trim().strip_prefix("ref: ")
    {
        println!("cargo:rerun-if-changed={}", git_dir.join(r).display());
    }
    let sha = std::env::var("SSHRR_BUILD_SHA").ok().filter(|s| !s.trim().is_empty()).or_else(|| {
        let out = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(env!("CARGO_MANIFEST_DIR")).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    if let Some(sha) = sha {
        println!("cargo:rustc-env=SSHRR_BUILD_SHA={}", sha.trim());
    }
}
