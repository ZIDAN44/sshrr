#!/usr/bin/env bash
# Build and package sshrr for FreeBSD (x86_64):
#
#   $DIST/sshrr-<version>-freebsd-x86_64.tar.gz   a /usr/local-style tree:
#       sshrr-<version>-freebsd-x86_64/{bin, share/applications, share/icons, share/doc/sshrr}
#
# Install the run-time libraries, then copy the tree into /usr/local:
#   pkg install libxkbcommon wayland libX11 libXcursor libXi libxcb mesa-libs vulkan-loader
#   tar -xzf sshrr-<version>-freebsd-x86_64.tar.gz --strip-components 1 -C /usr/local
#
# Usage: packaging/freebsd/package.sh [--skip-build]
#
# Needs: FreeBSD with bash, cargo and pkgconf (CI: a FreeBSD VM, .github/workflows/release.yml).
# A cross build from Linux also works: set CARGO_BUILD_TARGET=x86_64-unknown-freebsd plus the
# linker and C compiler variables for a FreeBSD sysroot, and the --version smoke test is skipped.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
LINUX="$ROOT/packaging/linux"

SKIP_BUILD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,16p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "${CARGO_BUILD_TARGET:-}" in
  "")
    if [[ "$(uname -s)" != FreeBSD ]]; then
      echo "error: build on FreeBSD, or cross-compile with CARGO_BUILD_TARGET=x86_64-unknown-freebsd" >&2
      exit 2
    fi
    case "$(uname -m)" in
      amd64 | x86_64) ARCH=x86_64 ;;
      *) echo "unsupported architecture $(uname -m)" >&2; exit 2 ;;
    esac
    ;;
  x86_64-unknown-freebsd) ARCH=x86_64 ;;
  *) echo "CARGO_BUILD_TARGET=$CARGO_BUILD_TARGET is not a supported FreeBSD target" >&2; exit 2 ;;
esac
BASENAME="sshrr-$VERSION-freebsd-$ARCH"
echo "==> sshrr $VERSION for FreeBSD $ARCH"

if [[ "$SKIP_BUILD" = 0 ]]; then
  (cd "$ROOT" && cargo build --release --locked -p sshrr -p sshrr-cli)
fi
BIN="$CARGO_TARGET_DIR/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}release"
WORK="$CARGO_TARGET_DIR/freebsd-package"
STAGE="$WORK/$BASENAME"
rm -rf "$WORK"

# FreeBSD's install(1) has no -D: create the directories first.
mkdir -p "$STAGE/bin" "$STAGE/share/applications" "$STAGE/share/doc/sshrr"
for exe in sshrr sshrr-cli; do
  install -m 755 "$BIN/$exe" "$STAGE/bin/"
  strip "$STAGE/bin/$exe" 2>/dev/null || true
done
install -m 644 "$LINUX/sshrr.desktop" "$STAGE/share/applications/sshrr.desktop"
for size in 16 24 32 48 64 128 256 512; do
  mkdir -p "$STAGE/share/icons/hicolor/${size}x${size}/apps"
  install -m 644 "$ROOT/assets/app-icon/png/sshrr-$size.png" "$STAGE/share/icons/hicolor/${size}x${size}/apps/sshrr.png"
done
copy_docs "$STAGE/share/doc/sshrr"
if [[ -z "${CARGO_BUILD_TARGET:-}" ]]; then
  "$STAGE/bin/sshrr" --version
  "$STAGE/bin/sshrr-cli" --version
else
  warn "cross build for FreeBSD not smoke-tested"
fi

tar -C "$WORK" -czf "$DIST/$BASENAME.tar.gz" "$BASENAME"
echo "wrote $DIST/$BASENAME.tar.gz"
echo "==> done"
