#!/usr/bin/env bash
# Repackage a sshrr Linux release tarball as a single-file Flatpak bundle:
#
#   $DIST/sshrr-<version>-linux-<arch>.flatpak
#
# Usage: packaging/linux/flatpak-bundle.sh [--no-test] [TARBALL]
#
# TARBALL defaults to $DIST/sshrr-<version>-linux-<host arch>.tar.gz from package.sh; it must
# match this machine's architecture (x86_64 or aarch64). Needs flatpak and flatpak-builder; the
# freedesktop runtime and SDK named in the manifest are installed per-user from Flathub. Unless
# --no-test, the bundle is then installed per-user and `sshrr-cli --version` runs inside the
# sandbox. Users install it with: flatpak install --user sshrr-<version>-linux-<arch>.flatpak
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/linux"
APP_ID=dev.sshrr.sshrr
FLATHUB=https://dl.flathub.org/repo/flathub.flatpakrepo

TEST=1
TARBALL=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-test) TEST=0; shift ;;
    -h | --help) sed -n '2,13p' "$0"; exit 0 ;;
    *) TARBALL="$1"; shift ;;
  esac
done
case "$(uname -m)" in
  x86_64) ARCH=x86_64 ;;
  aarch64 | arm64) ARCH=aarch64 ;;
  *) echo "unsupported architecture $(uname -m)" >&2; exit 2 ;;
esac
TARBALL="${TARBALL:-$DIST/sshrr-$VERSION-linux-$ARCH.tar.gz}"
[[ -f "$TARBALL" ]] || { echo "error: $TARBALL not found (run packaging/linux/package.sh first)" >&2; exit 1; }
for tool in flatpak flatpak-builder; do
  command -v "$tool" >/dev/null || { echo "error: $tool not found" >&2; exit 1; }
done

WORK="$CARGO_TARGET_DIR/flatpak-bundle"
rm -rf "$WORK"
mkdir -p "$WORK/stage"
tar -xzf "$TARBALL" -C "$WORK/stage" --strip-components 1
cp "$HERE/flatpak/$APP_ID.yml" "$WORK/"

runtime_version="$(sed -n "s/^runtime-version: '\(.*\)'$/\1/p" "$WORK/$APP_ID.yml")"
flatpak remote-add --user --if-not-exists flathub "$FLATHUB"
flatpak install --user --noninteractive flathub "org.freedesktop.Platform//$runtime_version" "org.freedesktop.Sdk//$runtime_version"

(cd "$WORK" && flatpak-builder --user --force-clean --disable-rofiles-fuse --repo=repo build "$APP_ID.yml")
OUT="$DIST/sshrr-$VERSION-linux-$ARCH.flatpak"
flatpak build-bundle --runtime-repo="$FLATHUB" "$WORK/repo" "$OUT" "$APP_ID"
echo "wrote $OUT"

if [[ "$TEST" = 1 ]]; then
  flatpak install --user --noninteractive --bundle "$OUT"
  flatpak run --command=sshrr-cli "$APP_ID" --version
  flatpak info --user "$APP_ID"
fi
