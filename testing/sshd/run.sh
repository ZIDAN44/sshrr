#!/usr/bin/env sh
# Build and start the test SSH server on 127.0.0.1:2222 and copy its test keys to
# target/test-sshd. Usage: testing/sshd/run.sh [stop]
set -eu
cd "$(dirname "$0")/../.."
name=sshrr-test-sshd
docker rm -f "$name" >/dev/null 2>&1 || true
[ "${1:-}" = stop ] && exit 0
docker build -q -t "$name" testing/sshd >/dev/null
docker run -d --name "$name" --hostname lab-server -p 127.0.0.1:2222:22 "$name" >/dev/null
rm -rf target/test-sshd && mkdir -p target
docker cp "$name:/keys" target/test-sshd
echo "test sshd on 127.0.0.1:2222, keys in target/test-sshd"
echo "run: SSHRR_TEST_SSHD=127.0.0.1:2222 SSHRR_TEST_KEYS=target/test-sshd cargo test -p sshrr-ssh"
