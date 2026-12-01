# Throwaway SSH server for sshrr's integration tests and manual testing.
# Every credential in here is a test value created at image build time; never reuse them.
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends openssh-server sudo vim nano htop tmux less ncurses-term locales mc curl ca-certificates \
 && locale-gen en_US.UTF-8 \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /run/sshd /keys

# Users:
#   tester    password "tester" (password + keyboard-interactive), also accepts the plain key
#   keyuser   public key only (plain key and passphrase-protected RSA key)
#   certuser  OpenSSH certificate signed by the test CA only
#   twofa     needs a key AND the password (partial-success flow)
#   kionly    keyboard-interactive only, password "kionly"
RUN for u in tester keyuser certuser twofa kionly; do useradd -m -s /bin/bash "$u"; done \
 && echo 'tester:tester' | chpasswd && echo 'twofa:twofa' | chpasswd && echo 'kionly:kionly' | chpasswd \
 && usermod -aG sudo tester

RUN ssh-keygen -q -t ed25519 -N '' -C 'sshrr-test-plain' -f /keys/id_ed25519 \
 && ssh-keygen -q -t rsa -b 3072 -N 'testpass' -C 'sshrr-test-encrypted' -f /keys/id_rsa_enc \
 && ssh-keygen -q -t ed25519 -N '' -C 'sshrr-test-ca' -f /keys/ca \
 && ssh-keygen -q -t ed25519 -N '' -C 'sshrr-test-cert' -f /keys/id_cert \
 && ssh-keygen -q -s /keys/ca -I sshrr-test -n certuser -V -1d:+3650d /keys/id_cert.pub \
 && cp /keys/ca.pub /etc/ssh/sshrr_ca.pub \
 && for u in tester keyuser twofa; do \
      install -d -m 700 -o "$u" -g "$u" "/home/$u/.ssh"; \
      cat /keys/id_ed25519.pub /keys/id_rsa_enc.pub > "/home/$u/.ssh/authorized_keys"; \
      chown "$u:$u" "/home/$u/.ssh/authorized_keys"; chmod 600 "/home/$u/.ssh/authorized_keys"; \
    done \
 && chmod 644 /keys/*

COPY sshd_config /etc/ssh/sshd_config.d/sshrr.conf
EXPOSE 22
CMD ["/usr/sbin/sshd", "-D", "-e"]
