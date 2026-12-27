#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""Tests Lantern Audio's channels by itself: Mozart into one channel, a circus
tune into another, then volumes, mutes and moves, measuring what comes out.

    python3 channels_check.py <lantern-audio program> <folder for results>

Nobody hears it: the tunes play about 70 dB below full. Each tune carries a
steady high tone of its own, so the two can be told apart exactly, whatever
else is playing, and a gap or a skip shows to the hundredth of a second.
Needs only python3 and PipeWire's own tools. It changes nothing but the two
test streams and Lantern's faders and mutes, and puts those back. It stops
before it begins if an app uses a Lantern mix as its microphone.
"""
import array, atexit, json, math, os, re, struct, subprocess, sys, time

APP, OUT = sys.argv[1], sys.argv[2]
os.makedirs(OUT, exist_ok=True)
RATE, W = 48000, 480                       # 10 ms windows
PILOT = {"mozart": 15000, "circus": 16200}
NUM = {"chat": "2", "music": "3", "browser": "4", "game": "5", "system": "6", "extra1": "7", "extra2": "8"}
# Where the tunes play, and the channels one of them is moved through: picked
# in main() from the ones that are there.
HOME = {"mozart": "music", "circus": "game"}
ROUND = ["browser", "game", "chat", "music"]
CH = lambda c: "lantern_audio.channel." + c
MIX = lambda m: "lantern_audio.mix." + m
results, running = [], []


def say(ok, what, more=""):
    results.append((ok, what, more))
    print(("ok    " if ok else "FAIL  ") + what + (": " + more if more else ""), flush=True)


def note(text):
    print("      " + text, flush=True)


def cmd(*a, check=True):
    r = subprocess.run(a, capture_output=True, text=True, timeout=30)
    if check and r.returncode:
        raise RuntimeError(f"{a[0]} {a[1:]}: {r.stderr.strip()}")
    return r.stdout


def do(*words):
    r = subprocess.run([APP, "do", *words], capture_output=True, text=True, timeout=30)
    if r.returncode:
        raise RuntimeError(f"lantern-audio do {' '.join(words)}: {r.stderr.strip()}")
    return r.stdout.strip()


def status():
    return json.loads(do("status"))


# ---- The tunes, made here from the notes ----
NAMES = {n: i for i, n in enumerate("C C# D D# E F F# G G# A A# B".split())}


def hz(n):
    m = re.match(r"([A-G]#?)(\d)", n)
    return 440 * 2 ** ((NAMES[m[1]] + 12 * int(m[2]) - 57) / 12)


# Eine kleine Nachtmusik, the opening (note, eighths; "-" is a rest).
MOZART = "G4 2,- 1,D4 1,G4 2,- 1,D4 1,G4 1,D4 1,G4 1,B4 1,D5 2,- 2,C5 2,- 1,A4 1,C5 2,- 1,A4 1,C5 1,A4 1,F#4 1,A4 1,D4 2,- 2"
# A circus march after Entry of the Gladiators: runs down in half steps.
CIRCUS = "C6 2,B5 2,A#5 1,B5 1,A#5 1,A5 1,G#5 2,G5 2,F#5 2,G5 2,C5 1,C#5 1,D5 1,D#5 1,E5 2,G5 2,F5 1,E5 1,D#5 1,D5 1,C5 2,- 2"


def tune(name, notes, eighth, seconds, on_off=None):
    """A stereo float WAV: the tune at about -72 dB, its marker at -80 dB."""
    path = os.path.join(OUT, name + ".wav")
    step = int(eighth * RATE)
    line = array.array("d")
    for part in notes.split(","):
        n, k = part.split()
        size = step * int(k)
        if n == "-":
            line.extend([0.0] * size)
            continue
        f = 2 * math.pi * hz(n) / RATE
        for i in range(size):
            env = min(1, i / 300) * min(1, (size - i) / 600) * math.exp(-1.5 * i / RATE)
            line.append(env * (math.sin(f * i) + 0.4 * math.sin(2 * f * i) + 0.2 * math.sin(3 * f * i)))
    p = 2 * math.pi * PILOT[name.split("-")[0]] / RATE
    period = RATE // math.gcd(RATE, PILOT[name.split("-")[0]])
    mark = [1e-4 * math.sin(p * i) for i in range(period)]
    out = array.array("f")
    for i in range(int(seconds * RATE)):
        on = on_off is None or (i / RATE) % sum(on_off) < on_off[0]
        v = (1.6e-4 * line[i % len(line)] + mark[i % period]) if on else 0.0
        out.append(v)
        out.append(v)
    data = out.tobytes()
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 3, 2, RATE, RATE * 8, 8, 32) + b"data" + struct.pack("<I", len(data)) + data)
    return path


# ---- PipeWire ----
def objects():
    """All of PipeWire's objects. While things change pw-dump prints more
    than one list; what comes later replaces what came before."""
    for _ in range(5):
        text, at, all_ = cmd("pw-dump"), 0, {}
        try:
            while text[at:].strip():
                at += len(text[at:]) - len(text[at:].lstrip())
                part, at = json.JSONDecoder().raw_decode(text, at)
                all_.update({o["id"]: o for o in part if "id" in o})
            if all_:
                return [o for o in all_.values() if o.get("info", 1) is not None]
        except ValueError:
            time.sleep(0.3)
    raise RuntimeError("pw-dump can't be read")


def nodes():
    out = {}
    for o in objects():
        if o.get("type", "").endswith("Node"):
            p = (o.get("info") or {}).get("props") or {}
            out[o["id"]] = p
    return out


def find(name):
    return next((i for i, p in nodes().items() if p.get("node.name") == name), None)


def play(path, name, channel):
    p = subprocess.Popen(["pw-play", "--target", CH(channel), "-P", json.dumps({"node.name": name, "application.name": name, "media.name": name, "state.restore-props": False, "state.restore-target": False}), path], stderr=subprocess.DEVNULL)
    running.append(p)
    for _ in range(50):
        time.sleep(0.1)
        i = find(name)
        if i is not None:
            return p, i
    raise RuntimeError("the test tune didn't start")


def record_start(label, node):
    path = os.path.join(OUT, f"rec-{label}.wav")
    props = json.dumps({"node.name": "channel-test-rec-" + label, "stream.capture.sink": True, "state.restore-props": False, "state.restore-target": False, "node.dont-fallback": True, "node.dont-reconnect": True})
    p = subprocess.Popen(["pw-record", "--target", node, "--rate", str(RATE), "--channels", "2", "--format", "f32", "-P", props, path], stderr=subprocess.DEVNULL)
    running.append(p)
    return p, path


def record_stop(p, path):
    p.send_signal(2)
    p.wait(10)
    running.remove(p)
    raw = open(path, "rb").read()
    os.remove(path)
    at = raw.find(b"data") + 8
    a = array.array("f")
    a.frombytes(raw[at:at + (len(raw) - at) // 8 * 8])
    return a[0::2]                          # the left side


def stop_all():
    for p in running:
        if p.poll() is None:
            p.terminate()


atexit.register(stop_all)
TABLES = {n: ([math.cos(2 * math.pi * f * i / RATE) for i in range(W)], [math.sin(2 * math.pi * f * i / RATE) for i in range(W)]) for n, f in PILOT.items()}


def track(samples, name):
    """(level, phase) of a tune's marker in every 10 ms."""
    c, s = TABLES[name]
    out = []
    for i in range(0, len(samples) - W + 1, W):
        w = samples[i:i + W]
        re_, im = sum(map(float.__mul__, w, c)), sum(map(float.__mul__, w, s))
        out.append((2 * math.hypot(re_, im) / W, math.atan2(im, re_)))
    return out


