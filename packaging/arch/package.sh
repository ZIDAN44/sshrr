#!/usr/bin/env bash
# Repackage a sshrr Linux release tarball as an Arch Linux package:
#
#   $DIST/sshrr-<version>-linux-<arch>.pkg.tar.zst   (x86_64, aarch64 or riscv64)
#
# Usage: packaging/arch/package.sh <sshrr-<version>-linux-<arch>.tar.gz>
#
# Needs: makepkg (Arch Linux, or the archlinux:base-devel container), run as a normal user;
# makepkg refuses root. The architecture comes from the tarball's name, so an x86_64 machine can
# package the aarch64 and riscv64 tarballs too. pacman versions can't hold a hyphen: a
# pre-release 1.2.3-rc.1 becomes 1.2.3rc.1, which pacman still sorts before 1.2.3.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/arch"

TARBALL="${1:?usage: packaging/arch/package.sh <sshrr-<version>-linux-<arch>.tar.gz>}"
TARBALL="$(cd "$(dirname "$TARBALL")" && pwd)/$(basename "$TARBALL")"
name="$(basename "$TARBALL" .tar.gz)"
if [[ ! "$name" =~ ^sshrr-([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?)-linux-(x86_64|aarch64|riscv64)$ ]]; then
  echo "error: $name is not a sshrr-<version>-linux-<arch> tarball" >&2
  exit 2
fi
pkg_version="${BASH_REMATCH[1]}"
ARCH="${BASH_REMATCH[3]}"
pkgver="${pkg_version//-/}"
PKGREL="${PKGREL:-1}"
command -v makepkg >/dev/null || { echo "error: makepkg not found (run on Arch or in archlinux:base-devel)" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/stage" "$WORK/out"
tar -xzf "$TARBALL" -C "$WORK/stage" --strip-components 1
sed -e "s/@PKGVER@/$pkgver/" -e "s/@PKGREL@/$PKGREL/" -e "s/@ARCH@/$ARCH/" "$HERE/PKGBUILD.in" >"$WORK/PKGBUILD"
# Package for the tarball's architecture whatever this machine is.
sed "s/^CARCH=.*/CARCH=\"$ARCH\"/" /etc/makepkg.conf >"$WORK/makepkg.conf"
(cd "$WORK" && SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(date +%s)}" PKGDEST="$WORK/out" \
  makepkg --config "$WORK/makepkg.conf" --nodeps --noconfirm --force)
out="$DIST/sshrr-$pkg_version-linux-$ARCH.pkg.tar.zst"
mv "$WORK"/out/sshrr-*.pkg.tar.zst "$out"
echo "wrote $out"
