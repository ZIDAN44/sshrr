# shellcheck shell=bash
# Shared setup for the packaging scripts. Source it: `. "$(dirname "$0")/../env.sh"`.
#
# Exports:
#   ROOT              workspace root
#   VERSION           [workspace.package] version from Cargo.toml (override: SSHRR_VERSION)
#   DIST              output directory for release files (default: $ROOT/dist/release)
#   SSHRR_BUILD_SHA   git commit baked into the binaries (read by crates/sshrr-core/build.rs)
#   CARGO_TARGET_DIR  cargo's target directory (default: $ROOT/target)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT

# The version lives in one place: `[workspace.package] version` in the root Cargo.toml.
# (`cargo xtask version` prints the same; awk avoids a build here.)
workspace_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]"); next }
    in_pkg && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }
  ' "$ROOT/Cargo.toml"
}

VERSION="${SSHRR_VERSION:-$(workspace_version)}"
VERSION="${VERSION#v}"
if [[ ! "$VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]]; then
  echo "error: '$VERSION' is not a semantic version (from Cargo.toml or SSHRR_VERSION)" >&2
  exit 1
fi
export VERSION

DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
DIST="$(cd "$DIST" && pwd)"
export DIST

if [[ -z "${SSHRR_BUILD_SHA:-}" ]]; then
  SSHRR_BUILD_SHA="$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)"
fi
export SSHRR_BUILD_SHA
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

# A GitHub Actions warning annotation, or plain stderr elsewhere.
warn() {
  if [[ -n "${GITHUB_ACTIONS:-}" ]]; then echo "::warning::$*"; else echo "warning: $*" >&2; fi
}

# Copy the readme and licence files into a package directory.
copy_docs() {
  local dest="$1" f
  for f in README.md LICENSE-MIT LICENSE-APACHE; do
    install -m 644 "$ROOT/$f" "$dest/"
  done
}

# Check a file against its expected SHA-256 (hex).
check_sha256() {
  local expected="$1" file="$2" actual
  if command -v sha256sum >/dev/null; then actual="$(sha256sum "$file" | cut -d' ' -f1)"; else actual="$(shasum -a 256 "$file" | cut -d' ' -f1)"; fi
  if [[ "$actual" != "$expected" ]]; then
    echo "error: $file has SHA-256 $actual, expected $expected" >&2
    return 1
  fi
}
