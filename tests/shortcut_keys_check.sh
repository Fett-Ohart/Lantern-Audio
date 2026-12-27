#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Runs the real app, in demo mode on a pretend screen and a private D-Bus,
# against a pretend desktop portal, and checks its shortcut keys and
# `lantern-audio do`. Needs xvfb, dbus and Qt's D-Bus development files.
#   tests/shortcut_keys_check.sh <lantern-audio program>
set -u
here=$(cd "$(dirname "$0")" && pwd)
app=$(realpath "${1:?which lantern-audio program?}")
if [ "${2:-}" != inside ]; then exec dbus-run-session -- xvfb-run -a -s "-screen 0 1600x1000x24" bash "$0" "$app" inside; fi
d=$(mktemp -d); trap 'kill $(jobs -p) 2>/dev/null; rm -rf "${d:?}"' EXIT
export HOME=$d XDG_CONFIG_HOME=$d/config XDG_RUNTIME_DIR=$d/run LANTERN_DEMO=1 LANTERN_INSTANCE_SOCKET=$d/run/app.sock RUST_LOG=warn
mkdir -p -m 700 "$XDG_RUNTIME_DIR"; mkdir -p "$XDG_CONFIG_HOME/lantern-audio"
g++ -std=c++17 -fPIC -o "$d/portal" "$here/pretend_portal.cpp" $(pkg-config --cflags --libs Qt6DBus Qt6Core) || exit 1
bad=0
check() { if [ "$2" = 0 ]; then echo "ok   $1"; else echo "FAIL $1"; bad=1; fi; }
settings() { echo "{\"welcome_done\":true,\"close_action\":\"quit\",\"shortcut_keys\":$1,\"remote_control\":$2}" > "$XDG_CONFIG_HOME/lantern-audio/settings.json"; }
wait_for() { for _ in $(seq 100); do eval "$1" && return 0; sleep 0.1; done; return 1; }
muted() { [ "$("$app" do status | grep -o '"streamMuted":[a-z]*' | head -1)" = "\"streamMuted\":$1" ]; }
# A new mixer has only four channels; these checks want all nine, on the knobs too.
echo '{"mixer":{"deck":[0,6,1,2,3,4,5,7,8],"gone":[false,false,false,false,false,false,false,false,false]}}' > "$XDG_CONFIG_HOME/lantern-audio/sound.json"
# One channel's line of "do status", by its number.
chan() { "$app" do status | grep -o "\"number\":$1,[^}]*"; }
listening() { "$app" do status | grep -o '"you":[0-9]*' | head -1 | cut -d: -f2; }

