//! Which SHA-256 a downloaded file must have, and checking a release's signed checksums.
//!
//! Every release carries `SHA256SUMS.txt` (written by `.github/workflows/release.yml`), and
//! GitHub records each file's SHA-256 itself. With no [`KEYS`] (as built before the project's
//! key existed), the file is held to GitHub's record, or to its line in `SHA256SUMS.txt`: that
//! guards against a damaged or swapped download, with GitHub's HTTPS as the root of trust. With a
//! key listed (as now), a release
//! must also carry `SHA256SUMS.txt.minisig`, a minisign signature by that key whose trusted
//! comment is `sshrr <tag>` (so a signature of another release can't be passed off), and the
//! file must have its line in that signed list: a release someone uploads without the key isn't
//! installed. See `docs/updates.md` for the key.

use std::io::Read;
use std::path::Path;

use crate::http::Http;
use crate::{Asset, Error, Offer, Result};

/// The minisign public keys (base64, the second line of a `.pub` file) sshrr's release
/// checksums are signed with. To replace a key, list the new one beside it for a release first:
/// see `docs/updates.md`.
pub const KEYS: &[&str] = &[
    // Key ID 204A2FEE1A5585D9, made 2026-12-03; its secret half is the SSHRR_MINISIGN_KEY secret.
    "RWTZhVUa7i9KILc6TA08QcsNen4XnqTgFlf2bYLVSsPyC1ytGgkGi/wA",
];

/// The checksums file every release carries, and its signature.
pub const SUMS: &str = "SHA256SUMS.txt";
pub const SUMS_SIG: &str = "SHA256SUMS.txt.minisig";

const MAX_SUMS: u64 = 256 << 10;
const MAX_SIG: u64 = 4 << 10;