def db(x):
    return 20 * math.log10(x / 1e-4) if x > 1e-9 else -100.0


def level(samples, name):
    t = sorted(v for v, _ in track(samples, name))
    return db(t[len(t) // 2]) if t else -100.0


POINTS = {"music": CH("music"), "game": CH("game"), "you": MIX("you"), "stream": MIX("stream")}


def choose(there):
    """Two channels for the tunes, and the way round for the quick moves."""
    want = [c for c in ("music", "game", "browser", "chat", "extra1", "extra2", "system") if c in there]
    if len(want) < 2:
        sys.exit("There have to be two channels that apps can play in.")
    a, b = ("music", "game") if "music" in want and "game" in want else (next(c for c in want if c != "game"), "game") if "game" in want else want[:2]
    HOME.update(mozart=a, circus=b)
    ROUND[:] = [c for c in ("browser", "chat") if c in want and c not in (a, b)]
    ROUND.insert(1, b)
    ROUND.append(a)
    POINTS.clear()
    POINTS.update({"music": CH(a), "game": CH(b), "you": MIX("you"), "stream": MIX("stream")})


def measure(points=POINTS, seconds=1.6):
    recs = {k: record_start(k, n) for k, n in points.items()}
    time.sleep(seconds + 0.7)
    out = {}
    for k, (p, path) in recs.items():
        s = record_stop(p, path)[-int((seconds - 0.4) * RATE):]
        # (Under -45 dB it's the other tune's own notes that are measured.)
        out[k] = {t: v if v > -45 else -99.0 for t in PILOT for v in [round(level(s, t), 1)]}
    return out


def show(m):
    return "; ".join(f"{k}: " + ", ".join(f"{n} {v[t]:+.0f}" if v[t] > -99 else f"{n} silent" for t, n in (("mozart", "Mozart"), ("circus", "circus"))) for k, v in m.items())


def breaks(samples, name):
    """Gaps (runs of windows with the tune missing) and skips (its marker
    jumps without going silent), in the part where it plays."""
    t = track(samples, name)
    top = sorted(v for v, _ in t)[int(len(t) * 0.8)]
    loud = [v > top * 0.7 for v, _ in t]
    if True not in loud:
        return [], 0, 0
    a, b = loud.index(True), len(loud) - loud[::-1].index(True)
    gaps, run, skips = [], 0, 0
    for i in range(a, b):
        if t[i][0] < top * 0.5:
            run += 1
        elif run:
            gaps.append(run * 10)
            run = 0
    for i in range(a + 1, b):
        if loud[i] and loud[i - 1]:
            d = abs((t[i][1] - t[i - 1][1] + math.pi) % (2 * math.pi) - math.pi)
            skips += d > 0.3
    return gaps, skips, (b - a) / 100


def pids():
    out = {}
    for n in ("pipewire", "wireplumber", "pipewire-pulse", "lantern-audio"):
        out[n] = sorted(cmd("pgrep", "-u", str(os.getuid()), "-x", n[:15], check=False).split())
    return out


def settle(most=120):
    """Lantern turns a channel up in the listener's ears in small steps when
    it wasn't their own hand: wait until no fader moves any more."""
    begin, last, since = time.time(), None, time.time()
    while time.time() - begin < most:
        now = []
        for o in objects():
            props = ((o.get("info") or {}).get("props") or {})
            if props.get("node.name", "").startswith("lantern_audio.route."):
                for q in ((o["info"].get("params") or {}).get("Props") or []):
                    now.append((o["id"], q.get("mute"), q.get("channelVolumes")))
        if now != last:
            last, since = now, time.time()
        elif time.time() - since > 3:
            break
        time.sleep(0.2)
    return since - begin


def move(stream, channel):
    cmd("pw-metadata", str(stream), "target.object", CH(channel), "Spa:String")


def main():
    # (The reports say Music and Game for the tunes' two channels, whichever
    # those are.)
    numbers = {str(c["number"]) for c in status()["channels"]}
    choose([c for c, n in NUM.items() if n in numbers])
    note(f"Mozart plays in {HOME['mozart']}, the circus tune in {HOME['circus']}")
    have = {p.get("node.name") for p in nodes().values()}
    missing = [n for n in [*POINTS.values(), *map(CH, ROUND), MIX("voicechat")] if n not in have]
    if missing:
        sys.exit("Lantern's channels aren't there yet: " + ", ".join(missing))
    # Does any app listen to a Lantern mix right now (Discord, OBS)?
    dump = objects()
    names = {o["id"]: ((o.get("info") or {}).get("props") or {}) for o in dump if o.get("type", "").endswith("Node")}
    for o in dump:
        if o.get("type", "").endswith("Link"):
            i = o["info"]
            src, dst = names.get(i["output-node-id"], {}), names.get(i["input-node-id"], {})
            # (Sound settings only draw a level bar with theirs.)
            if str(dst.get("resample.peaks", "")).lower() == "true" or dst.get("media.name") == "Peak detect":
                continue
            if src.get("node.name", "").startswith("lantern_audio.mic.") and not dst.get("node.name", "").startswith("lantern_audio."):
                sys.exit(f"{dst.get('application.name') or dst.get('node.name')} is using a Lantern mix as its microphone. Not starting.")
    before = {"defaults": cmd("pactl", "info", check=False), "status": status(), "pids": pids()}
    with open(os.path.join(OUT, "before.json"), "w") as f:
        json.dump(before, f, indent=1)
    first = {c["number"]: c for c in before["status"]["channels"]}
    print("Making the tunes…", flush=True)
    mozart = tune("mozart", MOZART, 0.2, 900)
    circus = tune("circus", CIRCUS, 0.14, 900)
    onoff = tune("circus-onoff", CIRCUS, 0.14, 40, (3, 2))
    try:
        test(mozart, circus, onoff)
    finally:
        stop_all()
        time.sleep(0.5)
        do("mute" if first[1]["streamMuted"] else "unmute", "1", "stream")
        for way in ("stream-only", "chat"):
            do("mute" if way in first[1].get("onlyMuted", []) else "unmute", "1", way)
        for c in ROUND:
            n = int(NUM[c])
            for mix, key in (("you", "you"), ("stream", "stream")):
                do("volume", NUM[c], str(first[n][key]), mix)
                do("mute" if first[n][key + "Muted"] else "unmute", NUM[c], mix)
        time.sleep(4)
        now = status()
        for c in (now, before["status"]):
            c.pop("link", None)
        say(now == before["status"], "every fader and mute is back as it was", "" if now == before["status"] else json.dumps([now, before["status"]]))
        a = [l for l in before["defaults"].splitlines() if l.startswith("Default S")]
        b = [l for l in cmd("pactl", "info", check=False).splitlines() if l.startswith("Default S")]
        say(a == b, "the computer's default output and input are unchanged")
        say(pids() == before["pids"], "nothing crashed or restarted (sound system and Lantern)", "" if pids() == before["pids"] else json.dumps([before["pids"], pids()]))
        for f in (mozart, circus, onoff):
            os.remove(f)
        bad = [w for ok, w, _ in results if not ok]
        print(f"\n{len(results) - len(bad)} of {len(results)} checks passed" + (". Failed: " + "; ".join(bad) if bad else ""))
        with open(os.path.join(OUT, "results.json"), "w") as f:
            json.dump(results, f, indent=1)


def test(mozart, circus, onoff):
    for c in ROUND:
        for mix in ("you", "stream"):
            do("unmute", NUM[c], mix)
            do("volume", NUM[c], "100", mix)
    settle()
    print("\n1. Each tune stays in its own channel", flush=True)
    _, m_id = play(mozart, "channel-test-mozart", HOME["mozart"])
    p, _ = play(onoff, "channel-test-onoff", HOME["circus"])
    rec = {k: record_start(k, n) for k, n in (("music", POINTS["music"]), ("game", POINTS["game"]))}
    time.sleep(16)
    got = {k: record_stop(*r) for k, r in rec.items()}
    p.terminate(); p.wait()
    t = track(got["game"], "circus")
    on = [v > 5e-5 for v, _ in t]
    turns = sum(1 for a, b in zip(on, on[1:]) if a != b)
    say(4 <= turns <= 8, "the circus tune comes and goes in Game", f"{turns} changes in 16 seconds")
    gaps, skips, secs = breaks(got["music"], "mozart")
    say(not gaps and not skips, "Mozart plays on in Music without a gap", f"{secs:.0f} seconds, {len(gaps)} gaps, {skips} skips")
    say(level(got["music"], "circus") < -30 and level(got["game"], "mozart") < -30, "neither tune leaks into the other channel")

    _, c_id = play(circus, "channel-test-circus", HOME["circus"])
    time.sleep(1)
    full = measure()
    note(show(full))
    say(all(abs(full[m][t] - full["you"]["mozart"]) < 1.5 and full[m][t] > -12 for m in ("you", "stream") for t in PILOT), "both tunes arrive in Your mix and the Stream mix")

    print("\n2. Volumes", flush=True)
    last = full["you"]["mozart"]
    for v in ("60", "30", "0"):
        do("volume", NUM[HOME["mozart"]], v, "you")
        time.sleep(1.2)
        m = measure()
        note(f"Music at {v}%: {show(m)}")
        say(m["you"]["mozart"] < last - 3 or (v == "0" and m["you"]["mozart"] < -60), f"Music at {v}% is quieter in Your mix", f"{m['you']['mozart']:+.1f} dB")
        say(abs(m["you"]["circus"] - full["you"]["circus"]) < 0.5, "the circus tune doesn't change")
        last = m["you"]["mozart"]
    do("volume", NUM[HOME["mozart"]], "100", "you"); do("volume", NUM[HOME["mozart"]], "100", "stream")
    note(f"back up to 100%, in small steps to spare the ears: {settle():.1f} seconds")
    m = measure()
    say(all(abs(m[x][t] - full[x][t]) < 0.5 for x in full for t in PILOT), "back at 100% both are as loud as before", show(m))

    print("\n3. Mutes", flush=True)
    # The Mic is in some of the mixes, and its own faint noise would be
    # taken for a tune there: it's muted while this is measured.
    for way in ("stream-only", "chat"):
        do("mute", "1", way)
    more = dict(POINTS, voicechat=MIX("voicechat"))
    base = measure(more)
    for channel, mine, other in (("music", "mozart", "circus"), ("game", "circus", "mozart")):
        for way, silent in (("you", ["you"]), ("stream-only", ["stream"]), ("chat", ["voicechat"]), ("all", ["you", "stream", "voicechat"])):
            do("mute", NUM[HOME[mine]], way)
            time.sleep(1.2)
            m = measure(more)
            gone = all(m[x][mine] < -60 for x in silent)
            kept = all(abs(m[x][mine] - base[x][mine]) < 0.5 for x in ("you", "stream", "voicechat") if x not in silent)
            rest = all(abs(m[x][other] - base[x][other]) < 0.5 for x in ("you", "stream", "voicechat"))
            say(gone and kept and rest, f"mute {channel} ({way}): silent only there, the other tune unchanged", "" if gone and kept and rest else show(m))
            do("unmute", NUM[HOME[mine]], way)
            settle()
    m = measure(more)
    say(all(abs(m[x][t] - base[x][t]) < 0.5 for x in base for t in PILOT), "after unmuting everything is as before", "" if m == base else show(m))

    print("\n4. Moving a playing tune to another channel", flush=True)
    r = record_start("you", MIX("you"))
    time.sleep(2)
    move(m_id, HOME["circus"])
    time.sleep(3)
    s = record_stop(*r)
    m = measure()
    say(m["game"]["mozart"] > -6 and m["music"]["mozart"] < -60, "Mozart moved from Music to Game", show(m))
    gaps, skips, _ = breaks(s, "mozart")
    say(sum(gaps) <= 100 and skips <= 2, "one move is close to seamless", f"gaps {gaps or 'none'} ms, {skips} skips")
    gaps, skips, _ = breaks(s, "circus")
    say(not gaps and not skips, "the circus tune in that channel doesn't notice")
    move(m_id, HOME["mozart"])
    settle()

    print("\n5. 200 quick moves", flush=True)
    r, g = record_start("you", MIX("you")), record_start("game", POINTS["game"])
    time.sleep(1.5)
    begin = time.time()
    for i in range(200):
        move(m_id, ROUND[i % len(ROUND)])
        time.sleep(max(0, begin + (i + 1) * 0.12 - time.time()))
    move(m_id, HOME["mozart"])
    took = time.time() - begin
    time.sleep(1.5)
    s, gs = record_stop(*r), record_stop(*g)
    gaps, skips, secs = breaks(s, "mozart")
    note(f"{took:.0f} seconds, Mozart in Your mix: {len(gaps)} short gaps, longest {max(gaps or [0])} ms, {sum(gaps)} ms in all, {skips} skips")
    say(max(gaps or [0]) <= 250, "Mozart keeps playing through 200 moves", f"longest gap {max(gaps or [0])} ms")
    gaps, skips, _ = breaks(gs, "circus")
    say(not gaps and not skips, "the circus tune plays on without a gap meanwhile", f"{len(gaps)} gaps, {skips} skips")
    m = measure()
    say(m["music"]["mozart"] > -6 and m["game"]["mozart"] < -60 and m["game"]["circus"] > -6, "both end up where they belong", show(m))
    cmd("pw-metadata", "-d", str(m_id), "target.object", check=False)


main()
