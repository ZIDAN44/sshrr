#!/usr/bin/env bash
# Start (or stop) a throwaway sshd inside WSL for testing sshrr, without touching the
# system sshd, its config or anyone's ~/.ssh. Run as root:
#   wsl -u root -- bash testing/wsl/sshd.sh start <user> <public-key-file>
#   wsl -u root -- bash testing/wsl/sshd.sh stop
# It listens on 127.0.0.1:2223 and accepts only the given public key for the given user.
set -euo pipefail
D=/tmp/sshrr-wsl
case "${1:-}" in
  start)
    user="$2"; pub="$3"
    if [ -f "$D/sshd.pid" ]; then kill "$(cat "$D/sshd.pid")" 2>/dev/null || true; fi
    rm -rf "$D"; mkdir -p "$D" /run/sshd; chmod 755 "$D"
    ssh-keygen -q -t ed25519 -N '' -f "$D/host_ed25519"
    install -m 644 "$pub" "$D/authorized_keys"
    cat > "$D/sshd_config" <<CFG
Port 2223
ListenAddress 127.0.0.1
HostKey $D/host_ed25519
AuthorizedKeysFile $D/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
AllowUsers $user
PidFile $D/sshd.pid
StrictModes no
CFG
    /usr/sbin/sshd -f "$D/sshd_config" -E "$D/sshd.log"
    sleep 1
    ssh-keygen -lf "$D/host_ed25519.pub"
    ;;
  stop)
    if [ -f "$D/sshd.pid" ]; then kill "$(cat "$D/sshd.pid")" 2>/dev/null || true; fi
    rm -rf "$D"
    echo stopped
    ;;
  *) echo "usage: $0 start <user> <pubkey-file> | stop" >&2; exit 2 ;;
esac
