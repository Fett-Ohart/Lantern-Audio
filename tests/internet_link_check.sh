#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Lantern Audio's own Link and the Lantern Link app's core, linking over the
# internet: pairing by internet address, the sound lock, sound, and finding
# each other again after a restart. Real internet addresses are needed, so
# the test runs in a network of its own (no way out to the real network)
# where this PC has two of them on its loopback. Needs root, or a user
# namespace (unshare -rn), and python3.
#
#   sh tests/internet_link_check.sh
set -eu
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
cargo test -q --lib --no-run >/dev/null 2>&1 || cargo test -q --lib --no-run
bin=$(ls -t "$target"/debug/deps/lantern_audio-* 2>/dev/null | grep -v '\.d$' | head -1)
[ -n "$bin" ] || { echo "INTERNET couldn't find the test program"; exit 1; }
# Two ordinary internet addresses (only inside the test's own network).
ips="81.2.69.160 81.2.69.161"
setup=$(mktemp -d)
trap 'rm -rf "$setup"' EXIT
cat > "$setup/addresses.py" <<'PY'
import fcntl, socket, struct, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
ifr = struct.pack('16sH14s', b'lo', 0, b'\0' * 14)
flags = struct.unpack('16sH14s', fcntl.ioctl(s, 0x8913, ifr))[1] | 1
fcntl.ioctl(s, 0x8914, struct.pack('16sH14s', b'lo', flags, b'\0' * 14))
def sa(ip):
    return struct.pack('HH4s8s', socket.AF_INET, 0, socket.inet_aton(ip), b'\0' * 8)
for i, ip in enumerate(sys.argv[1:]):
    name = ('lo:%d' % (i + 1)).encode()
    fcntl.ioctl(s, 0x8916, struct.pack('16s16s', name, sa(ip)))
    fcntl.ioctl(s, 0x891c, struct.pack('16s16s', name, sa('255.255.255.255')))
PY
if [ "$(id -u)" = 0 ]; then ns="unshare -n"; else ns="unshare -rn"; fi
$ns sh -c "python3 -I '$setup/addresses.py' $ips && \
  LANTERN_TEST_PUBLIC='$(echo $ips | tr ' ' ',')' '$bin' --ignored --exact \
  link_live::tests::lantern_audio_and_the_link_app_link_over_the_internet -q" \
  && echo "INTERNET PASSED" || { echo "INTERNET FAILED"; exit 1; }
