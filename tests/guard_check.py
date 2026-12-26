# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""The checks of tests/guard_check.sh, which starts this in a sound system of
its own."""
import json
import resource
import subprocess
import sys
import time

MIX = "lantern_audio.listen.out"
HEADSET, SPEAKERS, TV = "pretend_headphones", "pretend_speakers", "pretend_tv"
soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
resource.setrlimit(resource.RLIMIT_NOFILE, (min(65536, hard), hard))
failed = 0


def run(*c):
    return subprocess.run(c, capture_output=True, text=True, timeout=20).stdout


def nodes():
    for _ in range(5):
        try:
            d = json.loads(run("pw-dump"))
            return d, {o["info"]["props"].get("node.name"): o for o in d if o.get("type", "").endswith("Node")}
        except (ValueError, KeyError):
            time.sleep(0.3)
    sys.exit("pw-dump gives nothing")


def mix():
    """Where Your mix plays, and how loud (as a fader, 0 to 1)."""
    d, n = nodes()
    me = n[MIX]
    ids = {o["id"]: name for name, o in n.items()}
    to = {ids.get(o["info"]["input-node-id"]) for o in d if o.get("type", "").endswith("Link") and o["info"]["output-node-id"] == me["id"]}
    loud = next((p["channelVolumes"] for p in me["info"]["params"].get("Props", []) if "channelVolumes" in p), [])
    return to, [round(v ** (1 / 3), 2) for v in loud]


def loud(v):
    d, n = nodes()
    run("pw-cli", "set-param", str(n[MIX]["id"]), "Props", "{ channelVolumes = [ %f, %f ] }" % (v ** 3, v ** 3))


def pick(name):
    d, n = nodes()
    run("pw-metadata", str(n[MIX]["id"]), "target.object", name, "Spa:String")


def plug(name):
    run("pw-cli", "create-node", "adapter", "{ factory.name = support.null-audio-sink node.name = %s media.class = Audio/Sink object.linger = true audio.position = [ FL FR ] }" % name)


def unplug(name):
    d, n = nodes()
    run("pw-cli", "destroy", str(n[name]["id"]))


def check(what, on, level, wait=6):
    """Until it's so, and still so a second later."""
    global failed
    end = time.time() + wait
    while time.time() < end and mix() != ({on}, [level, level]):
        time.sleep(0.2)
    time.sleep(1)
    got = mix()
    ok = got == ({on}, [level, level])
    failed += not ok
    print(("GUARD ok      " if ok else "GUARD FAILED  ") + what + ("" if ok else f": {got}, wanted {on} at {level}"), flush=True)


def start():
    p = subprocess.Popen(["pipewire"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    w = subprocess.Popen(["wireplumber"], stderr=subprocess.DEVNULL)
    end = time.time() + 20
    while time.time() < end and MIX not in nodes()[1]:
        time.sleep(0.5)
    return p, w


pw, wp = start()
try:
    plug(HEADSET)
    pick(HEADSET)
    time.sleep(2)
    loud(0.9)
    check("plays in the headset", HEADSET, 0.9)
    unplug(HEADSET)
    check("the headset goes: the speakers, no louder than half", SPEAKERS, 0.5)
    plug(HEADSET)
    check("the headset is back: as loud as before", HEADSET, 0.9)

    unplug(HEADSET)
    check("it goes again", SPEAKERS, 0.5)
    pick(TV)
    check("a TV is picked by hand: no louder there", TV, 0.5)
    plug(HEADSET)
    check("the headset is back: nothing changes on the TV", TV, 0.5)

    pick(HEADSET)
    loud(0.8)
    check("the headset is picked, a little quieter", HEADSET, 0.8)
    unplug(HEADSET)
    check("it goes a third time", SPEAKERS, 0.5)
    me = str(nodes()[1][MIX]["id"])
    plug(HEADSET)
    end = time.time() + 5
    while time.time() < end and f"id:{me} key:'target.object' value:'{HEADSET}'" not in run("pw-metadata"):
        time.sleep(0.01)
    run("pw-metadata", me, "target.object", TV, "Spa:String")
    check("back, and the TV picked right away: not as loud as the headset", TV, 0.5)

    pick(HEADSET)
    loud(0.8)
    check("the headset once more", HEADSET, 0.8)
    unplug(HEADSET)
    check("it goes a fourth time", SPEAKERS, 0.5)
    # As after logging out and in again with the headset unplugged.
    wp.terminate()
    wp.wait()
    pw.terminate()
    pw.wait()
    pw, wp = start()
    check("the sound restarted: still the speakers, no louder", SPEAKERS, 0.5, 20)
    plug(HEADSET)
    check("the headset is back: as loud as before", HEADSET, 0.8)
finally:
    wp.terminate()
    pw.terminate()
    wp.wait()
    pw.wait()
print("GUARD " + ("all fine" if not failed else f"{failed} failed"))
sys.exit(1 if failed else 0)
