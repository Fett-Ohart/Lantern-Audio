#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
#
# What happens to Your mix when the headset it plays in is unplugged and
# plugged in again, on a real, private PipeWire with WirePlumber 0.4 (newer
# ones work differently): it moves to another output, quieter, comes back as
# loud as it was, and never takes the headset's loudness to another device.
# Nothing touches the computer's own sound. Takes about a minute.
set -eu
for t in pipewire wireplumber pw-dump pw-metadata dbus-run-session python3; do
    command -v "$t" >/dev/null 2>&1 || { echo "GUARD skipped: $t isn't installed"; exit 0; }
done
wireplumber --version | grep -q "libwireplumber 0\.4" || { echo "GUARD skipped: WirePlumber isn't 0.4"; exit 0; }
here=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/run" "$work/state" "$work/cfg/pipewire/pipewire.conf.d" "$work/cfg/wireplumber"
chmod 700 "$work/run"
sed '/bluetooth.lua, type/d' /usr/share/wireplumber/wireplumber.conf > "$work/cfg/wireplumber/wireplumber.conf"
cat > "$work/cfg/pipewire/pipewire.conf.d/10-pretend.conf" <<'CONF'
context.objects = [
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_speakers"
      media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true priority.session = 900 } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_tv"
      media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true priority.session = 500 } }
]
CONF
(cd "$here" && LANTERN_PW_SAMPLE="$work/cfg/pipewire/pipewire.conf.d/50-lantern-audio.conf" \
    cargo test --quiet --lib -- --ignored --exact pw_config::tests::write_sample_for_pipewire >/dev/null 2>&1)
cp "$here/tests/guard_check.py" "$work/check.py"
export XDG_RUNTIME_DIR="$work/run" XDG_CONFIG_HOME="$work/cfg" XDG_STATE_HOME="$work/state"
unset PIPEWIRE_REMOTE PULSE_SERVER || true
cd "$work"
timeout 300 dbus-run-session -- python3 check.py
