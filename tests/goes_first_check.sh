#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
#
# Sound threads go before everything else, also where the desktop's portal
# refuses it, as after a restart of the sound on Linux Mint 22: a private
# PipeWire with Lantern Audio's own settings, a pretend portal that says no
# and a pretend rtkit that says yes. Must run as root (a container, say),
# which it gives up for the programs it checks: only root may play rtkit.
set -eu
[ "$(id -u)" = 0 ] || { echo "GOES FIRST skipped: only root can play rtkit"; exit 0; }
for t in pipewire pipewire-pulse pw-mon dbus-daemon setpriv python3; do
    command -v "$t" >/dev/null 2>&1 || { echo "GOES FIRST skipped: $t isn't installed"; exit 0; }
done
python3 -c "import dbus_next" 2>/dev/null || { echo "GOES FIRST skipped: needs Python's dbus-next"; exit 0; }
here=$(cd "$(dirname "$0")/.." && pwd)
w=$(mktemp -d)
pids=""
trap 'kill $pids 2>/dev/null || true; rm -rf "$w"' EXIT
mkdir -p "$w/run" "$w/state" "$w/cfg/pipewire/pipewire.conf.d" "$w/cfg/pipewire/pipewire-pulse.conf.d"
chmod 700 "$w/run"
(cd "$here" && LANTERN_PW_GOES_FIRST="$w" LANTERN_PW_SAMPLE="$w/ours.conf" \
    cargo test --quiet --lib -- --ignored --exact pw_config::tests::write_sample_for_pipewire >/dev/null 2>&1)
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$w/system" DBUS_SESSION_BUS_ADDRESS="unix:path=$w/session"
export XDG_RUNTIME_DIR="$w/run" XDG_CONFIG_HOME="$w/cfg" XDG_STATE_HOME="$w/state"
for b in system session; do dbus-daemon --session --nofork --address="unix:path=$w/$b" 2>/dev/null & pids="$pids $!"; done
sleep 0.5
python3 "$here/tests/goes_first_check.py" "$w/up" & pids="$pids $!"
for i in 1 2 3 4 5 6 7 8 9 10; do [ -e "$w/up" ] && break; sleep 0.3; done
plain () { exec setpriv --bounding-set=-sys_nice --inh-caps=-sys_nice sh -c 'ulimit -r 0; exec "$@"' sh "$@"; }
# Whether one of a program's threads goes first ("yes" or "no").
first () { ps -T -o cls= -p "$1" | grep -q RR && echo yes || echo no; }
round () {
    plain pipewire >/dev/null 2>&1 & s=$!
    sleep 1.5
    plain pipewire-pulse >/dev/null 2>&1 & u=$!
    PIPEWIRE_CONFIG_NAME=$1 plain pw-mon >/dev/null 2>&1 & c=$!
    sleep 1.5
    echo "$(first $s) $(first $u) $(first $c)"
    kill $c $u $s 2>/dev/null || true; wait $c $u $s 2>/dev/null || true
}
before=$(round client-rt.conf)
cp "$w/ours.conf" "$w/cfg/pipewire/pipewire.conf.d/50-lantern-audio.conf"
cp "$w/pulse.conf" "$w/cfg/pipewire/pipewire-pulse.conf.d/50-lantern-audio.conf"
after=$(round "$w/helper.conf")
echo "GOES FIRST (sound system, apps' sound, a helper): without Lantern Audio's settings $before, with them $after"
[ "$after" = "yes yes yes" ] && echo "GOES FIRST PASSED" || { echo "GOES FIRST FAILED"; exit 1; }