# ---- With a portal, both switches on ----
settings true true
mkfifo "$d/in"; "$d/portal" ok < "$d/in" > "$d/portal.log" & exec 7> "$d/in"
wait_for 'grep -q ready "$d/portal.log"'
"$app" > "$d/app.log" 2>&1 & pid=$!
wait_for 'grep -q "^bind" "$d/portal.log"'
grep -q '^register io.github.fett_ohart.LanternAudio' "$d/portal.log"; check "tells the desktop which app it is" $?
# Every shortcut in src/shortcut_keys.rs's list.
want=41
grep -q "^bind $want oa(sa{sv})sa{sv} mine" "$d/portal.log"; check "asks for its $want shortcuts in the right shape" $?
wait_for '"$app" do status > /dev/null 2>&1'; check "lantern-audio do status answers" $?
sleep 0.5
muted false; check "the stream starts unmuted" $?
echo "press stream" >&7; wait_for 'muted true'; check "a pressed key mutes the stream" $?
was=$(listening); echo "press louder" >&7; wait_for '[ "$(listening)" -eq $((was + 5)) ]'; check "a pressed key turns listening up ($was)" $?
echo "press mute5all" >&7; wait_for 'chan 5 | grep -q "\"youMuted\":true,\"streamMuted\":true"'; check "a channel's key mutes it everywhere" $?
"$app" do toggle 5 all > /dev/null && chan 5 | grep -q '"youMuted":false,"streamMuted":false'; check "and do unmutes it" $?
"$app" do mute Chat chat > /dev/null && "$app" do mute "Main Out" recordings 2>&1 | grep -q "Main Out mutes"; check "do mutes by its ways, and Main Out has no parts" $?
echo "stranger stream" >&7; echo "press nonsense" >&7; sleep 0.5; muted true; check "another session's presses and unknown keys do nothing" $?
out=$("$app" do mic toggle); [ "$out" = Muted ] || [ "$out" = Unmuted ]; check "do mic toggle ($out)" $?
"$app" do volume Chat 40 > /dev/null && "$app" do status | grep -q '"name":"Chat","number":2,"stream":[0-9]*,"streamMuted":[a-z]*,"you":40\|"name":"Chat","you":40'; check "do volume" $?
"$app" do volume Chat 400 2> /dev/null; [ $? = 2 ]; check "a volume past 100 is turned down" $?
"$app" do profile "No such profile" 2> /dev/null; [ $? = 1 ]; check "a profile that isn't there" $?
first=$("$app" do profile number 1); "$app" do status | grep -q "\"profile\":\"$first\""; check "do profile number 1 ($first)" $?
"$app" do profile number 8 2>&1 | grep -q "no profile 8"; check "a profile number past the list says so" $?
"$app" do next profile > /dev/null 2>&1; echo "press nextprofile" >&7; echo "press profile1" >&7
wait_for '"$app" do status | grep -q "\"profile\":\"$first\""'; check "the profile keys" $?
# Demo mode has a pretend Mix Create.
[ "$("$app" do view yours)" = "Your mix" ] && echo "press view" >&7 && wait_for '"$app" do status | grep -q "\"mixCreateKnobs\":\"stream\""'; check "the knobs' key switches a Mix Create to the Stream mix" $?
[ "$("$app" do view toggle)" = "Your mix" ]; check "do view toggle" $?
[ "$("$app" do page 2)" = "Page 2" ] && [ "$("$app" do page next)" = "Page 3" ] && [ "$("$app" do page next)" = "Page 1" ]; check "do page turns the knobs' channels" $?
"$app" do page 7 2>&1 | grep -q "no page 7"; check "a page that isn't there says so" $?
echo "press page2" >&7; sleep 0.5; [ "$("$app" do page next)" = "Page 3" ]; check "a page's key turns to it" $?
echo "press linksend" >&7; wait_for '"$app" do status | grep -q "\"sendMuted\":true"'; check "the Link key mutes what this PC sends" $?
grep -q '"link_send_muted": true' "$XDG_CONFIG_HOME/lantern-audio/settings.json"; check "and it stays muted after a restart" $?
"$app" do link unmute send | grep -q "^Unmuted" && "$app" do status | grep -q '"sendMuted":false'; check "do link unmute send" $?
"$app" do link toggle receive | grep -q "^Muted" && "$app" do link toggle receive | grep -q "^Unmuted"; check "do link toggle receive" $?
[ "$(stat -c %a "$LANTERN_INSTANCE_SOCKET")" = 600 ]; check "only this user can ask" $?
for _ in $(seq 40); do "$app" do toggle Chat > /dev/null & done; wait_for '[ -z "$(jobs -r | grep toggle)" ]'; "$app" do status > /dev/null; check "forty at once" $?
# The portal restarts: the keys are set up again by themselves.
echo quit >&7; exec 7>&-; sleep 0.5
rm "$d/in"; mkfifo "$d/in"; "$d/portal" ok < "$d/in" > "$d/portal2.log" & exec 7> "$d/in"
wait_for 'grep -q "^bind" "$d/portal2.log"'; check "the desktop's part restarting sets the keys up again" $?
kill $pid; wait $pid 2>/dev/null
grep -E '\.qml:|QDBus|QObject' "$d/app.log"; [ $? = 1 ]; check "no warnings" $?
echo quit >&7; exec 7>&-

# ---- The person closes the question, or the desktop has no portal; and
# other programs aren't allowed ----
for mode in refuse without; do
    settings true false
    rm "$d/in"; mkfifo "$d/in"; "$d/portal" $mode < "$d/in" > "$d/$mode.log" & exec 7> "$d/in"
    wait_for 'grep -q ready "$d/$mode.log"'
    "$app" > "$d/app.log" 2>&1 & pid=$!
    wait_for '"$app" do show 2>&1 | grep -q "Turn on"'; check "$mode: other programs are turned down until Settings allows it" $?
    sleep 1; n=$(grep -c '^bind' "$d/$mode.log"); [ "$n" = $([ $mode = refuse ] && echo 1 || echo 0) ]; check "$mode: asked $n times, not over and over" $?
    kill -0 $pid; check "$mode: the app carries on" $?
    kill $pid; wait $pid 2>/dev/null; echo quit >&7; exec 7>&-
done
"$app" do status 2>&1 | grep -q "isn't running"; check "says so when Lantern Audio isn't running" $?
[ $bad = 0 ] && echo "SHORTCUT KEYS PASSED"; exit $bad
