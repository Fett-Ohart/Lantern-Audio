#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
#
# Tries Lantern Audio's channels on this computer's own sound system: adds
# them, restarts the sound with them, and makes PipeWire run out of open
# files on purpose, to see that Lantern takes them away and the sound comes
# back. It plays nothing, but the sound stops for moments: save your work,
# close Lantern Audio and leave calls first. Afterwards everything is as it
# was, also if this is stopped halfway (a systemd timer puts it back after 15
# minutes at the latest).
#
#   python3 tests/sound_try/make.py /tmp/sound-try   (needs cargo, not Qt)
#   bash tests/sound_try/try.sh /tmp/sound-try/target/release/sound-try
set -u
C=$HOME/.config; DEV=$C/pipewire/pipewire.conf.d/50-lantern-audio.conf
DROP=$C/systemd/user/pipewire.service.d; 
# (In the folder that's emptied at every restart of the computer, so a power
# cut can't leave the low limit behind.)
LOWDIR=$XDG_RUNTIME_DIR/systemd/user/pipewire.service.d; LOW=$LOWDIR/zz-lantern-test.conf
say() { echo "== $(date +%T) $*"; }
sc() { systemctl --user "$@"; }
if [ "${1:-}" = --put-back ]; then KEEP=$2; else mkdir -p "$HOME/.cache"; KEEP=$(mktemp -d "$HOME/.cache/lantern-sound-try.XXXXXX"); T=$(realpath "${1:?which program?}"); fi
defs() { pactl info | grep -E "^Default S(ink|ource)" | sed 's/usb-[^ ]*/usb-(hidden)/;s/bluez[^ ]*/bluez-(hidden)/'; }
raw() { echo "$(pactl get-default-sink)|$(pactl get-default-source)|$(pactl get-sink-volume @DEFAULT_SINK@ | head -1)|$(pactl get-source-volume @DEFAULT_SOURCE@ | head -1)"; }
restore() {
  trap - EXIT INT TERM HUP
  BEFORE=$(cat "$KEEP/before")
  say "putting everything back"
  rm -f "$DEV" "$LOW" "$DROP/50-lantern-audio.conf" "$C/wireplumber/policy.lua.d/60-lantern-audio.lua" "$C/wireplumber/scripts/lantern-audio-guard.lua"
  rmdir "$C/wireplumber/policy.lua.d" "$C/wireplumber/scripts" "$DROP" "$C/systemd/user" "$C/systemd" "$C/pipewire/pipewire.conf.d" "$LOWDIR" 2>/dev/null
  sc daemon-reload
  sc reset-failed pipewire.socket pipewire.service wireplumber.service pipewire-pulse.socket pipewire-pulse.service 2>/dev/null
  sc stop wireplumber.service; cp -a "$KEEP/wp/." "$HOME/.local/state/wireplumber/"
  sc restart pipewire.socket pipewire.service; sleep 1
  sc start wireplumber.service pipewire-pulse.socket pipewire-pulse.service filter-chain.service
  for i in $(seq 30); do sleep 1; [ "$(raw 2>/dev/null)" = "$BEFORE" ] && break; done
  if [ "$(raw)" = "$BEFORE" ]; then say "SAME as before: outputs, inputs, volumes ($i s)"; rm -rf "$KEEP"; else say "DIFFERENT from before"; defs; fi
  sc is-active pipewire pipewire-pulse wireplumber filter-chain | tr '\n' ' '; echo
  pactl list short sinks | grep -c lantern_audio | sed 's/^/lantern devices left: /'
  systemctl --user stop lantern-sound-try.timer 2>/dev/null
}
if [ "${1:-}" = --put-back ]; then restore; exit; fi
if pgrep -x lantern-audio >/dev/null; then say "Lantern Audio is open; nothing done"; exit 1; fi
if ! pactl info >/dev/null 2>&1; then say "sound isn't running; nothing done"; exit 1; fi
[ -e "$DEV" ] && { say "the device file is already there; nothing done"; exit 1; }
cp -a "$HOME/.local/state/wireplumber" "$KEEP/wp"
raw > "$KEEP/before"
systemd-run --user --quiet --unit lantern-sound-try --on-active=900 bash "$(realpath "$0")" --put-back "$KEEP"
trap restore EXIT; trap 'exit 1' INT TERM HUP
look() {
  local p; p=$(sc show pipewire.service -p MainPID --value)
  say "limit $(awk '/Max open files/{print $4}' /proc/$p/limits), files open $(ls /proc/$p/fd | wc -l), crashes $(sc show pipewire.service -p NRestarts --value), lantern sinks $(pactl list short sinks | grep -c lantern_audio), sources $(pactl list short sources | grep -c lantern_audio)"
  defs
}
live() { "$T" "$@" 2>&1; }
low() { mkdir -p "$LOWDIR"; printf '[Service]\nLimitNOFILE=1024\n' > "$LOW"; sc daemon-reload; }
gone() { [ -e "$DEV" ] && say "device file still there" || say "device file gone"; [ -e "$DROP/50-lantern-audio.conf" ] && say "limit file still there" || say "limit file gone"; }

say "1. before"; look
say "2. add the channels, as Settings does"
live add
sleep 10; look
say "3. restart the sound three times with them"
for n in 1 2 3; do live restart 20; look; done

say "4. too few open files, with Lantern running: it must save the sound"
low
( live watch 60 ) & W=$!
sleep 5; timeout 20 systemctl --user restart pipewire.service; wait $W
sleep 3; look; gone

say "5. with too low a limit the channels are refused"
live check

say "6. too few open files without Lantern, then Lantern opens (like after a login)"
rm -f "$LOW"; sc daemon-reload; sc restart pipewire.service; sleep 5
live add
low
timeout 20 systemctl --user restart pipewire.service; sleep 12
say "sound now: $(sc is-active pipewire.service)"
live watch 45
sleep 3; look; gone
