#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
#
# Loads Lantern Audio's sound-device config into a real, private PipeWire
# (with WirePlumber) and checks that every channel and mix shows up and
# every routing tick is linked. Nothing touches the computer's own sound:
# everything runs in a throwaway folder with its own runtime directory.
# Needs pipewire, wireplumber, pw-dump, dbus-run-session and python3;
# skipped with a note if any is missing. With pipewire-pulse and pactl it
# also checks what the desktop's sound settings list (KDE asks this way).
set -eu
# LANTERN_PW_DEBUG=1 uses the debug build already there, instead of a
# release build (quicker when only checking a change).
# LANTERN_PW_ONLY="voice_graph fx_engine" runs only the live tests whose name
# holds one of these words (to try a failed one again); the rest then fail.
rel="--release"
[ "${LANTERN_PW_DEBUG:-}" = 1 ] && rel=""
for t in pipewire wireplumber pw-dump dbus-run-session python3; do
    command -v "$t" >/dev/null 2>&1 || { echo "PIPEWIRE skipped: $t isn't installed"; exit 0; }
done
here=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap '[ -n "${LANTERN_PW_KEEP:-}" ] && cp "$work"/live.txt "$work"/meters.txt "$work"/ownmeter.txt "$work"/churn.txt "$work"/linkmic.txt "$work"/linksound.txt "$work"/linkhear.txt "$work"/pages.txt "$work"/bars.txt "$work"/notice.txt "$work"/voice.txt "$work"/capture.txt "$work"/player.txt "$work"/mictest.txt "$work"/extras.txt "$work"/busy.txt "$work"/surround.txt "$work"/record.txt "$work"/sounds.txt "$work"/anymic.txt "$work"/dump.json "$work"/gone.json "$work"/nothing.json "$LANTERN_PW_KEEP"/ 2>/dev/null; rm -rf "$work"' EXIT
mkdir -p "$work/run" "$work/cfg/pipewire/pipewire.conf.d" "$work/cfg/wireplumber"
chmod 700 "$work/run"
# A PipeWire with nothing of Lantern's in it.
cp /usr/share/pipewire/pipewire.conf "$work/cfg/pipewire/nolantern.conf"
# WirePlumber's Bluetooth part stops it where there's no login manager.
for f in /usr/share/wireplumber/wireplumber.conf /etc/wireplumber/wireplumber.conf; do
    [ -f "$f" ] && sed '/bluetooth.lua, type/d' "$f" > "$work/cfg/wireplumber/wireplumber.conf"
done
# A pretend mic and pretend headphones.
cat > "$work/cfg/pipewire/pipewire.conf.d/10-pretend.conf" <<'CONF'
context.objects = [
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_mic"
      media.class = Audio/Source/Virtual audio.position = [ FL FR ] object.linger = true } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_headphones"
      media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_studio_link_out"
      media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_studio_link_in"
      media.class = Audio/Source/Virtual audio.position = [ FL FR ] object.linger = true } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "pretend_capture_card"
      media.class = Audio/Source/Virtual audio.position = [ FL FR ] object.linger = true } }
]
CONF
(cd "$here" && LANTERN_PW_SAMPLE="$work/cfg/pipewire/pipewire.conf.d/50-lantern-audio.conf" \
    cargo test $rel --quiet --lib -- --ignored --exact pw_config::tests::write_sample_for_pipewire >/dev/null)
