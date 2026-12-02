#!/usr/bin/env bash
# Build and package sshrr for macOS (Apple silicon and Intel in one universal binary):
#
#   $DIST/sshrr-<version>-macos-universal.dmg      sshrr.app (drag to Applications)
#   $DIST/sshrr-<version>-macos-universal.tar.gz   sshrr-cli on its own, for scripts
#
# Usage: packaging/macos/package.sh [--skip-build] [--arch universal|arm64|x86_64]
#
# Needs: macOS with Xcode command line tools (lipo, iconutil, codesign, hdiutil) and the rustup
# targets aarch64-apple-darwin and x86_64-apple-darwin. The app is signed ad hoc only (no
# Developer ID, not notarized yet), so the first launch needs right-click > Open.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/macos"

SKIP_BUILD=0
ARCH=universal
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --arch) ARCH="$2"; shift 2 ;;
    -h | --help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin) ;;
  arm64) TARGETS=(aarch64-apple-darwin) ;;
  x86_64) TARGETS=(x86_64-apple-darwin) ;;
  *) echo "unknown --arch $ARCH (expected universal, arm64 or x86_64)" >&2; exit 2 ;;
esac
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
BASENAME="sshrr-$VERSION-macos-$ARCH"
echo "==> sshrr $VERSION for macOS $ARCH"

if [[ "$SKIP_BUILD" = 0 ]]; then
  for t in "${TARGETS[@]}"; do
    (cd "$ROOT" && cargo build --release --locked -p sshrr -p sshrr-cli --target "$t")
  done
fi
WORK="$CARGO_TARGET_DIR/macos-package"
rm -rf "$WORK"
mkdir -p "$WORK/bin"
for exe in sshrr sshrr-cli; do
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$CARGO_TARGET_DIR/$t/release/$exe"); done
  lipo -create -output "$WORK/bin/$exe" "${inputs[@]}"
  lipo -info "$WORK/bin/$exe"
done

# ---- sshrr.app ----------------------------------------------------------------------------------
APP="$WORK/sshrr.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$WORK/bin/sshrr" "$WORK/bin/sshrr-cli" "$APP/Contents/MacOS/"
sed "s/@VERSION@/$VERSION/g" "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
ICONSET="$WORK/sshrr.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  cp "$ROOT/assets/app-icon/png/sshrr-$size.png" "$ICONSET/icon_${size}x${size}.png"
  cp "$ROOT/assets/app-icon/png/sshrr-$((size * 2)).png" "$ICONSET/icon_${size}x${size}@2x.png"
done
iconutil -c icns -o "$APP/Contents/Resources/sshrr.icns" "$ICONSET"
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"
"$APP/Contents/MacOS/sshrr" --version

# ---- .dmg ---------------------------------------------------------------------------------------
DMG_ROOT="$WORK/dmg"
mkdir -p "$DMG_ROOT"
cp -R "$APP" "$DMG_ROOT/"
ln -s /Applications "$DMG_ROOT/Applications"
copy_docs "$DMG_ROOT"
rm -f "$DIST/$BASENAME.dmg"
hdiutil create -volname "sshrr $VERSION" -srcfolder "$DMG_ROOT" -fs HFS+ -format UDZO -ov "$DIST/$BASENAME.dmg"
echo "wrote $DIST/$BASENAME.dmg"

# ---- sshrr-cli .tar.gz --------------------------------------------------------------------------
mkdir -p "$WORK/cli/$BASENAME"
cp "$WORK/bin/sshrr-cli" "$WORK/cli/$BASENAME/"
copy_docs "$WORK/cli/$BASENAME"
tar -C "$WORK/cli" -czf "$DIST/$BASENAME.tar.gz" "$BASENAME"
echo "wrote $DIST/$BASENAME.tar.gz"
warn "the macOS app is signed ad hoc only (no Developer ID or notarization yet)"
echo "==> done"
ls -lh "$DIST"
