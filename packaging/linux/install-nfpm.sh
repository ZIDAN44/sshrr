#!/usr/bin/env bash
# Install nfpm (deb/rpm packager) from its GitHub release, checked against a pinned SHA-256.
# Usage: sudo packaging/linux/install-nfpm.sh   (Debian/Ubuntu, amd64 or arm64)
set -euo pipefail
NFPM_VERSION=2.48.0
case "$(dpkg --print-architecture)" in
  amd64) arch=amd64; sha=787af76e172dd5fc7cedf4d7c5a090a2f62be9001557a4db1103e270f90ddefd ;;
  arm64) arch=arm64; sha=8e9cd8b4ed372a5e8af555a997dfe5e111cb6c7d4d757fd0a0368a35ad84a9b0 ;;
  *) echo "no pinned nfpm for $(dpkg --print-architecture)" >&2; exit 2 ;;
esac
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 -o "$tmp/nfpm.deb" \
  "https://github.com/goreleaser/nfpm/releases/download/v$NFPM_VERSION/nfpm_${NFPM_VERSION}_$arch.deb"
echo "$sha  $tmp/nfpm.deb" | sha256sum -c -
dpkg -i "$tmp/nfpm.deb"
nfpm --version