# The live-control test, built now so it starts at once inside PipeWire.
live=$(cd "$here" && cargo test $rel --quiet --lib --no-run --message-format=json 2>/dev/null \
    | python3 -c "import json,sys
for l in sys.stdin:
    try: m = json.loads(l)
    except Exception: continue
    if m.get('reason') == 'compiler-artifact' and m.get('executable') and m['target']['name'] == 'lantern_audio' and m['profile']['test']: print(m['executable'])" | head -1)
# The app itself: the channels' extras run in a helper it starts.
(cd "$here" && cargo build $rel --quiet)
app=$(cd "$here" && cargo metadata --no-deps --format-version 1 | python3 -c "import json,sys; print(json.load(sys.stdin)['target_directory'])")/$([ -n "$rel" ] && echo release || echo debug)/lantern-audio
# Two minutes of silence for a pretend game to play: the live-control test
# needs the game the whole way through, and it has grown past ten seconds.
python3 -c "import wave; w = wave.open('$work/silence.wav', 'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(bytes(48000 * 4 * 120)); w.close()"
# Ten seconds of a tone at half volume (-6 dB) for the meters to hear.
python3 -c "import wave, math, struct; w = wave.open('$work/tone.wav', 'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(b''.join(struct.pack('<hh', v, v) for v in (int(16384 * math.sin(2 * math.pi * 440 * i / 48000)) for i in range(48000 * 10)))); w.close()"
# The same tone from one of 7.1's speakers at a time, and half a minute of
# hiss at about -29 dB, for the surround output and noise removal.
python3 - "$work" <<'PY'
import array, math, random, sys, wave
def save(name, channels, samples):
    w = wave.open(sys.argv[1] + "/" + name, "wb"); w.setnchannels(channels); w.setsampwidth(2); w.setframerate(48000); w.writeframes(array.array("h", samples).tobytes()); w.close()
tone = [int(16384 * math.sin(2 * math.pi * 440 * i / 48000)) for i in range(48000)] * 40
for place in (0, 2, 3, 5, 6):
    a = array.array("h", bytes(len(tone) * 16)); a[place::8] = array.array("h", tone); save("speaker%d.wav" % place, 8, a)
random.seed(1)
# What somebody says into a headset, for two minutes.
save("monotone.wav", 1, [v // 4 for v in tone] * 3)
save("hiss.wav", 2, [v for _ in range(48000 * 60) for v in [int(random.uniform(-2000, 2000))] * 2])
PY
cat > "$work/idof.py" <<'PY'
# Prints the node's id, nothing if it isn't there, or "unknown" if PipeWire
# couldn't be read (so a failed read is never taken as "it has gone").
import json, subprocess, sys, time
for _ in range(5):
    try:
        d = json.loads(subprocess.run(["pw-dump"], capture_output=True, text=True, timeout=20).stdout)
    except Exception:
        time.sleep(0.3)
        continue
    for o in d:
        if o.get("type", "").endswith("Node") and o.get("info", {}).get("props", {}).get("node.name") == sys.argv[1]:
            print(o["id"])
            break
    sys.exit(0)
print("unknown")
PY
mkdir -p "$work/state"
# (WirePlumber keeps what it remembers here, not in this computer's own folder.)
export XDG_RUNTIME_DIR="$work/run" XDG_CONFIG_HOME="$work/cfg" XDG_STATE_HOME="$work/state"
unset PIPEWIRE_REMOTE PULSE_SERVER || true
cd "$work"
if [ -n "${LANTERN_PW_ONLY:-}" ]; then
    { echo '#!/bin/sh'; echo "for w in $LANTERN_PW_ONLY; do case \"\$*\" in *\"\$w\"*) exec '$live' \"\$@\";; esac; done"; echo 'echo "left out"'; } > "$work/live.sh"
    chmod +x "$work/live.sh"; live="$work/live.sh"
fi
export LIVE="$live" APP="$app" REL="$rel"
timeout 1200 dbus-run-session -- sh -c '
    # Take a pretend device away and wait until PipeWire says it has gone
    # (asks again if the first try missed it), so a later snapshot never
    # still sees it.
    unplug () {
        for n in "$@"; do
            for i in 1 2 3 4 5 6 7 8 9 10; do
                id=$(python3 idof.py "$n")
                [ -z "$id" ] && break
                [ "$id" != unknown ] && pw-cli destroy "$id" > /dev/null 2>&1
                sleep 0.5
            done
        done
    }
    ( ulimit -Sn 65536 2>/dev/null || ulimit -Sn "$(ulimit -Hn)"; exec pipewire ) > pw.log 2>&1 & P=$!
    sleep 1
    wireplumber > wp.log 2>&1 & W=$!
    Q=""
    if command -v pipewire-pulse >/dev/null && command -v pactl >/dev/null; then
        pipewire-pulse > pp.log 2>&1 & Q=$!
    fi
    # The rate a Beacn Studio'"'"'s second port needs, set live the way the app does.
    sleep 1; pw-metadata -n settings 0 clock.force-rate 96000 > /dev/null 2>&1 || true
    for i in 1 2 3 4 5 6 7 8 9 10 11 12; do sleep 1; pw-dump > dump.json 2>/dev/null || true
        python3 -c "import json,sys; d=json.load(open(\"dump.json\")); sys.exit(0 if sum(o[\"type\"].endswith(\"Link\") for o in d) >= 188 else 1)" 2>/dev/null && break
    done
    pw-play -P "{ application.name = \"Pretend game\" }" silence.wav > /dev/null 2>&1 & G=$!
    sleep 1
    if [ -n "$Q" ]; then
        pactl list short sinks > sinks.txt 2>/dev/null || true
        pactl list short sources > sources.txt 2>/dev/null || true
        kill $Q
    fi
    if [ -n "$LIVE" ]; then
        "$LIVE" --ignored --exact --nocapture sound_graph::tests::live_control_on_a_real_pipewire > live.txt 2>&1 || true
        # Three and a half minutes of the tone: the meters and the Link checks may
        # need to be opened again, and the tone must last through all of them.
        python3 -c "import wave; r = wave.open(\"tone.wav\"); d = r.readframes(r.getnframes()); w = wave.open(\"tone90.wav\", \"wb\"); w.setparams(r.getparams()); w.writeframes(d * 22); w.close()"
        pw-play --target lantern_audio.channel.chat tone90.wav > /dev/null 2>&1 & T=$!
        "$LIVE" --ignored --exact --nocapture meters::tests::live_meters_on_a_real_pipewire > meters.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture meters::tests::live_meters_come_back_after_a_page_change > pages.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture sound_notice::tests::live_a_new_app_is_noticed_at_once > notice.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture voice_graph::tests::live_the_voice_picture_comes_back > voice.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture meters::tests::live_a_meter_for_each_of_many_apps > bars.txt 2>&1 || true
        # MALLOC_PERTURB_ spoils freed memory at once, so a stream used after
        # it was freed crashes every time rather than once in a while.
        MALLOC_PERTURB_=170 "$LIVE" --ignored --exact --nocapture meters::tests::live_meters_show_only_their_own_node > ownmeter.txt 2>&1 || true
        MALLOC_PERTURB_=170 "$LIVE" --ignored --exact --nocapture link_audio::tests::live_streams_open_and_close_while_sound_flows > churn.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture link_audio::tests::live_link_sound_on_a_real_pipewire > linksound.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture link_audio::tests::live_capture_keeps_only_its_own_node > capture.txt 2>&1 || true
        # Sound from another PC, heard where the person listens. (An output of
        # its own, so nothing else is heard on it. The tone in Chat stops first:
        # the live-control test may have left Chat in the Stream mix, which is
        # what is sent here.)
        kill $T 2>/dev/null || true
        pw-cli create-node adapter "{ factory.name = support.null-audio-sink node.name = pretend_speakers media.class = Audio/Sink object.linger = true audio.position = [ FL FR ] }" > /dev/null 2>&1
        sleep 1
        "$LIVE" --ignored --exact --nocapture link_live::tests::live_link_plays_where_the_person_listens > linkhear.txt 2>&1 || true
        unplug pretend_speakers
        # The channels'"'"' extras (EQ, limiter), with a fresh tone in Chat.
        python3 -c "import wave; r = wave.open(\"tone.wav\"); d = r.readframes(r.getnframes()); w = wave.open(\"longtone.wav\", \"wb\"); w.setparams(r.getparams()); w.writeframes(d * 60); w.close()"
        pw-play --target lantern_audio.channel.chat longtone.wav > /dev/null 2>&1 & T=$!
        sleep 1
        # (In small pieces: the steps and gaps are measured to 5 ms.)
        PIPEWIRE_LATENCY=240/48000 LANTERN_FX_PROGRAM="$APP" "$LIVE" --ignored --exact --nocapture fx_engine::tests::live_extras_on_a_real_pipewire > extras.txt 2>&1 || true
        LANTERN_FX_PROGRAM="$APP" "$LIVE" --ignored --exact --nocapture fx_engine::tests::live_a_busy_computer_on_a_real_pipewire > busy.txt 2>&1 || true
        # (Too slow for the sound thread in a debug build.)
        # (Freed memory is spoiled here too: the helper opens and closes its
        # own streams many times in this one.)
        [ -n "$REL" ] && MALLOC_PERTURB_=170 LANTERN_FX_PROGRAM="$APP" "$LIVE" --ignored --exact --nocapture fx_engine::tests::live_surround_and_noise_removal_on_a_real_pipewire > surround.txt 2>&1 || true
        # Recording, while the tone still plays into Chat.
        "$LIVE" --ignored --exact --nocapture recorder::tests::live_recording_on_a_real_pipewire > record.txt 2>&1 || true
        kill $T 2>/dev/null || true
        sleep 1
        "$LIVE" --ignored --exact --nocapture record_hub::tests::live_sounds_on_a_real_pipewire > sounds.txt 2>&1 || true
        # A mic that isn'"'"'t Beacn'"'"'s, with its voice work.
        LANTERN_FX_PROGRAM="$APP" "$LIVE" --ignored --exact --nocapture fx_engine::tests::live_any_mic_on_a_real_pipewire > anymic.txt 2>&1 || true
        # The tone is off by now: it plays in the headphones too, through
        # Your mix, and would be heard along with the beep.
        "$LIVE" --ignored --exact --nocapture player::tests::live_player_on_a_real_pipewire > player.txt 2>&1 || true
        "$LIVE" --ignored --exact --nocapture mic_test_hub::tests::live_recording_on_a_real_pipewire > mictest.txt 2>&1 || true
    fi
    # Unplug the mic and the headphones, with another mic about and a Lantern
    # channel as the default output: the routes must go quiet, not pick up
    # the other mic or play Your mix into the channel.
    pw-cli create-node adapter "{ factory.name = support.null-audio-sink node.name = pretend_laptop_mic media.class = Audio/Source priority.session = 2000 object.linger = true audio.position = [ FL FR ] }" > /dev/null 2>&1
    pw-metadata -n default 0 default.configured.audio.sink "{\"name\":\"lantern_audio.channel.system\"}" Spa:String:JSON > /dev/null 2>&1
    sleep 1
    unplug pretend_mic pretend_headphones
    sleep 2
    ls "/proc/$P/fd" | wc -l > files.txt
    [ -n "$LIVE" ] && LANTERN_ROOM=check "$LIVE" --ignored --exact --nocapture sound_room::tests::live_room_on_this_pc > big.txt 2>&1
    pw-dump > gone.json 2>/dev/null || true
    # No real mic or output left, and no default picked by hand: the
    # defaults on the desktop must be silent, not a mix mic or a channel.
    unplug pretend_laptop_mic pretend_studio_link_out pretend_studio_link_in pretend_capture_card
    pw-metadata -n default -d 0 default.configured.audio.sink > /dev/null 2>&1
    pw-metadata -n default -d 0 default.configured.audio.source > /dev/null 2>&1
    sleep 2
    pw-dump > nothing.json 2>/dev/null || true
    kill $G $W $P; wait
    # The limit most systems start programs with: Lantern must see that its
    # channels do not fit, and not add them.
    sh -c "ulimit -Sn 1024; exec pipewire -c nolantern.conf" > /dev/null 2>&1 & P=$!
    sleep 1
    [ -n "$LIVE" ] && "$LIVE" --ignored --exact --nocapture sound_room::tests::live_room_on_this_pc > small.txt 2>&1
    kill $P; wait' 2>/dev/null || true
# A bare sound system, without Lantern Audio's devices and with no mic at
# all: the one place a Link mic could become the default mic by itself.
if [ -n "$LIVE" ]; then
    mkdir -p "$work/bare/run" "$work/bare/cfg/wireplumber" "$work/bare/state"
    chmod 700 "$work/bare/run"
    [ -f "$work/cfg/wireplumber/wireplumber.conf" ] && cp "$work/cfg/wireplumber/wireplumber.conf" "$work/bare/cfg/wireplumber/"
    # No real sound cards either, so a PC's own mic can't be found.
    mkdir -p "$work/bare/cfg/wireplumber/main.lua.d"
    echo "alsa_monitor.enabled = false" > "$work/bare/cfg/wireplumber/main.lua.d/51-no-cards.lua"
    # The same for WirePlumber 0.5, which reads no Lua settings.
    mkdir -p "$work/bare/cfg/wireplumber/wireplumber.conf.d"
    echo 'wireplumber.profiles = { main = { monitor.alsa = disabled, monitor.bluez = disabled, monitor.v4l2 = disabled, monitor.libcamera = disabled } }' > "$work/bare/cfg/wireplumber/wireplumber.conf.d/51-no-cards.conf"
    XDG_RUNTIME_DIR="$work/bare/run" XDG_CONFIG_HOME="$work/bare/cfg" XDG_STATE_HOME="$work/bare/state" \
    timeout 120 dbus-run-session -- sh -c '
        pipewire > /dev/null 2>&1 & P=$!
        for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && break; sleep .1; done
        wireplumber > /dev/null 2>&1 & W=$!
        for i in $(seq 50); do pw-metadata 0 2> /dev/null | grep -q Found && break; sleep .1; done
        sleep 1
        "$LIVE" --ignored --exact --nocapture link_audio::tests::live_link_mic_is_never_the_default_by_itself > linkmic.txt 2>&1 || true
        kill $W $P; wait' 2>/dev/null || true
fi
python3 - "$here" <<'PY'
import json, sys
d = json.load(open("dump.json"))
nodes = {o["id"]: o["info"]["props"] for o in d if o["type"].endswith("Node")}
name = {i: p.get("node.name", "") for i, p in nodes.items()}
links = [(name.get(o["info"]["output-node-id"]), name.get(o["info"]["input-node-id"]))
         for o in d if o["type"].endswith("Link")]
fails = 0
def check(what, ok, detail=""):
    global fails
    print(("PIPEWIRE ok   " if ok else "PIPEWIRE FAIL ") + what + ("" if ok else "  (" + str(detail) + ")"))
    fails += not ok
chans = ["chat", "music", "browser", "game", "system", "extra1", "extra2"]
mixes = ["you", "stream", "voicechat", "rec2", "rec3"]
names = set(name.values())
check("every channel is a sound output", all("lantern_audio.channel." + c in names for c in chans))
text = lambda f: open(f).read() if __import__("os").path.exists(f) else "not run"
files = int(text("files.txt"))
check("the open files PipeWire needs for every channel fit in what Lantern asks for", 1024 < files < 8192 * 0.6, files)
check("with a raised limit there is room for the channels", "ROOM true" in text("big.txt"), text("big.txt")[-300:])
check("with the usual limit of 1,024 they are not added", "ROOM false" in text("small.txt"), text("small.txt")[-300:])
check("every mix is there", all("lantern_audio.mix." + m in names for m in mixes))
cls = {p.get("node.name"): p.get("media.class") for p in nodes.values()}
check("mixes are kept to Lantern Audio", all(cls.get("lantern_audio.mix." + m) == "Audio/Sink/Internal" for m in mixes))
mics = ["lantern_audio.mic." + m for m in mixes[1:]]
check("every mix but Your mix shows up as a mic", all(cls.get(n) == "Audio/Source" for n in mics) and "lantern_audio.mic.you" not in names,
      [cls.get(n) for n in mics])
check("each mix mic hears its mix", all(links.count(("lantern_audio.mix." + m, "lantern_audio.mic.%s.in" % m)) == 2 for m in mixes[1:]))
check("channels show their names", any(p.get("node.description") == "Game (Lantern Audio)" for p in nodes.values()))
routes = ["01111111", "11111111", "10000000", "11011100", "00010000"]
allch = ["mic"] + chans
missing = []
for m, r in zip(mixes, routes):
    for c, on in zip(allch, r):
        if on != "1": continue
        src = "pretend_mic" if c == "mic" else "lantern_audio.channel." + c
        base = "lantern_audio.route.%s.%s" % (c, m)
        if links.count((src, base + ".in")) < 2 or links.count((base + ".out", "lantern_audio.mix." + m)) < 2:
            missing.append(base)
check("every routing tick is linked, both sides", not missing, missing)
leaks = []
for m, r in zip(mixes, routes):
    for c, on in zip(allch, r):
        if on == "1": continue
        base = "lantern_audio.route.%s.%s" % (c, m)
        if base + ".out" not in names or any(a == base + ".out" and b != "lantern_audio.off" for a, b in links):
            leaks.append(base)
check("unticked routes go nowhere", not leaks, leaks)
check("your mix plays on the listening device", links.count(("lantern_audio.listen.out", "pretend_headphones")) == 2
      and links.count(("lantern_audio.mix.you", "lantern_audio.listen.in")) == 2)
check("a mix goes out of the Studio's second port", links.count(("lantern_audio.portout.out", "pretend_studio_link_out")) == 2
      and links.count(("lantern_audio.mix.stream", "lantern_audio.portout.in")) == 2)
check("the Studio's second port plays into a channel", links.count(("pretend_studio_link_in", "lantern_audio.portin.in")) == 2
      and links.count(("lantern_audio.portin.out", "lantern_audio.channel.extra2")) == 2)
check("the surround output plays into its channel",
      any(a == "lantern_audio.surround" and b == "lantern_audio.route.surround.in" for a, b in links)
      and links.count(("lantern_audio.route.surround.out", "lantern_audio.channel.game")) == 2)
check("another input (a capture card) plays into a channel, and the spare one hears nothing",
      links.count(("pretend_capture_card", "lantern_audio.input1.in")) == 2
      and links.count(("lantern_audio.input1.out", "lantern_audio.channel.extra1")) == 2
      and not [l for l in links if (l[1] == "lantern_audio.input2.in" and l[0] != "lantern_audio.nomic")
               or (l[0] == "lantern_audio.input2.out" and l[1] != "lantern_audio.off")])
rate = None
for o in d:
    if o["type"].endswith("Metadata") and o.get("props", {}).get("metadata.name") == "settings":
        for m in o.get("metadata") or []:
            if m.get("subject") == 0 and m.get("key") == "clock.force-rate":
                rate = m.get("value")
check("the sound can be held at 96 kHz live (as the app does for the second port)", str(rate) == "96000", rate)
loops = [l for l in links if l[0] and l[1] and l[0].startswith("lantern_audio.channel") and l[1].startswith("lantern_audio.mix")]
check("no channel is linked straight into a mix (only through its route)", not loops, loops)
import os
if os.path.exists("sinks.txt") and os.path.getsize("sinks.txt") > 0:
    sinks = [l.split("\t")[1] for l in open("sinks.txt") if "\t" in l]
    sources = [l.split("\t")[1] for l in open("sources.txt") if "\t" in l]
    want = {"lantern_audio.channel." + c for c in chans} | {"lantern_audio.surround", "lantern_audio.nooutput", "pretend_headphones", "pretend_studio_link_out"}
    check("the desktop's output list has the channels, the surround output, the silent no-output and nothing else of ours", set(sinks) == want, sinks)
    ours = {s for s in sources if s.startswith("lantern_audio.") and not s.endswith(".monitor")}
    check("the desktop's mic list has the four mix mics and the silent no-mic", ours == set(mics) | {"lantern_audio.nomic"}, sorted(ours))
else:
    print("PIPEWIRE note  pipewire-pulse or pactl isn't installed, so the desktop's lists weren't checked")
if os.path.exists("live.txt"):
    live = open("live.txt").read()
    for line in live.splitlines():
        if line.startswith("LIVE ok"):
            print("PIPEWIRE ok   " + line[9:].strip())
    check("live control (routing, faders, fades, crossfades, apps, default output) works", "LIVE PASSED" in live,
          live.splitlines()[-8:])
else:
    check("live control test ran", False, "no live.txt")
if os.path.exists("meters.txt"):
    m = open("meters.txt").read()
    check("the meters hear a tone in Chat and nothing in Music", "METERS PASSED" in m, m.splitlines()[-6:])
else:
    check("meters test ran", False, "no meters.txt")
if os.path.exists("linksound.txt"):
    m = open("linksound.txt").read()
    check("Link reads Chat in 5 ms blocks and plays it out of a Link mic", "LINKSOUND PASSED" in m, m.splitlines()[-6:])
else:
    check("Link sound test ran", False, "no linksound.txt")
for f, mark, what in [("churn.txt", "CHURN PASSED", "streams of every kind open and close while sound flows, and none is used after it is freed"),
                      ("pages.txt", "PAGES PASSED", "the bars move again after every page change"),
                      ("bars.txt", "BARS PASSED", "a dozen apps with their own bars never make a gap"),
                      ("notice.txt", "NOTICE PASSED", "a new app is noticed at once"),
                      ("voice.txt", "VOICE PASSED", "the live picture of a voice comes back every time"),
                      ("linkhear.txt", "LINK SOUND PASSED", "sound from another PC plays where the person listens, whole and once"),
                      ("linkmic.txt", "LINKMIC PASSED", "a Link mic is never the default mic by itself, and its stand-in goes with it, even after a crash"),
                      ("ownmeter.txt", "OWNMETER PASSED", "a meter shows only its own node, and finds it again by itself"),
                      ("capture.txt", "CAPTURE PASSED", "a capture keeps sound only from its own node, and ends if it's linked elsewhere"),
                      ("player.txt", "PLAYER PASSED", "a listening-test beep reaches the left ear only, and never moves to another output"),
                      ("anymic.txt", "ANYMIC PASSED", "a mic that isn't Beacn's: only heard once picked, with its voice work, and back after a replug"),
                      ("extras.txt", "EXTRAS PASSED", "the channels' extras: an EQ, a limiter, and straight sound when their helper stops"),
                      ("busy.txt", "BUSY PASSED", "sound without holes while every processor core is busy"),
                      ("surround.txt", "SURROUND PASSED", "surround sound for two ears, a plain mixdown without it, and noise removal"),
                      ("record.txt", "RECORD PASSED", "channels record into their own files, in step and without holes, and the replay keeps the last seconds"),
                      ("sounds.txt", "SOUNDS PASSED", "a sound button plays into its own channel only, and a bleep reaches the stream"),
                      ("mictest.txt", "MICTEST PASSED", "a mic test records the mic")]:
    if f == "surround.txt" and not os.environ.get("REL"):
        print("PIPEWIRE note  surround and noise removal weren't checked: that needs the release build")
        continue
    m = open(f).read() if os.path.exists(f) else ""
    for line in m.splitlines():
        if line.startswith(("EXTRAS gap", "EXTRAS steady", "EXTRAS burst", "EXTRAS closing", "SURROUND ok", "ANYMIC ok")):
            print("PIPEWIRE note  " + line.split(None, 1)[1])
    check(what, mark in m, m.splitlines()[-6:])
if os.path.exists("gone.json"):
    g = json.load(open("gone.json"))
    gname = {o["id"]: o["info"]["props"].get("node.name", "") for o in g if o["type"].endswith("Node")}
    glinks = [(gname.get(o["info"]["output-node-id"]), gname.get(o["info"]["input-node-id"]))
              for o in g if o["type"].endswith("Link")]
    unplugged = not {"pretend_mic", "pretend_headphones"} & set(gname.values()) and "pretend_laptop_mic" in gname.values()
    moved = [l for l in glinks if (l[1] or "").startswith("lantern_audio.route.mic.") and l[0] != "lantern_audio.nomic"]
    check("with the mic unplugged, no route moves to another mic", unplugged and not moved,
          moved or sorted(n for n in gname.values() if n.startswith("pretend")))
    heard = {l[1] for l in glinks if l[0] == "lantern_audio.listen.out"}
    check("with the headphones unplugged, Your mix plays on another real output, without the app running", heard == {"pretend_studio_link_out"}, heard)
else:
    check("unplugging test ran", False, "no gone.json")
if os.path.exists("nothing.json"):
    n = json.load(open("nothing.json"))
    nname = {o["id"]: o["info"]["props"].get("node.name", "") for o in n if o["type"].endswith("Node")}
    default = {}
    for o in n:
        if o["type"].endswith("Metadata") and o.get("props", {}).get("metadata.name") == "default":
            for m in o.get("metadata") or []:
                if m.get("subject") == 0 and m.get("key") in ("default.audio.source", "default.audio.sink"):
                    v = m.get("value")
                    default[m["key"]] = v.get("name") if isinstance(v, dict) else v
    real = sorted(x for x in nname.values() if x.startswith("pretend"))
    check("with no real mic, the default mic is the silent no-mic (never a mix mic)",
          not real and default.get("default.audio.source") == "lantern_audio.nomic", (default, real))
    check("with no real output, the default output is the silent no-output (never a channel)",
          not real and default.get("default.audio.sink") == "lantern_audio.nooutput", (default, real))
else:
    check("no-devices test ran", False, "no nothing.json")
print("PIPEWIRE PASSED" if fails == 0 else "PIPEWIRE FAILED %d" % fails)
sys.exit(1 if fails else 0)
PY
