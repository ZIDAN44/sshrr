#!/usr/bin/env bash
# Build and package sshrr for Linux (x86_64 or aarch64, the host's architecture):
#
#   $DIST/sshrr-<version>-linux-<arch>.tar.gz    plain tree (bin/, share/) for any distro
#   $DIST/sshrr-<version>-linux-<arch>.deb       Debian, Ubuntu, Mint, Pop!_OS, ...
#   $DIST/sshrr-<version>-linux-<arch>.rpm       Fedora, openSUSE, RHEL, ...
#   $DIST/sshrr-<version>-linux-<arch>.AppImage  one file; `sshrr.AppImage cli ...` runs sshrr-cli
#
# Usage: packaging/linux/package.sh [--skip-build] [--formats "tar deb rpm appimage" or tar,deb]
#
# Needs: cargo; nfpm for deb/rpm (https://nfpm.goreleaser.com). appimagetool and the AppImage
# runtime are downloaded into $CARGO_TARGET_DIR, pinned by SHA-256. Build on an old distro (CI:
# Ubuntu 22.04, glibc 2.35) so the binaries run on newer ones; set GLIBC_FLOOR for another one.
# Optional: desktop-file-validate.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/linux"

SKIP_BUILD=0
FORMATS="tar deb rpm appimage"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --formats) FORMATS="$2"; shift 2 ;;
    -h | --help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
FORMATS="$(printf %s "$FORMATS" | tr ',' ' ')"
for fmt in $FORMATS; do
  case "$fmt" in
    tar | deb | rpm | appimage) ;;
    *) echo "unknown format: $fmt (expected tar, deb, rpm or appimage)" >&2; exit 2 ;;
  esac
done
has() { case " $FORMATS " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64) DEB_ARCH=amd64 ;;
  aarch64 | arm64) ARCH=aarch64; DEB_ARCH=arm64 ;;
  *) echo "unsupported architecture $ARCH" >&2; exit 2 ;;
esac
export SSHRR_MAINTAINER="${SSHRR_MAINTAINER:-sshrr maintainers <maintainers@sshrr.invalid>}"
BASENAME="sshrr-$VERSION-linux-$ARCH"
echo "==> sshrr $VERSION for Linux $ARCH ($FORMATS)"

if [[ "$SKIP_BUILD" = 0 ]]; then
  (cd "$ROOT" && cargo build --release --locked -p sshrr -p sshrr-cli)
fi
BIN="$CARGO_TARGET_DIR/release"
WORK="$CARGO_TARGET_DIR/linux-package"
STAGE="$WORK/root"
rm -rf "$WORK"

# ---- stage an FHS tree (shared by every format) -------------------------------------------------
for exe in sshrr sshrr-cli; do
  install -Dm755 "$BIN/$exe" "$STAGE/usr/bin/$exe"
  strip "$STAGE/usr/bin/$exe" 2>/dev/null || true
done
install -Dm644 "$HERE/sshrr.desktop" "$STAGE/usr/share/applications/sshrr.desktop"
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "$ROOT/assets/app-icon/png/sshrr-$size.png" "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/sshrr.png"
done
mkdir -p "$STAGE/usr/share/doc/sshrr"
copy_docs "$STAGE/usr/share/doc/sshrr"
if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$STAGE/usr/share/applications/sshrr.desktop"
fi
# Smoke test before packaging anything.
"$STAGE/usr/bin/sshrr" --version
"$STAGE/usr/bin/sshrr-cli" --version

# ---- .tar.gz ------------------------------------------------------------------------------------
if has tar; then
  mkdir -p "$WORK/tar"
  cp -R "$STAGE/usr" "$WORK/tar/$BASENAME"
  tar -C "$WORK/tar" -czf "$DIST/$BASENAME.tar.gz" "$BASENAME"
  echo "wrote $DIST/$BASENAME.tar.gz"
fi

# ---- .deb / .rpm --------------------------------------------------------------------------------
if has deb || has rpm; then
  command -v nfpm >/dev/null || { echo "error: nfpm not found (https://nfpm.goreleaser.com/install/)" >&2; exit 1; }
  export NFPM_ARCH="$DEB_ARCH"
  export GLIBC_FLOOR="${GLIBC_FLOOR:-2.35}"
  # nfpm expands env vars in fields like `version` and `arch`, but not in `contents[].src`.
  sed "s|\${STAGE}|$STAGE|g" "$HERE/nfpm.yaml" >"$WORK/nfpm.yaml"
  for fmt in deb rpm; do
    if has "$fmt"; then
      (cd "$ROOT" && nfpm package -f "$WORK/nfpm.yaml" -p "$fmt" -t "$DIST/$BASENAME.$fmt")
      echo "wrote $DIST/$BASENAME.$fmt"
    fi
  done
fi

# ---- AppImage -----------------------------------------------------------------------------------
if has appimage; then
  # Pinned tools: appimagetool would otherwise embed the unpinned `continuous` runtime.
  APPIMAGETOOL_VERSION=1.9.1
  APPIMAGE_RUNTIME_VERSION=20251108
  case "$ARCH" in
    x86_64)
      APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
      APPIMAGE_RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
      ;;
    aarch64)
      APPIMAGETOOL_SHA256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
      APPIMAGE_RUNTIME_SHA256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
      ;;
  esac
  fetch() {
    local url="$1" sha="$2" dest="$3"
    if [[ ! -f "$dest" ]]; then
      curl --proto '=https' -fsSL -o "$dest.download" "$url"
      check_sha256 "$sha" "$dest.download"
      mv "$dest.download" "$dest"
    fi
    check_sha256 "$sha" "$dest"
  }
  TOOL="$CARGO_TARGET_DIR/appimagetool-$APPIMAGETOOL_VERSION-$ARCH.AppImage"
  RUNTIME="$CARGO_TARGET_DIR/appimage-runtime-$APPIMAGE_RUNTIME_VERSION-$ARCH"
  fetch "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-$ARCH.AppImage" "$APPIMAGETOOL_SHA256" "$TOOL"
  fetch "https://github.com/AppImage/type2-runtime/releases/download/$APPIMAGE_RUNTIME_VERSION/runtime-$ARCH" "$APPIMAGE_RUNTIME_SHA256" "$RUNTIME"
  chmod 755 "$TOOL"

  APPDIR="$WORK/sshrr.AppDir"
  cp -R "$STAGE" "$APPDIR"
  install -Dm755 "$HERE/AppRun" "$APPDIR/AppRun"
  cp "$HERE/sshrr.desktop" "$APPDIR/sshrr.desktop"
  cp "$ROOT/assets/app-icon/png/sshrr-256.png" "$APPDIR/sshrr.png"
  ln -s sshrr.png "$APPDIR/.DirIcon"
  # Extract-and-run works without FUSE (containers, CI); the result embeds the static runtime,
  # so users don't need libfuse2 either.
  ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream --runtime-file "$RUNTIME" "$APPDIR" "$DIST/$BASENAME.AppImage"
  APPIMAGE_EXTRACT_AND_RUN=1 "$DIST/$BASENAME.AppImage" --version
  APPIMAGE_EXTRACT_AND_RUN=1 "$DIST/$BASENAME.AppImage" cli --version
  echo "wrote $DIST/$BASENAME.AppImage"
fi

echo "==> done"
ls -lh "$DIST"