pub fn is_sha256(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The SHA-256 a `SHA256SUMS.txt` (as `sha256sum` writes it) gives `file`, in lowercase hex. A
/// file listed with two different sums has none.
pub fn sum_for(sums: &str, file: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in sums.lines().take(10_000) {
        let Some((hash, name)) = line.trim().split_once(char::is_whitespace) else { continue };
        let name = name.trim_start().trim_start_matches('*');
        if name != file || !is_sha256(hash) {
            continue;
        }
        let hash = hash.to_ascii_lowercase();
        match &found {
            None => found = Some(hash),
            Some(h) if *h == hash => {}
            Some(_) => return None,
        }
    }
    found
}

/// The SHA-256 of `bytes`, in lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// The SHA-256 of the file at `path`, in lowercase hex.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    Ok(hex(ctx.finish().as_ref()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Check that `sig` (a `.minisig` file) signs `sums` with one of `keys`, for the release `tag`.
pub fn verify_signed(keys: &[&str], tag: &str, sums: &[u8], sig: &str) -> Result<()> {
    let refused = |why: &str| Error::Refused(format!("{tag}'s checksums {why}; the update isn't installed."));
    let sig = minisign_verify::Signature::decode(sig).map_err(|_| refused("have an unreadable signature"))?;
    let signed = keys.iter().filter_map(|k| minisign_verify::PublicKey::from_base64(k).ok()).any(|pk| pk.verify(sums, &sig, false).is_ok());
    if !signed {
        return Err(refused("aren't signed with sshrr's release key"));
    }
    // The trusted comment is covered by the signature: it names the release it was made for.
    if sig.trusted_comment().trim() != format!("sshrr {tag}") {
        return Err(refused("carry a signature made for another release"));
    }
    Ok(())
}

/// The SHA-256 `asset` of `offer`'s release must have. With no `keys`: GitHub's own record, else
/// its line in the release's `SHA256SUMS.txt`. With keys: its line in that file once its
/// signature checks out, and GitHub's record, when there is one, must agree. An error when it
/// can't be told, so nothing is installed.
pub(crate) fn expected_sum(http: &Http, keys: &[&str], offer: &Offer, asset: &Asset) -> Result<String> {
    if keys.is_empty()
        && let Some(h) = &asset.sha256
    {
        return Ok(h.clone());
    }
    let missing = |what: &str| Error::Refused(format!("{} has no {what}; the update isn't installed.", offer.tag));
    let sums_file = offer.sums.as_ref().ok_or_else(|| missing("checksums file"))?;
    let sums = fetch(http, &sums_file.url, MAX_SUMS)?;
    if !keys.is_empty() {
        let sig_file = offer.sums_sig.as_ref().ok_or_else(|| missing("signature"))?;
        let sig = fetch(http, &sig_file.url, MAX_SIG)?;
        verify_signed(keys, &offer.tag, &sums, &String::from_utf8_lossy(&sig))?;
    }
    let sum = sum_for(&String::from_utf8_lossy(&sums), &asset.name)
        .ok_or_else(|| Error::Refused(format!("{}'s checksums don't list {}.", offer.tag, asset.name)))?;
    if asset.sha256.as_ref().is_some_and(|h| *h != sum) {
        return Err(Error::Refused(format!("{} isn't the file {}'s checksums list; the update isn't installed.", asset.name, offer.tag)));
    }
    Ok(sum)
}

fn fetch(http: &Http, url: &str, max: u64) -> Result<Vec<u8>> {
    let answer = http.get(url, &[], max)?;
    if answer.status != 200 {
        return Err(Error::Network(format!("{} answered HTTP {}.", crate::http::host(url), answer.status)));
    }
    Ok(answer.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_line_is_found_once() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{a}  sshrr-0.2.0-windows-x64.msi\n{b} *sshrr-0.2.0-windows-x64.zip\n");
        assert_eq!(sum_for(&sums, "sshrr-0.2.0-windows-x64.msi"), Some(a.clone()));
        assert_eq!(sum_for(&sums, "sshrr-0.2.0-windows-x64.zip"), Some(b.clone()), "binary-mode lines too");
        assert_eq!(sum_for(&sums, "sshrr-0.2.0-windows-arm64.msi"), None);
        let twice = format!("{sums}{b}  sshrr-0.2.0-windows-x64.msi\n");
        assert_eq!(sum_for(&twice, "sshrr-0.2.0-windows-x64.msi"), None, "two different sums: none");
        assert_eq!(sum_for("zz  sshrr.msi\n", "sshrr.msi"), None);
    }

    #[test]
    fn sha256_of_a_file_matches_its_bytes() {
        let dir = std::env::temp_dir().join(format!("sshrr-sums-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(sha256_file(&path).unwrap(), sha256_hex(&bytes));
        assert_ne!(sha256_hex(b"a"), sha256_hex(b"b"));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn keypair() -> (minisign::KeyPair, String) {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public = kp.pk.to_base64();
        (kp, public)
    }

    fn sign(kp: &minisign::KeyPair, data: &[u8], comment: &str) -> String {
        minisign::sign(Some(&kp.pk), &kp.sk, data, Some(comment), None).unwrap().into_string()
    }

    /// A key that doesn't parse would make every copy refuse every release.
    #[test]
    fn the_release_keys_are_minisign_public_keys() {
        for key in KEYS {
            assert!(minisign_verify::PublicKey::from_base64(key).is_ok(), "{key} isn't a minisign public key");
        }
    }

    /// Only checksums signed with a listed key, for this very release, are taken.
    #[test]
    fn signed_checksums_must_be_ours_and_for_this_release() {
        let (kp, public) = keypair();
        let (other, other_public) = keypair();
        let sums = b"abc  sshrr.msi\n";
        let good = sign(&kp, sums, "sshrr v0.2.0");
        assert!(verify_signed(&[&public], "v0.2.0", sums, &good).is_ok());
        assert!(verify_signed(&[&other_public, &public], "v0.2.0", sums, &good).is_ok(), "any listed key");
        assert!(verify_signed(&[&other_public], "v0.2.0", sums, &good).is_err(), "another key");
        assert!(verify_signed(&[&public], "v0.2.0", b"abd  sshrr.msi\n", &good).is_err(), "changed checksums");
        assert!(verify_signed(&[&public], "v0.3.0", sums, &good).is_err(), "an older release's signature replayed");
        assert!(verify_signed(&[&public], "v0.2.0", sums, &sign(&other, sums, "sshrr v0.2.0")).is_err());
        assert!(verify_signed(&[&public], "v0.2.0", sums, "not a signature").is_err());
        // A trusted comment edited after signing breaks the signature.
        let edited = good.replace("trusted comment: sshrr v0.2.0", "trusted comment: sshrr v0.3.0");
        assert!(verify_signed(&[&public], "v0.3.0", sums, &edited).is_err());
    }
}
