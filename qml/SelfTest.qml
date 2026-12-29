// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The built-in self-test (`lantern-audio selftest`). It drives the real
// window with pretend devices: every page in every style, the controls on
// each page, devices coming and going, demo mode, the tray behaviour and
// resizing. Each check prints one line; the app exits with 0 only if every
// check passed. With a folder given, it also saves a screenshot of every
// page in every style there.
import QtQuick
import QtQuick.Window
import LanternAudio

Item {
    id: st
    property var win
    property var root
    property var settings
    property var diagnostics
    property int passes: 0
    property int failures: 0
    property var steps: []
    property int next: 0
    property var sizeBefore: [0, 0]
    property var tabBefore: [0, 0]
    property string simStudio: ""
    property string twin: ""
    property string micBefore: ""
    property int keepRev: 0
    property real fadeAt: 0
    property bool fadeMuted: false
    property bool fadeTick: false
    property real knobHad: 0

    property string remoteBefore: ""
    property real twinGain: 0
    property string beacnMic: ""
    property string device: ""
    property int pageWas: 0
    property string fwOwn: ""
    property string fwSound: ""
    property string simMic: ""
    property string simOld: ""
    property var fwStudio: null
    property string fwFolder: ""
    // What the page showed at each step of a firmware backup.
    property var fwSeen: []
    property string fwStopAt: ""
    property string fwStuck: ""
    // Putting a backup back: checksums of what was on the device.
    property string fwSum0: ""
    property string fwSum1: ""
    property string fwMic: ""
    property string fwMicFolder: ""
    property string fwKept: ""
    property string simFw: ""
    property string gearWas: ""
    property var fwDev: null
    property string simLocked: ""
    property real gainBefore: 0
    property real micLightBefore: 0
    property real studioLightBefore: 0
    property int pageBeforeKeys: 0
    property real noteGainBefore: 0
    property real clockBefore: 0
    property real scrollBefore: 0
    property int devCount: 0
    property int pageBefore: 0
    property string confBefore: ""
    readonly property var pageNames: ["mixer", "devices", "channel", "mic", "headphones", "routing", "settings", "link"]

    Connections {
        target: FirmwareBackup
        function onStageChanged() {
            if (FirmwareBackup.stage === "") return
            var stage = FirmwareBackup.stage
            if (stage === st.fwStopAt) { st.fwStopAt = ""; FirmwareBackup.stop() }
            // Look once the page has caught up with the new step.
            Qt.callLater(function () {
                var panel = st.find("firmwarepanel")
                var line = st.find("firmwarestage")
                st.fwSeen.push({ stage: stage,
                                 panel: panel !== null && st.shown(panel) && panel.holding,
                                 text: FirmwareBackup.stage === stage && line !== null && st.shown(line) ? line.text : "(moved on)",
                                 stop: st.find("firmwarestop") !== null && st.shown(st.find("firmwarestop")),
                                 listed: st.win.devices.some((d) => panel !== null && panel.held !== null && d.id === panel.held.id) })
            })
        }
    }
    function fwStages() { return fwSeen.map((x) => x.stage).join(",") }
    function fwAt(stage) { return fwSeen.find((x) => x.stage === stage) || null }
    function studioNow() { return win.devices.find((d) => d.kind === "studio" && d.serial === st.fwStudio.serial) || null }

    // ---- helpers ------------------------------------------------------
    function say(line) { diagnostics.report(line) }
    function check(name, ok, detail) {
        if (ok) { passes++; say("SELFTEST ok   " + name) }
        else { failures++; say("SELFTEST FAIL " + name + (detail !== undefined ? "  (" + detail + ")" : "")) }
        return ok
    }
    function near(a, b) { return Math.abs(a - b) < 1e-6 }
    function findIn(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        var kids = item.children || []
        for (var i = 0; i < kids.length; i++) { var f = findIn(kids[i], name); if (f) return f }
        return null
    }
    function find(name) { return findIn(root, name) }
    // Lantern Link's video: the pretend second PC, one of its card's parts,
    // and the window with what it shows.
    function pc() { return JSON.parse(LinkHub.live_json).pcs.find((p) => p.name === "Streaming PC (pretend)") }
    function vid(part) { return findIn(root, "video:" + pc().id + ":" + part) }
    function file(part) { return findIn(root, "files:" + pc().id + ":" + part) }
    // Time for a card to settle: a press right after it changed is ignored.
    function pause(ms) { var from = 0; waitFor("(a moment)", function () { if (!from) from = Date.now(); return Date.now() - from >= ms }) }
    function videoWindow() { var w = findIn(win.contentItem, "linkvideo").windows; return w.count > 0 ? w.objectAt(0) : null }
    // The page item currently shown (one of the area's children).
    function pageItem(n) { return find("area").children[n] }
    function shown(item) {
        for (var p = item; p; p = p.parent) if (!p.visible) return false
        return item !== null
    }
    function v(key) { return DeviceHub.value(key) }
    // Contrast as WCAG counts it, for text colours on the surfaces they're
    // drawn on. Colours may be "#aarrggbb"; see-through ones are laid over `under`.
    function col(c) { return Qt.lighter(c, 1.0) }
    function over(fg, under) {
        var f = col(fg), u = col(under)
        return Qt.rgba(f.r * f.a + u.r * (1 - f.a), f.g * f.a + u.g * (1 - f.a), f.b * f.a + u.b * (1 - f.a), 1)
    }
    function lum(c) {
        var k = col(c)
        function ch(x) { return x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4) }
        return 0.2126 * ch(k.r) + 0.7152 * ch(k.g) + 0.0722 * ch(k.b)
    }
    function contrast(a, b) { var x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05) }
    // Every surface text sits on in a style.
    function surfaces(c) { return { window: c.bg, rail: c.rail, card: c.panel, inset: c.panel2, well: c.well, button: c.navOn, popup: c.popup } }
    property string pairCode: ""
    property string wrongCode: ""
    function step(name, fn) { steps.push({ name: name, fn: fn }) }
    // Wait (up to about 5 seconds) until cond() is true, then check it.
    function waitFor(name, cond, detail, most) {
        var tries = most || 70
        step(name, function () {
            var ok = false
            try { ok = cond() } catch (e) { ok = false }
            if (!ok && --tries > 0) { next--; return }
            check(name, ok, detail ? detail() : undefined)
        })
    }
    function link() { return LinkHub.state_json ? JSON.parse(LinkHub.state_json) : ({ running: false }) }
    function wait() { step("", function () {}) }
    // Something in the window for adding a channel.
    function popped(name) { return findIn(pageItem(0).adding.contentItem, name) }
    // Press a device's Update firmware button, tick I understand in the
    // consent window and press Continue.
    function fwConsentAndGo(id) {
        find("fwupdate:" + id).clicked()
        var c = find("firmware:" + id).consent
        c.understood = true
        findIn(c.contentItem, "fwconsent:continue").clicked()
    }
    // withPopups: grab the whole window, so open popups show too.
    function shot(file, withPopups) {
        step("screenshot " + file, function () {
            if (diagnostics.shot_dir === "") return
            if (withPopups) { check("screenshot " + file, diagnostics.grab_window(file)); return }
            root.grabToImage(function (r) {
                var path = diagnostics.shot_dir + "/" + file + ".png"
                check("screenshot " + file, r.saveToFile(path), path)
                tick.start()
            })
            return "wait"
        })
    }

    Timer { id: tick; interval: 70; onTriggered: st.runNext() }
    EasyChecks { id: easyChecks; st: st }
    Timer { interval: 290000; running: true; onTriggered: { st.check("finished in time", false, "the self-test took over 4 minutes and 50 seconds"); st.finish() } }

    function runNext() {
        if (next >= steps.length) { finish(); return }
        var s = steps[next++]
        var r
        try { r = s.fn() } catch (e) { check(s.name || "step", false, "error: " + e) }
        if (r !== "wait") tick.start()
    }
    function finish() {
        tick.stop()
        if (failures === 0) say("SELFTEST PASSED " + passes + " checks")
        else say("SELFTEST FAILED " + failures + " of " + (passes + failures) + " checks")
        Qt.exit(failures === 0 ? 0 : 1)
    }

    // ---- Mix and Mix Create ----------------------------------------------
    property string simMix: ""
    // The computer sleeping and waking.
    property string wakeMic: ""
    property string ownMic: ""
    property real ringWas: 0
    property int wakesBefore: 0
    property var mixBefore: ({})
    property var pagesBefore: ({})
    property real levelOther: 0
    property var mainBefore: ({})
    function deck() { return JSON.parse(MixDeck.state_json(DeviceHub.current_id)) }
    function simState() { return JSON.parse(DeviceHub.sim_mix_state(simMix)) }
    function mixIn(turn, index, value) { return DeviceHub.sim_mix_input(simMix, turn, index, value) }
    function mixTap(button) { mixIn(false, button, 1); mixIn(false, button, 0) }
    // Is a colour from the simulated screen (or a light) close to this one?
    // The screen's colours went through a JPEG.
    function closeTo(rgb, c) { c = Qt.lighter(c, 1.0); return Math.abs(rgb[0] / 255 - c.r) < 0.12 && Math.abs(rgb[1] / 255 - c.g) < 0.12 && Math.abs(rgb[2] / 255 - c.b) < 0.12 }
    function chanColor(i) { return Theme.c.chan[MixState.chans.get(i).colorSlot] }

    function mixChecks() {
        // The pretend one in demo mode, used from the page.
        step("", function () { win.page = 1; DeviceHub.select(win.devices.find((d) => d.kind === "mixcreate").id) })
        wait(); wait()
        step("a pretend Mix Create", function () {
            st.mixBefore = MixState.snapshot()
            check("a pretend one isn't called experimental", !shown(find("mixexperimental")))
            var c = MixState.chans.get(3), was = c.you
            find("mixturn:3:+").clicked()
            check("turning a knob moves its channel", near(c.you, Math.round(was * 100 + 5) / 100), was + " " + c.you)
            find("mixswitch").clicked()
            check("the mix button switches to the Stream mix", deck().stream === true)
            MixState.setLinked(3, false)
            was = c.stream
            var you = c.you
            find("mixturn:3:-").clicked()
            check("then the knob moves only the Stream mix", near(c.stream, Math.round(was * 100 - 5) / 100) && near(c.you, you), was + " " + c.stream + " " + c.you)
            find("mixswitch").clicked()
            var r = findIn(win.contentItem, "remotebridge")
            check("a shortcut switches the knobs to the Stream mix", r.act(JSON.stringify({ do: "view", how: "toggle" })) === "ok Stream mix" && deck().stream === true)
            check("asking for the Stream mix again keeps it", r.act(JSON.stringify({ do: "view", how: "stream" })) === "ok Stream mix" && deck().stream === true)
            check("and back to Your mix", r.act(JSON.stringify({ do: "view", how: "yours" })) === "ok Your mix" && deck().stream === false)
            check("the knobs' key is listed", JSON.parse(ShortcutKeys.keys_json).some((k) => k.id === "view" && k.group === "Mix Create"))
            MixState.setLinked(3, true)
            find("mixbutton:3").clicked()
            check("the button under the knob mutes the stream", c.streamMuted === !st.mixBefore.streamMuted[3])
            find("mixbutton:3").clicked()
            check("a second press unmutes it", c.streamMuted === st.mixBefore.streamMuted[3])
            find("mixpage:right").clicked()
            check("the page button shows the next four channels", JSON.stringify(deck().chans) === "[4,5,6,7]", JSON.stringify(deck().chans))
            check("there are three pages for nine channels", deck().pages === 3 && deck().page === 1)
            find("mixpage:left").clicked()
        })
        step("muting everywhere from a knob", function () {
            var c = MixState.chans.get(1)
            // The Mic starts muted for you only: "mute all" and back again
            // must not unmute that.
            check("the Mic starts muted for you", c.youMuted && !c.streamMuted)
            find("mixknob:1").pushed(true); find("mixknob:1").pushed(false)
            check("a knob press mutes the Mic everywhere", MixState.isQuiet(1, 0) && MixState.mutedIn(1, "stream") && MixState.quietText(1) === "Muted everywhere")
            check("the mixer says so", find("quiet:1").text === "Muted everywhere" && find("fader:1:stream").muted)
            find("mixknob:1").pushed(true); find("mixknob:1").pushed(false)
            check("a second press puts it back as it was", !MixState.isQuiet(1, 0) && c.youMuted && !c.streamMuted)
            MixState.pressMute(1, 0)
            MixState.toggleMute(1, "stream")
            check("unmuting one mix by hand leaves the other muted", !MixState.isQuiet(1, 0) && c.youMuted && !c.streamMuted)
            MixState.pressMute(1, 4)
            check("chat only mutes just voice chat", MixState.quiet[1] === "0010" && !MixState.mutedIn(1, "stream") && MixState.quietText(1) === "Chat muted", MixState.quiet[1])
            MixState.toggleMute(1, "stream"); MixState.pressMute(1, 4)
            check("unmuting chat while the stream is muted keeps the rest muted", !c.streamMuted && MixState.quiet[1] === "0101", MixState.quiet[1])
            // Main Out: Your mix back by itself leaves everyone else muted.
            var m = MixState.chans.get(0)
            MixState.pressMute(0, 0)
            MixState.toggleMute(0, "you")
            check("unmuting only Your mix keeps voice chat and recordings muted", !m.youMuted && m.streamMuted && MixState.quiet[0] === "0011", MixState.quiet[0])
            MixState.pressMute(0, 0); MixState.pressMute(0, 0)
            check("and Mute all, pressed twice, brings them back", !m.youMuted && MixState.quiet[0] === "0000", MixState.quiet[0])
            MixState.chans.setProperty(0, "streamMuted", false)
            MixState.quiet = st.mixBefore.quiet
        })
        step("holding a knob", function () {
            check("starts on the headset", MixState.demoListen === 0)
            find("mixknob:2").pushed(true)
            check("a held knob is watched", MixDeck.holding)
        })
        waitFor("holding a knob for half a second swaps the listening devices", function () { return MixState.demoListen === 1 })
        step("letting go", function () {
            var m = MixState.quiet[2]
            find("mixknob:2").pushed(false)
            check("letting go of a held knob doesn't mute", MixState.quiet[2] === m && !MixDeck.holding)
            check("the mixer page follows", find("listening").currentIndex === 1 && find("listening2").currentIndex === 0)
            find("swaplistening").go()
            check("the swap button swaps them back", MixState.demoListen === 0)
        })
        step("which channels are on the knobs", function () {
            const first = MixState.deck.slice(0, 2)
            find("deckdown:" + first[0]).clicked()
            check("a channel can be moved down", MixState.deck[0] === first[1] && MixState.deck[1] === first[0], JSON.stringify(MixState.deck))
            find("deckon:0").toggled(false)
            check("a channel can be taken off the knobs", MixState.deck.indexOf(0) < 0, JSON.stringify(MixState.deck))
            const was = MixState.deck, locks = MixState.deckLock
            find("deckrow").clicked()
            check("and all go back to the Mixer page's order", MixState.deckAsRow && MixState.knobs.slice(0, MixState.shown.length).join() === MixState.shown.join() && !find("deckrow").enabled, MixState.knobs)
            MixState.deck = was; MixState.deckLock = locks
        })
        // The deck hears about it at the end of the turn, all changes at once.
        step("locked channels", function () {
            check("eight channels make two pages", deck().pages === 2, deck().pages)
            find("decklock:1").clicked(); find("decklock:2").clicked(); find("decklock:3").clicked()
            check("three channels can be locked", MixState.lockedCount === 3 && !find("decklock:4").enabled)
            check("a fourth can't", MixState.setDeckLock(4, true) === false && MixState.lockedCount === 3)
        })
        step("", function () {
            check("locked channels stay on every page", deck().pages === 5, deck().pages)
            find("deckon:1").toggled(false)
            check("taking a channel off unlocks it", !MixState.deckLock[1])
            MixState.deck = st.mixBefore.deck; MixState.deckLock = st.mixBefore.deckLock
            for (var i = 0; i < 9; i++) { MixState.chans.setProperty(i, "you", st.mixBefore.you[i]); MixState.chans.setProperty(i, "stream", st.mixBefore.stream[i]) }
        })
        shot("midnight-mix-create", false)
        step("", function () { DeviceHub.demo_plug("mix") })
        step("", function () { DeviceHub.select(win.devices.find((d) => d.kind === "mix").id) })
        wait(); wait()
        step("a pretend Mix", function () {
            check("a Mix has no buttons or lights", !shown(find("mixbutton:0")) && !shown(find("mixswitch")) && !shown(find("section:knobs")))
            check("its screen shows", shown(find("mixpart:0")) && find("mixpart:0").status === Image.Ready && find("mixpart:0").sourceSize.width === 200)
        })
        shot("midnight-mix")
        step("", function () { DeviceHub.demo_unplug(DeviceHub.current_id); win.setDemo(false) })

        // A simulated Mix Create, through the whole USB path.
        step("simulated Mix Create", function () { st.simMix = DeviceHub.sim_plug("mixcreate:forgets") })
        waitFor("a Mix Create is found and stays open", function () { return win.devices.some((d) => d.serial === st.simMix && d.error === "") && simState().open },
                function () { return JSON.stringify(win.devices) })
        step("", function () { DeviceHub.select(win.devices.find((d) => d.serial === st.simMix).id) })
        waitFor("its screen shows the first four channels", function () {
            var s = simState()
            return s.on && s.shown >= 5 && [0, 1, 2, 3].every((k) => closeTo(s.bands[k], chanColor(k)))
        }, function () { return JSON.stringify(simState()) })
        step("a real one's warning", function () {
            check("it's marked experimental", shown(find("mixexperimental")))
            check("there are no pretend knobs for it", !shown(find("mixturn:0:+")))
        })
        waitFor("the buttons are lit in the channels' colours", function () {
            var l = simState().lights
            return [0, 2, 3].every((k) => closeTo(l[k], chanColor(k))) && simState().buttons === 7 && simState().brightness === 80
        }, function () { return JSON.stringify(simState()) })
        // Turns in its first moments are left out (it may have saved them up).
        step("", function () { st.levelBefore = Date.now() })
        waitFor("its first moments are over", function () { return Date.now() - st.levelBefore > 950 })
        step("", function () { st.levelBefore = MixState.chans.get(2).you; mixIn(true, 2, 6) })
        waitFor("turning its knob moves the mixer", function () { return near(MixState.chans.get(2).you, Math.round(st.levelBefore * 100 + 6) / 100) },
                function () { return st.levelBefore + " " + MixState.chans.get(2).you })
        // Main Out is on the first knob: it turns Main Out in the mix shown.
        step("", function () { st.mainBefore = MixState.snapshot(); mixIn(true, 0, 3) })
        waitFor("its first knob turns Main Out, in both mixes while they're linked", function () {
            return st.mainBefore.linked[0] && near(MixState.chans.get(0).you, Math.round(st.mainBefore.you[0] * 100 + 3) / 100) && near(MixState.chans.get(0).stream, Math.round(st.mainBefore.stream[0] * 100 + 3) / 100)
        },
                function () { return st.mainBefore.you[0] + " " + MixState.chans.get(0).you })
        step("", function () { MixState.setLinked(0, false); mixTap(0) })
        waitFor("the mix button turns it to the Stream mix", function () { return deck().stream === true })
        step("", function () { mixIn(true, 0, -2) })
        waitFor("then the knob turns Main Out in the Stream mix only", function () {
            return near(MixState.chans.get(0).stream, Math.round(st.mainBefore.stream[0] * 100 + 1) / 100) && near(MixState.chans.get(0).you, Math.round(st.mainBefore.you[0] * 100 + 3) / 100)
        }, function () { return JSON.stringify([MixState.chans.get(0).you, MixState.chans.get(0).stream]) })
        step("", function () {
            mixTap(0)
            MixState.setLinked(0, st.mainBefore.linked[0])
            MixState.chans.setProperty(0, "you", st.mainBefore.you[0]); MixState.chans.setProperty(0, "stream", st.mainBefore.stream[0])
        })
        waitFor("and back to Your mix", function () { return deck().stream === false })
        step("", function () { mixTap(12 + 2) })
        waitFor("its button mutes, and turns red", function () { return MixState.chans.get(2).streamMuted && closeTo(simState().lights[2], "#ff1018") },
                function () { return JSON.stringify(simState().lights) })
        step("", function () { mixTap(12 + 2); mixTap(2) })
        waitFor("the half-moon button turns the page on its screen", function () { return !MixState.chans.get(2).streamMuted && [0, 1, 2, 3].every((k) => closeTo(simState().bands[k], chanColor(4 + k))) },
                function () { return JSON.stringify(simState().bands) })
        step("", function () { find("knob:display.brightness").setValue(35); find("knob:buttons.brightness").setValue(20); find("toggle:buttons.follow").flip(); DeviceHub.set_value("knob1.color", 0x102030) })
        waitFor("brightness and your own light colours reach it", function () { var s = simState(); return s.brightness === 35 && s.buttons === 2 && closeTo(s.lights[0], "#102030") },
                function () { return JSON.stringify(simState()) })
        shot("midnight-mix-simulated")
        // The little lantern: switching it on shows it once.
        step("", function () { find("toggle:display.greeting").flip() })
        step("the little lantern can be switched off", function () { check("switched off, nothing greets", v("display.greeting") === 0 && !MixDeck.greeting) })
        step("", function () { find("toggle:display.greeting").flip(); st.levelBefore = Date.now() })
        waitFor("the little lantern covers the mixer on its screen", function () { return MixDeck.greeting && [0, 1, 2, 3].every((k) => closeTo(simState().bands[k], Theme.c.bg)) },
                function () { return JSON.stringify([MixDeck.greeting, simState().bands]) })
        waitFor("and fades into the mixer by itself", function () { return !MixDeck.greeting && [0, 1, 2, 3].every((k) => closeTo(simState().bands[k], chanColor(4 + k))) },
                function () { return JSON.stringify([MixDeck.greeting, simState().bands]) })
        step("", function () { check("within a few seconds, however slow the computer is", Date.now() - st.levelBefore < 4500, Date.now() - st.levelBefore) })
        step("", function () { find("toggle:display.greeting").flip(); find("toggle:display.greeting").flip() })
        waitFor("it can be seen again", function () { return MixDeck.greeting })
        step("", function () { st.levelBefore = MixState.chans.get(4).you; mixIn(true, 0, 3) })
        waitFor("a knob works while it shows, and brings the mixer at once", function () { return !MixDeck.greeting && near(MixState.chans.get(4).you, Math.round(st.levelBefore * 100 + 3) / 100) },
                function () { return st.levelBefore + " " + MixState.chans.get(4).you + " " + MixDeck.greeting })
        step("", function () { MixState.chans.setProperty(4, "you", st.mixBefore.you[4]); MixState.chans.setProperty(4, "stream", st.mixBefore.stream[4]) })
        // The computer sleeps, and the Mix Create forgets its screen.
        step("the computer sleeps", function () {
            st.wakesBefore = DeviceHub.wakes
            check("the simulated Mix Create forgets its screen and lights", DeviceHub.sim_sleep() === 1)
            var s = simState()
            check("it's dark after the sleep", !s.on && s.brightness === 0 && s.buttons === 0 && s.bands.every((b) => closeTo(b, "#000000")), JSON.stringify(s))
        })
        waitFor("after waking, its screen, lights and brightness come back by themselves", function () {
            var s = simState()
            return DeviceHub.wakes > st.wakesBefore && s.on && s.brightness === 35 && s.buttons === 2 && closeTo(s.lights[0], "#102030")
                && [0, 1, 2, 3].every((k) => closeTo(s.bands[k], chanColor(4 + k)))
        }, function () { return JSON.stringify(simState()) })
        waitFor("it's read again", function () { return !DeviceHub.scanning })
        step("after the wake", function () {
            check("nothing is said about a normal wake", DeviceHub.notice === "" && !shown(find("devicenotice")), DeviceHub.notice)
            check("the Experimental page says so, with a (?)", findIn(find("experimentalpage"), "wakenote") !== null && find("info:wake") !== null
                  && find("wakenote").text.indexOf("wakes from sleep") > 0)
            // As src/hub.rs `forgotten` does: quieter stays, the factory
            // volume or louder goes back to the profile's.
            check("its help says which headphone volumes stay", find("info:wake").text.indexOf("quieter than your profile") > 0
                  && find("info:wake").text.indexOf("factory volume, or louder") > 0, find("info:wake").text)
            check("its own settings stay as they were", near(v("display.brightness"), 35), v("display.brightness"))
        })
        step("", function () {
            check("the simulated device got no broken pictures", simState().broken === 0 && !simState().locked, JSON.stringify(simState()))
            MixState.chans.setProperty(2, "you", st.mixBefore.you[2]); MixState.chans.setProperty(2, "stream", st.mixBefore.stream[2])
            DeviceHub.reset_group("display"); DeviceHub.reset_group("knobs")
            check("the simulated Mix Create can be unplugged", DeviceHub.sim_unplug(st.simMix))
        })
        waitFor("and its screen's copy goes away", function () { return win.devices.length === 0 && MixDeck.state_json("usb:sim.1") === "{}" && !shown(find("mixpanel")) })
        // Somebody who only has a Mix: no mic of Beacn's anywhere.
        step("only a simulated Mix", function () { st.simMix = DeviceHub.sim_plug("mix") })
        waitFor("a Mix by itself is found and picked", function () { return win.devices.length === 1 && win.devices[0].error === "" && DeviceHub.current_kind === "mix" && simState().open && simState().on },
                function () { return JSON.stringify(win.devices) })
        for (let p = 0; p < 10; p++) {
            step("", function () { win.page = p })
            wait()
            step("page " + p + " with only a Mix", function () {
                check("page " + p + " opens with only a Mix", win.page === p && shown(pageItem(p)) && DeviceHub.current_kind === "mix")
                if (p === 1)
                    check("a real Mix isn't called experimental", shown(find("mixpanel")) && !shown(find("mixexperimental")))
            })
            shot("only-mix-page" + p)
            step("", function () { DeviceHub.sim_unplug(st.simMix) })
            waitFor("page " + p + " stays when the Mix is unplugged", function () { return win.devices.length === 0 && win.page === p && shown(pageItem(p)) })
            step("", function () { st.simMix = DeviceHub.sim_plug("mix") })
            waitFor("and it's back when it's plugged in again", function () { return win.devices.length === 1 && win.devices[0].error === "" && DeviceHub.current_kind === "mix" && simState().open && simState().on && simState().shown >= 1 },
                    function () { return JSON.stringify([win.devices, DeviceHub.current_kind, simState()]) })
        }
        step("", function () { st.levelBefore = Date.now() })
        waitFor("its first moments are over again", function () { return Date.now() - st.levelBefore > 950 })
        step("", function () { win.page = 1; st.levelBefore = MixState.chans.get(2).you; mixIn(true, 2, 4) })
        waitFor("its knob still turns after all that", function () { return near(MixState.chans.get(2).you, Math.round(st.levelBefore * 100 + 4) / 100) })
        // A Mix has no page buttons: keys and the window turn its pages.
        step("a Mix's pages", function () {
            var r = findIn(win.contentItem, "remotebridge")
            st.pagesBefore = MixState.snapshot()
            check("a Mix has pages too", deck().pages === 3 && deck().page === 0 && shown(find("showpage:3")) && shown(find("pagekeys")) && shown(find("pagekeysnone")), JSON.stringify([deck().page, deck().pages]))
            check("a key turns the page", r.act(JSON.stringify({ do: "page", page: 2 })) === "ok Page 2" && JSON.stringify(deck().chans) === JSON.stringify(MixState.knobs.slice(4, 8)) && MixDeck.saying, JSON.stringify(deck().chans))
            check("a page that isn't there changes nothing", r.act(JSON.stringify({ do: "page", page: 7 })).indexOf("no There's no page 7") === 0 && deck().page === 1)
        })
        shot("only-mix-second-page")
        waitFor("its screen shows the next four", function () { return [0, 1, 2, 3].every((k) => closeTo(simState().bands[k], chanColor(MixState.knobs[4 + k]))) }, function () { return JSON.stringify(simState().bands) })
        step("", function () { st.levelBefore = MixState.chans.get(MixState.knobs[5]).you; st.levelOther = MixState.chans.get(MixState.knobs[1]).you; mixIn(true, 1, -3) })
        waitFor("and its knobs turn only those", function () { return near(MixState.chans.get(MixState.knobs[5]).you, Math.round(st.levelBefore * 100 - 3) / 100) && near(MixState.chans.get(MixState.knobs[1]).you, st.levelOther) })
        waitFor("the page's name goes from its screen by itself", function () { return !MixDeck.saying })
        step("", function () {
            find("showpage:3").clicked()
            check("a number in the window turns it too", deck().page === 2)
            check("after the last comes the first", findIn(win.contentItem, "remotebridge").act(JSON.stringify({ do: "page", page: 0 })) === "ok Page 1" && deck().page === 0)
            MixState.load(JSON.stringify(st.pagesBefore))
        })
        step("", function () {
            check("and no picture was cut off", simState().broken === 0 && !simState().locked, JSON.stringify(simState()))
            MixState.chans.setProperty(2, "you", st.mixBefore.you[2]); MixState.chans.setProperty(2, "stream", st.mixBefore.stream[2])
            DeviceHub.sim_unplug(st.simMix)
        })
        waitFor("the Mix is gone again", function () { return win.devices.length === 0 })
        step("", function () { win.setDemo(true) })
        wait()
    }
    property real levelBefore: 0
    property var setupBefore: []
    property string orderNow: ""
    property string recFolder: ""

    // ---- the checks -----------------------------------------------------
    // ---- A translation, or the made-up one that marks every word --------
    // Goes through the pages and lists words still in English, and words
    // that don't fit where they are.
    property var langSeen: ({})
    function langLook(where) {
        step(where, function () {
            function look(it) {
                if (!it.visible) return
                if (it.truncated !== undefined && it.text !== undefined && it.width > 0) {
                    var text = String(it.text)
                    if (/[A-Za-z]{3}/.test(text) && text.indexOf("\u27e6") < 0 && !st.langSeen["e" + text]) { st.langSeen["e" + text] = 1; say("LANG english  " + where + ": " + text) }
                    if (it.truncated && !st.langSeen["t" + text]) { st.langSeen["t" + text] = 1; say("LANG cut  " + where + ": " + text) }
                }
                for (var i = 0; i < it.children.length; i++) look(it.children[i])
            }
            look(root)
        })
    }
    function langSteps() {
        var pages = ["mixer", "devices", "channel", "mic", "headphones", "routing", "settings", "link"]
        pages.forEach(function (name, i) {
            step("", function () { win.showView(true); win.page = i })
            wait(); wait()
            langLook(name)
            shot("lang-" + name)
        })
        for (var e = 0; e < 4; e++) (function (p) {
            step("", function () { win.showView(false); win.easyPage = p })
            wait(); wait()
            langLook("simple " + p); shot("lang-simple-" + p)
        })(e)
        step("", function () { win.showView(true); win.page = 0 })
        wait(); langLook("mixer routing")
        step("", function () { win.page = 3; pageItem(3).tab = 1 })
        wait(); langLook("mic lighting")
        step("", function () { win.page = 6; find("makereport").clicked(); find("showtour").clicked() })
        wait(); langLook("tour")
        step("the translation is in use", function () { check("the translation is in use", find("tour:title").text.indexOf("\u27e6") === 0, find("tour:title").text) })
    }

    // Ending Lantern Audio while another PC's video is open here: tests/
    // window.rs looks that the program is really gone. `how` is "close" (the
    // window's X) or "quit" (the tray's Quit).
    function endingSteps(how) {
        // (The question is pressed on the pretend desktop, tests/message_check.py.)
        step("", function () { win.setDemo(false); diagnostics.ask("Stream PC wants to send you \"b.jpg\"", "Yes or <i>no</i>?"); LinkHub.live_start(); LinkHub.live_test_partner(true) })
        waitFor("the other PC is found", function () { LinkHub.live_refresh(); return pc() !== undefined })
        step("", function () { st.pairCode = LinkHub.live_test_partner_asks() })
        waitFor("it asks to pair", function () { LinkHub.live_refresh(); return pc().state === "waiting" })
        step("", function () { LinkHub.live_enter_code(pc().id, st.pairCode) })
        waitFor("the two pair", function () { LinkHub.live_refresh(); return pc().state === "paired" && pc().here && pc().video.can === true }, function () { return LinkHub.live_json })
        step("", function () { LinkHub.live_set_way(pc().id, "both"); LinkHub.live_test_partner_video("window") })
        waitFor("it shows a window", function () { LinkHub.live_refresh(); return pc().video.offered === "window" }, function () { return LinkHub.live_json })
        step("", function () { LinkHub.live_video_watch(pc().id, true) })
        waitFor("its picture is open here", function () { LinkHub.live_refresh(); return videoWindow() !== null && videoWindow().visible && videoWindow().pictureW > 0 }, function () { return LinkHub.live_json }, 100)
        step("", function () {
            // How it arrives is looked at by tests/message_check.py.
            say("SELFTEST PAGE " + (win.simple ? "simple " + win.easyPage : win.page))
            diagnostics.ask("Stream PC wants to send you \"c.jpg\"", "Yes?")
            diagnostics.tell("Stream PC wants to send you \"a photo & more.jpg\"", "In \"Tom & <b>Jerry</b>\".")
            settings.close_action = "quit"
            say("SELFTEST ENDING " + how)
            if (how === "close") win.close(); else win.quitApp()
            return "wait"
        })
    }

    function start() {
        // A new person has four channels. The rest of the checks need all nine.
        step("a new person starts small", function () {
            check("a new person's mixer has four channels", MixState.shown.join() === "0,6,1,5" && MixState.knobs.join() === "0,6,1,5", MixState.shown + " / " + MixState.knobs)
            check("and room for more", MixState.spare === 5)
            // Off for the rest, which adds channels and moves apps by hand.
            check("new apps are sorted from the start", SoundHub.sort_apps); SoundHub.set_sort_apps_by_user(false)
            MixState.gone = MixState.gone.map((g, i) => g && i !== 3); MixState.hidden = MixState.hidden.map((h, i) => i === 3)
            check("a hidden one isn't in the row but still there", MixState.shown.length === 4 && MixState.here.indexOf(3) > 0 && MixState.places.some((p) => p.i === 3) && !shown(find("strip:3")), MixState.shown)
            check("what's saved says so", MixState.snapshot().hidden[3] === true)
            { const was = MixState.deck.slice(), row = MixState.order.slice()
              MixState.deck = MixState.shown.concat([3]); MixState.placeChannel(5, 1); check("the knobs go along with one hidden", MixState.knobs.filter((c) => c !== 3).join() === MixState.shown.join(), MixState.knobs + " " + MixState.shown)
              MixState.order = row; MixState.deck = was }
            MixState.keepBasics(); check("the basic ones leave it alone", MixState.hidden[3] && !MixState.gone[3])
            MixState.show(3); check("and it can be shown", MixState.shown.indexOf(3) > 0, MixState.shown)
            MixState.gone = MixState.gone.map(() => false)
            MixState.order = [0, 6, 1, 2, 3, 4, 5, 7, 8]
            MixState.deck = [0, 1, 2, 3, 4, 5, 6, 7, 8]
        })
        wait()
        if (diagnostics.ending !== "") { steps = []; endingSteps(diagnostics.ending); tick.start(); return }
        if (diagnostics.simple_check) { easyChecks.add(); tick.start(); return }
        // Everything below is about the Advanced view.
        if (diagnostics.lang_check) { langSteps(); tick.start(); return }
        // Starting point
        step("starts with pretend devices", function () {
            var d = win.devices
            check("starts in demo mode with three pretend devices", d.length === 3 && settings.demo, JSON.stringify(d.map((x) => x.kind)))
            check("every pretend device is marked as pretend", d.every((x) => x.demo === true))
            check("a Mic is picked first", DeviceHub.current_kind === "mic", DeviceHub.current_kind)
            check("a new person starts in Simple, on Sound, in the Lantern style", win.simple && win.easyPage === 0 && Theme.name === "lantern" && shown(find("easysoundpage")))
            win.showView(true)
            check("Advanced starts on the Mixer", win.page === 0 && shown(pageItem(0)) && !shown(find("easysoundpage")))
            Theme.name = "midnight"
            check("window is showing", win.visible)
        })
        step("the tray's mute", function () {
            var was = DeviceHub.real_mic_mute, m = JSON.stringify(MixState.snapshot())
            check("the tray offers to mute the mic", win.trayMicText === "Mute my mic" && !win.trayMicMuted, win.trayMicText)
            win.trayMuteMic(); check("and to unmute it", win.trayMicText === "Unmute my mic" && win.trayMicMuted && win.trayTip !== "")
            win.trayMuteMic(); check("and back, all as before", win.trayMicText === "Mute my mic" && DeviceHub.real_mic_mute === was && JSON.stringify(MixState.snapshot()) === m)
        })

        // Text is easy to read in every style: 4.5:1 or more on every surface.
        step("text contrast", function () {
            for (var i = 0; i < Theme.order.length; i++) {
                var name = Theme.order[i], c = Theme.styles[name], surf = st.surfaces(c)
                for (var role of ["text", "dim", "faint", "accent", "accent2", "danger"]) {
                    var worst = 99, where = ""
                    for (var k in surf) { var r = st.contrast(c[role], surf[k]); if (r < worst) { worst = r; where = k } }
                    check(name + ": " + role + " text reaches 4.5:1 everywhere", worst >= 4.5, worst.toFixed(2) + " on " + where)
                }
                check(name + ": text on an accent button reaches 4.5:1", st.contrast(c.onAccent, c.accent) >= 4.5)
            }
        })

        // Every page in every style, with screenshots
        for (var s = 0; s < Theme.order.length; s++) {
            (function (style) {
                for (var p = 0; p < 8; p++) {
                    (function (pg) {
                        step("", function () { Theme.name = style; win.page = pg })
                        wait(); wait()
                        step("page " + st.pageNames[pg] + " in " + style, function () {
                            var it = st.pageItem(pg)
                            check(style + ": " + st.pageNames[pg] + " page shows", it.visible && it.width > 500 && it.height > 300,
                                  it.width + "x" + it.height)
                        })
                        shot(style + "-" + st.pageNames[pg])
                        if (pg === 3) {
                            step("", function () { st.pageItem(3).tab = 1 })
                            wait(); wait()
                            step("lighting tab in " + style, function () {
                                check(style + ": light ring preview shows", shown(find("lightring")))
                                // A longer title mustn't be cut.
                                var cut = ["light.brightness", "light.speed", "light.meter_sensitivity", "light.sleep_brightness"]
                                    .filter(function (k) { return findIn(find("knob:" + k), "knobtitle").truncated })
                                check(style + ": light knob titles fit", cut.length === 0, cut.join(", "))
                                var kn = find("knob:light.meter_sensitivity")
                                check(style + ": the light knobs stay inside the page", kn.mapToItem(st.pageItem(3), kn.width, 0).x <= st.pageItem(3).width,
                                      kn.mapToItem(st.pageItem(3), kn.width, 0).x + " / " + st.pageItem(3).width)
                            })
                            shot(style + "-mic-lighting")
                            step("", function () { st.pageItem(3).tab = 0 })
                        }
                        if (pg === 1) {
                            step("", function () { DeviceHub.select(st.win.devices.find((d) => d.kind === "mixcreate").id) })
                            wait(); wait()
                            step("mix settings in " + style, function () { check(style + ": Mix Create settings show on Devices", shown(find("mixscreen")) && shown(find("knob:display.brightness")) && shown(find("swatches:buttons.color")))
                                                                                     st.pageItem(1).contentY = 270 })
                            shot(style + "-devices-mix")
                            step("", function () { st.pageItem(1).contentY = 0 })
                        }
                    })(p)
                }
            })(Theme.order[s])
        }
        step("styles are saved", function () {
            Theme.name = "ember"
        })
        wait()
        step("", function () {
            var saved = diagnostics.saved_settings()
            check("picked style is saved to the settings file", saved.indexOf("\"ember\"") >= 0, saved)
            Theme.name = "midnight"
        })

        // Mixer: linked and unlinked faders
        step("", function () { win.page = 0 })
        wait()
        step("mixer faders", function () {
            var i = 3, c = MixState.chans.get(i)
            check("Music starts linked", c.linked)
            find("fader:3:you").moved(0.5)
            check("moving a linked fader moves its partner by the same amount", near(c.you, 0.5) && near(c.stream, 0.5), c.you + " " + c.stream)
            MixState.setLinked(i, false)
            find("fader:3:you").moved(0.2)
            check("an unlinked fader moves on its own", near(c.you, 0.2) && near(c.stream, 0.5), c.you + " " + c.stream)
            MixState.setLinked(i, true)
            find("fader:3:stream").moved(1.0)
            check("linked faders never go past the top or bottom", c.you <= 1 && c.you >= 0 && near(c.stream, 1), c.you + " " + c.stream)
            find("fader:3:you").moved(-4)
            check("a fader can't go below zero", near(c.you, 0) && c.stream >= 0, c.you + " " + c.stream)
            var m = c.youMuted
            find("fader:3:you").muteToggled()
            check("mute button toggles", c.youMuted === !m)
            find("fader:3:you").muteToggled()
        })

        // Channel page: open from the mixer, rename, colour
        step("open a channel from the mixer", function () {
            find("strip:4").open()
            check("the chevron opens that channel on the Channel page", win.page === 2 && MixState.selected === 4, win.page + " " + MixState.selected)
        })
        step("", function () { win.page = 0 })
        wait()
        step("the Mic's strip leads to its knobs", function () {
            check("only the Mic's strip has the button", shown(findIn(find("strip:1"), "micknobs")) && !shown(findIn(find("strip:2"), "micknobs")))
            findIn(find("strip:1"), "micknobs").clicked()
            check("it opens the Mic page's Voice tab", win.page === 3 && st.pageItem(3).tab === 0, win.page)
        })
        wait()
        step("a knob's number box", function () {
            var k = find("knob:mic.gain")
            var had = k.value
            k.setValue(10)
            k.openTyping()
            st.knobHad = had
        })
        wait(); wait()
        step("", function () { diagnostics.grab_window("midnight-knob-typing") })
        wait()
        step("", function () {
            var k = find("knob:mic.gain")
            check("the box opens with the knob's number in it", k.typingOpen && k.typingText === k.text(10), k.typingText)
            diagnostics.key(Qt.Key_1); diagnostics.key(Qt.Key_5); diagnostics.key(Qt.Key_Return)
            check("typing a number and Enter sets it", near(k.value, 15), k.value)
            k.setValue(st.knobHad)
            win.page = 2
        })
        wait()
        wait()
        step("rename a channel", function () {
            var got = MixState.rename(4, "  Browser games  ")
            check("renaming trims spaces", got === "Browser games", got)
            check("the Channel page shows the new name", find("channelname").text === "Browser games", find("channelname").text)
            check("an empty name is refused", MixState.rename(4, "   ") === "Browser games")
            check("a name over 24 letters is refused", MixState.rename(4, "x".repeat(25)) === "Browser games")
            check("a name with a line break or tab is refused", MixState.rename(4, "Two\nlines") === "Browser games" && MixState.rename(4, "a\tb") === "Browser games")
            MixState.chans.setProperty(4, "colorSlot", 6)
            check("colour choice is kept", MixState.chans.get(4).colorSlot === 6)
            find("chfader:you").moved(0.3)
            check("the Channel page's faders change the same channel as the mixer", near(MixState.chans.get(4).you, 0.3))
            MixState.rename(4, "Browser")
        })
        step("a channel's extras", function () {
            MixState.selected = 2
            var fx = MixState.fx
            check("extras start off", fx.limit === false && fx.ch.every((c) => !c.gate && !c.duck && !c.clean && c.eq.every((g) => g === 0)) && MixState.eqPresetOf(2) === 0)
            var b = find("fx:band0")
            b.setValue(50)
            check("an EQ band stops at +6 dB", MixState.fx.ch[2].eq[0] === 6 && b.shows === "+6.0 dB", b.shows)
            check("and only its own channel changes", MixState.fx.ch[3].eq[0] === 0 && MixState.eqPresetOf(2) < 0)
            b.nudge(-1)
            check("half a dB at a time", MixState.fx.ch[2].eq[0] === 5.5)
            find("fx:preset").activated(2)
            check("a ready-made EQ goes on", MixState.eqPresetOf(2) === 2 && MixState.fx.ch[2].eq[3] === 4)
            find("fx:gate").flip(); find("fx:duck").flip(); find("fx:clean").flip()
            check("background noise comes out of only this channel", MixState.fx.ch[2].clean && !MixState.fx.ch[3].clean)
            // As the helper does (src/clean.rs, src/fx.rs): every extra's way
            // stays until the sound devices are off, noise removal's own
            // part only until the helper starts again with Lantern Audio.
            var eh = find("info:extras").text, ch = find("info:clean").text
            check("the panel's help says which delay goes when", eh.indexOf("until the sound devices are turned off in Settings") > 0
                  && eh.indexOf("Removing background noise adds a little more delay of its own, and that part goes sooner, when Lantern Audio opens again") > 0, eh)
            check("and noise removal's help says the same of its own part", ch.indexOf("a little later than the other extras do") > 0
                  && ch.indexOf("That extra bit stays after you turn it off, until Lantern Audio opens again") > 0, ch)
            check("surround starts off", !MixState.surround && !find("fx:surround").checked && !shown(find("fx:restart")))
            find("fx:gateAt").setValue(-52); find("fx:duckBy").setValue(100)
            check("the gate and the dip are kept, within limits", MixState.fx.ch[2].gate && MixState.fx.ch[2].duck && MixState.fx.ch[2].gateAt === -52 && MixState.fx.ch[2].duckBy === 30)
        })
        wait()
        step("", function () { var p = find("channelextras").parent.parent; p.contentY = Math.max(0, p.contentHeight - p.height) })
        shot("midnight-channel-extras")
        step("the stream's limiter", function () {
            MixState.selected = 0
            find("fx:limit").flip()
            check("Main Out has the stream's limiter", shown(find("fx:limit")) && !shown(find("fx:gate")) && MixState.fx.limit)
        })
        wait()
        step("", function () {
            MixState.selected = 1
            check("the mic's extras stay on the Mic page", !shown(find("fx:limit")) && !shown(find("fx:gate")))
            var p = find("channelextras").parent.parent
            p.contentY = 0
        })
        // Typing a name, then picking another channel (the project owner's screen recording,
        // Dec 15 2026): the name stays with the channel it was typed for.
        step("rename by typing, then press Enter", function () {
            var f = find("channelname")
            MixState.selected = 0
            f.forceActiveFocus(); f.selectAll(); f.remove(0, f.length); f.insert(0, "test")
            f.editingFinished()
            check("a typed name is saved", MixState.chans.get(0).name === "test", MixState.chans.get(0).name)
        })
        wait()
        step("pick another channel after renaming", function () {
            var f = find("channelname")
            MixState.selected = 1
        })
        wait()
        step("", function () {
            var f = find("channelname")
            check("the name box shows the newly picked channel", f.text === MixState.chans.get(1).name, f.text)
            f.editingFinished()
            check("leaving the name box doesn't rename the next channel", MixState.chans.get(1).name === "Mic", MixState.chans.get(1).name)
            f.forceActiveFocus(); f.selectAll(); f.remove(0, f.length); f.insert(0, "Vocals")
            MixState.selected = 2
        })
        wait()
        step("", function () {
            var f = find("channelname")
            check("switching channels while typing saves the name to the old channel", MixState.chans.get(1).name === "Vocals", MixState.chans.get(1).name)
            check("and leaves the new channel's name alone", MixState.chans.get(2).name === "Chat" && f.text === "Chat", f.text)
            f.editingFinished()
            check("Chat keeps its name after leaving the box", MixState.chans.get(2).name === "Chat", MixState.chans.get(2).name)
            f.focus = false
            MixState.rename(0, "Main Out"); MixState.rename(1, "Mic"); MixState.selected = 4
        })
        wait()

        // Dials and sliders take the mouse, not the page (project owner, Dec 15 2026:
        // "trying to move a dial scrolls the whole page"). Real mouse input.
        step("", function () { st.sizeBefore = [win.width, win.height]; win.page = 3; st.pageItem(3).tab = 0; win.width = 1000; win.height = 600 })
        wait(); wait()
        step("dials turn instead of scrolling the page", function () {
            var k = findIn(st.pageItem(3), "knob:mic.gain")
            var fl = k; while (fl && fl.contentY === undefined) fl = fl.parent
            check("the Mic page scrolls in a small window", fl && fl.contentHeight > fl.height)
            fl.contentY = 0
            var p = k.mapToItem(null, k.width / 2, 16 + k.size / 2)
            var v = k.value
            check("a mouse drag reaches the window", diagnostics.drag(p.x, p.y, p.x, p.y - 90, 12))
            check("dragging a dial up turns it up", k.value > v, v + " -> " + k.value)
            check("dragging a dial doesn't scroll the page", fl.contentY === 0, fl.contentY)
            // Only the distance counts, wherever on the dial the drag starts
            // (project owner, Dec 25 2026: "linked to the cursor location on
            // the dial"): right is more too, and so is up from its right edge.
            k.setValue(8)
            diagnostics.drag(p.x, p.y, p.x + 40, p.y, 8)
            check("dragging a dial right turns it up", k.value > 8, k.value)
            k.setValue(8)
            diagnostics.drag(p.x + k.size / 2 - 4, p.y, p.x + k.size / 2 - 4, p.y - 40, 8)
            check("up is more from the dial's right edge too", k.value > 8, k.value)
            k.setValue(16)
            diagnostics.drag(p.x, p.y, p.x, p.y - 40, 8)
            var held = k.value
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
            check("letting go and clicking again changes nothing", k.value === held && held > 16, held + " -> " + k.value)
            k.setValue(10)
            var more = findIn(k, "knobmore"), less = findIn(k, "knobless")
            var mp = more.mapToItem(null, 10, 10), lp = less.mapToItem(null, 10, 10)
            diagnostics.drag(mp.x, mp.y, mp.x, mp.y, 1)
            check("the plus button is one step more", near(k.value, 10 + k.spec.step), k.value)
            diagnostics.drag(lp.x, lp.y, lp.x, lp.y, 1)
            diagnostics.drag(lp.x, lp.y, lp.x, lp.y, 1)
            check("the minus button is one step less", near(k.value, 10 - k.spec.step), k.value)
            check("a typed number is used", k.typeValue(" 14 dB") && near(k.value, 14), k.value)
            check("a comma works as a point", near(k.typed("2,5"), 2.5) && near(k.typed("-28"), -28) && near(k.typed("\u22123.5 dB"), -3.5))
            check("a typed number stays inside the range", k.typeValue("400") && near(k.value, k.spec.max), k.value)
            check("words are not a number", !k.typeValue("loud") && near(k.value, k.spec.max), k.value)
            k.setValue(12)
            v = k.value
            diagnostics.wheel(p.x, p.y, -120)
            check("the mouse wheel on a dial turns it", k.value < v, v + " -> " + k.value)
            check("the mouse wheel on a dial doesn't scroll the page", fl.contentY === 0, fl.contentY)
            k.setValue(k.spec["default"])
            var e = fl.mapToItem(null, 6, fl.height - 6)
            for (var i = 0; i < 3; i++) diagnostics.wheel(e.x, e.y, -120)
        })
        wait(); wait(); wait(); wait()
        step("", function () {
            var fl = findIn(st.pageItem(3), "knob:mic.gain"); while (fl && fl.contentY === undefined) fl = fl.parent
            check("the mouse wheel elsewhere still scrolls the page", fl.contentY > 0, fl.contentY)
            fl.contentY = 0
            // Keyboard focus far down the page scrolls it into sight.
            var far = findIn(st.pageItem(3), "knob:gate.threshold")
            check("a control far down starts out of sight", far.mapToItem(fl, 0, 0).y > fl.height, far.mapToItem(fl, 0, 0).y)
            // The drag and wheel steps above used the real mouse. On a slow
            // run the page can still count this as just after a click and not
            // scroll (it fails now and then on main too), so start afresh.
            win.pointerAt = 0
            win.lastShown = null
            far.forceActiveFocus(Qt.TabFocusReason)
            // Wide ranges: Home goes to the bottom; a level in dB never jumps
            // up more than 3 dB on one key, so End can't blast the sound.
            diagnostics.key(Qt.Key_Home)
            check("Home turns a dial all the way down", far.value === far.spec.min, far.value)
            diagnostics.key(Qt.Key_End)
            check("End raises a dB level by 3 dB at most", far.value > far.spec.min && far.value <= far.spec.min + 3 + 1e-6, far.value)
            diagnostics.key(Qt.Key_PageUp)
            check("Page Up raises it 3 dB more", Math.abs(far.value - (far.spec.min + 6)) <= far.spec.step + 1e-6, far.value)
            diagnostics.key(Qt.Key_PageDown)
            check("Page Down lowers it a tenth of the range", Math.abs(far.value - Math.max(far.spec.min, far.spec.min + 6 - far.span / 10)) <= far.spec.step + 1e-6, far.value)
            far.setValue(far.spec["default"])
            // Added bass is loudness too, though it has no unit.
            var bass = findIn(st.pageItem(3), "knob:bass.amount")
            if (bass && bass.enabledHere) {
                bass.forceActiveFocus(Qt.TabFocusReason)
                diagnostics.key(Qt.Key_Home)
                diagnostics.key(Qt.Key_End)
                check("End adds only a little bass, not all of it", bass.value > bass.spec.min && bass.value <= bass.spec.min + bass.span / 10 + 1e-6, bass.value)
                bass.setValue(bass.spec["default"])
                bass.focus = false
            }
            far.forceActiveFocus(Qt.TabFocusReason)
        })
        wait()
        step("keyboard focus scrolls into sight", function () {
            var far = findIn(st.pageItem(3), "knob:gate.threshold")
            var fl = far; while (fl && fl.contentY === undefined) fl = fl.parent
            var y = far.mapToItem(fl, 0, 0).y
            check("Tab to a control out of sight scrolls the page to it", y >= 0 && y + far.height <= fl.height, y)
            far.focus = false
            // A dial only half in sight, clicked with the real mouse: it takes
            // focus, but the page mustn't scroll under the pointer.
            var k = findIn(st.pageItem(3), "knob:compressor.threshold")
            fl.contentY = Math.max(0, k.mapToItem(fl.contentItem, 0, 0).y + 16 + k.size / 2 + 10 - fl.height)
            st.scrollBefore = fl.contentY
            var p = k.mapToItem(null, k.width / 2, 16 + k.size / 2)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
        })
        wait(); wait()
        step("", function () {
            var k = findIn(st.pageItem(3), "knob:compressor.threshold")
            var fl = k; while (fl && fl.contentY === undefined) fl = fl.parent
            check("a click on a half-hidden dial gives it focus", k.activeFocus)
            check("and doesn't scroll the page under the pointer", fl.contentY === st.scrollBefore, st.scrollBefore + " -> " + fl.contentY)
            k.focus = false
            fl.contentY = 0
            // A (?) pinned open with Space, then another page: the bubble
            // mustn't stay over that page.
            var i = find("info:mic")
            i.forceActiveFocus(Qt.TabFocusReason)
            i.toggle()
            check("a (?) can be pinned open", i.bubbleOpen && i.pinned)
            i.focus = false
            check("a pinned bubble stays open when focus moves on", i.bubbleOpen)
            win.page = 4
        })
        wait()
        step("", function () {
            var i = find("info:mic")
            check("a pinned bubble closes when its page is hidden", !i.bubbleOpen && !i.pinned, i.bubbleOpen + " " + i.pinned)
            win.page = 3
        })
        wait(); wait()
        step("", function () {
            var i = find("info:mic")
            var p = i.mapToItem(null, i.width / 2, i.height / 2)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
        })
        wait()
        step("", function () {
            var i = find("info:mic")
            var fl = i; while (fl && fl.contentY === undefined) fl = fl.parent
            check("a click opens the bubble again", i.bubbleOpen)
            // Scroll the (?) out of sight: the bubble mustn't stay pinned at
            // the window's top, over the title bar.
            fl.contentY = Math.min(fl.contentHeight - fl.height, i.mapToItem(fl.contentItem, 0, 0).y + 60)
            check("scrolling its (?) out of sight closes the bubble", !i.bubbleOpen && !i.pinned, fl.contentY + " " + i.bubbleOpen)
            fl.contentY = 0
        })
        step("", function () { win.width = st.sizeBefore[0]; win.height = st.sizeBefore[1] })
        wait()

        // Routing shared between Who hears what and the mixer
        step("", function () { win.page = 5 })
        wait()
        step("routing", function () {
            var before = MixState.routed(2, 3)
            var cell = findIn(st.pageItem(5), "route:2:3")
            cell.flip()
            check("ticking a box on Who hears what changes the route", MixState.routed(2, 3) === !before)
            var mixCell = findIn(find("mixerrouting"), "route:2:3")
            check("the mixer's routing grid shows the same tick", mixCell.active === !before)
            mixCell.flip()
            check("unticking under the mixer shows on Who hears what", cell.active === before)
            var map = find("whohears")
            check("Who hears what opens as a map", shown(find("whomap")) && !shown(find("whoboxes")))
            find("whochan:3").go()
            check("pressing a channel picks it", map.chan === 3 && find("whochan:3").Accessible.checked && !find("whochan:5").Accessible.checked)
            var had = MixState.routed(2, 3), voice = find("who:2")
            voice.flip()
            check("pressing who should hear it switches just that", MixState.routed(2, 3) === !had && voice.on === !had && cell.active === !had)
            voice.Keys.spacePressed(null)
            check("Space on it switches it back", MixState.routed(2, 3) === had && voice.Accessible.checked === had)
            check("a channel says who hears it", find("whochan:3").Accessible.description.indexOf(MixState.whoNames[0]) > 0, find("whochan:3").Accessible.description)
            find("whoview:1").go()
            check("the tick boxes show, and that's remembered", shown(find("whoboxes")) && !shown(find("whomap")) && win.saved.who_boxes)
            find("whoview:0").go()
            check("and the map again", shown(find("whomap")) && !win.saved.who_boxes)
            MixState.setGone(8, true)
            check("a channel taken away isn't on the map", map.shownChans.length === 7 && !find("whochan:8"))
            MixState.setGone(8, false)
            MixState.setRouted(0, 0, true)
            check("Main Out can't be routed into a mix", MixState.routes.get(0).on.length === 8)
            win.page = 0
        })
        wait(); wait()
        // Sound devices (stage 5), with a pretend PipeWire: the switch in
        // Settings, the restart prompt, the listening device, apps, routing,
        // renames, default outputs, and turning it all off again.
        step("", function () { win.setDemo(false); win.page = 0 })
        waitFor("sound devices start off, with no file written", function () {
            return SoundHub.state === "off" && !SoundHub.enabled && SoundHub.saved_config() === ""
        }, function () { return SoundHub.state + " " + SoundHub.enabled })
        step("the mixer says the channels are off", function () {
            check("the mixer says the channels aren't switched on, with a button", shown(find("channelsoff")) && shown(find("channelsoff:on")) && !shown(find("channelsoff:restart")))
        })
        shot("midnight-mixer-channels-off")
        step("", function () { find("channelsoff:on").clicked() })
        waitFor("that button switches them on and offers the restart", function () { return SoundHub.enabled && SoundHub.saved_config() !== "" && shown(find("channelsoff:restart")) && !shown(find("channelsoff:on")) }, function () { return SoundHub.state })
        step("", function () { SoundHub.set_enabled_by_user(false); win.page = 6 })
        waitFor("and off again", function () { return SoundHub.state === "off" && SoundHub.saved_config() === "" }, function () { return SoundHub.state })
        // The question at the first start, all the way there and back.
        step("the first start's question", function () {
            check("it isn't asked in the self-test by itself", !shown(find("soundoffer")))
            find("soundoffer").testing = true
            check("it asks first, and changes nothing yet", shown(find("soundoffer:yes")) && shown(find("soundoffer:later")) && !shown(find("soundoffer:undo")) && !SoundHub.enabled)
        })
        shot("midnight-sound-offer")
        step("", function () {
            st.confBefore = SoundHub.default_output()
            find("soundoffer:yes").clicked()
        })
        waitFor("yes sets it all up and asks about the notes", function () { return SoundHub.state === "on" && shown(find("soundoffer:heard")) && SoundHub.default_output() === "lantern_audio.channel.system" },
                function () { return SoundHub.state + " " + find("soundoffer").stage + " " + SoundHub.default_output() })
        step("", function () { find("soundoffer:undo").clicked() })
        waitFor("one button puts it all back", function () { return SoundHub.state === "off" && SoundHub.saved_config() === "" && !shown(find("soundoffer")) && SoundHub.default_output() === st.confBefore },
                function () { return SoundHub.state + " " + SoundHub.default_output() + " / " + st.confBefore })
        step("sound devices switch", function () {
            check("Settings shows the sound devices switch", shown(find("soundswitch")))
            check("no restart is asked for while nothing changed", !shown(find("soundrestart")))
            check("the default output choice stays hidden until sound devices are on", !shown(find("defaultoutputs")))
            find("soundswitch").flip()
            var conf = SoundHub.saved_config()
            check("turning sound devices on writes the device file", SoundHub.enabled && conf.indexOf("lantern_audio.channel.chat") >= 0, conf.length)
            check("the device file says how to remove it", conf.indexOf("to my sound settings\" off") >= 0)
            check("the file uses the Beacn mic for the Mic channel", conf.indexOf("alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback") >= 0)
        })
        waitFor("a restart is offered before the channels appear", function () { return SoundHub.state === "restart" && shown(find("soundrestart")) },
                function () { return SoundHub.state })
        step("", function () { var sp = st.pageItem(6); sp.contentY = Math.max(0, find("soundswitch").mapToItem(sp.contentItem, 0, 0).y - 140) })
        shot("midnight-settings-sound-restart")
        step("", function () { st.pageItem(6).contentY = 0 })
        step("restart sound", function () { find("soundrestart:now").clicked() })
        waitFor("after the restart the channels are there", function () { return SoundHub.state === "on" && !shown(find("soundrestart")) },
                function () { return SoundHub.state + " " + SoundHub.problem })
        step("sound devices on", function () {
            check("no problem is shown", SoundHub.problem === "" && !shown(find("soundproblem")), SoundHub.problem)
            check("the default output choice shows once sound devices are on", shown(find("defaultoutputs")))
            check("your mix plays where the sound played before", SoundHub.listen_on === "alsa_output.pci-0000_00_1f.3.analog-stereo", SoundHub.listen_on)
            var outs = JSON.parse(SoundHub.outputs_json).map((o) => o.label)
            check("the listening device list holds only real outputs", outs.length === 2 && outs.indexOf("Speakers") >= 0 && outs.indexOf("Beacn Studio headphones") >= 0, outs.join(", "))
        })
        // (Chat's extras and the limiter were turned on earlier.)
        waitFor("the channels' extras start working", function () { return SoundHub.extras === "chat,stream" }, function () { return SoundHub.extras })
        step("", function () { MixState.fx = MixState.plainFx() })
        waitFor("and none is at work once they're turned off", function () { return SoundHub.extras === "" }, function () { return SoundHub.extras })
        step("the mixer's mic unplugged", function () {
            var g = find("micgone")
            check("nothing is said while the mixer's mic is there", !g.visible && !SoundHub.mic_gone)
            g.demo = false
            SoundHub.mic_gone = true
            check("with only another mic left, it says nobody hears you", shown(find("micgone:text")) && find("micgone:use").text.indexOf("Beacn Studio mic") > 0, find("micgone:use").text)
        })
        shot("midnight-mic-gone")
        step("", function () {
            SoundHub.mic_gone = false
            SoundHub.mic_left_muted = true
            check("a mic left muted can be unmuted there", shown(find("micgone:text")) && find("micgone:use").text === "Unmute it", find("micgone:use").text)
            SoundHub.mic_left_muted = false
            SoundHub.mic_gone = true
            find("micgone:use").clicked()
            check("the other one is used only when picked", !SoundHub.mic_gone && SoundHub.mic_from.indexOf("Beacn_Studio") > 0 && !find("micgone").visible, SoundHub.mic_from)
            find("micgone").demo = true
        })
        // Any other mic (here a capture card) can be the mixer's.
        step("another mic", function () {
            st.beacnMic = SoundHub.mic_from
            st.device = DeviceHub.current_id
            check("the computer's other mics can be picked, Beacn's come first", MixState.mics.length === 2 && MixState.mics[0].other !== true && MixState.otherMics.length === 1, SoundHub.mics_json)
            check("nobody picked one yet", !MixState.otherPicked && !win.devices.some((d) => d.kind === "other") && DeviceHub.other_voice() === "")
            MixState.pickMic(MixState.otherMics[0].name)
            var d = win.devices.find((d) => d.kind === "other")
            check("once picked it's a device with its own name", SoundHub.mic_from.indexOf("Capture_Card") > 0 && !!d && d.title === "Capture card" && DeviceHub.current_id === d.id, JSON.stringify(d || null))
            check("and has no serial number to show", !!d && SoundHub.mic_from.indexOf(d.serial) < 0)
            check("its level is its own", MixState.micIsMine(DeviceHub.current_serial()))
            DeviceHub.set_value("mic.gain", 6)
        })
        step("", function () { st.pageWas = win.page; win.page = 3 })
        wait()
        step("its Mic page", function () {
            check("the Mic page is about it, without lights", shown(find("mictab:0")) && find("mictab:1") === null && !shown(find("section:nodriver")) && !shown(find("knob:headphones.monitor")) && shown(find("knob:mic.gain")))
        })
        shot("midnight-other-mic")
        step("", function () { win.page = 1 })
        wait()
        shot("midnight-other-mic-devices")
        step("", function () { win.page = st.pageWas })
        waitFor("the computer does its voice work", function () { return SoundHub.extras === "mic" && SoundHub.mic_heard === "lantern_audio.fx.mic" }, function () { return SoundHub.extras + " " + SoundHub.mic_heard })
        step("", function () { check("\"None\" isn't offered while a Beacn mic would take over", !MixState.canLetGo); MixState.pickMic("") })
        step("letting go of it", function () {
            check("then it's a Beacn mic again, or none", !MixState.otherPicked && !win.devices.some((d) => d.kind === "other") && SoundHub.mic_from.indexOf("Capture_Card") < 0, SoundHub.mic_from)
            MixState.pickMic(st.beacnMic)
            DeviceHub.select(st.device)
        })
        waitFor("and its voice work ends", function () { return SoundHub.extras === "" && SoundHub.mic_from === st.beacnMic }, function () { return SoundHub.extras + " " + SoundHub.mic_from })
        step("second port routing", function () {
            check("Who hears what offers the Studio's second port on either computer", find("whoport").found && find("whoport:out") !== null)
            var p = JSON.parse(SoundHub.port_json)
            check("the Studio's second port is found in the computer's sound", p.found && p.outMix === -1 && p.inChannel === -1 && !p.echo, SoundHub.port_json)
            SoundHub.pick_port_out(4)
            SoundHub.pick_port_in(8)
            var conf = SoundHub.saved_config()
            check("a mix can be sent out of the second port", conf.indexOf("node.name = \"lantern_audio.portout.in\"\n        target.object = \"lantern_audio.mix.rec3\"") >= 0
                  && conf.indexOf("Link__Line4__sink") >= 0)
            check("the second port's sound can play in a channel", conf.indexOf("node.name = \"lantern_audio.portin.out\"\n        target.object = \"lantern_audio.channel.extra2\"") >= 0)
            p = JSON.parse(SoundHub.port_json)
            check("no echo warning when that channel isn't in the mix going out", p.outMix === 4 && p.inChannel === 8 && !p.echo, SoundHub.port_json)
            SoundHub.pick_port_out(1)
            check("a warning when the second computer would hear itself", JSON.parse(SoundHub.port_json).echo, SoundHub.port_json)
            SoundHub.pick_port_in(1)
            SoundHub.pick_port_out(7)
            p = JSON.parse(SoundHub.port_json)
            check("the mic channel and a mix that isn't there can't be picked", p.inChannel === -1 && p.outMix === -1, SoundHub.port_json)
            check("the sound runs at 96 kHz while the second port is there", p.rate === 96000 && p.rateChoice === "auto" && SoundHub.default_output !== undefined, SoundHub.port_json)
            check("the Settings sample rate box shows Automatic", find("samplerate").currentText === "Automatic")
            SoundHub.set_rate_choice("48000")
            check("48 kHz can be picked, and the second port says what that means", JSON.parse(SoundHub.port_json).rate === 48000 && find("samplerate").currentText === "48 kHz")
            SoundHub.set_rate_choice("44100")
            check("only the offered rates", JSON.parse(SoundHub.port_json).rateChoice === "48000")
            SoundHub.set_rate_choice("auto")
            check("the second port's sound plays nowhere again", SoundHub.saved_config().indexOf("node.name = \"lantern_audio.portin.out\"\n        target.object = \"lantern_audio.off\"") >= 0)
        })
        step("", function () { SoundHub.pick_port_out(4); win.page = 5 })
        wait()
        step("", function () {
            check("Who hears what shows the second port outside demo mode", shown(find("whoport")) && find("whoport:out").currentText === "Recording 3")
            st.pageItem(5).contentY = st.pageItem(5).contentHeight - st.pageItem(5).height
        })
        shot("midnight-routing-second-port")
        step("", function () { SoundHub.pick_port_out(-1); st.pageItem(5).contentY = 0; win.page = 6 })
        wait()
        step("", function () { var sp = st.pageItem(6); sp.contentY = Math.max(0, find("soundswitch").mapToItem(sp.contentItem, 0, 0).y - 140) })
        shot("midnight-settings-sound-on")
        step("", function () { st.pageItem(6).contentY = 0 })

        // The mixer's listening device and apps
        step("", function () { win.page = 0 })
        waitFor("the mixer lists the apps playing sound", function () { return MixState.liveApps.length === 4 && shown(find("appchannel:0")) },
                function () { return SoundHub.apps_json })
        step("listening device and apps", function () {
            check("the listening device box shows that device", find("listening").currentText === "Speakers", find("listening").currentText)
            SoundHub.pick_listening("alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo")
            check("a device not heard on before starts no louder than half", MixState.chans.get(0).you <= 0.5 + 1e-6, MixState.chans.get(0).you)
            st.levelBefore = MixState.chans.get(0).you
            SoundHub.pick_listening("alsa_output.pci-0000_00_1f.3.analog-stereo")
            check("picking another listening device rewrites the file", SoundHub.saved_config().indexOf("alsa_output.pci-0000_00_1f.3.analog-stereo") >= 0)
            SoundHub.pick_listening("lantern_audio.channel.chat")
            SoundHub.pick_listening("not.a.real.device")
            check("only real outputs can be picked to listen on", SoundHub.saved_config().indexOf("lantern_audio.listen") >= 0 && SoundHub.saved_config().indexOf("not.a.real.device") < 0)
            var music = MixState.liveApps.find((a) => a.name === "Music player")
            check("an app can be sent into a channel", SoundHub.move_app(music.id, 3))
            check("an app can't be sent into Main Out, the Mic channel or past the last channel", !SoundHub.move_app(music.id, 0) && !SoundHub.move_app(music.id, 1) && !SoundHub.move_app(music.id, 9))
        })
        waitFor("the app plays into that channel", function () { return MixState.liveAppNames[3].indexOf("Music player") >= 0 },
                function () { return SoundHub.apps_json })
        waitFor("the listening device follows the pick", function () { return SoundHub.listen_on === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.listen_on })
        step("two listening devices", function () {
            SoundHub.pick_second_listening("alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo")
            check("the second device box shows it", find("listening2").currentText === "Beacn Studio headphones", find("listening2").currentText)
            MixState.setOneLevel(0, "you", 0.9)
            SoundHub.update_mixer(JSON.stringify(MixState.snapshot()))
            find("swaplistening").go()
            check("the headphones get their own volume back, not the speakers'", near(MixState.chans.get(0).you, st.levelBefore), MixState.chans.get(0).you)
            check("the speakers are now the second one", find("listening2").currentText === "Speakers", find("listening2").currentText)
        })
        waitFor("your mix moves to the headphones", function () { return SoundHub.listen_on === "alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo" },
                function () { return SoundHub.listen_on })
        step("", function () {
            SoundHub.pick_listening("alsa_output.pci-0000_00_1f.3.analog-stereo")
            check("picking the second device swaps the two", find("listening2").currentText === "Beacn Studio headphones" && near(MixState.chans.get(0).you, 0.9), find("listening2").currentText + " " + MixState.chans.get(0).you)
            SoundHub.pick_second_listening("")
            check("no second device, nothing to swap to", !find("swaplistening").can && !MixState.swapListening(false))
            MixState.setOneLevel(0, "you", st.levelBefore)
        })
        waitFor("and it moves back", function () { return SoundHub.listen_on === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.listen_on })
        step("apps on the mixer", function () {
            var i = MixState.liveApps.findIndex((a) => a.name === "Music player")
            check("the app's channel box shows the channel's name", find("appchannel:" + i).currentText === MixState.chans.get(3).name, find("appchannel:" + i).currentText)
            var strip = find("strip:3")
            check("the Music strip lists the app", strip.ch.apps.indexOf("Music player") >= 0, JSON.stringify(strip.ch.apps))
        })
        shot("midnight-mixer-apps")
        step("mixer setups", function () {
            check("there's one setup to begin with", SoundHub.setup === "Main" && !find("setup:delete").enabled, SoundHub.setups_json)
            st.setupBefore = [MixState.chans.get(3).you, MixState.chans.get(3).stream]
            MixState.setLinked(3, false)
            MixState.setLevel(3, "you", 0.9)
            find("setup:new").clicked()
            find("setup:name").text = "main"
            find("setup:ok").clicked()
            check("a name that's taken is refused, in plain words", SoundHub.setup === "Main" && find("setups").trouble.indexOf("already") > 0, find("setups").trouble)
            find("setup:name").text = "Just me"
        })
        shot("midnight-mixer-setup-new")
        step("", function () {
            find("setup:ok").clicked()
            check("a new one is a copy, and in use", SoundHub.setup === "Just me" && find("setuppick").count === 2 && near(MixState.chans.get(3).you, 0.9), SoundHub.setups_json)
            MixState.setLevel(3, "you", 0.2)
            MixState.toggleMute(3, "stream")
            find("setuppick").activated(0)
            check("switching back starts from what's heard now", SoundHub.setup === "Main" && MixState.chans.get(3).you < 0.26 && !MixState.chans.get(3).streamMuted, MixState.chans.get(3).you)
            find("setuppick").activated(1)
            check("gone again before it got there: quieter at once", near(MixState.chans.get(3).you, 0.2) && MixState.chans.get(3).streamMuted, MixState.chans.get(3).you)
            find("setuppick").activated(0)
        })
        waitFor("and comes up a little at a time", function () { return near(MixState.chans.get(3).you, 0.9) }, function () { return MixState.chans.get(3).you })
        step("", function () {
            find("setuppick").activated(1)
            find("setuppick").activated(0)
            const kept = JSON.parse(MixState.settle() || "{}")
            check("closed on the way up, it's saved where it was going", MixState.chans.get(3).you < 0.26 && near(kept.you[3], 0.9) && kept.gentle && !MixState.glide.running && MixState.settle() === "", JSON.stringify(kept))
            find("setuppick").activated(1)
            find("setup:rename").clicked(); find("setup:name").text = "Quiet evening"; find("setup:ok").clicked()
            check("renamed", SoundHub.setup === "Quiet evening" && find("setups").ask === "", SoundHub.setups_json)
            find("setup:delete").clicked()
        })
        shot("midnight-mixer-setup-delete")
        step("", function () {
            find("setup:ok").clicked()
            check("deleted, and the other one is used", SoundHub.setup === "Main" && find("setuppick").count === 1 && !MixState.chans.get(3).streamMuted, SoundHub.setups_json)
            MixState.setLevel(3, "you", 0.1)
        })
        wait(); wait(); wait()
        step("", function () {
            check("a fader moved by hand stays where it's put", near(MixState.chans.get(3).you, 0.1), MixState.chans.get(3).you)
            MixState.chans.setProperty(3, "you", st.setupBefore[0]); MixState.chans.setProperty(3, "stream", st.setupBefore[1])
            MixState.setLinked(3, true)
            find("fademutes").flip()
            check("fading mutes can be turned on", SoundHub.fade)
            MixState.toggleMute(3, "you"); MixState.toggleMute(3, "you")
            find("fademutes").flip()
            check("and off", !SoundHub.fade)
        })
        // "Crossfade when I switch mixer setups" (off by default).
        step("crossfading setups", function () {
            check("the crossfade is offered on the Experimental page, off by default", find("crossfade") !== null && SoundHub.enabled && !SoundHub.crossfade)
            find("crossfade").flip()
            check("and can be turned on", SoundHub.crossfade)
            MixState.setOneLevel(3, "you", 0.3)
            MixState.addSetup("Fade test")
            MixState.setOneLevel(3, "you", 0.5)
            MixState.switchSetup("Main")
            const v = MixState.chans.get(3).you
            check("switching goes down over a few steps, not at once", MixState.fader.running && v < 0.5 && v > 0.35, v)
        })
        waitFor("and gets there", function () { return !MixState.fader.running && near(MixState.chans.get(3).you, 0.3) }, function () { return MixState.chans.get(3).you })
        step("", function () {
            MixState.switchSetup("Fade test")
            const v = MixState.chans.get(3).you
            check("going back comes up a step at a time", MixState.fader.running && v <= 0.3 + 0.051, v)
            st.fadeAt = v
        })
        waitFor("each step only a little louder", function () { const v = MixState.chans.get(3).you; return v > st.fadeAt && v <= st.fadeAt + 0.051 },
                function () { return st.fadeAt + " " + MixState.chans.get(3).you })
        waitFor("up to where that setup had it", function () { return !MixState.fader.running && near(MixState.chans.get(3).you, 0.5) }, function () { return MixState.chans.get(3).you })
        // A mute or tick changed while it glides (by hand, a knob, a key or
        // another program) wins, and the next step doesn't undo it.
        step("", function () {
            MixState.switchSetup("Main")
            st.fadeMuted = MixState.chans.get(4).streamMuted
            MixState.toggleMute(4, "stream")
            MixState.setRouted(4, 6, !MixState.routed(4, 6))
            st.fadeTick = MixState.routed(4, 6)
        })
        wait(); wait()
        step("", function () {
            check("a mute changed while it glides isn't undone", MixState.chans.get(4).streamMuted === !st.fadeMuted && MixState.routed(4, 6) === st.fadeTick)
        })
        waitFor("and it still gets there, keeping the mute", function () { return !MixState.fader.running && near(MixState.chans.get(3).you, 0.3) },
                function () { return MixState.chans.get(3).you })
        step("", function () {
            check("the mute and tick are still as they were put", MixState.chans.get(4).streamMuted === !st.fadeMuted && MixState.routed(4, 6) === st.fadeTick)
            MixState.toggleMute(4, "stream")
            MixState.setRouted(4, 6, !st.fadeTick)
            // (From here, on to the other setup.)
            MixState.switchSetup("Fade test")
            const kept = JSON.parse(MixState.meant())
            check("a setup half way there is kept where it was going", MixState.fader.running && near(kept.you[3], 0.5) && !near(MixState.chans.get(3).you, 0.5), kept.you[3])
        })
        step("", function () { MixState.setOneLevel(3, "you", 0.6) })
        wait(); wait(); wait()
        step("", function () {
            check("a fader moved by hand while it glides stays put", !MixState.fader.running && near(MixState.chans.get(3).you, 0.6), MixState.chans.get(3).you)
            MixState.deleteSetup()
            check("deleting a setup keeps the mic as it was", !MixState.micCameOn)
            const m = JSON.parse(JSON.stringify(MixState.snapshot())), q = (x) => { m.streamMuted[0] = x; return [MixState.micOn(m, 1), MixState.micOn(m, 2)].join() }
            m.routes[1] = "1" + m.routes[1].substring(1); m.routes[2] = "1" + m.routes[2].substring(1); m.streamMuted[1] = false; m.quiet[0] = m.quiet[1] = "0000"
            check("Main Out's Stream mute keeps the mic only off the stream", q(true) === "false,true" && q(false) === "true,true", q(true))
            check("deleting a setup crossfades too", MixState.fader.running && SoundHub.setup === "Main", SoundHub.setup)
        })
        // An input picked half-way there starts from silence, and still comes
        // up to where that setup has it.
        step("", function () {
            MixState.pickInput(3, "pretend_input")
            check("an input picked half-way starts quiet", MixState.fader.running && MixState.chans.get(3).you <= 0.051, MixState.chans.get(3).you)
            SoundHub.pick_input(3, "")
        })
        waitFor("to the setup left", function () { return !MixState.fader.running && SoundHub.setup === "Main" && near(MixState.chans.get(3).you, 0.3) },
                function () { return SoundHub.setup + " " + MixState.chans.get(3).you })
        step("the sound extras are marked experimental", function () {
            const tags = ["extras", "channels", "inputs", "pads"]
            const missing = tags.filter((n) => { const x = find("exp:" + n); return x === null || x.children[0].text !== "Experimental" })
            check("each sound extra has its Experimental tag", missing.length === 0, missing.join(" "))
            // Its sentence on a line of its own, wrapping inside the panel.
            const spill = ["extras", "pads", "soundextras"].filter((n) => { const x = find("expnote:" + n)
                return x === null || x.wrapMode !== Text.WordWrap || x.width <= 0 || x.width > x.parent.width + 0.5 || x.contentWidth > x.width + 0.5 })
            check("their notes wrap inside their panels", spill.length === 0, spill.join(" "))
            check("the mixer setups are in Settings, not among the experiments", find("setups") !== null && findIn(find("experimentalpage"), "setups") === null)
        })
        step("", function () {
            find("crossfade").flip()
            check("the crossfade turns off", !SoundHub.crossfade && find("setuppick").count === 1)
            MixState.chans.setProperty(3, "you", st.setupBefore[0])
        })
        step("add and take away channels", function () {
            st.levelBefore = MixState.chans.get(3).you
            MixState.selected = 0
            check("Main Out and Mic always stay", !shown(find("addchannel")) && !find("removechannel").parent.visible)
            MixState.setGone(1, true)
            check("not even when asked", MixState.here.length === 9)
            var music = MixState.liveApps.find((a) => a.name === "Music player")
            check("an app is on Music", music.channel === 3)
            MixState.selected = 3
            // Its app would be on the stream then: asked first.
            MixState.setRouted(1, 3, false)
            find("removechannel").clicked()
            check("a private channel asks before it goes", !MixState.gone[3] && find("removechannel:leak").askedFor === 3 && find("removechannel:leak").into === 6)
            find("removechannel:stay").clicked()
            check("and can stay", !MixState.gone[3] && find("removechannel:leak").askedFor < 0)
            MixState.setRouted(1, 3, true)
            find("removechannel").clicked()
            check("a channel goes off the mixer", MixState.gone[3] && MixState.selected === 0 && !shown(find("strip:3")) && shown(find("addchannel")) && MixState.waiting.map((w) => w.i).join() === "3")
            check("off the knobs and the lists too", MixState.knobs.indexOf(3) < 0 && MixState.deck.indexOf(3) >= 0 && MixState.places.length === 6)
        })
        waitFor("its app moves to System, and the mixer asks for nothing", function () { return !shown(find("channelrestart")) && MixState.liveApps.find((a) => a.name === "Music player").channel === 6 },
                function () { return SoundHub.rename_pending + " " + SoundHub.apps_json })
        shot("midnight-mixer-channel-gone")
        step("", function () {
            var i = MixState.liveApps.findIndex((a) => a.name === "Voice chat")
            find("appchannel:" + i).activated(MixState.places.findIndex((p) => p.i === 4))
        })
        waitFor("the app list still moves apps to the right channel", function () { return MixState.liveAppNames[4].indexOf("Voice chat") >= 0 }, function () { return SoundHub.apps_json })
        step("adding a channel", function () {
            SoundHub.forget_app(MixState.liveApps.find((a) => a.name === "Voice chat").id)
            const add = find("addchannel"), box = pageItem(0).adding
            const q = add.mapToItem(null, add.width / 2, 40)
            diagnostics.drag(q.x, q.y, q.x, q.y, 1)
            check("Add a channel opens its window", box.visible)
            check("it asks for a name first", !popped("easyadd:go").enabled && popped("easyadd:name").activeFocus)
        })
        wait(); wait()
        shot("midnight-mixer-add", true)
        step("", function () {
            popped("easyadd:ready:3").clicked()
            check("a ready name fills itself in", pageItem(0).adding.name === "Music" && pageItem(0).adding.back.i === 3)
            popped("easyadd:go").clicked()
            check("adding it brings its settings back", !MixState.gone[3] && near(MixState.chans.get(3).you, st.levelBefore) && shown(find("strip:3")) && !shown(find("addchannel")))
            MixState.hidden = MixState.hidden.map((h, i) => i === 3); check("a hidden one leaves the row", !shown(find("strip:3")))
            MixState.show(3); check("and comes back into it", shown(find("strip:3")))
            check("last in the row and on the knobs", MixState.shown[8] === 3 && MixState.knobs[8] === 3, MixState.shown + " / " + MixState.knobs)
        })
        waitFor("its app is back on it, without a restart", function () { return !SoundHub.rename_pending && !SoundHub.channel_waits && MixState.liveAppNames[3].indexOf("Music player") >= 0 }, function () { return SoundHub.rename_pending + " " + SoundHub.channel_waits + " " + SoundHub.apps_json })
        step("a channel of one's own", function () {
            MixState.setGone(8, true)
            const box = pageItem(0).adding; box.begin()
            popped("easyadd:name").text = "Podcasts"
            popped("easyadd:app:Voice chat").clicked()
            popped("easyadd:go").clicked()
            check("a new one, with its name", !box.visible && MixState.chans.get(8).name === "Podcasts" && MixState.shown[8] === 8, MixState.chans.get(8).name)
        })
        waitFor("and the app that was ticked", function () { return MixState.liveAppNames[8].indexOf("Voice chat") >= 0 }, function () { return SoundHub.apps_json })
        step("another order", function () {
            MixState.rename(8, "Extra 2")
            SoundHub.forget_app(MixState.liveApps.find((a) => a.name === "Voice chat").id)
            
            const row = MixState.shown.slice(), g = find("grip:" + row[1]), p = g.mapToItem(null, g.width / 2, g.height / 2), step = find("strip:" + row[2]).mapToItem(null, 0, 0).x - find("strip:" + row[1]).mapToItem(null, 0, 0).x
            diagnostics.drag(p.x, p.y, p.x + step * 1.6, p.y, 14)
            check("dragging a channel moves it", MixState.shown.indexOf(row[1]) === 3 || MixState.shown.indexOf(row[1]) === 2, row + " -> " + MixState.shown)
            check("the ones it passes move up", MixState.shown[1] === row[2] && MixState.shown.length === 9)
            const at = MixState.shown.indexOf(row[1])
            g.forceActiveFocus(); diagnostics.key(Qt.Key_Left)
            check("the arrow keys move it too", MixState.shown.indexOf(row[1]) === at - 1, MixState.shown)
            for (var i = 0; i < 9; i++) diagnostics.key(Qt.Key_Left)
            check("never before Main Out", MixState.shown[0] === 0 && MixState.shown.indexOf(row[1]) === 1, MixState.shown)
            check("the lists follow", MixState.places[0].i === row[1])
            check("Main Out has no grip", !shown(find("grip:0")))
            st.orderNow = MixState.shown.join()
        })
step("", function () { check("the order is part of what's saved", MixState.snapshot().order.join() === st.orderNow, MixState.snapshot().order) })
        step("only the basic ones", function () {
            check("with all nine there's a way back", shown(find("fewerchannels")))
            MixState.setRouted(1, 2, false)
            find("fewerchannels").clicked(); popped("easyadd:basics").clicked()
            check("a private one among them asks first", !MixState.gone[2] && popped("easyadd:leak").visible)
            popped("easyadd:anyway").clicked()
            MixState.setRouted(1, 2, true)
            check("the four basic ones stay", MixState.shown.slice().sort().join() === "0,1,5,6" && !shown(find("fewerchannels")) && shown(find("addchannel")), MixState.shown)
            MixState.gone = MixState.gone.map(() => false)
            MixState.order = [0, 6, 1, 2, 3, 4, 5, 7, 8]
            MixState.deck = [0, 1, 2, 3, 4, 5, 6, 7, 8]
        })
        wait()
        step("noise removal asks before music", function () {
            win.page = 2; MixState.selected = 3
            var box = find("channelextras"); while (box && !box.askingClean) box = box.parent
            var ask = box.askingClean, b = (n) => findIn(ask.contentItem, n)
            find("fx:clean").flip()
            check("on a music channel it asks first", ask.visible && !MixState.fx.ch[3].clean)
            b("clean:leave").clicked(); check("leaving it off leaves it off", !ask.visible && !MixState.fx.ch[3].clean && !find("fx:clean").checked)
            find("fx:clean").flip(); b("clean:on").clicked(); check("or on, when only voices play there", MixState.fx.ch[3].clean && find("fx:clean").checked)
            find("fx:clean").flip(); check("off never asks", !MixState.fx.ch[3].clean && !ask.visible)
            MixState.selected = 2; find("fx:clean").flip(); check("Chat never asks", MixState.fx.ch[2].clean); find("fx:clean").flip()
            win.page = 0
        })
        step("surround sound", function () {
            win.page = 2
            MixState.selected = 5
            var s = find("fx:surround")
            s.flip()
            check("surround goes on for this channel", MixState.surround && MixState.surroundAt === 5 && s.checked)
            MixState.selected = 4
            check("and only this one", !s.checked)
            MixState.selected = 5
        })
        waitFor("which asks for a restart, right there", function () { return shown(find("fx:restart")) }, function () { return SoundHub.rename_pending + " " + SoundHub.state })
        step("", function () { var p = find("channelextras").parent.parent; p.contentY = Math.max(0, p.contentHeight - p.height) })
        shot("midnight-channel-surround")
        step("", function () { find("fx:restart:now").clicked() })
        waitFor("and works after it", function () { return SoundHub.state === "on" && !SoundHub.rename_pending && SoundHub.extras === "surround" }, function () { return SoundHub.state + " " + SoundHub.rename_pending + " " + SoundHub.extras })
        // With "Keep putting them back" on too, the person picking the
        // surround output as the computer's output is left alone; something
        // else picking the speakers still isn't.
        step("keeping the defaults with surround on", function () {
            SoundHub.set_default_outputs_by_user(true)
            SoundHub.set_keep_defaults_by_user(true)
            check("the help for keeping the defaults says Surround is left alone", find("info:keepdefaults").text.indexOf("Surround (Lantern Audio), while it's on") > 0, find("info:keepdefaults").text)
        })
        waitFor("the System channel is the output", function () { return SoundHub.keep_defaults && SoundHub.default_output() === "lantern_audio.channel.system" },
                function () { return SoundHub.default_output() })
        step("", function () { SoundHub.selftest_outside_default(false, "lantern_audio.surround") })
        waitFor("the person picks Surround as the computer's output", function () { return SoundHub.default_output() === "lantern_audio.surround" },
                function () { return SoundHub.default_output() })
        // A report after a look asked for now comes after anything done about
        // the change.
        step("", function () { st.keepRev = SoundHub.revision; SoundHub.selftest_look() })
        waitFor("it isn't put back, and nothing is said", function () {
            return SoundHub.revision >= st.keepRev + 1 && SoundHub.default_output() === "lantern_audio.surround" && SoundHub.problem === ""
        }, function () { return SoundHub.default_output() + " " + SoundHub.problem }, 140)
        step("", function () { SoundHub.selftest_outside_default(false, "alsa_output.pci-0000_00_1f.3.analog-stereo") })
        waitFor("but the speakers picked by something else still give way to System", function () { return SoundHub.default_output() === "lantern_audio.channel.system" },
                function () { return SoundHub.default_output() }, 140)
        step("", function () { SoundHub.set_keep_defaults_by_user(false); SoundHub.set_default_outputs_by_user(false) })
        waitFor("both off again, the speakers are back", function () {
            return !SoundHub.keep_defaults && !SoundHub.default_outputs && SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo"
        }, function () { return SoundHub.default_output() })
        step("", function () {
            check("the device file has the 7.1 output", SoundHub.saved_config().indexOf("Surround (Lantern Audio)") > 0)
            check("nothing more is asked", !shown(find("fx:restart")))
            MixState.setGone(5, true)
            check("with its channel gone it plays on System", MixState.surround && MixState.surroundAt === 6)
            MixState.setGone(5, false)
            MixState.selected = 5
            find("fx:surround").flip()
            check("off again", !MixState.surround)
        })
        waitFor("which asks too", function () { return SoundHub.rename_pending && SoundHub.extras === "" }, function () { return SoundHub.rename_pending + " " + SoundHub.extras })
        step("", function () { SoundHub.restart_sound() })
        waitFor("and then the output is gone", function () { return SoundHub.state === "on" && !SoundHub.rename_pending && SoundHub.saved_config().indexOf("Surround (Lantern Audio)") < 0 }, function () { return SoundHub.state + " " + SoundHub.rename_pending })
        step("an input on a channel", function () {
            win.page = 2
            MixState.selected = 7
            st.levelBefore = MixState.chans.get(7).you
            var p = find("inputpick")
            check("the capture card is offered", p.enabled && p.model.length === 2 && p.currentIndex === 0, JSON.stringify(p.model))
            p.activated(1)
            check("it's picked, and starts from silent", MixState.inputOf(7).indexOf("Capture_Card") > 0 && p.currentIndex === 1 && MixState.chans.get(7).you < 0.06, SoundHub.inputs_json)
        })
        waitFor("coming up a little at a time", function () { return near(MixState.chans.get(7).you, st.levelBefore) }, function () { return MixState.chans.get(7).you })
        shot("midnight-channel-input")
        step("", function () {
            check("an input that isn't there can't be picked", !SoundHub.pick_input(8, "alsa_input.nothing") && !SoundHub.pick_input(1, MixState.inputOf(7)))
            check("one input is on one channel", SoundHub.pick_input(8, MixState.inputOf(7)) && MixState.inputOf(7) === "" && MixState.inputOf(8) !== "")
            MixState.pickInput(8, "")
            check("and let go of", MixState.inputs.picked.length === 0)
            win.page = 0
            MixState.selected = 1
        })
        step("record channels", function () {
            win.page = 8
            check("nothing records by itself", !Recording.recording && !Recording.replaying && !shown(findIn(win.contentItem, "recbadge")) && Recording.folder === "")
            check("a channel can be left out", find("recordpick:2").checked && !find("recordpick:0").checked)
            find("recordpick:2").flip()
            find("record:go").clicked()
        })
        waitFor("it records, and every page shows it", function () { return Recording.seconds >= 1 && shown(findIn(win.contentItem, "recbadge")) && find("record:go").text === "Stop recording" }, function () { return Recording.recording + " " + Recording.seconds + " " + Recording.problem })
        shot("midnight-recording")
        step("", function () {
            check("the tray says so too", win.trayToggleText.indexOf("Hide") === 0 && Recording.folder.indexOf("Recordings") > 0 && shown(find("record:where")), Recording.folder)
            check("what's picked can't change in the middle", !find("recordpick:2").parent.enabled)
            find("record:go").clicked()
        })
        waitFor("and stops", function () { return !Recording.recording && !shown(findIn(win.contentItem, "recbadge")) }, function () { return Recording.recording })
        step("instant replay", function () {
            find("recordpick:2").flip()
            check("there's nothing to save while it's off", !find("replay:save").enabled && !Recording.save_replay("2026-01-01"))
            find("replay:on").flip()
        })
        waitFor("the replay fills", function () { return Recording.held >= 1 && find("replay:save").enabled && shown(findIn(win.contentItem, "recbadge")) }, function () { return Recording.held + " " + Recording.problem })
        step("", function () { st.recFolder = Recording.folder; find("replay:save").clicked() })
        waitFor("saving it says where", function () { return Recording.replay_folder.indexOf("Replays") > 0 && shown(find("replay:where")) && Recording.folder === st.recFolder && Recording.problem === "" }, function () { return Recording.replay_folder + " " + Recording.problem })
        step("sound buttons", function () {
            find("replay:on").flip()
            check("only sound files go on a button", !Recording.use_sound(0, "/etc/passwd") && shown(find("record:problem")) && find("pad:0").empty)
            check("one that's there does", Recording.use_sound(0, st.recFolder + "/Music.wav") && find("pad:0").it.name === "Music" && !shown(find("record:problem")), Recording.problem)
            find("pad:0").pressed()
            check("pressing plays it", Recording.playing === "10000000" && find("pad:0").playing && find("pads:stop").enabled)
            find("pad:0").pressed()
            check("pressing again stops it", Recording.playing === "00000000")
            find("pad:0").change()
            find("pads:db").setValue(-20)
            Recording.name_sound(0, "Tada")
            check("its name and volume can be changed", shown(find("pads:change")) && find("pad:0").it.name === "Tada" && find("pads:db").value === -20)
        })
        waitFor("the replay is forgotten", function () { return !Recording.replaying && !shown(findIn(win.contentItem, "recbadge")) }, function () { return Recording.replaying })
        step("", function () { find("recordpage").contentY = Math.max(0, find("recordpage").contentHeight - find("recordpage").height) })
        shot("midnight-sound-buttons")
        step("", function () {
            find("pads:clear").clicked()
            check("a sound can be taken off", find("pad:0").empty && !shown(find("pads:change")))
            check("a bleep covers a live mic", find("bleep").enabled && SoundHub.bleep(0, true) && SoundHub.bleeping)
        })
        waitFor("the mic's own sound is muted for others meanwhile", function () { return SoundHub.mic_heard_now() === 0 }, function () { return SoundHub.mic_heard_now() })
        step("", function () {
            SoundHub.bleep(2, true)
            SoundHub.bleep(2, false)
            check("a shortcut's end never cuts short a held button", SoundHub.bleeping && find("recordpage").mutes() === 2, find("recordpage").mutes())
            MixState.toggleMute(0, "stream")
            check("the stream muted on Main Out is said on the page", shown(find("record:note")) && find("recordpage").mutes() === 1022, find("recordpage").mutes())
            MixState.toggleMute(0, "stream")
            check("and gone after", !shown(find("record:note")))
            SoundHub.bleep(0, false)
        })
        waitFor("and comes back after", function () { return !SoundHub.bleeping && SoundHub.mic_heard_now() > 0 }, function () { return SoundHub.mic_heard_now() })
        step("", function () {
            find("recordpage").contentY = 0
            win.page = 0
            Recording.finish()
        })
        step("sorting apps", function () {
            check("nothing in Chat before", !SoundHub.sort_apps && MixState.liveAppNames[2].length === 0)
            find("sortapps").flip()
            check("the switch turns it on", SoundHub.sort_apps)
        })
        waitFor("voice chat and the browser go to their channels", function () { return MixState.liveAppNames[2].indexOf("Voice chat") >= 0 && MixState.liveAppNames[4].indexOf("Web browser") >= 0 },
                function () { return SoundHub.apps_json })
        step("", function () {
            check("an app moved by hand stays put", MixState.liveAppNames[3].indexOf("Music player") >= 0, SoundHub.apps_json)
            var chat = MixState.liveApps.find((a) => a.name === "Voice chat"), web = MixState.liveApps.find((a) => a.name === "Web browser")
            check("sorted apps can be taken out", SoundHub.forget_app(chat.id) && SoundHub.forget_app(web.id))
        })
        waitFor("and aren't sorted straight back in", function () { return MixState.liveAppNames[2].length === 0 && MixState.liveAppNames[4].length === 0 },
                function () { return SoundHub.apps_json })
        wait(); wait(); wait()
        step("", function () {
            check("still out a moment later", MixState.liveAppNames[2].length === 0)
            find("sortapps").flip()
            check("off again", !SoundHub.sort_apps)
            find("miclevellock").flip()
            check("the mic's level can be kept", SoundHub.mic_level_lock)
            find("miclevellock").flip()
            check("and let go of", !SoundHub.mic_level_lock)
            var g = Qt.createQmlObject("import LanternAudio; VoiceGuide { width: 200 }", win.contentItem)
            var words = [g.word]
            for (var l of [0, 0.5, 0.8, 0.95]) { g.level = l; words.push(g.word) }
            g.muted = true; words.push(g.word)
            check("the voice guide says quiet, good and too loud", words.join() === ",wait,quiet,good,loud,", words.join())
            g.destroy()
        })

        // Routing ticks, renames and faders reach the device file and PipeWire.
        step("routing reaches the sound devices", function () {
            st.confBefore = SoundHub.saved_config()
            MixState.setRouted(0, 3, false)
        })
        waitFor("unticking a route moves it in the device file", function () { return SoundHub.saved_config() !== st.confBefore })
        step("", function () { MixState.setRouted(0, 3, true) })
        waitFor("ticking it again puts the file back as it was", function () { return SoundHub.saved_config() === st.confBefore })
        step("rename shows after a restart", function () {
            MixState.rename(3, "Tunes")
            var i = MixState.liveApps.findIndex((a) => a.name === "Music player")
            check("renaming a channel leaves each app's channel box on its channel", find("appchannel:" + i).currentText === "Tunes",
                  find("appchannel:" + i).currentText)
        })
        waitFor("a renamed channel asks for a restart to show its new name", function () { return SoundHub.rename_pending && SoundHub.saved_config().indexOf("Tunes (Lantern Audio)") >= 0 })
        step("", function () { win.page = 6 })
        waitFor("Settings explains the rename restart", function () { return shown(find("soundrestart")) })
        step("", function () { find("soundrestart:now").clicked() })
        waitFor("after the restart the new name is in use", function () { return SoundHub.state === "on" && !SoundHub.rename_pending },
                function () { return SoundHub.state + " " + SoundHub.rename_pending })
        waitFor("apps go back to their channel after a restart", function () { return MixState.liveAppNames[3].indexOf("Music player") >= 0 },
                function () { return SoundHub.apps_json })
        step("", function () { MixState.rename(3, "Music") })
        waitFor("renaming back asks again", function () { return SoundHub.rename_pending })
        step("", function () { SoundHub.restart_sound() })
        waitFor("and settles again", function () { return SoundHub.state === "on" && !SoundHub.rename_pending })

        // Default outputs, then turning everything off.
        step("default outputs", function () {
            find("defaultoutputs").flip()
            check("the System channel can be made the default output", SoundHub.default_outputs)
        })
        waitFor("the computer's default output is now the System channel", function () { return SoundHub.default_output() === "lantern_audio.channel.system" },
                function () { return SoundHub.default_output() })
        step("", function () { find("defaultoutputs").flip() })
        waitFor("turning it off puts back the output there was before", function () { return !SoundHub.default_outputs && SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.default_output() })
        step("default mic", function () {
            st.micBefore = SoundHub.default_mic_now()
            find("defaultmic").flip()
        })
        waitFor("the Voice chat mix can be the default mic", function () { return SoundHub.default_mic && SoundHub.default_mic_now() === "lantern_audio.mic.voicechat" },
                function () { return SoundHub.default_mic_now() })
        step("", function () { find("defaultmic").flip() })
        waitFor("and the mic from before comes back", function () { return !SoundHub.default_mic && st.micBefore !== "" && SoundHub.default_mic_now() === st.micBefore },
                function () { return SoundHub.default_mic_now() })
        step("", function () { win.page = 9 })
        wait()
        step("", function () {
            check("with nothing to put back, keeping the defaults is dimmed", !SoundHub.default_outputs && !SoundHub.default_mic && !find("keepdefaults").enabled && !shown(find("keepdefaults:idle")),
                  SoundHub.default_outputs + " " + SoundHub.default_mic + " " + find("keepdefaults").enabled)
            SoundHub.set_keep_defaults_by_user(true)
            check("and if it's on, it says it does nothing now", shown(find("keepdefaults:idle")))
            check("and it can still be turned off", find("keepdefaults").enabled)
            find("keepdefaults").flip()
            check("off, nothing is said", !SoundHub.keep_defaults && !shown(find("keepdefaults:idle")) && !find("keepdefaults").enabled)
        })
        step("", function () { find("defaultoutputs").flip(); find("defaultmic").flip() })
        waitFor("on again for the next check", function () { return SoundHub.default_output() === "lantern_audio.channel.system" })
        // "Keep putting them back" (off by default).
        step("keeping the defaults", function () {
            check("keeping the defaults is offered, off by default", shown(find("keepdefaults")) && find("keepdefaults").enabled && !SoundHub.keep_defaults)
            check("an app or the desktop can change the default", SoundHub.selftest_outside_default(false, "alsa_output.pci-0000_00_1f.3.analog-stereo"))
        })
        waitFor("with it off, another default is left alone", function () { return SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.default_output() })
        // A report after a look asked for now comes after anything that was
        // done about the change (put back, wrongly): enough to see it stays.
        step("", function () { st.keepRev = SoundHub.revision; SoundHub.selftest_look() })
        waitFor("and stays", function () { return SoundHub.revision >= st.keepRev + 1 && SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.default_output() }, 140)
        step("", function () { find("keepdefaults").flip(); check("it can be turned on", SoundHub.keep_defaults) })
        waitFor("turned on, the System channel comes back by itself", function () { return SoundHub.default_output() === "lantern_audio.channel.system" },
                function () { return SoundHub.default_output() }, 140)
        step("", function () { SoundHub.selftest_outside_default(true, "alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line1__source") })
        waitFor("and so does the Voice chat mic, never the Link mic", function () { return SoundHub.default_mic_now() === "lantern_audio.mic.voicechat" },
                function () { return SoundHub.default_mic_now() }, 140)
        step("", function () { find("keepdefaults").flip(); SoundHub.selftest_outside_default(false, "alsa_output.pci-0000_00_1f.3.analog-stereo") })
        waitFor("turned off again, it stops", function () { return !SoundHub.keep_defaults && SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.default_output() })
        step("", function () { st.keepRev = SoundHub.revision; SoundHub.selftest_look() })
        waitFor("and leaves it be", function () { return SoundHub.revision >= st.keepRev + 1 && SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" && SoundHub.problem === "" },
                function () { return SoundHub.default_output() + " " + SoundHub.problem }, 140)
        step("", function () { find("defaultoutputs").flip(); find("defaultoutputs").flip() })
        waitFor("on again for the next check", function () { return SoundHub.default_output() === "lantern_audio.channel.system" })
        step("turn sound devices off", function () {
            find("soundswitch").flip()
            check("turning sound devices off removes the file", !SoundHub.enabled && SoundHub.saved_config() === "")
            check("turning them off also gives back the default output", !SoundHub.default_outputs)
        })
        step("", function () { win.page = 6 })
        waitFor("turning sound devices off puts back the default output", function () { return SoundHub.default_output() === "alsa_output.pci-0000_00_1f.3.analog-stereo" },
                function () { return SoundHub.default_output() })
        waitFor("and the default mic", function () { return !SoundHub.default_mic && SoundHub.default_mic_now() === st.micBefore }, function () { return SoundHub.default_mic_now() })
        waitFor("a restart is offered to remove the channels", function () { return SoundHub.state === "restart" && shown(find("soundrestart")) })
        step("", function () { SoundHub.restart_sound() })
        waitFor("after the restart the channels are gone", function () { return SoundHub.state === "off" && MixState.liveAppNames[3].length === 0 },
                function () { return SoundHub.state + " " + SoundHub.apps_json })
        // Meters (stage 6): real levels are read only while the Mixer or Mic
        // page is on screen outside demo mode. The self-test never opens a
        // real PipeWire stream, so every level reads as silent.
        step("", function () { win.page = 0 })
        wait()
        step("meters", function () {
            check("real meters run on the Mixer outside demo mode", win.metering)
            var got = JSON.parse(SoundHub.levels())
            check("the level list has a place for every meter", Array.isArray(got) && got.length === 10, JSON.stringify(got))
            check("with nothing playing every meter reads silent", got.every((x) => x === 0), JSON.stringify(got))
            check("the mixer shows the real levels, not pretend ones", st.pageItem(0).levels === win.levels && win.levels.every((x) => x === 0))
        })
        // Minimized on Wayland, the window still reads as visible: the
        // meters stop (and let go of the mic) once it isn't drawn.
        step("", function () { win.pretendNotDrawn = true })
        waitFor("meters stop while the window isn't drawn (minimized on Wayland)", function () { return !win.metering && win.levels.every((x) => x === 0) },
                function () { return win.drawn + " " + win.metering })
        step("", function () { win.pretendNotDrawn = false })
        waitFor("and start again once it's drawn again", function () { return win.metering }, function () { return win.drawn })
        step("", function () { win.page = 3 })
        wait()
        step("", function () {
            check("real meters run on the Mic page too", win.metering)
            check("the light ring follows the real mic level", find("lightring").live && find("lightring").level === 0)
        })
        step("", function () { win.page = 6 })
        waitFor("meters stop on pages without them, a moment later", function () { return !win.metering }, undefined, 250)
        step("", function () { win.setDemo(true); win.page = 0 })
        wait()
        step("", function () {
            check("demo mode uses pretend meters and reads no real sound", !win.metering && st.pageItem(0).levels !== win.levels)
            check("the light ring wobbles on its own in demo mode", !find("lightring").live)
        })

        // Lantern Link (project owner, Dec 15 2026: "we need to test as best we can as
        // we go"). Two pretend copies on this PC, real network packets.
        step("", function () { win.page = 7 })
        wait()
        step("link page", function () {
            var nav5 = find("nav:5"), nav7 = find("nav:7"), nav6 = find("nav:6")
            check("Link sits in the side menu right before Settings", nav7 && nav5.y < nav7.y && nav7.y < nav6.y,
                  nav5.y + " " + (nav7 ? nav7.y : "none") + " " + nav6.y)
            check("the Link page shows", shown(st.pageItem(7)) && st.pageItem(7).width > 500)
            check("demo mode starts the pretend copies", LinkHub.running)
        })
        waitFor("the pretend copies find each other", function () { LinkHub.refresh(); return st.link().other.state === "found" })
        step("link not paired", function () {
            check("sound can't be turned on before pairing", (find("linksend").flip(), !st.link().sending))
            find("linkask").clicked()
        })
        waitFor("the other PC asks to pair and this PC asks for its code", function () { LinkHub.refresh(); return st.link().other.state === "waiting" && shown(find("linkcodefield")) })
        step("link code", function () {
            var code = st.link().other.code
            check("the other PC shows a six-digit code", /^[0-9]{6}$/.test(code), code)
            check("the code is shown as two groups of three", find("linkcode").text === code.substring(0, 3) + " " + code.substring(3), find("linkcode").text)
        })
        shot("midnight-link-code")
        step("link wrong code", function () {
            var code = st.link().other.code
            find("linkcodefield").text = code === "000000" ? "111 111" : "000 000"
            find("linkpair").clicked()
        })
        waitFor("a wrong code is refused and explained", function () { LinkHub.refresh(); return shown(find("linknote")) && find("linknote").text.indexOf("doesn't match") >= 0 },
                function () { return find("linknote").text })
        step("link code used up", function () {
            check("a wrong code pairs nothing", st.link().other.state !== "paired" && st.link().other.otherSide !== "paired")
            check("a code is good for one try: it's gone, and Pair is offered again", st.link().other.code === "" && !shown(find("linkcodefield")) && shown(find("linkask")))
            find("linkask").clicked()
        })
        waitFor("pressing Pair again shows a new code", function () { LinkHub.refresh(); return st.link().other.state === "waiting" && st.link().other.code !== "" && shown(find("linkcodefield")) })
        step("link right code", function () {
            var code = st.link().other.code
            find("linkcodefield").text = code.substring(0, 3) + " " + code.substring(3)
            find("linkpair").clicked()
        })
        waitFor("the right code pairs both PCs", function () { LinkHub.refresh(); var l = st.link(); return l.other.state === "paired" && l.other.otherSide === "paired" })
        step("link send", function () {
            check("the code box goes away once paired", !shown(find("linkcodefield")))
            check("Unpair shows once paired", shown(find("linkforget")))
            find("linksend").flip()
            check("sending demo sound starts", st.link().sending)
        })
        waitFor("demo sound arrives both ways", function () {
            LinkHub.refresh(); var l = st.link()
            return l.toOther.heard.exact >= 60 && l.fromOther.heard.exact >= 60
        }, function () { return LinkHub.state_json })
        step("link sound", function () {
            var l = st.link()
            for (var d of ["toOther", "fromOther"]) {
                var dn = d === "toOther" ? "to the other PC" : "from the other PC"
                check("sound " + dn + ": no block changed on the way", l[d].heard.changed === 0, l[d].heard.changed)
                check("sound " + dn + ": no block lost", l[d].stats.lost === 0, l[d].stats.lost)
                check("sound " + dn + ": delay is under 30 ms", l[d].stats.delayAvg < 30, l[d].stats.delayAvg)
                check("sound " + dn + ": the page shows the delay", find("linkdelay:" + d).text.indexOf(" ms") > 0, find("linkdelay:" + d).text)
            }
        })
        shot("midnight-link-paired")
        step("link stranger", function () {
            // Keyboard use: Tab reaches the button (walk the window's Tab
            // order, as Tab itself does), and Space presses it.
            var b = find("linkstranger"), it = win.contentItem, n = 0
            do { it = it.nextItemInFocusChain(true); n++ } while (it && it !== b && n < 500)
            check("Tab reaches a button", it === b, n + " steps")
            check("a button is a button to screen readers", b.Accessible.role === Accessible.Button && b.Accessible.name === b.text)
            check("no focus ring before it has keyboard focus", !findIn(b, "focusring").visible)
            b.forceActiveFocus(Qt.TabFocusReason)
            check("a button reached with Tab shows a focus ring", b.activeFocus && findIn(b, "focusring").visible)
            b.Keys.spacePressed(null)
        })
        waitFor("a stranger's sound is refused", function () { LinkHub.refresh(); return st.link().stranger.refused >= 20 })
        step("link stranger result", function () {
            var l = st.link()
            check("Space pressed the button", l.stranger.refused >= 20)
            find("linkstranger").focus = false
            check("none of the stranger's sound is played", l.stranger.heard === 0 && l.fromOther.heard.changed === 0)
            check("the page says what the stranger tried", find("linkstrangertext").text.indexOf("refused") >= 0, find("linkstrangertext").text)
            check("the Stream mix is sent by default", MixState.linkSent(1) && !MixState.linkSent(0))
            findIn(find("linksends"), "linkmix:0").flip()
            check("ticking a mix adds it to what's sent", MixState.linkSent(0))
            findIn(find("linksends"), "linkmix:0").flip()
            check("unticking takes it off", !MixState.linkSent(0))
            find("linkforget").clicked()
        })
        waitFor("unpairing reaches both PCs and stops the sound", function () {
            LinkHub.refresh(); var l = st.link(); return l.other.state === "found" && l.other.otherSide === "found" && !l.sending })

        // "Test with a PC somewhere else": listens for the Link test app.
        function net() { return LinkHub.net_json ? JSON.parse(LinkHub.net_json) : ({ on: false }) }
        function netPanelOutside() { var n = net(); return n.router ? n.router.outside : "" }
        step("link net", function () {
            check("the test-with-another-PC panel shows in demo mode", shown(find("linknet")))
            check("it starts switched off", !LinkHub.net_running)
            var d = find("linknetdesc"), tg = find("linknettoggle")
            check("its description ends above the switch, not on top of it",
                  d.mapToItem(null, 0, d.height).y <= tg.mapToItem(null, 0, 0).y - 4)
            check("a pretend home router is used for this test", LinkHub.net_test_router("open"))
            find("linknettoggle").flip()
            check("switching it on starts listening", LinkHub.net_running && net().on === true, LinkHub.net_error)
            check("it listens on Link's port", net().port === 47800)
            // Over the internet, the other PC's address is someone's home: hidden
            // until asked for, since this page may be on a stream.
            // (Its row only shows once a PC asks or pairs, so these read the
            // address's own switch rather than whether it's on screen.)
            var lp = st.pageItem(7), show = find("linknetshowaddress")
            check("the other PC's address is hidden at first", !lp.netAddressShown && show.text === "Show address")
            check("and the pairing line doesn't give it either", find("linknetstate").text.indexOf(" at ") < 0, find("linknetstate").text)
            show.clicked()
            check("Show address shows it", lp.netAddressShown && show.text === "Hide address")
            show.clicked()
            check("Hide address hides it again", !lp.netAddressShown && show.text === "Show address")
            check("the description doesn't promise a locked sound when it can be unlocked",
                  find("linknetdesc").text.indexOf("unless you turn off Lock the sound") > 0, find("linknetdesc").text)
        })
        waitFor("the router lets the test app in and the page gives the address to send", function () {
            LinkHub.net_refresh()
            return shown(find("linknetstate")) && find("linknetstate").text.indexOf("Waiting") === 0
                && find("linknetaddress").text.indexOf("Send the other person your internet address") >= 0
                && netPanelOutside() === "203.0.113.7"
        }, function () { return find("linknetstate").text + " | " + find("linknetaddress").text })
        step("link net sound", function () {
            check("the page says the other person sees this home's address", shown(find("linknetprivacy")) && find("linknetprivacy").text.indexOf("sees your home's internet address") >= 0)
            check("and that the way in closes again", find("linknetprivacy").text.indexOf("within an hour") >= 0, find("linknetprivacy").text)
            check("there's a button to copy the address", shown(find("linknetcopy")))
            check("this home's internet address stays hidden until Show", find("linknetaddress").text.indexOf("203.0.113.7") < 0 && !shown(find("linknetown")))
            find("linknetownshow").clicked()
            check("Show shows this home's internet address", shown(find("linknetown")) && find("linknetown").text === "203.0.113.7" && find("linknetownshow").text === "Hide")
            find("linknetownshow").clicked()
            check("Hide hides it again", !shown(find("linknetown")))
            var homeAddr = net().home || ""
            check("a PC at home gets this PC's home address first, in big type",
                  homeAddr === "" ? shown(find("linknethomelabel")) : (shown(find("linknethome")) && find("linknethome").text === homeAddr
                      && find("linknethome").font.pixelSize > find("linknetaddress").font.pixelSize
                      && find("linknethome").mapToItem(null, 0, 0).y < find("linknetaddress").mapToItem(null, 0, 0).y), homeAddr)
            check("the router only comes up under \"For a PC in another home\"", shown(find("linknetawayhead")) && find("linknetaddress").text.indexOf("A PC at home") < 0)
            find("linknetcopy").clicked()
            check("pressing it says it's copied", find("linknetcopy").text === "Copied")
            check("music is picked at first", net().sound === "music")
            find("linknetsound:leftright").clicked()
            check("picking a sound changes it", net().sound === "leftright")
            find("linknetsend").flip()
            check("nothing is sent before pairing", !net().sending)
            find("linknetconnectaddr").text = "224.0.0.1"
            find("linknetconnect").clicked()
            check("an address no PC can have is refused in plain words", find("linknetnote").text.indexOf("isn't an address another PC can have") >= 0, find("linknetnote").text)
            // The real lock and the home-network switch (owner, Dec 16 2026).
            check("Link uses the real lock", net().lockReal === true)
            check("the sound lock switch is on by default", shown(find("linknetlocksound")) && find("linknetlocksound").checked && net().lockSound === true)
            check("it says only the paired PC can hear the sound", find("linknetlocknote").text.indexOf("Only the PC you paired with") === 0, find("linknetlocknote").text)
            find("linknetlocksound").flip()
            check("turning it off reaches Link and the settings", !find("linknetlocksound").checked && net().lockSound === false && !settings.link_lock_sound)
            var note = find("linknetlocknote").text
            check("turning it off gets a calm note: an extra step we recommend at home", note.indexOf("extra safety step we recommend") >= 0 && note.indexOf("both have this switch off") >= 0, note)
            check("and says pairing, keys and internet sound stay locked", note.indexOf("Pairing and the keys always stay locked") >= 0 && note.indexOf("over the internet the sound is always locked") >= 0, note)
            check("the switch is saved", diagnostics.saved_settings().indexOf("\"link_lock_sound\": false") >= 0, diagnostics.saved_settings())
        })
        shot("midnight-link-sound-unlocked-note")
        step("link net lock on again", function () {
            find("linknetlocksound").flip()
            check("turning it back on locks the sound again", find("linknetlocksound").checked && net().lockSound === true && settings.link_lock_sound)
            check("and that's saved too", diagnostics.saved_settings().indexOf("\"link_lock_sound\": true") >= 0)
        })
        // A small (?) beside settings most people won't know (owner, Dec 16 2026).
        step("link help", function () {
            var i = find("info:linknetlocksound")
            check("the sound lock has a (?) beside it", shown(i) && i.text.indexOf("Scrambles the sound so only the PC you paired with can hear it") === 0, i ? i.text : "")
            check("its explanation is closed until asked for", !i.bubbleOpen)
            i.toggle()
            check("a click or tap opens it", i.bubbleOpen)
            check("the test app switches explain themselves too", find("info:linknettoggle").text !== "" && find("info:linknetsend").text.indexOf("never your real sound") >= 0)
        })
        wait()
        shot("midnight-link-help", true)
        step("link help closes", function () {
            var i = find("info:linknetlocksound")
            i.toggle()
            check("a second click closes it", !i.bubbleOpen)
            i.forceActiveFocus()
            check("reaching it with Tab opens it too", i.bubbleOpen)
            i.focus = false
            check("and moving on closes it", !i.bubbleOpen)
        })
        wait()
        step("link help by mouse", function () {
            var i = find("info:linknetlocksound")
            var p = i.mapToItem(null, i.width / 2, i.height / 2)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
            check("a click opens it with focus, so Escape closes it", i.bubbleOpen && i.bubble.activeFocus && !i.activeFocus)
            i.bubble.close()
            check("closed while the pointer is still on it, it stays closed", !i.bubbleOpen && !i.shown)
        })
        shot("midnight-link-test-another-pc")
        step("link net off", function () {
            find("linknettoggle").flip()
            check("switching it off stops listening", !LinkHub.net_running)
            LinkHub.net_test_router("shared")
            find("linknettoggle").flip()
        })
        waitFor("a provider that shares one address between homes is explained", function () {
            LinkHub.net_refresh()
            return find("linknetaddress").text.indexOf("shares one internet address") >= 0 && !shown(find("linknetprivacy"))
        }, function () { return find("linknetaddress").text })
        step("link net router refuses", function () {
            find("linknettoggle").flip()
            LinkHub.net_test_router("refuse")
            find("linknettoggle").flip()
        })
        waitFor("a router that won't open it gets the steps to do it by hand", function () {
            LinkHub.net_refresh()
            var t = find("linknetaddress").text
            return t.indexOf("forward UDP port 47800 to this PC") >= 0 && t.indexOf("203.0.113.7") < 0 && netPanelOutside() === "203.0.113.7" && t.indexOf("PCs at home aren't affected") > 0
        }, function () { return find("linknetaddress").text })
        shot("midnight-link-router-by-hand")
        step("link net router without a time limit", function () {
            find("linknettoggle").flip()
            LinkHub.net_test_router("permanent")
            find("linknettoggle").flip()
        })
        waitFor("a router that only opens without a time limit is explained", function () {
            LinkHub.net_refresh()
            return netPanelOutside() === "203.0.113.7" && find("linknetprivacy").text.indexOf("keeps it until then") >= 0
        }, function () { return find("linknetprivacy").text })
        step("link net off again", function () {
            find("linknettoggle").flip()
            check("switching it off stops listening", !LinkHub.net_running)
        })

        // Link with real PCs at home (outside demo mode), with a pretend
        // second PC on this PC and pretend sound.
        step("", function () { win.setDemo(false) })
        wait()
        step("link home", function () {
            check("outside demo mode the Link page shows your PCs at home", shown(find("linkhome")))
            check("and not the pretend copies or the test panel", !shown(find("linknet")) && !shown(find("linksends")))
            check("Link at home starts switched off", !LinkHub.live_running && shown(find("liveoff")))
            check("its off note says the name is only shared while it's on", find("liveoff").text.indexOf("tells other PCs at home the name above") > 0)
            check("it says your computer's own name is never sent", find("livenamenote").text.indexOf("never sends your computer's own name") >= 0)
            check("other PCs see a neutral name, not this computer's own", find("livethispc").text === "Gaming PC (pretend)", find("livethispc").text)
            find("livetoggle").flip()
            check("switching it on starts Link at home", LinkHub.live_running, LinkHub.live_error)
            check("and that's saved, for the next start", st.settings.link_home_on && diagnostics.saved_settings().indexOf("\"link_home_on\": true") > 0)
            check("it uses the real lock", JSON.parse(LinkHub.live_json).lockReal === true)
            check("a pretend second PC starts", LinkHub.live_test_partner(true))
        })
        waitFor("the other PC is found", function () { LinkHub.live_refresh(); return shown(find("livepc:Streaming PC (pretend)")) }, function () { return LinkHub.live_json })
        step("link home pair", function () {
            check("a found PC offers Pair", shown(find("livepair:Streaming PC (pretend)")))
            check("its address is hidden until Show", !shown(find("liveaddress:Streaming PC (pretend)")))
            var code = LinkHub.live_test_partner_asks()
            check("the other PC asks to pair and shows a code", code.length === 6, code)
            LinkHub.live_refresh()
            st.pairCode = code
        })
        waitFor("this PC is asked to type the code", function () { LinkHub.live_refresh(); return shown(find("livecodefield:Streaming PC (pretend)")) }, function () { return LinkHub.live_json })
        step("link home not now", function () {
            check("Not now is offered beside the code box", shown(find("livenotnow:Streaming PC (pretend)")))
            find("livenotnow:Streaming PC (pretend)").clicked()
            check("Not now takes the question away", !shown(find("livecodefield:Streaming PC (pretend)")) && shown(find("livepair:Streaming PC (pretend)")), LinkHub.live_json)
            st.pairCode = LinkHub.live_test_partner_asks()
        })
        waitFor("a new ask is shown again", function () { LinkHub.live_refresh(); return shown(find("livecodefield:Streaming PC (pretend)")) }, function () { return LinkHub.live_json })
        step("link home wrong code", function () {
            st.wrongCode = st.pairCode === "314159" ? "271828" : "314159"
            find("livecodefield:Streaming PC (pretend)").text = st.wrongCode
            find("livetyped:Streaming PC (pretend)").clicked()
        })
        waitFor("a wrong code ends the pairing and says how to go on", function () { LinkHub.live_refresh(); return !shown(find("livecodefield:Streaming PC (pretend)")) && JSON.parse(LinkHub.live_json).note.indexOf("Wrong code") === 0 && shown(find("livenewcode")) }, function () { return LinkHub.live_json })
        step("", function () { st.pairCode = LinkHub.live_test_partner_asks() })
        waitFor("the next code is asked for", function () { LinkHub.live_refresh(); return shown(find("livecodefield:Streaming PC (pretend)")) }, function () { return LinkHub.live_json })
        step("link home used code", function () {
            find("livecodefield:Streaming PC (pretend)").text = st.wrongCode
            find("livetyped:Streaming PC (pretend)").clicked()
            check("a code typed before isn't sent again, and the page says so", LinkHub.live_error.indexOf("tried already") > 0 && shown(find("livecodefield:Streaming PC (pretend)")), LinkHub.live_error)
            find("livecodefield:Streaming PC (pretend)").text = st.pairCode
            find("livetyped:Streaming PC (pretend)").clicked()
        })
        waitFor("the two PCs pair", function () { LinkHub.live_refresh(); return find("livestate:Streaming PC (pretend)").text === "Paired and connected" }, function () { return find("livestate:Streaming PC (pretend)").text })
        step("link home ways", function () {
            check("a new pairing starts as Send, with the Stream mix", find("liveway:Streaming PC (pretend):send").primary && find("livemix:Streaming PC (pretend):stream").primary)
            check("and says what it sends", find("livesound:Streaming PC (pretend)").text.indexOf("Sending Stream mix") === 0 && find("livesound:Streaming PC (pretend)").text.indexOf("Locked.") > 0, find("livesound:Streaming PC (pretend)").text)
            find("liveway:Streaming PC (pretend):both").clicked()
            check("Both can be picked", find("liveway:Streaming PC (pretend):both").primary)
            check("the other PC sends to this one too", LinkHub.live_test_partner_way("both"))
        })
        waitFor("sound from the other PC plays here", function () { LinkHub.live_refresh(); return find("livesound:Streaming PC (pretend)").text.indexOf("You hear its sound") > 0 }, function () { return find("livesound:Streaming PC (pretend)").text })
        step("link home mix", function () {
            find("livemix:Streaming PC (pretend):voicechat").clicked()
            check("the mix to send can be changed", find("livemix:Streaming PC (pretend):voicechat").primary && find("livesound:Streaming PC (pretend)").text.indexOf("Sending Voice chat mic") === 0, find("livesound:Streaming PC (pretend)").text)
            find("liveway:Streaming PC (pretend):receive").clicked()
            check("Receive only hides the mix choice", !shown(find("livemix:Streaming PC (pretend):stream")))
            find("liveway:Streaming PC (pretend):both").clicked()
            find("liveshow:Streaming PC (pretend)").clicked()
            check("Show shows the address", shown(find("liveaddress:Streaming PC (pretend)")) && find("liveaddress:Streaming PC (pretend)").text.indexOf("127.0.0.1:") === 0, find("liveaddress:Streaming PC (pretend)").text)
        })
        step("link home mutes", function () {
            check("Link starts unmuted", !LinkHub.live_send_muted && !LinkHub.live_receive_muted && !shown(find("livemuted")) && shown(find("livemutesend")))
            find("livemutesend").clicked()
            check("sending can be muted for every PC", LinkHub.live_send_muted && JSON.parse(LinkHub.live_json).sendMuted === true && shown(find("livemuted"))
                  && find("livemuted").text.indexOf("Sending is muted") === 0 && find("livemutesend").text === "Unmute what this PC sends", find("livemuted").text)
            check("and that's saved, to stay muted after a restart", st.settings.link_send_muted && diagnostics.saved_settings().indexOf("\"link_send_muted\": true") >= 0)
            find("livemutereceive").clicked()
            check("playing too, and it says both", LinkHub.live_receive_muted && JSON.parse(LinkHub.live_json).receiveMuted === true && find("livemuted").text.indexOf("both ways") > 0)
            var r = findIn(win.contentItem, "remotebridge")
            check("a shortcut can unmute it", r.act(JSON.stringify({ do: "link", how: "unmute", way: "send" })) === "ok Unmuted" && !LinkHub.live_send_muted
                  && JSON.parse(LinkHub.live_json).sendMuted === false && find("livemuted").text.indexOf("Playing is muted") === 0)
            check("muting twice stays muted", r.act(JSON.stringify({ do: "link", how: "mute", way: "receive" })) === "ok Muted" && LinkHub.live_receive_muted)
            find("livemutereceive").clicked()
            check("unmuted both ways", !LinkHub.live_receive_muted && !shown(find("livemuted")) && !st.settings.link_receive_muted
                  && diagnostics.saved_settings().indexOf("\"link_receive_muted\": false") >= 0)
            check("the Link keys are listed", ["linksend", "linkreceive"].every((id) => JSON.parse(ShortcutKeys.keys_json).some((k) => k.id === id && k.group === "Lantern Link")))
            check("nothing else is turned down", r.act(JSON.stringify({ do: "link", how: "mute", way: "both" })).indexOf("no ") === 0 && !LinkHub.live_send_muted)
        })
        step("link home hide", function () {
            find("liveshow:Streaming PC (pretend)").clicked()
            check("and Hide hides it again", !shown(find("liveaddress:Streaming PC (pretend)")))
        })
        shot("midnight-link-home")
        // ---- Video, both ways, with made-up pictures ----
        waitFor("a PC that can take video offers to show it something", function () { LinkHub.live_refresh(); return shown(vid("screen")) }, function () { return LinkHub.live_json })
        step("link video", function () {
            check("nothing is shown yet, and no bar or window is there", !shown(findIn(win.contentItem, "showing")) && win.trayStopText === "" && findIn(win.contentItem, "linkvideo").windows.count === 0)
            check("it says how to see that PC's screen here", shown(vid("nothing")) && vid("nothing").text.indexOf("start it on that PC") > 0)
            vid("screen").clicked()
            check("Show a screen opens its choices, and shows nothing by itself", shown(vid("setup")) && pc().video.out === "", LinkHub.live_json)
        })
        waitFor("this PC's screens are listed", function () { return shown(vid("thing")) && vid("thing").count === 1 && vid("start").enabled }, function () { return LinkHub.live_video_things() })
        shot("midnight-link-video-setup")
        step("link video start", function () {
            check("it warns that everything on it can be seen", vid("about").text.indexOf("private messages too") > 0, vid("about").text)
            vid("start").clicked()
            check("Start showing starts it", pc().video.out !== "" && !shown(vid("setup")), LinkHub.live_json)
        })
        waitFor("it waits for Watch over there", function () { LinkHub.live_refresh(); return pc().video.out === "waiting" && vid("state").text.indexOf("nobody has pressed Watch there yet") > 0 }, function () { return vid("state").text })
        step("link video bar", function () {
            var bar = findIn(win.contentItem, "showing")
            check("a bar says so on every page", shown(bar) && bar.text.indexOf("Showing") === 0 && bar.text.indexOf("Streaming PC (pretend)") > 0, bar.text)
            check("the tray too, with a way to stop", win.trayShowing && win.trayStopText === "Stop showing video" && win.trayTip === "Showing your screen to Streaming PC (pretend)", win.trayTip)
            check("the other PC presses Watch", LinkHub.live_test_partner_watch(true))
        })
        waitFor("pictures go there", function () { LinkHub.live_refresh(); return pc().video.out === "on" && pc().video.w > 0 && vid("state").text.indexOf(" a second") > 0 }, function () { return vid("state").text }, 100)
        step("link video quality", function () {
            findIn(root, "videosize:" + pc().id + ":720").clicked()
            check("a smaller size can be picked", pc().video.rows === 720 && findIn(root, "videosize:" + pc().id + ":720").primary, LinkHub.live_json)
            check("a size that isn't offered is turned down", !LinkHub.live_video_quality(pc().id, 555, 60, false) && pc().video.rows === 720)
        })
        waitFor("and the pictures follow", function () { LinkHub.live_refresh(); return pc().video.h === 720 }, function () { return LinkHub.live_json }, 100)
        shot("midnight-link-video-on")
        step("link video stop", function () {
            findIn(win.contentItem, "showing:stop").clicked()
            check("Stop showing on the bar ends it", pc().video.out === "" && !shown(findIn(win.contentItem, "showing")) && win.trayStopText === "", LinkHub.live_json)
            check("the other PC shows its window", LinkHub.live_test_partner_video("window") === "")
        })
        waitFor("this PC is offered to watch", function () { LinkHub.live_refresh(); return shown(vid("watch")) && vid("offer").text === "Streaming PC (pretend) is showing a window" }, function () { return LinkHub.live_json })
        step("link video watch", function () {
            check("nothing opens until Watch", videoWindow() === null)
            vid("watch").clicked()
            check("Watch becomes Stop watching", shown(vid("unwatch")) && !shown(vid("watch")))
        })
        waitFor("a window of its own shows the picture", function () { return videoWindow() !== null && videoWindow().pictureW === 1000 && videoWindow().pictureH === 700 }, function () { return videoWindow() ? videoWindow().pictureW + " x " + videoWindow().pictureH : "no window" }, 100)
        step("link video window", function () {
            check("named after that PC", videoWindow().title === "Streaming PC (pretend): window" && !videoWindow().gone, videoWindow().title)
            videoWindow().close()
        })
        waitFor("closing it stops watching", function () { LinkHub.live_refresh(); return videoWindow() === null && pc().video.watching === false && shown(vid("watch")) }, function () { return LinkHub.live_json })
        step("", function () { vid("watch").clicked() })
        waitFor("it can be watched again", function () { return videoWindow() !== null && videoWindow().pictureW > 0 }, function () { return LinkHub.live_json }, 100)
        step("link video ended there", function () { LinkHub.live_test_partner_video("") })
        waitFor("when it stops there, the window goes", function () { LinkHub.live_refresh(); return videoWindow() === null && pc().video.offered === "" }, function () { return LinkHub.live_json })
        step("link video off", function () {
            check("a camera can be shown", LinkHub.live_video_start(pc().id, "camera", "c1") === "", LinkHub.live_json)
            find("liveway:Streaming PC (pretend):off").clicked()
        })
        waitFor("Off stops it", function () { LinkHub.live_refresh(); return pc().video.out === "" && !shown(findIn(win.contentItem, "showing")) }, function () { return LinkHub.live_json })
        step("", function () { find("liveway:Streaming PC (pretend):both").clicked() })
        // ---- Files, both ways, between here and the pretend PC ----
        waitFor("files can be sent to it", function () { LinkHub.live_refresh(); return shown(file("send")) }, function () { return LinkHub.live_json })
        step("link files", function () {
            check("nothing is asked yet", !shown(file("in:title")) && !shown(file("out:title")))
            check("files can be dropped on its card", file("droparea").enabled && file("droparea").parent === find("livepc:Streaming PC (pretend)"))
            check("the usual place is named", find("livefilesfolder").text.indexOf("\"Lantern Link\" in your Downloads") > 0 && !shown(find("livefilesreset")), find("livefilesfolder").text)
            check("only files on this PC", LinkHub.live_files_send(pc().id, JSON.stringify(["https://example.com/a.jpg"])).indexOf("Save it here first") > 0)
            check("that PC sends a file", LinkHub.live_test_partner_sends("Holiday plans.txt") === "")
        })
        waitFor("this PC asks before saving", function () { LinkHub.live_refresh(); return shown(file("in:yes")) && file("in:title").text === "Streaming PC (pretend) wants to send you \"Holiday plans.txt\"" }, function () { return LinkHub.live_json })
        waitFor("the buttons are ready", function () { return file("in:no").text === "No thanks" && shown(file("in:elsewhere")) && !shown(file("in:reveal")) })
        shot("midnight-link-files-ask")
        step("", function () { check("it says where they go", file("in:where").text.indexOf("They go into the folder \"Lantern Link\"") > 0, file("in:where").text) })
        step("link files hidden", function () { check("a camera is shown", LinkHub.live_video_start(pc().id, "camera", "c1") === "") })
        waitFor("the name is hidden while something is shown", function () { LinkHub.live_refresh(); return file("in:title").text.indexOf("Holiday") < 0 && shown(file("in:reveal")) }, function () { return file("in:title").text })
        pause(500)
        step("", function () { file("in:reveal").clicked() })
        waitFor("Show tells it", function () { LinkHub.live_refresh(); return file("in:title").text.indexOf("Holiday") > 0 && !shown(file("in:reveal")) }, function () { return file("in:title").text })
        step("", function () { LinkHub.live_video_stop(pc().id) })
        pause(500)
        step("", function () { file("in:yes").clicked() })
        waitFor("Save saves it", function () { LinkHub.live_refresh(); return file("in:yes").text === "Show in folder" && shown(file("in:yes")) && !shown(file("in:always")) }, function () { return LinkHub.live_json })
        pause(500)
        step("", function () { file("in:no").clicked() })
        waitFor("OK puts it away", function () { LinkHub.live_refresh(); return !shown(file("in:title")) })
        step("link files folder", function () {
            check("a folder can be kept for all", LinkHub.live_files_folder("file:///tmp/My%20files") && st.settings.link_files_folder === "/tmp/My files" && diagnostics.saved_settings().indexOf("\"link_files_folder\": \"/tmp/My files\"") > 0, st.settings.link_files_folder)
            check("it's shown", find("livefilesfolder").text.indexOf("/tmp/My files") > 0 && shown(find("livefilesreset")))
            check("not just any words", !LinkHub.live_files_folder("somewhere") && LinkHub.files_folder === "/tmp/My files")
            find("livefilesreset").clicked()
            check("Use Downloads puts it back", st.settings.link_files_folder === "" && LinkHub.files_folder === "")
        })
        step("", function () { check("a file goes the other way", LinkHub.live_files_send(pc().id, JSON.stringify([LinkHub.live_test_file()])) === "") })
        waitFor("it waits for a yes there", function () { LinkHub.live_refresh(); return shown(file("out:no")) && file("out:no").text === "Stop" && !shown(file("send")) }, function () { return LinkHub.live_json })
        waitFor("the other PC says yes", function () { return LinkHub.live_test_partner_takes(true) })
        waitFor("it's there", function () { LinkHub.live_refresh(); return pc().files.out.state === "done" }, function () { return LinkHub.live_json })
        shot("midnight-link-files-sent")
        pause(500)
        step("", function () { file("out:no").clicked() })
        waitFor("and Send files is back", function () { LinkHub.live_refresh(); return shown(file("send")) && !shown(file("out:title")) })
        step("link home remove", function () {
            find("liveforget:Streaming PC (pretend)").clicked()
            check("Remove asks first", shown(find("liveforgetask:Streaming PC (pretend)")) && !shown(find("liveforget:Streaming PC (pretend)")) && pc().saved)
            find("liveforgetno:Streaming PC (pretend)").clicked()
            LinkHub.live_refresh()
            check("Keep it changes nothing", pc().saved && !shown(find("liveforgetask:Streaming PC (pretend)")) && shown(find("liveforget:Streaming PC (pretend)")))
            find("liveforget:Streaming PC (pretend)").clicked()
            find("liveforgetyes:Streaming PC (pretend)").clicked()
            LinkHub.live_refresh()
            check("Remove unpairs it", !shown(find("liveforget:Streaming PC (pretend)")))
        })
        step("link home rename", function () {
            find("liverename").clicked()
            check("Rename opens a name field", shown(find("livenamefield")) && !shown(find("livethispc")))
            find("livenamefield").text = "  Desk PC  "
            find("livenamesave").clicked()
            check("the name is saved", st.settings.link_pc_name === "Desk PC", st.settings.link_pc_name)
            check("and Link goes on with it", LinkHub.live_running, LinkHub.live_error)
        })
        waitFor("other PCs now see the new name", function () { LinkHub.live_refresh(); return find("livethispc").text === "Desk PC" }, function () { return find("livethispc").text })
        step("link home rename back", function () {
            find("liverename").clicked()
            check("the field starts with the current name", find("livenamefield").text === "Desk PC", find("livenamefield").text)
            find("livenamefield").text = ""
            find("livenamesave").clicked()
            check("an empty name goes back to the neutral one", st.settings.link_pc_name === "")
        })
        step("link home: a damaged key", function () {
            check("no new key is offered while the key works", !shown(find("livenewkey")) && !LinkHub.live_new_key())
            find("livetoggle").flip()
            check("switched off is saved too", !LinkHub.live_running && !st.settings.link_home_on && diagnostics.saved_settings().indexOf("\"link_home_on\": false") > 0)
            check("(the key is damaged for this test)", LinkHub.live_test_damage_key())
            find("livetoggle").flip()
            check("a damaged key stops Link and says so", !LinkHub.live_running && LinkHub.live_error.indexOf("damaged") > 0, LinkHub.live_error)
            check("a new key is offered", shown(find("livenewkey")) && !shown(find("livenewkeyask")))
            find("livenewkey").clicked()
            check("it asks first and says to pair again", shown(find("livenewkeyask")) && !LinkHub.live_running)
        })
        shot("midnight-link-new-key")
        step("link home: a new key", function () {
            find("livenewkeyno").clicked()
            check("Not now changes nothing", LinkHub.live_key_damaged && !shown(find("livenewkeyask")))
            find("livenewkey").clicked()
            find("livenewkeyyes").clicked()
            check("a yes makes the key and Link starts", LinkHub.live_running && !LinkHub.live_key_damaged && LinkHub.live_error === "", LinkHub.live_error)
        })
        waitFor("and other PCs see that again", function () { LinkHub.live_refresh(); return find("livethispc").text === "Gaming PC (pretend)" }, function () { return find("livethispc").text })
        // A PC in another home, with a pretend router that lets Link in.
        step("link away", function () {
            check("\"Link with a PC in another home\" is there and off", shown(find("liveaway")) && !find("liveaway").checked && shown(find("liveawayoff")))
            check("while it's off nothing can be typed", !shown(find("liveawayaddress")))
            check("a pretend router", LinkHub.net_test_router("open"))
            find("liveaway").flip()
            LinkHub.live_refresh()
            check("switching it on reaches Link", JSON.parse(LinkHub.live_json).awayOn === true && find("liveaway").checked)
            check("an address can be typed then", shown(find("liveawayaddress")) && shown(find("liveawayconnect")))
        })
        waitFor("the router lets Link in", function () { LinkHub.live_refresh(); return find("liverouter").text.indexOf("Your router lets Lantern Link in") === 0 }, function () { return find("liverouter").text })
        step("", function () { find("livepublicshow").clicked(); find("liveaway").forceActiveFocus() })
        shot("midnight-link-away")
        step("link away address", function () {
            find("livepublicshow").clicked()
            check("this home's internet address is hidden until Show", shown(find("livepublicshow")) && !shown(find("livepublic")))
            find("livepublicshow").clicked()
            check("Show shows it, with Link's port", shown(find("livepublic")) && find("livepublic").text.indexOf("203.0.113.7:") === 0, find("livepublic").text)
            find("livepublicshow").clicked()
            check("Hide hides it", !shown(find("livepublic")))
            find("liveawayaddress").text = "192.168.1.20"
            find("liveawayconnect").clicked()
            check("an address at home is turned down, with why", shown(find("liveerror")) && find("liveerror").text.indexOf("address at home") > 0, find("liveerror").text)
            find("liveawayaddress").text = "81.2.69.1600"
            find("liveawayconnect").clicked()
            check("a typo is turned down too", shown(find("liveerror")) && !JSON.parse(LinkHub.live_json).reaching, find("liveerror").text)
            find("liveawayaddress").text = ""
            find("liveaway").flip()
            LinkHub.live_refresh()
            check("switching it off stops it", JSON.parse(LinkHub.live_json).awayOn === false && shown(find("liveawayoff")) && !shown(find("liverouter")))
        })
        step("link home off", function () {
            find("livetoggle").flip()
            check("switching it off stops Link at home", !LinkHub.live_running && shown(find("liveoff")))
            LinkHub.live_test_partner(false)
            win.setDemo(true)
        })
        wait()

        // Mic page controls
        step("", function () { win.page = 3 })
        wait(); wait()
        step("mic knobs", function () {
            check("Mic page is ready with a pretend Mic", !shown(findIn(st.pageItem(3), "emptystate")))
            var k = find("knob:mic.gain")
            check("gain knob writes the setting", k.setValue(16) && near(v("mic.gain"), 16), v("mic.gain"))
            k.setValue(15.4)
            check("there is a starting point for a Mic", shown(find("startpoint:lantern")) && !shown(find("startpoint:undo")))
            var hadMonitor = v("headphones.monitor"), hadThr = v("compressor.threshold")
            find("startpoint:lantern").clicked()
            check("Lantern's starting point is put on", near(v("mic.gain"), 16) && near(v("compressor.threshold"), -28) && near(v("mic.output_gain"), 5), v("mic.gain") + " " + v("compressor.threshold"))
            check("and one press takes it back", shown(find("startpoint:undo")))
            find("startpoint:undo").clicked()
            check("everything is as it was before", near(v("compressor.threshold"), hadThr) && near(v("mic.output_gain"), 0) && !shown(find("startpoint:undo")), v("compressor.threshold"))
            k.setValue(15.4)
            check("knob values snap to the setting's steps", near(v("mic.gain"), 15), v("mic.gain"))
            check("the Mic's gain range is the Mic's own", k.spec.min === 3 && k.spec.max === 20, JSON.stringify(k.spec))
            var ok = DeviceHub.set_value("mic.gain", 21)
            check("a value out of range is refused", !ok && near(v("mic.gain"), 15) && DeviceHub.last_error !== "", DeviceHub.last_error)
            check("an unknown setting is refused", !DeviceHub.set_value("mic.loudness", 1))
            check("Studio-only controls are off for a Mic", !DeviceHub.has("studio.phantom"))
            var parts = ["mic", "eq", "gate", "compressor", "deesser", "exciter", "bass", "subwoofer", "suppressor"]
            var missing = parts.filter(function (g) { var i = find("info:" + g); return !i || i.text === "" })
            check("each part of the Mic page has a plain (?) explanation", missing.length === 0, missing.join(", "))
        })
        step("mic EQ", function () {
            var eq = find("eqgraph:eq")
            check("EQ curve shows", shown(eq))
            check("the EQ has nine bands", shown(find("eqhandle:eq:9")) && find("eqhandle:eq:10") === null)
            check("the EQ view can be picked", shown(find("choice:eq.mode")))
            check("dragging a band moves it", eq.moveBand(3, 2000, 6) && near(v("eq.band3.freq"), 2000) && near(v("eq.band3.gain"), 6))
            eq.picked = 3
            check("EQ curve rises where the band is boosted", eq.totalDb(2000) > 4 && Math.abs(eq.totalDb(20000)) < 3, eq.totalDb(2000).toFixed(2))
            var with3 = eq.totalDb(2000)
            DeviceHub.set_value("eq.band3.on", 0)
            check("turning a band off takes it out of the curve", with3 - eq.totalDb(2000) > 5, (with3 - eq.totalDb(2000)).toFixed(2))
            DeviceHub.set_value("eq.band3.on", 1)
            DeviceHub.set_value("eq.band3.type", 1)
            check("a cut has no gain of its own", Math.abs(eq.handleDb(eq.values[2])) < 1e-6 && eq.totalDb(18000) < -6, eq.totalDb(18000).toFixed(2))
            check("the keys can't change a cut's gain", !eq.nudgeGain(1))
            DeviceHub.set_value("eq.band3.type", 4)
            check("Tab reaches the EQ graph, and it's a slider to screen readers", eq.activeFocusOnTab && eq.Accessible.role === Accessible.Slider)
            var g = v("eq.band3.gain")
            check("the up key raises the picked band's gain a step", eq.nudgeGain(1) && v("eq.band3.gain") > g, g + " -> " + v("eq.band3.gain"))
            eq.nudgeGain(-1)
            check("and the down key lowers it again", near(v("eq.band3.gain"), g), v("eq.band3.gain"))
        })
        wait()
        step("mic EQ band controls", function () {
            var q = find("knob:eq.band3.q")
            check("the picked band's controls follow the pick", q !== null && shown(q))
            check("band width knob works", q.setValue(2.5) && near(v("eq.band3.q"), 2.5), v("eq.band3.q"))
            find("choice:eq.band3.type").choose(5)
            check("band shape can be changed", near(v("eq.band3.type"), 5))
            check("a section the Mic doesn't have is hidden", !shown(find("section:limiter")) && find("knob:limiter.threshold") === null)
        })
        step("reset a section", function () {
            find("knob:gate.threshold").setValue(-20)
            check("gate threshold changed", near(v("gate.threshold"), -20))
            var n = DeviceHub.reset_group("gate")
            check("Reset puts a section back to its defaults", near(v("gate.threshold"), -50) && n > 0, v("gate.threshold"))
            var sw = find("toggle:compressor.on")
            check("a switch tells screen readers it's on", sw.Accessible.role === Accessible.CheckBox && sw.Accessible.checked === true)
            sw.flip()
            check("a section's switch turns it off", near(v("compressor.on"), 0))
            check("a switch tells screen readers it's off", sw.Accessible.checked === false)
            sw.flip()
            check("...and on again", sw.Accessible.checked === true)
        })
        step("a click doesn't leave a focus ring", function () {
            var sw = find("toggle:compressor.on")
            var fl = sw; while (fl && fl.contentY === undefined) fl = fl.parent
            if (fl) fl.contentY = Math.max(0, Math.min(fl.contentHeight - fl.height, sw.mapToItem(fl.contentItem, 0, 0).y - 40))
            var p = sw.mapToItem(null, 20, sw.height / 2)
            check("a mouse click reaches a switch", diagnostics.drag(p.x, p.y, p.x, p.y, 1) && near(v("compressor.on"), 0))
            check("clicking a switch doesn't give it a focus ring", !sw.activeFocus && !findIn(sw, "focusring").visible)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
            check("clicking it again turns it back on", near(v("compressor.on"), 1))
            if (fl) fl.contentY = 0
        })
        step("lighting", function () {
            st.tabBefore = [win.page, st.pageItem(3).tab]
            win.page = 3; st.pageItem(3).tab = 1
            find("choice:light.mode").choose(4)
            check("light style can be changed", near(v("light.mode"), 4) && find("lightring").s.mode === "Meter up", find("lightring").s.mode)
            const color2Before = v("light.color2")
            DeviceHub.set_value("light.color2", v("light.color1"))
            check("two equal colours are pointed out", shown(find("light:same")))
            DeviceHub.set_value("light.color2", color2Before)
            check("and not when they differ", !shown(find("light:same")))
            check("keeping the lights on is offered, off by default", shown(find("miclights")) && !SoundHub.mic_lights)
            find("miclights").flip()
            check("it can be turned on", SoundHub.mic_lights)
            find("miclights").flip()
            check("and off", !SoundHub.mic_lights)
            check("a voice style shows its knobs", shown(find("knob:light.meter_sensitivity")) && shown(find("light:about")))
            find("choice:light.mode").choose(1)
            check("a rainbow doesn't ask for colours or a voice", !shown(find("swatches:light.color1")) && !shown(find("knob:light.meter_sensitivity")) && shown(find("knob:light.speed")))
            find("choice:light.mode").choose(4)
            check("the Mic has its eight light styles", find("lightring").modes.length === 8)
            find("choice:light.mute_mode").choose(2)
            DeviceHub.set_value("mic.mute", 1)
            check("lights off when muted stops the preview", !find("lightring").moving)
            DeviceHub.set_value("mic.mute", 0)
            find("choice:light.mute_mode").choose(1)
            find("swatches:light.color1").pick(0xffb547)
            check("light colour can be picked", near(v("light.color1"), 0xffb547))
            check("an impossible colour is refused", !DeviceHub.set_value("light.color1", 0x1000000))
            st.pageItem(3).tab = st.tabBefore[1]; win.page = st.tabBefore[0]
        })

        // Studio-only parts
        step("studio", function () {
            var s = win.devices.find((d) => d.kind === "studio")
            check("picking the Studio works", DeviceHub.select(s.id) && DeviceHub.current_kind === "studio")
            check("Studio has phantom power", DeviceHub.has("studio.phantom"))
            check("each device keeps its own settings", !near(v("mic.gain"), 15), v("mic.gain"))
            check("the Studio's gain goes higher than the Mic's", JSON.parse(DeviceHub.spec("mic.gain")).max === 69)
            check("the Studio has its own light styles", JSON.parse(DeviceHub.spec("light.mode")).options.length === 3)
        })
        // The light style box follows the picked device, also when both
        // devices hold the same style number (their lists differ).
        step("light style box", function () {
            var studio = DeviceHub.current_id
            st.studioLightBefore = v("light.mode")
            DeviceHub.set_value("light.mode", 1)
            DeviceHub.select(win.devices.find((d) => d.kind === "mic").id)
            st.micLightBefore = v("light.mode")
            DeviceHub.set_value("light.mode", 1)
            DeviceHub.select(studio)
            st.pageItem(3).tab = 1
        })
        wait()
        step("", function () {
            var box = find("choice:light.mode")
            check("the light style box shows the picked device's own style", box.currentIndex === 1 && box.currentText === "Peak meter"
                  && find("lightring").s.mode === "Peak meter", box.currentText + " / " + find("lightring").s.mode)
            // A pick the device refuses (here a style only the Mic has) goes
            // back to the style that's really set.
            box.currentIndex = 3
            box.activated(3)
            check("a refused light style goes back to the one that's set", near(v("light.mode"), 1) && box.currentIndex === 1 && box.currentText === "Peak meter",
                  box.currentIndex + " " + box.currentText)
            box.currentIndex = 2
            box.activated(2)
            check("a light style picked in the box is used", near(v("light.mode"), 2) && box.currentIndex === 2, v("light.mode"))
            DeviceHub.set_value("light.mode", 0)
            Theme.name = "daylight"
        })
        waitFor("a steady light ring is drawn again when the art style changes", function () { return find("lightring").drawnLight })
        step("", function () { Theme.name = "midnight" })
        waitFor("and again when it changes back", function () { return !find("lightring").drawnLight })
        step("", function () {
            var studio = DeviceHub.current_id
            DeviceHub.set_value("light.mode", st.studioLightBefore)
            DeviceHub.select(win.devices.find((d) => d.kind === "mic").id)
            DeviceHub.set_value("light.mode", st.micLightBefore)
            DeviceHub.select(studio)
            st.pageItem(3).tab = 0
        })
        step("ready-made voice EQ", function () {
            var d = find("eqpreset:voice")
            check("ready-made voice EQs show on the Mic page", shown(d) && d.count === 7, d.count)
            d.activated(1)
            check("a voice EQ goes on the mic", d.displayText === "Deeper voice" && near(v("eq.band3.gain"), -3) && near(v("eq.band1.freq"), 70), d.displayText)
            find("knob:eq.band" + find("eqgraph:eq").picked + ".freq").nudge(1)
            check("changing a band makes it your own again", d.displayText === "Your own")
            var fk = find("knob:eq.band" + find("eqgraph:eq").picked + ".freq")
            fk.setValue(2540)
            check("typing a frequency starts from the exact one", fk.text(fk.value) === "2.5 kHz" && fk.exactText() === "2540 Hz" && near(fk.typed(fk.exactText()), 2540), fk.exactText())
            find("eqpreset:undo:voice").go()
        })
        wait()
        step("", function () { win.page = 4 })
        wait(); wait()
        step("headphones", function () {
            check("hearing your mic with its effects can be switched", shown(find("toggle:headphones.fx")))
            check("newer firmware shows an EQ for each ear, not bass, mids and treble",
                  shown(find("eqgraph:headphones.eq.left")) && find("band:headphones.eq.bass.amount") !== null && !shown(find("band:headphones.eq.bass.amount")))
            var port = JSON.parse(DeviceHub.second_port_json)
            check("a Studio shows its second port, marked Experimental", shown(find("section:secondport")) && shown(find("portexperimental")))
            check("the pretend second computer's apps show with their channels", port.connected && port.apps.length === 3
                  && find("port:status").text.indexOf("Playing on it") >= 0, DeviceHub.second_port_json)
            var dl = find("port:driverless")
            check("driverless mode shows as a switch", shown(dl) && !dl.on && v("studio.driverless") === 0)
            dl.flip()
            check("changing driverless mode asks first and changes nothing yet", shown(find("port:driverlessask")) && v("studio.driverless") === 0)
            find("port:driverlessno").clicked()
            check("keeping it as it is changes nothing", !shown(find("port:driverlessask")) && v("studio.driverless") === 0)
            dl.flip()
            find("port:driverlessyes").clicked()
            check("saying yes turns driverless mode on", v("studio.driverless") === 1 && !shown(find("port:driverlessask")) && find("port:driverless").on)
            dl.flip()
            find("port:driverlessyes").clicked()
            check("and off again", v("studio.driverless") === 0)
            check("hearing the second port can be switched and its volume turned", shown(find("toggle:studio.link_monitor")) && shown(find("knob:studio.link_monitor_volume"))
                  && near(v("studio.link_monitor_volume"), 80) && DeviceHub.set_value("studio.link_monitor_volume", 50) && near(v("studio.link_monitor_volume"), 50))
            DeviceHub.set_value("studio.link_monitor_volume", 80)
            check("each app on the second computer has a channel to pick", find("portapp:Game").currentText === "Link 1")
            check("an app moves to another channel", DeviceHub.move_port_app("Game", 3) && JSON.parse(DeviceHub.second_port_json).apps[0].channelName === "Link 3")
            check("only real channels and apps", !DeviceHub.move_port_app("Game", 5) && !DeviceHub.move_port_app("Nobody", 1) && DeviceHub.last_error !== "")
            DeviceHub.move_port_app("Game", 1)
            check("pretend gear has no Check again button", !shown(find("port:check")))
            check("the mix going out and where the second port plays can be picked", shown(find("port:out")) && shown(find("port:in"))
                  && find("port:out").currentText === "Nothing" && find("port:in").currentText === "Nowhere", find("port:out").currentText)
        })
        shot("midnight-second-port")
        step("", function () {
            var hp = st.pageItem(4)
            hp.setLinked(true)
        })
        wait()
        step("headphone EQ linked", function () {
            var eq = find("eqgraph:headphones.eq.left")
            check("linked shows one EQ", findIn(st.pageItem(4), "eqgraph:headphones.eq.right") === null)
            check("one EQ for both ears", eq.moveBand(4, 1000, 4) && near(v("headphones.eq.left.band4.gain"), 4) && near(v("headphones.eq.right.band4.gain"), 4)
                  && near(v("headphones.eq.right.band4.freq"), 1000))
            eq.picked = 4
        })
        wait()
        step("headphone EQ linked band controls", function () {
            find("knob:headphones.eq.left.band4.q").setValue(3)
            check("band controls change both ears too", near(v("headphones.eq.left.band4.q"), 3) && near(v("headphones.eq.right.band4.q"), 3))
            st.pageItem(4).setLinked(false)
        })
        wait()
        // Ready-made EQs (eq_presets.rs).
        step("ready-made headphone EQ", function () {
            var d = find("eqpreset:headphones")
            check("your own EQ isn't called a ready-made one", d.displayText === "Your own" && d.currentIndex === -1, d.displayText)
            st.gainBefore = v("headphones.eq.left.band4.gain")
            d.activated(1)
            check("picking More bass shows it", d.displayText === "More bass" && find("eqpreset:about:headphones").text !== "", d.displayText)
            check("its bass rises a little at a time", near(v("headphones.eq.left.band1.gain"), 3) && DeviceHub.ramping, v("headphones.eq.left.band1.gain"))
        })
        waitFor("the ready-made EQ goes on both ears", function () { return near(v("headphones.eq.left.band1.gain"), 5) && near(v("headphones.eq.right.band1.gain"), 5) })
        wait()
        shot("headphones-preset")
        step("", function () {
            check("a ready-made EQ can be undone", shown(find("eqpreset:undo:headphones")))
            find("eqpreset:undo:headphones").go()
        })
        waitFor("Undo brings your own EQ back", function () { return near(v("headphones.eq.left.band4.gain"), st.gainBefore) && find("eqpreset:headphones").displayText === "Your own" && !shown(find("eqpreset:undo:headphones")) },
                function () { return v("headphones.eq.left.band4.gain") + " " + st.gainBefore })

        // The one choice for any headphones, beside the device's own EQ.
        step("how everything sounds", function () {
            check("nothing is said about two EQs without a pick", !MixState.twoEqs && MixState.deviceEq)
            find("hear:sound").activated(1); MixState.pretendBeacnOut = true
            check("the device's own EQ on top of it is said", MixState.twoEqs && shown(find("hear:onlythis")))
            find("hear:onlythis").clicked()
        })
        waitFor("one press leaves only this one", function () { return !MixState.deviceEq && !shown(find("hear:onlythis")) && find("eqpreset:headphones").displayText === "Flat" })
        step("", function () { DeviceHub.undo_eq("headphones"); MixState.pretendBeacnOut = false; MixState.pickSound(0) })
        waitFor("and Undo brings the device's own back", function () { return MixState.deviceEq && near(v("headphones.eq.left.band4.gain"), st.gainBefore) })

        // Looking after the listener's ears (hearing.rs).
        step("hearing notes", function () {
            var hp = st.pageItem(4)
            var box = find("earnote")
            hp.freshVisit()
            check("no hearing note without a reason", !shown(box))
            find("eqgraph:headphones.eq.left").picked = 5
        })
        wait()
        step("", function () {
            find("eqgraph:headphones.eq.right").moveBand(5, 1250, 4)
            find("knob:headphones.eq.left.band5.gain").setValue(6)
            check("a boost of 6 dB says nothing", !shown(find("earnote")))
            find("knob:headphones.eq.left.band5.gain").setValue(6.5)
            check("a boost past 6 dB shows a note", shown(find("earnote")) && find("earnote:title").text.indexOf("big boost") >= 0, st.pageItem(4).earNote)
        })
        wait()
        shot("headphones-boost-note")
        step("", function () {
            var was = v("headphones.level")
            find("earnote:quieter").clicked()
            check("the note's button turns the volume down 3 dB and closes it", near(v("headphones.level"), was - 3) && !shown(find("earnote")), v("headphones.level"))
            DeviceHub.set_value("headphones.level", was)
            find("knob:headphones.eq.left.band5.gain").setValue(8)
            check("the same note shows once per visit", !shown(find("earnote")))
            find("eqgraph:headphones.eq.left").moveBand(5, 1250, -6)
            var other = v("headphones.eq.right.band5.gain")
            check("left and right never end more than 4 dB apart", near(other, -2), other)
            check("a note says the ears stay close", shown(find("earnote")) && find("earnote:title").text.indexOf("close together") >= 0)
        })
        wait()
        shot("headphones-ears-note")
        step("", function () {
            find("earnote:ok").clicked()
            check("OK closes the note", !shown(find("earnote")))
            find("eqgraph:headphones.eq.left").moveBand(5, 1250, 0); find("eqgraph:headphones.eq.right").moveBand(5, 1250, 0)
            st.pageItem(4).freshVisit()
        })
        // Tuned to your ears (ear_tuning.rs), with no sound played.
        step("ear tuning window", function () {
            var hp = st.pageItem(4), b = hp.earTestBox
            check("the ear tuning part shows, marked as experimental", shown(find("tuning:new")) && find("tuning:pick").currentIndex === 0)
            DeviceHub.set_value("headphones.mono", 1); DeviceHub.set_value("headphones.monitor", -30)
            find("tuning:new").clicked()
            check("the test starts by getting ready", b.opened && b.step === "fit" && b.pretend)
        })
        wait(); wait()
        shot("eartest-1-fit", true)
        step("", function () { findIn(st.pageItem(4).earTestBox.contentItem, "eartest:next1").clicked() })
        wait()
        shot("eartest-2-room", true)
        step("", function () {
            var b = st.pageItem(4).earTestBox
            b.pretend = false; b.micLevel = -1; b.listenAgain()
            for (var n = 0; n < 60; n++) b.roomTick()
            check("a mic that isn't heard yet doesn't make the room quiet", b.roomTicks === 0)
            b.micLevel = 0.05
            for (n = 0; n < 30; n++) b.roomTick()
            b.micLevel = -1
            for (n = 0; n < 100; n++) b.roomTick()
            check("nor one lost half-way", b.roomTicks === b.roomLength && b.roomPeak === 0)
            b.listenAgain(); b.micLevel = 0.05
            for (n = 0; n < 40; n++) b.roomTick()
            check("a mic that is heard does", b.roomTicks === b.roomLength && b.roomPeak > 0)
            b.listenAgain()
            b.micLevel = Qt.binding(function () { return st.pageItem(4).micLevel })
            b.pretend = Qt.binding(function () { return DeviceHub.current_id.indexOf("demo:") === 0 })
            check("a noise gate that hides the room is said plainly", b.roomHidden && findIn(b.contentItem, "eartest:room").text.indexOf("Listen for yourself") >= 0)
            findIn(b.contentItem, "eartest:next2").clicked()
            findIn(b.contentItem, "eartest:start").clicked()
        })
        waitFor("the listening test starts once the device is set up", function () { return EarTest.state === "running" })
        step("", function () {
            var b = st.pageItem(4).earTestBox
            check("the test runs, with mono and your own mic out of the headphones", b.step === "run" && EarTest.state === "running"
                  && v("headphones.mono") === 0 && v("headphones.monitor") === -100, b.step + " " + EarTest.state)
            check("the space bar can answer straight away", findIn(b.contentItem, "eartest:heard").activeFocus)
        })
        wait()
        shot("eartest-3-run", true)
        step("", function () {
            var b = st.pageItem(4).earTestBox
            EarTest.heard()
            findIn(b.contentItem, "eartest:pause").clicked()
            check("the test can pause", EarTest.state === "paused" && !findIn(b.contentItem, "eartest:heard").enabled)
            findIn(b.contentItem, "eartest:pause").clicked()
            check("and carry on", EarTest.state === "running")
            EarTest.finish_for_test()
        })
        wait()
        step("", function () {
            var b = st.pageItem(4).earTestBox
            check("the results show when it's done", b.step === "done" && b.shown[1][6] < b.shown[0][6], JSON.stringify(b.shown))
            check("mono is back, and your own mic is coming back gently", v("headphones.mono") === 1 && v("headphones.monitor") < -90, v("headphones.monitor"))
            DeviceHub.set_value("headphones.mono", 0)
        })
        waitFor("your own mic is back as it was", function () { return v("headphones.monitor") === -30 && !DeviceHub.ramping }, function () { return v("headphones.monitor") })
        shot("eartest-4-results", true)
        step("", function () {
            var b = st.pageItem(4).earTestBox
            b.nameField.text = "  "
            findIn(b.contentItem, "eartest:save").clicked()
            check("results need a name", b.opened && findIn(b.contentItem, "eartest:nameerror").text !== "")
            b.nameField.text = "At my desk"
            findIn(b.contentItem, "eartest:save").clicked()
            check("saving closes the window and uses the result", !b.opened && find("tuning:pick").displayText === "At my desk" && v("headphones.tuning") > 0, find("tuning:pick").displayText)
        })
        waitFor("the weaker ear gets more of the high sounds", function () { return !DeviceHub.ramping && v("headphones.eq.right.band8.gain") > v("headphones.eq.left.band8.gain") + 0.5 },
                function () { return v("headphones.eq.right.band8.gain") + " " + v("headphones.eq.left.band8.gain") })
        shot("headphones-tuned")
        step("", function () {
            var was = v("headphones.eq.right.band8.gain")
            find("knob:headphones.tuning.high").setValue(0)
            check("the knob takes the high sounds back out", v("headphones.eq.right.band8.gain") < was, v("headphones.eq.right.band8.gain") + " " + was)
            find("knob:headphones.tuning.high").setValue(50)
            find("tuning:results").clicked()
            check("saved results can be seen again", st.pageItem(4).earTestBox.opened && st.pageItem(4).earTestBox.step === "view")
            st.pageItem(4).earTestBox.close()
            check("results never leave the ear tuning file", diagnostics.saved_profiles().indexOf("At my desk") < 0)
        })
        waitFor("the EQ settles", function () { return !DeviceHub.ramping })
        step("", function () {
            st.pageItem(4).setLinked(true)
            check("one EQ for both ears turns the tuning off", v("headphones.tuning") === 0 && find("tuning:pick").currentIndex === 0)
            find("tuning:pick").activated(1)
            check("it can be picked again", v("headphones.tuning") > 0 && !st.pageItem(4).linked)
        })
        waitFor("the EQ settles again", function () { return !DeviceHub.ramping })
        step("", function () {
            var sec = find("tuning:pick"); while (sec && sec.renamePopup === undefined) sec = sec.parent
            find("tuning:rename").clicked()
            findIn(sec.renamePopup.contentItem, "tuningrename:field").text = "Old headphones"
            findIn(sec.renamePopup.contentItem, "tuningrename:ok").clicked()
            check("a result can be renamed", !sec.renamePopup.visible && find("tuning:pick").displayText === "Old headphones", find("tuning:pick").displayText)
            find("tuning:delete").clicked()
            check("deleting one asks first", sec.deletePopup.visible)
            findIn(sec.deletePopup.contentItem, "tuningdelete:ok").clicked()
            check("deleting it takes it out of the EQ", v("headphones.tuning") === 0 && sec.saved.length === 0 && sec.used === null, sec.saved.length)
            DeviceHub.undo_eq("headphones")
        })
        waitFor("everything is back as it was", function () { return !DeviceHub.ramping })
        step("", function () { st.pageItem(4).setLinked(false); st.pageItem(4).freshVisit() })
        wait()
        step("headphone EQ unlinked", function () {
            check("unlinking shows an EQ per ear", findIn(st.pageItem(4), "eqgraph:headphones.eq.right") !== null)
            var left = find("eqgraph:headphones.eq.left")
            left.moveBand(2, 63, -6)
            check("each ear on its own once unlinked", near(v("headphones.eq.left.band2.gain"), -6) && !near(v("headphones.eq.right.band2.gain"), -6))
            left.moveBand(2, 63, 99)
            check("EQ bands stop at their limits", near(v("headphones.eq.left.band2.gain"), 12), v("headphones.eq.left.band2.gain"))
            check("balance shows as words", find("knob:headphones.balance").text(0) === "Center" && find("knob:headphones.balance").text(-20) === "L 20")
            var sw = find("toggle:headphones.eq.linked")
            var fl = sw; while (fl && fl.contentY === undefined) fl = fl.parent
            fl.contentY = Math.max(0, Math.min(fl.contentHeight - fl.height, sw.mapToItem(fl.contentItem, 0, 0).y - 60))
            find("eqgraph:headphones.eq.right").forceActiveFocus(Qt.TabFocusReason)
        })
        wait()
        step("", function () {
            var sw = find("toggle:headphones.eq.linked")
            var p = sw.mapToItem(null, 20, 12)
            diagnostics.drag(p.x, p.y, p.x, p.y, 1)
        })
        wait(); wait()
        step("", function () {
            var sw = find("toggle:headphones.eq.linked")
            check("a click on Same EQ for both ears links them", st.pageItem(4).linked)
            check("focus in the right ear's EQ goes to the switch, not lost", sw.activeFocus, win.activeFocusItem)
            sw.focus = false
            st.pageItem(4).setLinked(false)
            var fl = sw; while (fl && fl.contentY === undefined) fl = fl.parent
            fl.contentY = 0
        })

        // Hear yourself, on a pretend device: nothing is listened to
        step("", function () { win.page = 3; st.pageItem(3).tab = 0 })
        wait()
        step("mic test", function () {
            check("with no recording there's nothing to play", !shown(find("mictest:new")) && !shown(find("mictest:old")) && MicTest.takes === 0)
            find("mictest:record").clicked()
            const at = find("mictest:output"), outs = JSON.parse(SoundHub.outputs_json)
            check("it plays on the computer's sound unless another is picked", at.currentIndex === 0 && at.count === outs.length + 1 && find("mictest:record").parent.parent.picked === "", at.count)
            check("Record starts one", MicTest.state === "recording" && find("mictest:record").text === "Stop and listen", MicTest.state)
        })
        waitFor("the bar fills while it records", function () { return MicTest.filled > 0.05 }, function () { return MicTest.filled })
        shot("midnight-mic-test-recording")
        step("", function () {
            find("mictest:record").clicked()
            check("stopping plays it back", MicTest.state === "playing" && MicTest.playing === 0 && MicTest.takes === 1 && shown(find("mictest:new")), MicTest.state)
            find("mictest:record").clicked()
        })
        waitFor("a second one records", function () { return MicTest.filled > 0.05 }, function () { return MicTest.filled })
        step("", function () {
            find("mictest:record").clicked()
            check("two are kept to compare", MicTest.takes === 2 && shown(find("mictest:old")), MicTest.takes)
            var gain = DeviceHub.value("mic.gain")
            MicTest.suggest = -4
            check("the gain can be set for you", shown(find("mictest:gain")) && find("mictest:gain").text.indexOf(String(gain - 4)) > 0, find("mictest:gain").text)
            find("mictest:gain").clicked()
            check("down goes at once", near(DeviceHub.value("mic.gain"), gain - 4) && !shown(find("mictest:gain")), DeviceHub.value("mic.gain"))
            MicTest.suggest = 100
            check("never past what the mic can do", find("mictest:gain").parent.gainNext === JSON.parse(DeviceHub.spec("mic.gain")).max)
            MicTest.suggest = 4
            find("mictest:gain").clicked()
            check("up goes 3 dB at a time", DeviceHub.value("mic.gain") <= gain - 1, DeviceHub.value("mic.gain"))
            st.gainBefore = gain
        })
        waitFor("and gets there", function () { return near(DeviceHub.value("mic.gain"), st.gainBefore) }, function () { return DeviceHub.value("mic.gain") })
        step("", function () {
            MicTest.suggest = 4
            find("mictest:old").clicked()
            check("the one before can be played", MicTest.playing === 1 && find("mictest:old").text === "Stop")
            const was = MixState.micOut, bar = find("mictest:slider")
            check("the Mixer's Mic slider stands under it", shown(bar) && near(bar.value, was) && bar.shows === Math.round(was * 100) + "%", bar.shows)
            bar.moved(0)
            check("moving it moves the Mixer's", MixState.micOut === 0 && MixState.chans.get(1).stream === 0)
            check("all the way down says why there's nothing to hear", find("mictest:note").text.indexOf("the way down") > 0, find("mictest:note").text)
            check("the slider fits its card", bar.trackWidth + bar.labelWidth + 50 <= bar.parent.width, bar.trackWidth + " " + bar.parent.width)
            bar.moved(was)
            check("and back", near(MixState.micOut, was) && find("mictest:note").text.indexOf("the way down") < 0)
        })
        shot("midnight-mic-test")
        step("", function () {
            MicTest.suggest = 0
            find("mictest:old").clicked()
            check("and stopped, without losing them", MicTest.state === "idle" && MicTest.takes === 2, MicTest.state)
            DeviceHub.set_value("mic.mute", 1)
            check("a muted mic can't be recorded", !find("mictest:record").enabled && find("mictest:note").text.indexOf("muted") > 0)
            DeviceHub.set_value("mic.mute", 0)
            MicTest.play(0)
            win.page = 0
            check("leaving the page stops it and wipes the recordings", MicTest.state === "idle" && MicTest.takes === 0, MicTest.state + " " + MicTest.takes)
            check("a mic or headphones that aren't there are refused in plain words", !MicTest.record("", "", false) && MicTest.problem.indexOf("Play it on") > 0
                  && !MicTest.record("", "x", false) && MicTest.problem.indexOf("your mic") > 0, MicTest.problem)
            MicTest.forget()
        })

        // A name for a device
        step("", function () { win.page = 1 })
        wait()
        step("rename a device", function () {
            var id = DeviceHub.current_id, box = st.pageItem(1).namePopup
            find("rename:" + id).pressed()
            check("Rename opens a box for that device, empty while it has no name", box.opened && box.which === id && findIn(box.contentItem, "devicerename:field").text === "")
            findIn(box.contentItem, "devicerename:field").text = "Desk one"
            findIn(box.contentItem, "devicerename:ok").clicked()
            check("the box closes once the name is kept", !box.opened || box.closing !== undefined)
            check("the card shows the name, and the model under it", find("devicename:" + id).text === "Desk one", find("devicename:" + id).text)
        })
        shot("midnight-devices-named")
        step("", function () { win.page = 4 })
        wait()
        step("", function () {
            check("the picker shows the name with the model", find("devicepicker").displayText.indexOf("Desk one") === 0, find("devicepicker").displayText)
            DeviceHub.rename_device(DeviceHub.current_id, "")
            check("an empty name goes back to the model", find("devicepicker").displayText.indexOf("Desk one") < 0, find("devicepicker").displayText)
        })

        // Devices coming and going
        step("hot-plug", function () {
            var id = DeviceHub.demo_plug("mix")
            check("a pretend Mix can be plugged in", id !== "" && win.devices.length === 4, win.devices.length)
            check("plugging in doesn't change the picked device", DeviceHub.current_kind === "studio")
            var cur = DeviceHub.current_id
            check("unplugging the picked device works", DeviceHub.demo_unplug(cur))
            check("another device is picked after an unplug", DeviceHub.current_id !== "" && DeviceHub.current_id !== cur, DeviceHub.current_id)
            check("real devices can't be unplugged from the app", !DeviceHub.demo_unplug("usb:1-2"))
        })
        step("two of the same device", function () {
            var first = win.devices.find((d) => d.kind === "mic")
            check("one Mic is just called by its model", first.title === "Beacn Mic" && !shown(find("twinnote")), first.title)
            DeviceHub.select(first.id)
            st.twinGain = v("mic.gain")
            st.twin = DeviceHub.demo_plug("mic")
            var names = win.devices.filter((d) => d.kind === "mic").map((d) => d.title)
            check("two Mics are numbered", names.join() === "Beacn Mic 1,Beacn Mic 2", names.join())
            DeviceHub.select(first.id); DeviceHub.set_value("mic.gain", 9); DeviceHub.set_value("mic.mute", 1)
            DeviceHub.select(st.twin)
            check("mute goes to both", v("mic.mute") === 1)
            DeviceHub.set_value("mic.gain", 5); DeviceHub.set_value("mic.mute", 0)
            DeviceHub.select(first.id)
            check("and so does unmute", v("mic.mute") === 0)
            check("they can change places", DeviceHub.make_first(st.twin) && win.devices.find((d) => d.id === st.twin).title === "Beacn Mic 1" && v("mic.gain") === 5, v("mic.gain"))
            check("and back", DeviceHub.make_first(first.id) && !DeviceHub.make_first(first.id) && v("mic.gain") === 9, v("mic.gain"))
            DeviceHub.set_value("mic.gain", st.twinGain)
            DeviceHub.select(st.twin)
            DeviceHub.set_value("mic.gain", st.twinGain === 9 ? 7 : 9)
            DeviceHub.select(first.id)
            check("changing the second Mic leaves the first alone", near(v("mic.gain"), st.twinGain), v("mic.gain"))
            win.page = 1
        })
        wait()
        step("two Mics on the Devices page", function () {
            check("the Devices page says each keeps its own settings", shown(find("twinnote")) && find("info:twins") !== null)
            check("the mic pick for the mixer stays out of demo mode", !shown(find("mixermic")))
            check("the second Mic can be unplugged", DeviceHub.demo_unplug(st.twin))
        })
        step("", function () { win.page = 3 })
        wait()
        step("no mic left", function () {
            check("Mic page still works with the other device", !shown(findIn(st.pageItem(3), "emptystate")))
            var mic = win.devices.find((d) => d.kind === "mic")
            if (mic) DeviceHub.demo_unplug(mic.id)
        })
        wait(); wait()
        step("empty mic page", function () {
            check("with no Mic or Studio, the Mic page says so", shown(findIn(st.pageItem(3), "emptystate")))
            var b = findIn(st.pageItem(3), "emptyplug")
            st.devCount = win.devices.length
            check("in demo mode it offers a pretend Mic", b && b.text === "Plug in a pretend Mic", b ? b.text : "")
            b.clicked()
        })
        wait(); wait()
        step("mic back", function () {
            check("plugging a Mic back in brings the page back", !shown(findIn(st.pageItem(3), "emptystate")))
            check("and leaves the other pretend devices as they were", win.devices.length === st.devCount + 1, st.devCount + " -> " + win.devices.length)
            // Every pretend device unplugged: no dead end.
            win.page = 1
            win.devices.slice().forEach(function (d) { DeviceHub.demo_unplug(d.id) })
        })
        wait(); wait()
        step("all unplugged in demo mode", function () {
            check("unplugging every pretend device leaves none", win.devices.length === 0, win.devices.length)
            var b = find("demoagain")
            check("the Devices page offers to bring the pretend devices back", shown(b) && b.text.indexOf("Bring back") === 0, b ? b.text : "")
            b.clicked()
        })
        wait(); wait()
        step("pretend devices back", function () {
            check("the button brings the pretend devices back", win.devices.length > 0, win.devices.length)
        })

        // Demo mode off and on
        step("demo off", function () {
            win.page = 1
            win.setDemo(false)
            check("demo off leaves no pretend devices", win.devices.length === 0, win.devices.length)
            check("demo off stops the pretend Link copies", !LinkHub.running)
        })
        wait(); wait()
        step("", function () {
            check("Devices page explains how to start", shown(find("nodevices")))
            check("demo mode choice is saved", diagnostics.saved_settings().indexOf("\"demo\": false") >= 0)
        })
        shot("midnight-no-devices")

        // Real devices, through the real USB code with simulated hardware
        step("simulated devices plugged in", function () {
            st.simStudio = DeviceHub.sim_plug("studio:pc2")
            st.simMic = DeviceHub.sim_plug("mic:busy")
            check("simulated USB is on in the self-test", st.simStudio !== "" && st.simMic !== "", st.simStudio + " " + st.simMic)
        })
        waitFor("plugged-in devices show up by themselves", function () { return win.devices.length === 2 && !DeviceHub.scanning },
                function () { return JSON.stringify(win.devices) })
        wait(); wait()
        step("devices read", function () {
            var studio = win.devices.find((d) => d.kind === "studio")
            var mic = win.devices.find((d) => d.kind === "mic")
            check("the Studio shows its serial and firmware", studio && studio.serial === st.simStudio && studio.firmware === "1.3.0.12" && studio.error === "",
                  JSON.stringify(studio))
            check("simulated devices are marked as simulated", studio && shown(find("simtag:" + studio.id)))
            check("a device in use by another app says so in plain words", mic && mic.error.indexOf("Another app is using this device") === 0 && shown(find("problem:" + mic.id)),
                  JSON.stringify(mic))
            check("the device that works is picked", DeviceHub.current_kind === "studio", DeviceHub.current_kind)
            check("the Studio's settings are read from it", near(v("mic.gain"), 30) && near(v("light.mode"), 0) && DeviceHub.has("eq.band9.freq"),
                  v("mic.gain"))
            check("a Studio that was read can be changed", DeviceHub.current_writable)
            // One mute for both mics, the one that can't be reached included.
            DeviceHub.mute_mics(1)
            check("closing asks while real mics are muted", win.micOff && win.trayMicMuted && DeviceHub.real_mic_mute === 1)
            DeviceHub.select(mic.id); check("also with the other mic picked", win.micOff); DeviceHub.select(studio.id)
            win.micOnAgain(); check("both are on again", !win.micOff && DeviceHub.real_mic_mute === 0 && !win.trayMicMuted, DeviceHub.real_mic_mute)
            var sp = JSON.parse(DeviceHub.second_port_json)
            check("the Studio says which apps on its second computer are playing", sp.known && sp.connected && sp.apps.length === 3
                  && sp.apps[0].name === "Game" && sp.apps[0].channelName === "Link 1", DeviceHub.second_port_json)
            check("the Studio's second-port settings are read from it", DeviceHub.has("studio.driverless") && v("studio.driverless") === 1)
            check("an app on the second computer can be moved on the Studio", DeviceHub.move_port_app("Voice chat", 4))
            check("the Studio's second-port volume can be changed", DeviceHub.set_value("studio.link_monitor_volume", 60) && near(v("studio.link_monitor_volume"), 60))
            check("a change shows at once", DeviceHub.set_value("mic.gain", 20) && near(v("mic.gain"), 20), v("mic.gain"))
            check("a change outside the Studio's range is refused", !DeviceHub.set_value("mic.gain", 70) && near(v("mic.gain"), 20)
                  && DeviceHub.last_error !== "", DeviceHub.last_error)
            check("a choice and a colour can be changed", DeviceHub.set_value("light.mode", 1) && DeviceHub.set_value("light.color1", 0x3fe0ff)
                  && near(v("light.mode"), 1), v("light.mode"))
            check("a busy device shows no settings", !mic || DeviceHub.select(mic.id) && !DeviceHub.has("mic.gain"))
            DeviceHub.select(studio.id)
            check("Look again is offered", shown(find("lookagain")))
            check("real devices can't be unplugged from the app", !DeviceHub.demo_unplug(studio.id))
        })
        shot("midnight-devices-real")
        step("a busy device on the Mic page", function () {
            DeviceHub.select(win.devices.find((d) => d.kind === "mic").id)
            win.page = 3
        })
        wait(); wait()
        step("", function () {
            var picker = findIn(st.pageItem(3), "devicepicker")
            check("the Mic page moves off a busy device to one that works", DeviceHub.current_kind === "studio"
                  && !shown(findIn(st.pageItem(3), "emptystate")) && picker.currentText.indexOf(st.simStudio) >= 0,
                  DeviceHub.current_kind + " " + picker.currentText)
            win.page = 1
        })
        wait()
        step("read again after changes", function () { DeviceHub.refresh() })
        waitFor("Look again reads the Studio afresh", function () { return !DeviceHub.scanning && DeviceHub.current_kind === "studio" })
        step("changes reached the Studio", function () {
            var sp = JSON.parse(DeviceHub.second_port_json)
            var vc = sp.apps.find((a) => a.name === "Voice chat")
            check("the app's move is on the Studio itself", vc && vc.channel === 4 && sp.note === "", DeviceHub.second_port_json)
            check("the changes are on the Studio itself", near(v("mic.gain"), 20) && near(v("light.mode"), 1) && near(v("light.color1"), 0x3fe0ff),
                  v("mic.gain") + " " + v("light.mode") + " " + v("light.color1"))
            check("no note while changes go through", DeviceHub.notice === "", DeviceHub.notice)
            DeviceHub.sim_ignore_changes(st.simStudio, true)
            check("a change shows at once even before the device answers", DeviceHub.set_value("mic.gain", 40) && near(v("mic.gain"), 40))
        })
        waitFor("a change the device didn't take is put back", function () { return DeviceHub.notice !== "" && near(v("mic.gain"), 20) },
                function () { return v("mic.gain") + " " + DeviceHub.notice })
        step("note about the change", function () {
            check("the note says so in plain words", DeviceHub.notice.indexOf("The Beacn Studio didn't take that change") === 0, DeviceHub.notice)
            check("the note is shown", shown(find("devicenotice")))
        })
        shot("midnight-change-not-taken")
        step("note hidden", function () {
            DeviceHub.sim_ignore_changes(st.simStudio, false)
            DeviceHub.clear_notice()
            check("the note can be hidden", !shown(find("devicenotice")))
            check("the Studio takes changes again", DeviceHub.set_value("mic.gain", 30))
        })
        wait(); wait()

        // After the computer sleeps: a Mic that forgot gets its settings back.
        step("a Mic that forgets while the computer sleeps", function () { st.wakeMic = DeviceHub.sim_plug("mic:forgets") })
        waitFor("it shows up and is read", function () { var d = win.devices.find((d) => d.serial === st.wakeMic); return d && d.error === "" && d.writable && !DeviceHub.scanning },
                function () { return JSON.stringify(win.devices) })
        step("", function () {
            check("a Mic the profile has nothing for fills it, and nothing is kept", DeviceHub.kept_json === "" && !shown(find("devicekept")), DeviceHub.kept_json)
            DeviceHub.select(win.devices.find((d) => d.serial === st.wakeMic).id)
            check("its settings can be changed", DeviceHub.set_value("mic.gain", 17) && DeviceHub.set_value("light.mode", 1))
        })
        wait(); wait(); wait()
        step("the computer sleeps", function () {
            st.wakesBefore = DeviceHub.wakes
            check("only the Mic that forgets forgot", DeviceHub.sim_sleep() === 1)
        })
        waitFor("after waking, the devices are read again by themselves", function () { return DeviceHub.wakes > st.wakesBefore && !DeviceHub.scanning })
        wait(); wait()
        step("read again after the wake", function () { DeviceHub.refresh() })
        waitFor("Look again reads them afresh", function () { return !DeviceHub.scanning })
        step("the Mic has its settings back", function () {
            check("the Mic shown is the one that forgot", DeviceHub.current_kind === "mic" && win.devices.find((d) => d.id === DeviceHub.current_id).serial === st.wakeMic)
            check("its settings are on the Mic itself again", near(v("mic.gain"), 17) && near(v("light.mode"), 1), v("mic.gain") + " " + v("light.mode"))
            check("nothing is said about a normal wake", DeviceHub.notice === "", DeviceHub.notice)
            DeviceHub.select(win.devices.find((d) => d.kind === "studio").id)
            check("the Studio, which didn't forget, is as it was", near(v("mic.gain"), 30) && near(v("light.mode"), 1), v("mic.gain"))
            // Back as it was, so the Mics plugged in later get the same
            // profile as before.
            DeviceHub.select(win.devices.find((d) => d.serial === st.wakeMic).id)
            DeviceHub.set_value("mic.gain", 12); DeviceHub.set_value("light.mode", 0)
        })
        waitFor("its voice in the headphones has come back up", function () { return !DeviceHub.ramping })
        wait(); wait()
        step("", function () { check("the Mic can be unplugged", DeviceHub.sim_unplug(st.wakeMic)) })
        waitFor("and it's gone", function () { return !win.devices.some((d) => d.serial === st.wakeMic) })

        // A Mic that comes in holding settings of its own keeps them as a
        // profile before the active one goes on it (src/hub.rs keep_own).
        step("a Mic with settings of its own", function () { st.ownMic = DeviceHub.sim_plug("mic") })
        waitFor("it shows up and is read", function () { var d = win.devices.find((d) => d.serial === st.ownMic); return d && d.writable && !DeviceHub.scanning })
        wait(); wait()
        step("", function () {
            // (It holds only its defaults: nothing of its own to keep.)
            check("a new Mic straight from the box keeps nothing", DeviceHub.kept_json === "" && !shown(find("devicekept")), DeviceHub.kept_json)
            check("no kept profile for it", JSON.parse(DeviceHub.profiles_json).filter((n) => n.indexOf("On device") === 0).length === 0, DeviceHub.profiles_json)
            check("its gain can be changed as another computer would", DeviceHub.sim_set_setting(st.ownMic, "mic.gain", 5)
                  && DeviceHub.sim_set_setting(st.ownMic, "light.color1", 0x123456) && !DeviceHub.sim_set_setting(st.ownMic, "eq.band1.gain", 1))
            check("and it's plugged in again", DeviceHub.sim_replug(st.ownMic))
        })
        waitFor("its own settings are kept as a profile", function () { return DeviceHub.kept_json !== "" && !DeviceHub.scanning }, function () { return DeviceHub.kept_json })
        wait(); wait()
        step("", function () {
            var names = JSON.parse(DeviceHub.profiles_json)
            check("the kept profile is in the list", names.indexOf("On device: Mic") >= 0 && DeviceHub.active_profile === "My settings", DeviceHub.profiles_json)
            check("a note says so in plain words", shown(find("devicekept")) && find("devicekept:text").text.indexOf("“On device: Mic”") >= 0
                  && find("devicekept:text").text.indexOf("“My settings”") >= 0, find("devicekept:text").text)
            check("the note is tagged experimental", shown(find("devicekept:experimental")))
            check("it says deleting it changes nothing only while another profile is in use",
                  find("devicekept:text").text.indexOf("you're using another profile") > 0, find("devicekept:text").text)
            DeviceHub.select(win.devices.find((d) => d.serial === st.ownMic).id)
            check("the active profile still went on the Mic", near(v("mic.gain"), 12) && near(v("light.color1"), 0x3fe0ff), v("mic.gain"))
            find("devicekept:use").clicked()
            check("using those settings picks the kept profile and closes the note", DeviceHub.active_profile === "On device: Mic" && !shown(find("devicekept"))
                  && near(v("mic.gain"), 5) && near(v("light.color1"), 0x123456), DeviceHub.active_profile + " " + v("mic.gain"))
            check("going back to your own profile", DeviceHub.switch_profile("My settings") && near(v("mic.gain"), 12))
        })
        waitFor("the profile has finished going on", function () { return !DeviceHub.ramping })
        wait(); wait()
        step("plugged in again as the profile left it", function () { DeviceHub.sim_replug(st.ownMic) })
        waitFor("it's read again", function () { var d = win.devices.find((d) => d.serial === st.ownMic); return d && d.writable && !DeviceHub.scanning })
        wait(); wait()
        step("", function () {
            check("a device that matches the profile says nothing", DeviceHub.kept_json === "" && !shown(find("devicekept")), DeviceHub.kept_json)
            win.page = 0
        })
        wait()
        // The kept profile is deleted from the profile menu without going
        // on the Mic first (the note says how).
        step("delete the kept profile", function () {
            var pm = find("profilemenu")
            DeviceHub.select(win.devices.find((d) => d.serial === st.ownMic).id)
            // Its note is up again (it doesn't block the menu).
            DeviceHub.kept_json = JSON.stringify({ profile: "On device: Mic", device: "Mic", active: "My settings", full: false })
            check("the kept note is up, offering its settings", shown(find("devicekept")) && shown(find("devicekept:use")))
            pm.choose("deleteother")
            var rows = pm.othersPopup.rows, names = []
            for (var i = 0; i < rows.count; i++) names.push(rows.itemAt(i).name)
            check("the menu lists the profiles not in use", pm.othersPopup.visible && names.indexOf("On device: Mic") >= 0 && names.indexOf(DeviceHub.active_profile) < 0, names.join(", "))
            rows.itemAt(names.indexOf("On device: Mic")).deleteButton.clicked()
            check("it asks first, and says nothing changes on the devices", pm.deletePopup.visible && !pm.othersPopup.visible
                  && findIn(pm.deletePopup.contentItem, "profiledelete:text").text.indexOf("Nothing changes") >= 0, findIn(pm.deletePopup.contentItem, "profiledelete:text").text)
            findIn(pm.deletePopup.contentItem, "profiledelete:ok").clicked()
            check("the kept profile is gone and the one in use stays", JSON.parse(DeviceHub.profiles_json).indexOf("On device: Mic") < 0
                  && DeviceHub.active_profile === "My settings", DeviceHub.profiles_json + " " + DeviceHub.active_profile)
            check("and nothing went on the Mic", near(v("mic.gain"), 12) && near(v("light.color1"), 0x3fe0ff) && !DeviceHub.ramping && DeviceHub.phantom_question === "", v("mic.gain"))
            check("the note about the deleted profile closes", DeviceHub.kept_json === "" && !shown(find("devicekept")), DeviceHub.kept_json)
            win.page = 3; st.pageItem(3).tab = 0
        })
        wait(); wait()
        // A full list of profiles: a device's own settings can't be kept,
        // and the note says so (the list itself: src/hub.rs's tests).
        step("a full list of profiles", function () {
            check("the note for a full list shows", DeviceHub.sim_kept_full() && shown(find("devicekept")))
            check("it says they couldn't be kept, and why", find("devicekept:text").text.indexOf("full") >= 0 && !shown(find("devicekept:use")), find("devicekept:text").text)
            find("devicekept:ok").clicked()
            check("and closes", DeviceHub.kept_json === "" && !shown(find("devicekept")))
        })
        // The Mic's no-driver mode (USB compliance mode).
        step("no-driver mode on the Mic page", function () {
            var mp = st.pageItem(3), sec = findIn(mp, "section:nodriver"), sw = findIn(mp, "nodriver:switch")
            check("the Mic offers no-driver mode, tagged experimental", shown(sec) && sec.experimental && shown(findIn(mp, "nodriver:note")))
            check("it's off, the Mic's own way", sw && !sw.checked && v("mic.driverless") === 0)
            sw.flip()
            check("turning it on asks first and changes nothing yet", shown(findIn(mp, "nodriver:ask")) && v("mic.driverless") === 0)
            findIn(mp, "nodriver:no").clicked()
            check("keeping it as it is changes nothing", !shown(findIn(mp, "nodriver:ask")) && v("mic.driverless") === 0)
            sw.flip()
            findIn(mp, "nodriver:yes").clicked()
            check("saying yes turns it on", v("mic.driverless") === 1 && !shown(findIn(mp, "nodriver:ask")) && sw.checked)
            check("a Reset of the Mic's settings leaves it", DeviceHub.reset_group("usb") === 0 && v("mic.driverless") === 1)
            DeviceHub.save_profiles()
            check("profiles never keep it", diagnostics.saved_profiles().indexOf("mic.driverless") < 0)
        })
        wait(); wait()
        step("", function () {
            var mp = st.pageItem(3)
            findIn(mp, "nodriver:switch").flip()
            findIn(mp, "nodriver:yes").clicked()
            check("and off again", v("mic.driverless") === 0)
            DeviceHub.select(win.devices.find((d) => d.kind === "studio").id)
            check("a Studio doesn't show it", !shown(findIn(mp, "section:nodriver")))
            win.page = 1
            check("the Mic can be unplugged", DeviceHub.sim_unplug(st.ownMic))
        })
        waitFor("and it's gone", function () { return !win.devices.some((d) => d.serial === st.ownMic) })

        // Light rings off when Lantern Audio closes (src/lights_out.rs).
        step("light rings off at closing", function () {
            DeviceHub.select(win.devices.find((d) => d.kind === "studio").id)
            st.ringWas = v("light.brightness")
            check("the Studio's ring is lit", st.ringWas > 0 && DeviceHub.sim_holds(st.simStudio, "light.brightness", st.ringWas), st.ringWas)
            check("nothing goes dark unless it's chosen", DeviceHub.lights_out_now() === 0)
            DeviceHub.set_lights_out(true)
            check("closing turns the Studio's ring off", DeviceHub.lights_out_now() === 1)
        })
        waitFor("the Studio's ring is dark", function () { return DeviceHub.sim_holds(st.simStudio, "light.brightness", 0) })
        step("Lantern Audio starts again", function () {
            DeviceHub.save_profiles()
            check("the profile keeps the ring's brightness", diagnostics.saved_profiles().indexOf("\"light.brightness\": " + st.ringWas) >= 0)
            check("the Studio is plugged in afresh", DeviceHub.sim_replug(st.simStudio))
        })
        waitFor("the ring comes back as the profile says", function () { return DeviceHub.sim_holds(st.simStudio, "light.brightness", st.ringWas) && !DeviceHub.scanning })
        wait(); wait()
        step("", function () {
            check("a ring Lantern Audio turned off isn't kept as the device's own", DeviceHub.kept_json === "", DeviceHub.kept_json)
            DeviceHub.select(win.devices.find((d) => d.kind === "studio").id)
            check("and it shows lit again", near(v("light.brightness"), st.ringWas))
            DeviceHub.set_lights_out(false)
        })

        // Firmware backup (read-only) from the simulated Studio.
        step("firmware backup", function () {
            st.fwStudio = win.devices.find((d) => d.kind === "studio")
            check("firmware backup isn't offered", !shown(find("firmwarepanel")))
            pageItem(1).firmwareBackup = true
            check("the firmware backup panel shows for the picked device", shown(find("firmwarepanel")))
            check("it has a (?) that says it only reads", find("info:firmware") !== null
                  && find("info:firmware").text.indexOf("it never changes it") >= 0)
            check("a simulated device can be backed up", find("firmwarebackup").enabled
                  && JSON.parse(FirmwareBackup.readiness(st.fwStudio.id, "studio", st.fwStudio.firmware)).state === "ready")
            var pretend = JSON.parse(FirmwareBackup.readiness("demo:mic-1", "mic", "1.3.0.12"))
            check("a pretend device says it has no firmware to back up", pretend.state === "pretend" && pretend.text !== "", pretend.text)
            var real = JSON.parse(FirmwareBackup.readiness("usb:1.99", "studio", "1.3.0.12"))
            check("real gear that can't be read safely says why", real.state === "noread" && real.text.indexOf("Nothing was changed") >= 0, real.state + " " + real.text)
            check("a simulated device isn't marked experimental", !shown(find("firmwareexperimental")) && !shown(find("firmwarewarning")) && !shown(find("firmwarereport")))
            st.fwSeen = []
            FirmwareBackup.back_up_to(st.fwStudio.id, "studio", st.fwStudio.firmware, "firmware-backups")
        })
        waitFor("the backup is saved", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note })
        step("backup saved", function () {
            check("it says it was saved, in plain words", FirmwareBackup.outcome === "saved"
                  && FirmwareBackup.note.indexOf("Saved a checked copy of your Beacn Studio's firmware") === 0, FirmwareBackup.note)
            check("it says a simulated image isn't real firmware", FirmwareBackup.note.indexOf("not real firmware") >= 0)
            check("the folder is named for the model, version and date", FirmwareBackup.folder_name.indexOf("Beacn Studio firmware 1.3.0.12, ") === 0
                  && FirmwareBackup.folder_name.indexOf("(simulated)") > 0, FirmwareBackup.folder_name)
            check("the note shows on the panel", shown(find("firmwarenote")) && shown(find("firmwarefolder")))
            check("it switched into firmware mode, read twice and switched back", fwStages() === "switching,reading1,reading2,returning", fwStages())
            var r = fwAt("reading1")
            check("while it's read, the Studio is off the device list but the panel stays", r !== null && r.panel && !r.listed, JSON.stringify(r))
            var said = { switching: "Switching your Beacn Studio into its firmware mode…", reading1: "Reading the firmware (copy 1 of 2)…",
                         reading2: "Reading the firmware again (copy 2 of 2)…", returning: "Putting your Beacn Studio back to normal…" }
            check("each step is said in plain words, with a Stop button", r !== null && r.stop
                  && st.fwSeen.every((x) => x.text === said[x.stage] || x.text === "(moved on)")
                  && st.fwSeen.filter((x) => x.text !== "(moved on)").length >= 2, JSON.stringify(st.fwSeen))
            check("it says the Studio is back to normal", FirmwareBackup.note.indexOf("Your Beacn Studio is back to normal.") > 0, FirmwareBackup.note)
            check("Stop goes away when it's done", !shown(find("firmwarestop")) && !shown(find("firmwarestage")))
        })
        waitFor("the Studio comes back and is picked again", function () {
            var s = studioNow()
            return s !== null && s.id !== st.fwStudio.id && DeviceHub.current_id === s.id
        }, function () { return JSON.stringify(studioNow()) + " picked " + DeviceHub.current_id })
        step("Studio back", function () {
            var s = studioNow()
            check("it came back at a new address with the same serial", s !== null && s.id !== st.fwStudio.id && s.serial === st.fwStudio.serial && s.error === "")
            check("its settings came back too", DeviceHub.value("mic.gain") === 30, DeviceHub.value("mic.gain"))
            check("the panel still shows the result for it", shown(find("firmwarepanel")) && find("firmwarepanel").mine && shown(find("firmwarenote")))
            st.fwStudio = s
        })
        shot("midnight-firmware-backup")
        step("checking a backup", function () {
            st.fwFolder = "firmware-backups/" + FirmwareBackup.folder_name
            FirmwareBackup.check_backup_at(st.fwStudio.id, "studio", st.fwFolder)
            check("a good backup checks out", FirmwareBackup.outcome === "checked"
                  && FirmwareBackup.note.indexOf("This backup checks out: a Beacn Studio on firmware 1.3.0.12") === 0, FirmwareBackup.note)
            FirmwareBackup.check_backup_at(st.fwStudio.id, "mic", st.fwFolder)
            check("a backup from another model is refused", FirmwareBackup.outcome === "badbackup"
                  && FirmwareBackup.note.indexOf("This backup is from a Beacn Studio, not a Beacn Mic") === 0, FirmwareBackup.note)
            FirmwareBackup.check_backup_at(st.fwStudio.id, "studio", "firmware-backups/not-there")
            check("a folder that isn't a backup is refused", FirmwareBackup.outcome === "badbackup", FirmwareBackup.note)
            FirmwareBackup.clear()
            check("the note can be hidden", FirmwareBackup.outcome === "" && !shown(find("firmwarenote")))
        })
        // Putting a backup back (simulated): the round trip the project owner
        // asked for. Made-up firmware only, never Beacn's.
        step("firmware restore ready", function () {
            st.fwSum0 = FirmwareBackup.sim_firmware_sum(st.fwStudio.serial)
            check("a checksum of what's on the simulated Studio can be taken", st.fwSum0.length === 64, st.fwSum0)
            check("the panel offers to put a backup back", shown(find("firmwarerestorehead")) && shown(find("firmwarerestore")) && find("firmwarerestore").enabled)
            check("it says what putting a backup back does", find("info:firmwarerestore") !== null
                  && find("info:firmwarerestore").text.indexOf("What's on the device now is saved first") >= 0
                  && find("firmwarerestorewhy").text.indexOf("made-up test image, so it's safe to try") >= 0)
            check("a simulated device needs no turning on", !shown(find("firmwareunlock")) && !shown(find("firmwareunlockbox")))
            check("simulated, pretend and real gear say where putting back stands",
                  JSON.parse(FirmwareBackup.readiness(st.fwStudio.id, "studio", st.fwStudio.firmware)).restore === "ready"
                  && JSON.parse(FirmwareBackup.readiness("demo:mic-1", "mic", "1.3.0.12")).restore === "no"
                  && !FirmwareBackup.real_restore_on)
            // A pretend update: other made-up firmware goes on the Studio.
            check("other made-up firmware goes on the Studio", FirmwareBackup.sim_load_firmware(st.fwStudio.serial, 77))
        })
        waitFor("the Studio comes back with the other firmware", function () {
            var s = studioNow()
            return s !== null && s.firmware === "1.4.77.1" && (DeviceHub.current_id === s.id || DeviceHub.select(s.id))
        }, function () { return JSON.stringify(studioNow()) })
        step("firmware restore asks first", function () {
            st.fwStudio = studioNow()
            st.fwSum1 = FirmwareBackup.sim_firmware_sum(st.fwStudio.serial)
            check("the Studio now holds different firmware", st.fwSum1.length === 64 && st.fwSum1 !== st.fwSum0)
            FirmwareBackup.choose_restore_at(st.fwStudio.id, "studio", st.fwStudio.firmware, st.fwFolder)
            check("it asks before writing, in plain words", FirmwareBackup.outcome === "confirm"
                  && FirmwareBackup.note.indexOf("Put firmware 1.3.0.12 (made-up test firmware) from Beacn Studio firmware 1.3.0.12") === 0
                  && FirmwareBackup.note.indexOf("back on your Beacn Studio? It has firmware 1.4.77.1 now. What's on it now is saved first") > 0
                  && FirmwareBackup.note.indexOf("Don't unplug it") > 0, FirmwareBackup.note)
            check("it shows Put it back and Cancel", shown(find("firmwareconfirm")) && shown(find("firmwareconfirmyes")) && shown(find("firmwareconfirmno")))
            check("the question isn't shown as an error", Qt.colorEqual(find("firmwarenote").color, Theme.c.text))
            check("it can't be asked twice", !find("firmwarerestore").enabled)
            check("nothing was written yet", FirmwareBackup.sim_firmware_sum(st.fwStudio.serial) === st.fwSum1)
        })
        shot("midnight-firmware-restore-confirm")
        step("firmware restore cancel", function () {
            find("firmwareconfirmno").clicked()
            check("Cancel writes nothing", FirmwareBackup.outcome === "cancelled" && FirmwareBackup.note === "Nothing was put on your Beacn Studio."
                  && FirmwareBackup.sim_firmware_sum(st.fwStudio.serial) === st.fwSum1 && !FirmwareBackup.busy, FirmwareBackup.note)
            check("the question goes away", !shown(find("firmwareconfirm")))
            check("a confirm can't happen after Cancel", (FirmwareBackup.confirm_restore(), !FirmwareBackup.busy))
            // Refused before anything happens.
            FirmwareBackup.choose_restore_at(st.fwStudio.id, "mic", st.fwStudio.firmware, st.fwFolder)
            check("a backup from another model is refused", FirmwareBackup.outcome === "restorefailed"
                  && FirmwareBackup.note === "This backup is from a Beacn Studio, not a Beacn Mic. Nothing on your Beacn Mic was changed.", FirmwareBackup.note)
            FirmwareBackup.choose_restore_at(st.fwStudio.id, "studio", st.fwStudio.firmware, "firmware-backups/not-there")
            check("a folder that isn't a backup is refused", FirmwareBackup.outcome === "restorefailed"
                  && FirmwareBackup.note.indexOf("This isn't a good firmware backup") === 0, FirmwareBackup.note)
            FirmwareBackup.choose_restore("demo:mic-1", "mic", "1.3.0.12")
            check("a pretend device has nothing to put back", FirmwareBackup.outcome === "restorefailed"
                  && FirmwareBackup.note.indexOf("Pretend devices in demo mode have no firmware to put back") === 0, FirmwareBackup.note)
            FirmwareBackup.choose_restore("usb:1.99", "studio", "1.3.0.12")
            check("real gear is switched off until it's turned on", FirmwareBackup.outcome === "restorefailed"
                  && FirmwareBackup.note === "Putting firmware back on real gear is switched off. Nothing was changed.", FirmwareBackup.note)
            check("none of that wrote anything", FirmwareBackup.sim_firmware_sum(st.fwStudio.serial) === st.fwSum1)
        })
        step("firmware restore go", function () {
            FirmwareBackup.choose_restore_at(st.fwStudio.id, "studio", st.fwStudio.firmware, st.fwFolder)
            st.fwSeen = []
            find("firmwareconfirmyes").clicked()
            check("Put it back starts it", FirmwareBackup.busy && FirmwareBackup.restoring)
        })
        waitFor("the backup is put back", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("firmware restored", function () {
            check("it says it was put back and matches byte for byte", FirmwareBackup.outcome === "restored"
                  && FirmwareBackup.note.indexOf("Put firmware 1.3.0.12 back on your Beacn Studio and checked it: it matches the backup byte for byte.") === 0,
                  FirmwareBackup.outcome + " " + FirmwareBackup.note)
            var m = /saved as (Beacn Studio firmware 1\.4\.77\.1, .*\(simulated\))\./.exec(FirmwareBackup.note)
            st.fwKept = m ? m[1] : ""
            check("it says what was on it before was saved first", st.fwKept !== "", FirmwareBackup.note)
            check("it says the Studio is back to normal", FirmwareBackup.note.indexOf("Your Beacn Studio is back to normal.") > 0, FirmwareBackup.note)
            check("the Studio holds exactly the backup again", FirmwareBackup.sim_firmware_sum(st.fwStudio.serial) === st.fwSum0)
            check("it switched, read what was there twice, wrote, came back and checked", fwStages() === "switching,reading1,reading2,writing,returning,checking", fwStages())
            var said = { switching: "Switching your Beacn Studio into its firmware mode…", reading1: "Reading what's on it now (copy 1 of 2)…",
                         reading2: "Reading what's on it now (copy 2 of 2)…", returning: "Putting your Beacn Studio back to normal…",
                         checking: "Reading it back to check it matches the backup…" }
            check("each step was said in plain words", st.fwSeen.every((x) => x.text === "(moved on)" || x.text === said[x.stage]
                  || (x.stage === "writing" && /^Putting the firmware back… \d+%\. Don't unplug your Beacn Studio\.$/.test(x.text)))
                  && st.fwSeen.filter((x) => x.text !== "(moved on)").length >= 2, JSON.stringify(st.fwSeen))
            check("Stop shows before writing and not once writing starts", fwAt("switching").stop && !fwAt("writing").stop && !fwAt("checking").stop, JSON.stringify(st.fwSeen))
            check("no Try again when it worked", !shown(find("firmwaretryagain")))
        })
        waitFor("the Studio comes back on its old firmware", function () {
            var s = studioNow()
            return s !== null && s.firmware === "1.3.0.12" && (DeviceHub.current_id === s.id || DeviceHub.select(s.id))
        }, function () { return JSON.stringify(studioNow()) })
        shot("midnight-firmware-restored")
        step("firmware restore kept", function () {
            st.fwStudio = studioNow()
            FirmwareBackup.check_backup_at(st.fwStudio.id, "studio", "firmware-backups/" + st.fwKept)
            check("the copy saved before writing is a good backup", FirmwareBackup.outcome === "checked"
                  && FirmwareBackup.note.indexOf("on firmware 1.4.77.1") > 0, FirmwareBackup.note)
            // Putting back what's already there writes nothing.
            FirmwareBackup.choose_restore_at(st.fwStudio.id, "studio", st.fwStudio.firmware, st.fwFolder)
            FirmwareBackup.confirm_restore()
        })
        waitFor("putting back the same firmware ends", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("firmware restore same", function () {
            check("it says the Studio already has it and writes nothing", FirmwareBackup.outcome === "already"
                  && FirmwareBackup.note.indexOf("Your Beacn Studio already has exactly this firmware, so nothing was written.") === 0
                  && FirmwareBackup.sim_firmware_sum(st.fwStudio.serial) === st.fwSum0, FirmwareBackup.note)
        })
        waitFor("the Studio is back again", function () {
            var s = studioNow()
            return s !== null && s.id !== st.fwStudio.id && (DeviceHub.current_id === s.id || DeviceHub.select(s.id))
        })
        step("", function () {
            st.fwStudio = studioNow()
            FirmwareBackup.clear()
            // A Mic that loses power while the backup goes back on.
            st.fwMic = DeviceHub.sim_plug("mic:fwpower")
            check("a Mic that loses power part way is plugged in", st.fwMic !== "")
        })
        waitFor("the Mic is listed and picked", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic && d.error === "")
            return m !== undefined && (DeviceHub.current_id === m.id || DeviceHub.select(m.id))
        })
        step("", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic)
            st.fwSum0 = FirmwareBackup.sim_firmware_sum(st.fwMic)
            FirmwareBackup.back_up_to(m.id, "mic", m.firmware, "firmware-backups")
        })
        waitFor("the Mic is backed up", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("", function () {
            check("the Mic's backup is saved", FirmwareBackup.outcome === "saved", FirmwareBackup.note)
            st.fwMicFolder = "firmware-backups/" + FirmwareBackup.folder_name
        })
        waitFor("the Mic is back and picked", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic && d.error === "")
            return m !== undefined && (DeviceHub.current_id === m.id || DeviceHub.select(m.id)) && !find("firmwarepanel").holding
        })
        step("", function () {
            check("other made-up firmware goes on the Mic", FirmwareBackup.sim_load_firmware(st.fwMic, 55))
        })
        waitFor("the Mic comes back with the other firmware", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic && d.error === "")
            return m !== undefined && m.firmware === "1.4.55.1" && (DeviceHub.current_id === m.id || DeviceHub.select(m.id))
        })
        step("firmware restore power lost", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic)
            FirmwareBackup.choose_restore_at(m.id, "mic", m.firmware, st.fwMicFolder)
            check("it asks first", FirmwareBackup.outcome === "confirm", FirmwareBackup.note)
            find("firmwareconfirmyes").clicked()
        })
        waitFor("the power-lost put-back ends", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("firmware restore left in firmware mode", function () {
            check("it says plainly not to unplug and to try again", FirmwareBackup.outcome === "leftinmode"
                  && FirmwareBackup.note.indexOf("Putting the backup back stopped part way. Your Beacn Mic is waiting in its firmware mode. Don't unplug it; press Try again to finish.") === 0,
                  FirmwareBackup.outcome + " " + FirmwareBackup.note)
            check("it offers Try again", FirmwareBackup.can_try_again && shown(find("firmwaretryagain")))
            check("the panel stays for the Mic while it's away", find("firmwarepanel").holding && !win.devices.some((d) => d.serial === st.fwMic && d.error === ""))
            check("the note isn't shown as an error", Qt.colorEqual(find("firmwarenote").color, Theme.c.accent2))
            check("nothing else can start meanwhile", !find("firmwarebackup").enabled && !find("firmwarerestore").enabled)
        })
        shot("midnight-firmware-restore-try-again")
        step("firmware restore try again", function () {
            check("the power problem is gone", FirmwareBackup.sim_clear_faults(st.fwMic))
            find("firmwaretryagain").clicked()
            check("Try again starts it", FirmwareBackup.busy)
        })
        waitFor("trying again ends", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("firmware restore tried again", function () {
            check("the second try puts it back and checks it", FirmwareBackup.outcome === "restored"
                  && FirmwareBackup.note.indexOf("matches the backup byte for byte") > 0, FirmwareBackup.outcome + " " + FirmwareBackup.note)
            check("the Mic holds exactly its backup again", FirmwareBackup.sim_firmware_sum(st.fwMic) === st.fwSum0)
            check("Try again goes away", !FirmwareBackup.can_try_again && !shown(find("firmwaretryagain")))
        })
        waitFor("the Mic comes back and is picked", function () {
            var m = win.devices.find((d) => d.serial === st.fwMic && d.error === "")
            return m !== undefined && DeviceHub.current_id === m.id && !find("firmwarepanel").holding
        })
        step("", function () {
            FirmwareBackup.clear()
            check("the Mic can be unplugged", DeviceHub.sim_unplug(st.fwMic))
        })
        waitFor("the Studio is picked once more", function () {
            var s = studioNow()
            return s !== null && (DeviceHub.current_id === s.id || DeviceHub.select(s.id))
        })
        step("", function () { st.fwStudio = studioNow() })

        // Stop part way: it still comes back.
        step("firmware stop", function () {
            st.fwSeen = []
            st.fwStopAt = "switching"
            FirmwareBackup.back_up_to(st.fwStudio.id, "studio", st.fwStudio.firmware, "firmware-backups")
        })
        waitFor("a stopped backup ends", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note })
        waitFor("after Stop the Studio is back and picked", function () {
            var s = studioNow()
            return s !== null && s.id !== st.fwStudio.id && DeviceHub.current_id === s.id
        })
        step("firmware stopped", function () {
            check("Stop says no backup was made and the Studio is back", FirmwareBackup.outcome === "cancelled"
                  && FirmwareBackup.note.indexOf("Stopped, so no backup was made.") === 0
                  && FirmwareBackup.note.indexOf("back to normal") > 0, FirmwareBackup.outcome + " " + FirmwareBackup.note)
            check("it went back to normal after Stop, without reading", fwStages().indexOf("returning") > 0 && fwStages().indexOf("reading") < 0, fwStages())
            st.fwStudio = studioNow()
            // A Mic that stays stuck in its firmware mode.
            st.fwStuck = DeviceHub.sim_plug("mic:fwstuck")
            check("a Mic that gets stuck is plugged in", st.fwStuck !== "")
        })
        waitFor("the Mic that gets stuck shows up", function () {
            return win.devices.some((d) => d.serial === st.fwStuck && d.error === "")
        })
        step("firmware stuck", function () {
            var m = win.devices.find((d) => d.serial === st.fwStuck)
            check("it can be picked", DeviceHub.select(m.id))
            st.fwSeen = []
            FirmwareBackup.back_up_to(m.id, "mic", m.firmware, "firmware-backups")
        })
        waitFor("the stuck backup ends", function () { return !FirmwareBackup.busy && FirmwareBackup.outcome !== "" },
                function () { return FirmwareBackup.outcome + " " + FirmwareBackup.note }, 200)
        step("firmware stuck said", function () {
            check("it says plainly to unplug the Mic and plug it back in", FirmwareBackup.outcome === "stuck"
                  && FirmwareBackup.note.indexOf("Your Beacn Mic didn't come back from its firmware mode by itself. Unplug it, wait a few seconds and plug it back in. Nothing on it was changed.") > 0,
                  FirmwareBackup.outcome + " " + FirmwareBackup.note)
            check("the copies it read are still kept", FirmwareBackup.folder_name !== "" && shown(find("firmwarefolder")), FirmwareBackup.folder_name)
            check("the panel stays for the stuck Mic even though it's gone", shown(find("firmwarepanel")) && find("firmwarepanel").holding
                  && shown(find("firmwarenote")) && !win.devices.some((d) => d.serial === st.fwStuck))
            check("the stuck note isn't shown as an error", Qt.colorEqual(find("firmwarenote").color, Theme.c.accent2))
            check("the gone Mic can't be backed up again until it's back", !find("firmwarebackup").enabled)
        })
        shot("midnight-firmware-stuck")
        step("firmware unplug and replug", function () {
            check("unplugging and replugging the Mic works", FirmwareBackup.sim_power_cycle(st.fwStuck))
        })
        waitFor("the Mic comes back and is picked", function () {
            var m = win.devices.find((d) => d.serial === st.fwStuck && d.error === "")
            return m !== undefined && DeviceHub.current_id === m.id && !find("firmwarepanel").holding
        })
        step("firmware stuck over", function () {
            check("a backup can be made again", find("firmwarebackup").enabled)
            FirmwareBackup.clear()
            check("the stuck Mic can be unplugged", DeviceHub.sim_unplug(st.fwStuck))
        })
        waitFor("the Studio is picked again", function () {
            var s = studioNow()
            return s !== null && (DeviceHub.current_id === s.id || DeviceHub.select(s.id))
        })
        step("", function () {
            check("the panel isn't held on to the unplugged Mic", !find("firmwarepanel").holding)
            // How real gear looks (no real device here, so it can't be read).
            var panel = find("firmwarepanel")
            panel.device = { id: "usb:1.99", kind: "studio", model: "Beacn Studio", firmware: "1.3.0.12", error: "" }
        })
        wait()
        step("real gear in the firmware panel", function () {
            check("real gear is marked experimental", shown(find("firmwareexperimental")) && shown(find("firmwarewarning"))
                  && find("firmwarewarning").text.indexOf("it does switch it into its firmware mode for a moment") >= 0
                  && find("firmwarewarning").text.indexOf("unplug it, wait a few seconds and plug it back in") >= 0)
            check("real gear that can't be read can't be backed up", !find("firmwarebackup").enabled && shown(find("firmwareready")))
            var report = findIn(find("firmwarereport"), "reportdetails").text
            check("real gear offers details for a bug report, without the serial", shown(find("firmwarereport"))
                  && report.indexOf("Device: Beacn Studio, firmware 1.3.0.12") >= 0 && report.indexOf(st.simStudio) < 0, report)
        })
        shot("midnight-firmware-real-gear")
        step("real gear restore is greyed out", function () {
            check("putting a backup back on real gear is greyed out", !find("firmwarerestore").enabled)
            check("a warning button sits beside it", shown(find("firmwareunlock")) && find("firmwareunlock").danger)
            check("it's marked very experimental", find("firmwarerestorewhy").text.indexOf("only been tested on simulated devices, never on real Beacn gear") > 0)
            find("firmwareunlock").clicked()
            check("the first warning shows", shown(find("firmwareunlockbox")) && find("firmwareunlockstep").text === "Warning 1 of 3"
                  && find("firmwareunlocktext").text.indexOf("very experimental") > 0 && find("firmwareunlocktext").text.indexOf("only been tested on simulated devices") > 0)
            find("firmwareunlockcancel").clicked()
            check("Keep it off backs out", !shown(find("firmwareunlockbox")) && !FirmwareBackup.real_restore_on)
            find("firmwareunlock").clicked()
            find("firmwareunlocknext").clicked()
            check("the second warning shows", find("firmwareunlockstep").text === "Warning 2 of 3"
                  && find("firmwareunlocktext").text.indexOf("could stop working") > 0)
            find("firmwareunlocknext").clicked()
            check("the third warning needs the box ticked", find("firmwareunlockstep").text === "Warning 3 of 3"
                  && shown(find("firmwareunderstand")) && !find("firmwareunlocknext").enabled && find("firmwareunlocknext").text === "Turn it on"
                  && find("firmwareunlocktext").text.indexOf("only until you close Lantern Audio") > 0)
            check("it isn't on yet", !FirmwareBackup.real_restore_on)
        })
        shot("midnight-firmware-restore-unlock")
        step("real gear restore turned on", function () {
            find("firmwareunderstand").flip()
            check("ticking the box lets it be turned on", find("firmwareunlocknext").enabled)
            find("firmwareunlocknext").clicked()
            check("after three steps it's on, until Lantern closes", FirmwareBackup.real_restore_on && !shown(find("firmwareunlockbox"))
                  && shown(find("firmwareunlockedtext")) && shown(find("firmwarelock")) && !shown(find("firmwareunlock")))
            FirmwareBackup.choose_restore("usb:1.99", "studio", "1.3.0.12")
            check("real gear that can't be read still can't take a backup", FirmwareBackup.outcome === "restorefailed" && FirmwareBackup.note !== ""
                  && FirmwareBackup.note.indexOf("switched off") < 0, FirmwareBackup.note)
            find("firmwarelock").clicked()
            check("it can be turned off again", !FirmwareBackup.real_restore_on && shown(find("firmwareunlock")))
            FirmwareBackup.clear()
        })

        step("", function () {
            var panel = find("firmwarepanel")
            panel.device = Qt.binding(function () { return panel.picked })
            check("the panel goes back to the picked device", panel.device !== null && panel.device.id === st.fwStudio.id)
            pageItem(1).firmwareBackup = false
            check("and it's put away again", !shown(panel))
        })
        wait()

        // Profiles with a (simulated) real Studio
        step("profiles with a real device", function () {
            // The Mics the firmware checks plugged in held only their
            // defaults, so nothing was kept from them.
            var kept = JSON.parse(DeviceHub.profiles_json).filter((n) => n.indexOf("On device: ") === 0)
            check("new Mics holding only their defaults keep nothing", kept.length === 0, DeviceHub.profiles_json)
            kept.forEach((n) => DeviceHub.delete_profile(n))
            DeviceHub.clear_kept()
            var names = JSON.parse(DeviceHub.profiles_json)
            check("your own profiles start with one", names.length === 1 && DeviceHub.active_profile === "My settings", DeviceHub.profiles_json)
            DeviceHub.save_profiles()
            var saved = diagnostics.saved_profiles()
            check("the Studio's settings are kept in the profile", saved.indexOf("\"studio\"") >= 0 && saved.indexOf("\"mic.gain\": 30") >= 0, saved.slice(0, 300))
            check("the profile file holds no serial numbers", saved !== "" && saved.indexOf(st.simStudio) < 0 && saved.indexOf(st.simMic) < 0)
            check("the profile file also holds mute, headphone volume and phantom power",
                  saved.indexOf("mic.mute") >= 0 && saved.indexOf("headphones.level") >= 0 && saved.indexOf("studio.phantom") >= 0, saved.slice(0, 300))
            DeviceHub.set_value("studio.phantom", 0)
            DeviceHub.set_value("headphones.level", -40)
            check("a new profile can be made", DeviceHub.create_profile("Loud") && DeviceHub.active_profile === "Loud")
            check("a profile change is sent to the Studio", DeviceHub.set_value("mic.gain", 50) && near(v("mic.gain"), 50))
            DeviceHub.set_value("studio.phantom", 1)
            DeviceHub.set_value("headphones.level", -6)
            check("switching back puts the old settings back", DeviceHub.switch_profile("My settings") && near(v("mic.gain"), 30), v("mic.gain"))
            check("a profile turns phantom power off at once", near(v("studio.phantom"), 0), v("studio.phantom"))
            check("a profile makes headphones quieter at once", near(v("headphones.level"), -40) && !DeviceHub.ramping, v("headphones.level"))
            check("nothing is asked when phantom power goes off", !shown(find("phantomask")))
            DeviceHub.switch_profile("Loud")
            // The first step waits for the Studio to confirm the volume it has now.
            check("a profile raises headphones a little at a time", DeviceHub.ramping && v("headphones.level") >= -40 && v("headphones.level") < -30, v("headphones.level"))
            check("a profile asks before turning phantom power on", DeviceHub.phantom_question === "Loud" && near(v("studio.phantom"), 0), DeviceHub.phantom_question)
        })
        waitFor("the headphones reach the profile's volume", function () { return !DeviceHub.ramping && near(v("headphones.level"), -6) },
                function () { return v("headphones.level") })
        step("phantom power question", function () {
            check("the question is shown, with the profile's name", shown(find("phantomask")) && find("phantomask:text").text.indexOf("“Loud”") >= 0)
        })
        shot("midnight-phantom-ask")
        step("a note while the question is up", function () {
            st.noteGainBefore = v("mic.gain")
            DeviceHub.sim_ignore_changes(st.simStudio, true)
            DeviceHub.set_value("mic.gain", 40)
        })
        waitFor("a change the device didn't take is put back while the question is up", function () {
            return DeviceHub.notice !== "" && near(v("mic.gain"), st.noteGainBefore) }, function () { return v("mic.gain") + " " + DeviceHub.notice })
        step("", function () {
            var n = find("devicenotice"), q = find("phantomask")
            var noteBottom = n.mapToItem(null, 0, n.height).y, askTop = q.mapToItem(null, 0, 0).y
            check("the note sits above the phantom power question, not under it", shown(n) && shown(q) && noteBottom <= askTop,
                  noteBottom + " / " + askTop)
        })
        shot("midnight-note-and-phantom-ask")
        step("", function () {
            DeviceHub.sim_ignore_changes(st.simStudio, false)
            var x = find("devicenotice:close")
            x.forceActiveFocus(Qt.TabFocusReason)
            x.Keys.spacePressed(null)
            var f = win.activeFocusItem
            check("hiding the note from the keyboard hands focus on, not lost", DeviceHub.notice === "" && f !== null && f !== x && f.activeFocusOnTab && shown(f),
                  f ? f.objectName : "none")
            DeviceHub.clear_notice()
        })
        step("phantom power answered", function () {
            find("phantomask:on").forceActiveFocus(Qt.TabFocusReason)
            find("phantomask:on").clicked()
            check("saying yes turns it on and the question goes", near(v("studio.phantom"), 1) && !shown(find("phantomask")), v("studio.phantom"))
            var f = win.activeFocusItem
            check("answering from the keyboard hands focus on, not lost", f !== null && f.activeFocusOnTab && shown(f), f ? f.objectName : "none")
            if (f) f.focus = false
            DeviceHub.refresh()
        })
        waitFor("a switched profile reaches the Studio itself", function () { return !DeviceHub.scanning && near(v("mic.gain"), 50) },
                function () { return v("mic.gain") })
        step("profile backup", function () {
            var path = diagnostics.scratch_path("profiles-backup.json")
            check("a backup goes to one file", path !== "" && DeviceHub.back_up_profiles_to(path), DeviceHub.profile_message)
            check("the backup says how many it saved", DeviceHub.profile_message === "Saved 2 profiles to profiles-backup.json.", DeviceHub.profile_message)
            check("a profile can be deleted", DeviceHub.delete_profile("Loud") && DeviceHub.active_profile === "My settings" && near(v("mic.gain"), 30),
                  DeviceHub.active_profile + " " + v("mic.gain"))
            check("the last profile can't be deleted", !DeviceHub.delete_profile("My settings") && DeviceHub.profile_message.indexOf("only profile") >= 0,
                  DeviceHub.profile_message)
            check("a backup brings profiles back without replacing any", DeviceHub.restore_profiles_from(path)
                  && JSON.stringify(JSON.parse(DeviceHub.profiles_json)) === JSON.stringify(["My settings", "My settings (2)", "Loud"])
                  && DeviceHub.active_profile === "My settings", DeviceHub.profiles_json)
            check("restoring says what it added", DeviceHub.profile_message.indexOf("Added 2 profiles") === 0, DeviceHub.profile_message)
            check("restoring doesn't change the devices", near(v("mic.gain"), 30), v("mic.gain"))
            check("a file that isn't a backup is refused", !DeviceHub.restore_profiles_from(diagnostics.scratch_path("settings.json"))
                  && DeviceHub.profile_message === "That file isn't a Lantern Audio profile backup.", DeviceHub.profile_message)
            check("a missing file is refused", !DeviceHub.restore_profiles_from(diagnostics.scratch_path("nothing-here.json")))
            check("odd file names are never used", diagnostics.scratch_path("../x.json") === "" && diagnostics.scratch_path(".hidden") === "")
            DeviceHub.delete_profile("My settings (2)")
            DeviceHub.save_profiles()
            check("the restored profiles are saved", diagnostics.saved_profiles().indexOf("\"Loud\"") >= 0)
        })
        // Firmware Update button, with a pretend helper and pretend downloads
        // (no network, nothing sent to the device).
        step("firmware update: plug in a Mic", function () {
            // The Mic another app is using would be a second one, and with
            // two of a model nothing is updated.
            DeviceHub.sim_unplug(st.simMic)
            st.simFw = DeviceHub.sim_plug("mic")
            win.page = 1
        })
        waitFor("a Mic for the firmware update shows up", function () {
            return win.devices.some((d) => d.serial === st.simFw && d.error === "") && !DeviceHub.scanning
        }, function () { return JSON.stringify(win.devices) })
        wait()
        // "Check this device" on the simulated Mic.
        step("check this device: look", function () {
            DeviceHub.select(win.devices.find((d) => d.serial === st.simFw).id)
            st.gearWas = DeviceHub.settings_json()
            check("a real Mic can be checked", shown(find("gearcheck")) && find("gearlook").enabled)
            check("trying settings waits for a look first", !find("geartry").enabled)
            find("gearlook").clicked()
        })
        waitFor("the look is done", function () { return !DeviceHub.checking && DeviceHub.check_summary !== "" })
        step("check this device: try", function () {
            check("the look went well and changed nothing", DeviceHub.check_good && find("gearsummary").text.indexOf("Nothing on it was changed") > 0, DeviceHub.check_report)
            check("the check's details leave out the serial", DeviceHub.check_report.indexOf("firmware") > 0 && DeviceHub.check_report.indexOf(st.simFw) < 0, DeviceHub.check_report)
            check("trying settings is offered now", find("geartry").enabled)
            find("geartry").clicked()
        })
        waitFor("every setting was tried", function () { return !DeviceHub.checking && DeviceHub.check_summary !== "" })
        step("check this device: done", function () {
            check("every setting is back as it was", DeviceHub.check_good && DeviceHub.check_report.indexOf("Every setting is back as it was") > 0, DeviceHub.check_report)
            check("the pages still show the same settings", DeviceHub.settings_json() === st.gearWas)
        })
        shot("midnight-gear-check")
        wait()
        step("firmware update: press Update", function () {
            st.fwDev = win.devices.find((d) => d.serial === st.simFw)
            check("updating firmware isn't offered while it can't be done", FirmwareUpdate.offered() === pageItem(1).firmwareUpdate
                  && shown(find("fwupdate:" + st.fwDev.id)) === FirmwareUpdate.offered())
            pageItem(1).firmwareUpdate = true
            check("each real device has an Update firmware button", shown(find("fwupdate:" + st.fwDev.id)))
            st.fwSound = DeviceHub.settings_json()
            FirmwareUpdate.pretend("9.9.9.9", "")
            find("fwupdate:" + st.fwDev.id).clicked()
        })
        wait()
        shot("midnight-firmware-consent", true)
        step("firmware update: the consent window", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            check("pressing Update first opens Lantern's own small window", c.opened, c.visible)
            check("nothing starts before Continue", !FirmwareUpdate.busy)
            check("it says the app is downloaded and deleted afterwards", findIn(c.contentItem, "fwconsent:text").text.indexOf("deletes it") >= 0)
            check("it says there's no way back to the old firmware", findIn(c.contentItem, "fwconsent:oneway").text.indexOf("no way back") >= 0)
            check("it says the settings are saved first", findIn(c.contentItem, "fwconsent:sound").text.indexOf("saved first") >= 0)
            var l = findIn(c.contentItem, "fwconsent:link")
            check("it links to Beacn's own download page", shown(l) && find("firmware:" + st.fwDev.id).beacnPage === "https://beacn.com/pages/downloads")
            l.forceActiveFocus(Qt.TabFocusReason)
            diagnostics.key(Qt.Key_Return)
            check("the link opens Beacn's page (not in the self-test's browser)", find("firmware:" + st.fwDev.id).openedLink === "https://beacn.com/pages/downloads")
            var go = findIn(c.contentItem, "fwconsent:continue")
            check("Continue is greyed out until I understand is ticked", !go.enabled)
            go.clicked()
            check("pressing it greyed out does nothing", c.opened && !FirmwareUpdate.busy)
            findIn(c.contentItem, "fwconsent:cancel").clicked()
        })
        wait()
        step("", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            check("Not now closes it and nothing starts", !c.visible && !FirmwareUpdate.busy && FirmwareUpdate.outcome === "")
            find("fwupdate:" + st.fwDev.id).clicked()
        })
        wait()
        step("", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            check("it opens unticked again", c.opened && !c.understood)
            diagnostics.key(Qt.Key_Escape)
        })
        wait()
        step("", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            check("Escape closes it and nothing starts", !c.visible && !FirmwareUpdate.busy)
            find("fwupdate:" + st.fwDev.id).clicked()
        })
        wait()
        step("", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            var u = findIn(c.contentItem, "fwconsent:understand")
            check("I understand can be ticked", u.flip() && c.understood)
            var go = findIn(c.contentItem, "fwconsent:continue")
            check("ticking it makes Continue pressable", go.enabled)
            go.clicked()
        })
        waitFor("pressing it shows a bar and plain words, not a window", function () {
            return FirmwareUpdate.busy && shown(find("fwbar:" + st.fwDev.id)) && find("fwtext:" + st.fwDev.id).text !== "" && !shown(find("fwupdate:" + st.fwDev.id))
        }, function () { return FirmwareUpdate.text })
        step("firmware update: closing is refused", function () {
            win.quitApp()
            check("Quit doesn't end Lantern Audio while an update runs", FirmwareUpdate.busy && !win.quitting)
            check("it says why instead", shown(find("closeblocked")) && find("closeblocked:text").text.indexOf("stays open") >= 0, find("closeblocked:text").text)
        })
        waitFor("the pretend update finishes and the new firmware is checked", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome !== "" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: done", function () {
            var said = find("fwmessage:" + st.fwDev.id).text
            check("it says the new firmware in plain words", FirmwareUpdate.outcome === "updated" && said.indexOf("Done. Your Beacn Mic now has firmware 9.9.9.9.") === 0, FirmwareUpdate.message)
            check("the note about closing goes once it's done", !shown(find("closeblocked")))
            FirmwareUpdate.dismiss()
        })
        waitFor("every sound setting is as it was before the update", function () { return DeviceHub.settings_json() === st.fwSound })
        wait()
        step("firmware update: offline", function () {
            check("after OK the button is back", shown(find("fwupdate:" + st.fwDev.id)) && !shown(find("fwmessage:" + st.fwDev.id)))
            FirmwareUpdate.pretend("9.9.9.9", "offline")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("with no internet it stops and says so", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "failed" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: too old", function () {
            check("the offline words are plain and say nothing changed", FirmwareUpdate.message.indexOf("internet") >= 0 && FirmwareUpdate.message.indexOf("Nothing was changed") >= 0, FirmwareUpdate.message)
            FirmwareUpdate.dismiss()
            FirmwareUpdate.pretend("9.9.9.9", "tooold")
            find("fwupdate:" + st.fwDev.id).clicked()
            check("on a too-old Linux the consent window doesn't open", !find("firmware:" + st.fwDev.id).consent.opened)
            check("it says so at once in plain words", !FirmwareUpdate.busy && FirmwareUpdate.outcome === "failed" && FirmwareUpdate.message.indexOf("newer version of Linux") >= 0 && FirmwareUpdate.message.indexOf("Nothing was changed") >= 0, FirmwareUpdate.message)
            check("the words show under the device", shown(find("fwmessage:" + st.fwDev.id)) && find("fwmessage:" + st.fwDev.id).text === FirmwareUpdate.message)
        })
        step("firmware update: up to date", function () {
            FirmwareUpdate.dismiss()
            FirmwareUpdate.pretend("", "")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("with nothing newer it says it's up to date", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "uptodate" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: stop", function () {
            FirmwareUpdate.dismiss()
            FirmwareUpdate.pretend("9.9.9.9", "")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("Stop shows while stopping is safe", function () { return FirmwareUpdate.can_cancel && shown(find("fwstop:" + st.fwDev.id)) })
        step("", function () { FirmwareUpdate.cancel() })
        waitFor("Stop stops it and nothing changes", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "cancelled" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: Beacn's app looks different", function () {
            FirmwareUpdate.dismiss()
            check("nothing about a report or doing it yourself before", !shown(find("fwreport:" + st.fwDev.id)) && !shown(find("fwbyhand:" + st.fwDev.id)))
            FirmwareUpdate.pretend("9.9.9.9", "changed")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("it stops when Beacn's app looks different", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "failed" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        shot("midnight-firmware-changed")
        step("firmware update: the report and doing it yourself", function () {
            var id = st.fwDev.id
            check("it says it can't go on safely and nothing was changed", FirmwareUpdate.message.indexOf("can't go on safely") > 0 && FirmwareUpdate.message.indexOf("Nothing was changed") > 0, FirmwareUpdate.message)
            check("there's a report, with GitHub and the contact form", FirmwareUpdate.report_folder !== "" && shown(find("fwopenreport:" + id)) && shown(find("fwgithub:" + id)) && shown(find("fwcontact:" + id)))
            check("doing it yourself is offered, not recorded unless asked", shown(find("fwtrymyself:" + id)) && !find("fwrecord:" + id).checked)
            find("fwrecord:" + id).toggled(true)
            check("recording can be switched on", find("fwrecord:" + id).checked)
            find("fwrecord:" + id).toggled(false)
            FirmwareUpdate.dismiss()
            check("after OK both are gone", !shown(find("fwreport:" + id)) && !shown(find("fwbyhand:" + id)))
        })
        step("firmware update: the PC was too busy", function () {
            FirmwareUpdate.pretend("9.9.9.9", "busypc")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("it says that the PC was too busy", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "failed" && FirmwareUpdate.message.indexOf("very busy") > 0 },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("", function () { check("doing it yourself is offered then too", shown(find("fwtrymyself:" + st.fwDev.id))); FirmwareUpdate.dismiss() })
        step("firmware update: other Beacn gear", function () {
            FirmwareUpdate.pretend("9.9.9.9", "others")
            find("fwupdate:" + st.fwDev.id).clicked()
            check("with other Beacn gear plugged in the consent window doesn't open", !find("firmware:" + st.fwDev.id).consent.opened)
            check("it says to unplug it before anything is downloaded", !FirmwareUpdate.busy && FirmwareUpdate.outcome === "failed" && FirmwareUpdate.message.indexOf("Unplug your other Beacn gear") === 0, FirmwareUpdate.message)
            FirmwareUpdate.dismiss()
        })
        step("firmware update: the newest already", function () {
            var panel = find("firmware:" + st.fwDev.id)
            check("older firmware gets the button, not the words", shown(find("fwupdate:" + st.fwDev.id)) && !shown(find("fwuptodate:" + st.fwDev.id)))
            panel.device = Object.assign({}, st.fwDev, { upToDate: true, newer: "" })
            check("the newest firmware says so and shows no button", shown(find("fwuptodate:" + st.fwDev.id)) && !shown(find("fwupdate:" + st.fwDev.id)))
        })
        shot("midnight-firmware-up-to-date")
        step("", function () {
            var panel = find("firmware:" + st.fwDev.id)
            FirmwareUpdate.pretend("9.9.9.9", "notnewer")
            panel.ask()
            check("checking anyway explains itself first", panel.consent.opened && shown(findIn(panel.consent.contentItem, "fwconsent:uptodate")))
        })
        wait()
        shot("midnight-firmware-check-consent", true)
        step("", function () {
            var panel = find("firmware:" + st.fwDev.id)
            panel.consent.understood = true
            findIn(panel.consent.contentItem, "fwconsent:continue").clicked()
        })
        waitFor("firmware that isn't newer isn't written", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "notnewer" && FirmwareUpdate.message.indexOf("didn't press Continue") > 0 },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("", function () {
            check("doing it yourself is offered", shown(find("fwtrymyself:" + st.fwDev.id)))
        })
        shot("midnight-firmware-not-newer")
        step("", function () {
            FirmwareUpdate.dismiss()
            var panel = find("firmware:" + st.fwDev.id)
            panel.device = Qt.binding(function () { return win.devices.find((d) => d.serial === st.simFw) || st.fwDev })
        })
        step("firmware update: the person's own download", function () {
            FirmwareUpdate.pretend("9.9.9.9", "")
            st.fwOwn = FirmwareUpdate.pretend_installer()
            find("fwupdate:" + st.fwDev.id).clicked()
            var c = find("firmware:" + st.fwDev.id).consent
            var go = findIn(c.contentItem, "fwconsent:continue")
            c.understood = true
            check("the drop box stays out of the way at first", !shown(findIn(c.contentItem, "fwconsent:box")) && go.enabled)
            findIn(c.contentItem, "fwconsent:ownway").toggled(true)
            check("choosing your own download shows the box", shown(findIn(c.contentItem, "fwconsent:box")))
            check("Continue waits for the file", !go.enabled)
            check("the words say your file is deleted after", findIn(c.contentItem, "fwconsent:text").text.indexOf("then deletes both") > 0)
            check("a file that isn't the installer is turned down", !FirmwareUpdate.use_file("file:///etc/os-release") && !go.enabled
                  && FirmwareUpdate.own_file_problem.indexOf(".pkg") > 0, FirmwareUpdate.own_file_problem)
            check("Beacn's installer is taken, as a drop gives it", FirmwareUpdate.use_file("file://" + encodeURI(st.fwOwn)) && go.enabled, FirmwareUpdate.own_file)
            check("its name shows", findIn(c.contentItem, "fwconsent:file").text.indexOf("(pretend).pkg") > 0)
        })
        wait()
        shot("midnight-firmware-own-download", true)
        step("firmware update: with that file", function () {
            var c = find("firmware:" + st.fwDev.id).consent
            findIn(c.contentItem, "fwconsent:continue").clicked()
            check("it starts, and the file is only for this once", FirmwareUpdate.busy && FirmwareUpdate.own_file === "")
        })
        waitFor("the update finishes with the person's file", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "updated" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: finished", function () {
            check("the file is gone, as it said", !FirmwareUpdate.pretend_exists(st.fwOwn))
            FirmwareUpdate.dismiss()
        })
        step("firmware update: Beacn's app says it failed", function () {
            FirmwareUpdate.pretend("9.9.9.9", "trouble")
            st.fwConsentAndGo(st.fwDev.id)
        })
        waitFor("it says so and asks to plug it in again", function () { return FirmwareUpdate.trouble === "failed" && shown(find("fwtroubletext:" + st.fwDev.id))
                  && find("fwtroubletext:" + st.fwDev.id).text.indexOf("plug it in again") > 0 && !shown(find("fwagain:" + st.fwDev.id)) })
        waitFor("then it offers to try again", function () { return FirmwareUpdate.trouble === "ready" && shown(find("fwagain:" + st.fwDev.id)) && shown(find("fwgiveup:" + st.fwDev.id)) })
        shot("midnight-firmware-failed")
        step("firmware update: unplugged, as asked", function () {
            check("the Mic can be unplugged", DeviceHub.sim_unplug(st.simFw))
        })
        waitFor("its card stays, with what to do", function () { return !win.devices.some((d) => d.serial === st.simFw) && shown(find("fwtroubletext:" + st.fwDev.id)) && shown(find("fwagain:" + st.fwDev.id)) })
        step("firmware update: try again", function () {
            check("it no longer says that it's updating", !shown(find("fwtext:" + st.fwDev.id)) && !shown(find("fwbar:" + st.fwDev.id)))
            find("fwagain:" + st.fwDev.id).clicked()
        })
        waitFor("trying again works", function () { return !FirmwareUpdate.busy && FirmwareUpdate.outcome === "updated" && FirmwareUpdate.trouble === "" },
                function () { return FirmwareUpdate.outcome + " " + FirmwareUpdate.message })
        step("firmware update: over", function () {
            check("how it ended still shows without the Mic", shown(find("fwmessage:" + st.fwDev.id)))
            FirmwareUpdate.dismiss()
            check("then its card goes", find("fwmessage:" + st.fwDev.id) === null || !shown(find("fwmessage:" + st.fwDev.id)))
            pageItem(1).firmwareUpdate = FirmwareUpdate.offered()
            st.simMic = DeviceHub.sim_plug("mic:busy")
        })
        // ---- The welcome tour, and a bug report for the whole app -------
        step("the welcome tour", function () {
            st.pageBefore = win.page
            check("the tour stays out of the self-test's way", !shown(find("tour")))
            win.page = 6
        })
        wait()
        step("", function () { find("showtour").clicked() })
        wait()
        step("the tour opens", function () {
            check("Settings opens the tour again", shown(find("tour")) && win.page === 0 && find("tour").step === 0)
            check("nothing to go back to yet", !shown(find("tour:back")) && shown(find("tour:skip")))
        })
        shot("midnight-welcome-tour")
        step("", function () { find("tour:next").clicked(); find("tour:next").clicked() })
        wait(); wait()
        step("the tour turns the pages", function () {
            check("the third step shows the sound devices part of Settings", win.page === 6 && pageItem(6).contentY > 200, pageItem(6).contentY)
            find("tour:back").clicked()
            check("Back goes back", find("tour").step === 1 && win.page === 1)
            var seen = []
            while (!find("tour:next").last) { find("tour:next").clicked(); seen.push(win.page) }
            check("every step has its page", JSON.stringify(seen) === "[6,5,3,7]", JSON.stringify(seen))
            check("the last step says Done", find("tour:next").text === "Done")
            find("tour:next").clicked()
            check("and closes it for good", !shown(find("tour")) && settings.welcome_done)
        })
        wait()
        step("check for updates", function () {
            win.page = 6
            check("Settings shows the version", diagnostics.version().indexOf("1.") === 0 && shown(find("appnews:says")))
            diagnostics.app_update("pretend 99.0.0"); find("appnews").look()
            check("a newer version is offered", find("appnews:says").text.indexOf("99.0.0") > 0 && (find("appnews").s.apt || find("appnews:press").text === "Open the download page"), find("appnews:says").text)
            if (!find("appnews").s.apt) {
                find("appnews:press").clicked()
                check("the button opens the download page", find("appnews").openedLink.indexOf("/Lantern-Audio/releases/latest") > 0)
            }
            diagnostics.app_update("pretend 0.0.1"); find("appnews").look()
            check("nothing newer says so", find("appnews:says").text === "You have the newest version.")
            diagnostics.app_update("pretend"); find("appnews").look()
            check("no answer says so", find("appnews:says").text.indexOf("Couldn't check") === 0 && find("appnews:press").text === "Check for updates")
        })
        step("a bug report", function () {
            check("seeing the tour is saved", JSON.parse(diagnostics.saved_settings()).welcome_done === true)
            win.page = 6
            check("no report until asked for", !shown(find("appreport")) && !shown(find("openbugpage")))
            find("makereport").clicked()
            var r = find("appreport").report
            check("the report says the basics", /^Lantern Audio \d/.test(r) && r.indexOf("System: ") > 0 && r.indexOf("Qt: 6.") > 0 && r.indexOf("Sound devices: ") > 0, r)
            check("the report shows in full, with the way to the bug page", shown(find("appreport")) && shown(find("openbugpage")))
            check("no serial numbers", win.devices.every((d) => d.serial.length < 6 || r.indexOf(d.serial) < 0), r)
            check("no folders or profile names", r.indexOf("/home") < 0 && r.indexOf("/tmp") < 0 && r.indexOf(DeviceHub.active_profile) < 0, r)
        })
        wait()
        step("", function () { pageItem(6).contentY = pageItem(6).contentHeight - pageItem(6).height })
        shot("midnight-bug-report")
        step("", function () { pageItem(6).contentY = 0; win.page = st.pageBefore })
        // ---- Shortcut keys and other programs --------------------------
        step("", function () {
            st.remoteBefore = JSON.stringify(MixState.snapshot())
            MixState.setOneLevel(3, "you", 0.1)
            check("asking for a lot", findIn(win.contentItem, "remotebridge").act(JSON.stringify({ do: "volume", channel: "3", mix: "you", by: false, value: 60 })) === "ok 60")
        })
        waitFor("it gets there", function () { return near(MixState.chans.get(3).you, 0.6) }, function () { return MixState.chans.get(3).you })
        wait(); wait()
        step("asking again and again is no faster", function () {
            var r = findIn(win.contentItem, "remotebridge")
            MixState.setOneLevel(3, "you", 0.1)
            for (var n = 0; n < 12; n++) r.act(JSON.stringify({ do: "volume", channel: "3", mix: "you", by: false, value: 90 }))
            check("one step for twelve asks", MixState.chans.get(3).you < 0.16, MixState.chans.get(3).you)
            MixState.setOneLevel(4, "you", 0.1)
            for (n = 0; n < 12; n++) r.act(JSON.stringify({ do: "volume", channel: "4", mix: "you", by: true, value: 5 }))
            check("nor for twelve small ones", MixState.chans.get(4).you < 0.16, MixState.chans.get(4).you)
        })
        waitFor("they all count in the end", function () { return near(MixState.chans.get(3).you, 0.9) && near(MixState.chans.get(4).you, 0.7) },
                function () { return MixState.chans.get(3).you + " " + MixState.chans.get(4).you })
        wait(); wait()
        step("", function () { MixState.load(st.remoteBefore) })
        step("what other programs may ask for", function () {
            var r = findIn(win.contentItem, "remotebridge")
            function ask(o) { return r.act(JSON.stringify(o)) }
            check("a program can't start a recording, only save a replay that's on", ask({ do: "record" }).indexOf("no ") === 0 && ask({ do: "replay" }).indexOf("no The instant replay is off") === 0 && !Recording.recording)
            check("an empty sound button says so", ask({ do: "sound", pad: 3 }).indexOf("no ") === 0 && ask({ do: "sound", pad: 0 }) === "ok")
            check("both switches start off", !settings.remote_control && !settings.shortcut_keys && ShortcutKeys.state === "off")
            st.pageBeforeKeys = win.page
            win.shortcutKeysAsked = true
            win.shortcutKeysAnswer("missing")
            win.page = 6
            check("a desktop that can't do shortcut keys: the switch goes back off and it says what to do", !settings.shortcut_keys && shown(find("shortcutkeysnote")) && find("shortcutkeysnote").text.indexOf("custom shortcut") > 0)
            win.noShortcutKeys = false
            check("and nothing is said until it's asked", !find("shortcutkeysnote").visible)
            win.page = st.pageBeforeKeys
            var keyList = JSON.parse(ShortcutKeys.keys_json)
            check("nothing waits for a desktop when it's off", !shown(find("shortcutkeysnote")) && keyList.length >= 11 && keyList.every((k) => k.keys === ""))
            var groups = []
            keyList.forEach((k) => { if (groups.indexOf(k.group) < 0) groups.push(k.group) })
            var heads = keyList.filter((k, n) => find("shortcutkeyslist").startsGroup(n)).length
            check("the shortcuts are listed under a heading for each kind, each heading once", heads === groups.length && groups[0] === "Mic and listening"
                  && keyList.every((k) => k.about !== "" && k.group !== "" && find("shortcut:" + k.id) !== null), JSON.stringify(groups) + " " + heads)
            check("each mixer channel has a key for its own way and one for everywhere", [0, 1, 2, 3, 4, 5, 6, 7, 8].every((i) =>
                  keyList.some((k) => k.id === "mute" + i && k.group === "Mixer channels") && keyList.some((k) => k.id === "mute" + i + "all")))
            check("the shortcuts have plain names and an id each", keyList.every((k) => k.about.length <= 80 && /^[a-z0-9]+$/i.test(k.id)
                  && keyList.filter((o) => o.id === k.id || o.about === k.about).length === 1))
            var before = MixState.snapshot(), was = JSON.stringify(before)
            check("a volume by number", ask({ do: "volume", channel: "Chat", mix: "you", by: false, value: 30 }) === "ok 30" && Math.abs(MixState.chans.get(2).you - 0.3) < 0.001)
            check("a step up", ask({ do: "volume", channel: "chat", mix: "you", by: true, value: 5 }) === "ok 35")
            check("never past the top", ask({ do: "volume", channel: "2", mix: "you", by: true, value: 100 }) === "ok 100")
            check("a lot louder comes a little at a time", MixState.chans.get(2).you < 0.45, MixState.chans.get(2).you)
            check("another step counts from where it's going", ask({ do: "volume", channel: "2", mix: "you", by: true, value: -20 }) === "ok 80" && MixState.chans.get(2).you < 0.5)
            check("quieter is at once", ask({ do: "volume", channel: "2", mix: "you", by: false, value: 20 }) === "ok 20" && near(MixState.chans.get(2).you, 0.2) && Object.keys(r.rising).length === 0)
            var stream = MixState.chans.get(0).stream
            ask({ do: "volume", channel: "0", mix: "you", by: true, value: -10 })
            check("your listening volume moves alone", MixState.chans.get(0).stream === stream)
            check("a channel that isn't there", ask({ do: "mute", channel: "Nope", how: "mute", mix: "all" }).indexOf("no There's no channel called Nope") === 0)
            ask({ do: "mute", channel: "Game", how: "mute", mix: "all" }); ask({ do: "mute", channel: "Game", how: "mute", mix: "all" })
            check("muting twice stays muted", MixState.mutedIn(5, "you") && MixState.mutedIn(5, "stream"))
            ask({ do: "mute", channel: "Game", how: "unmute", mix: "all" })
            check("and unmutes", !MixState.mutedIn(5, "you") && !MixState.mutedIn(5, "stream"))
            ask({ do: "mute", channel: "Game", how: "toggle", mix: "stream" })
            check("one mix alone", !MixState.mutedIn(5, "you") && MixState.mutedIn(5, "stream"))
            check("still muted there after unmuting everywhere", ask({ do: "mute", channel: "Game", how: "unmute", mix: "all" }).indexOf("ok Still muted on the stream") === 0)
            // Each way a channel mutes, and its own Button choice.
            MixState.chans.setProperty(2, "press", 0)
            ask({ do: "mute", channel: "#2", how: "mute", mix: "chosen" })
            check("a channel's own way: Button: stream mutes the stream", MixState.mutedIn(2, "stream") && !MixState.mutedIn(2, "you"))
            ask({ do: "mute", channel: "#2", how: "toggle", mix: "chosen" })
            MixState.chans.setProperty(2, "press", 2)
            ask({ do: "mute", channel: "#2", how: "toggle", mix: "chosen" })
            check("and Button: yours mutes only what you hear", !MixState.mutedIn(2, "stream") && MixState.mutedIn(2, "you"))
            ask({ do: "mute", channel: "#2", how: "toggle", mix: "chosen" })
            check("which unmutes again", !MixState.mutedIn(2, "you") && !MixState.mutedIn(2, "stream"))
            ask({ do: "mute", channel: "Chat", how: "mute", mix: "chat" })
            check("chat only", MixState.isQuiet(2, 2) && !MixState.mutedIn(2, "stream") && !MixState.mutedIn(2, "you"))
            ask({ do: "mute", channel: "Chat", how: "mute", mix: "chat" })
            check("muting chat twice stays muted", MixState.isQuiet(2, 2))
            ask({ do: "mute", channel: "Chat", how: "toggle", mix: "recordings" }); ask({ do: "mute", channel: "Chat", how: "mute", mix: "stream-only" })
            check("recordings and stream only", MixState.isQuiet(2, 3) && MixState.isQuiet(2, 1))
            ask({ do: "mute", channel: "Chat", how: "mute", mix: "stream" })
            ask({ do: "mute", channel: "Chat", how: "unmute", mix: "chat" })
            check("unmuting chat while the stream is muted leaves the rest muted", !MixState.isQuiet(2, 2) && MixState.isQuiet(2, 1) && MixState.isQuiet(2, 3) && !MixState.chans.get(2).streamMuted)
            check("Main Out has no parts to mute", ask({ do: "mute", channel: "#0", how: "mute", mix: "chat" }).indexOf("no ") === 0 && !MixState.mutedIn(0, "stream"))
            // Main Out's own two buttons leave voice chat and the recordings:
            // "mute everywhere" still mutes them, and doesn't unmute anything.
            MixState.chans.setProperty(0, "youMuted", true); MixState.chans.setProperty(0, "streamMuted", true)
            ask({ do: "mute", channel: "#0", how: "mute", mix: "all" })
            check("Main Out muted by its buttons, then everywhere", MixState.isQuiet(0, 0) && MixState.chans.get(0).youMuted)
            ask({ do: "mute", channel: "#0", how: "toggle", mix: "all" })
            check("and the toggle back leaves its buttons as they were", !MixState.isQuiet(0, 0) && MixState.chans.get(0).youMuted && MixState.chans.get(0).streamMuted)
            MixState.chans.setProperty(0, "youMuted", false); MixState.chans.setProperty(0, "streamMuted", false)
            MixState.rename(3, "Tunes")
            ask({ do: "mute", channel: "#3", how: "toggle", mix: "all" })
            check("a key goes by the channel's place, so a new name doesn't break it", MixState.isQuiet(3, 0))
            ask({ do: "mute", channel: "#3", how: "toggle", mix: "all" })
            check("and back", !MixState.isQuiet(3, 0) && !MixState.mutedIn(3, "you"))
            check("a profile that isn't there", ask({ do: "profile", name: "Nope" }).indexOf("no ") === 0)
            var s = JSON.parse(ask({ do: "status" }).substring(3))
            check("the status is all there", s.channels.length === 9 && s.channels[5].streamMuted === true && s.profile === DeviceHub.active_profile, JSON.stringify(s))
            check("anything else is turned down", ask({ do: "phantom" }).indexOf("no ") === 0 && r.act("junk").indexOf("no ") === 0)
            MixState.load(was)
            check("the mixer is as it was", JSON.stringify(MixState.snapshot()) === was)
        })
        step("profiles by their place in the list", function () {
            var r = findIn(win.contentItem, "remotebridge")
            function ask(o) { return r.act(JSON.stringify(o)) }
            var names = JSON.parse(DeviceHub.profiles_json), was = DeviceHub.active_profile
            check("there are profiles to go between", names.length >= 2, DeviceHub.profiles_json)
            check("the second one", ask({ do: "profileat", place: 2 }) === "ok " + names[1] && DeviceHub.active_profile === names[1], DeviceHub.active_profile)
            check("the next one after it", ask({ do: "nextprofile" }) === "ok " + names[2 % names.length] && DeviceHub.active_profile === names[2 % names.length], DeviceHub.active_profile)
            ask({ do: "profileat", place: names.length })
            check("after the last comes the first", ask({ do: "nextprofile" }) === "ok " + names[0] && DeviceHub.active_profile === names[0])
            check("again is fine", ask({ do: "profileat", place: 1 }) === "ok " + names[0])
            check("a place past the end says so", ask({ do: "profileat", place: names.length + 1 }).indexOf("no There's no profile " + (names.length + 1)) === 0 && DeviceHub.active_profile === names[0])
            check("the profile keys are listed", ["profile1", "profile2", "profile3", "profile4", "nextprofile"].every((id) =>
                  JSON.parse(ShortcutKeys.keys_json).some((k) => k.id === id && k.group === "Profiles")))
            DeviceHub.switch_profile(was)
        })
        step("older firmware plugged in", function () {
            st.simOld = DeviceHub.sim_plug("studio:old")
        })
        waitFor("a Studio with older firmware shows up", function () {
            return win.devices.some((d) => d.serial === st.simOld && d.error === "") && !DeviceHub.scanning
        }, function () { return JSON.stringify(win.devices) })
        step("older firmware", function () {
            var old = win.devices.find((d) => d.serial === st.simOld)
            check("picking it works", DeviceHub.select(old.id) && old.firmware === "1.2.1.50", old.firmware)
            check("older firmware has bass, mids and treble, not an EQ for each ear",
                  DeviceHub.has("headphones.eq.bass.amount") && !DeviceHub.has("headphones.eq.left.band1.on"))
            check("the deep bass part shows on older firmware", DeviceHub.has("subwoofer.on"))
            st.pageBefore = win.page
            win.page = 1
        })
        wait()
        step("a note about newer firmware", function () {
            var old = win.devices.find((d) => d.serial === st.simOld)
            var news = find("firmwarenews:" + old.id)
            check("older firmware says there's a newer one", shown(news) && findIn(news, "firmwarenews:text").text.indexOf(old.newer) > 0, old.newer)
            check("the steps stay folded away until asked for", !shown(findIn(news, "firmwarenews:steps")))
            findIn(news, "firmwarenews:how").opened()
            check("the steps open", shown(findIn(news, "firmwarenews:steps")))
            findIn(news, "firmwarenews:link").opened()
            check("the link is Beacn's own page", news.openedLink === "https://beacn.com/pages/downloads", news.openedLink)
            check("pretend devices never get the note", win.devices.every((d) => !d.demo || d.newer === ""))
        })
        shot("midnight-firmware-news")
        step("", function () { win.page = 4 })
        wait(); wait()
        step("", function () {
            var b = find("band:headphones.eq.treble.amount")
            var fl = b; while (fl && fl.contentY === undefined) fl = fl.parent
            fl.contentY = Math.max(0, Math.min(fl.contentHeight - fl.height, b.mapToItem(fl.contentItem, 0, 0).y - 60))
            find("knob:headphones.level").forceActiveFocus(Qt.TabFocusReason)
        })
        wait()
        step("", function () {
            var b = find("band:headphones.eq.treble.amount")
            // Scrolled again: a Studio's second-port part above it can
            // change height while the Studio is read.
            var fl = b; while (fl && fl.contentY === undefined) fl = fl.parent
            fl.contentY = Math.max(0, Math.min(fl.contentHeight - fl.height, b.mapToItem(fl.contentItem, 0, 0).y - 60))
            var p = b.mapToItem(null, b.width / 2, 70)
            diagnostics.drag(p.x, p.y, p.x, p.y - 10, 2)
        })
        wait()
        step("", function () {
            var b = find("band:headphones.eq.treble.amount")
            check("pressing a bass, mids or treble slider gives it keyboard focus", b.activeFocus, win.activeFocusItem)
            b.focus = false
            var fl = b; while (fl && fl.contentY === undefined) fl = fl.parent
            fl.contentY = 0
            win.page = st.pageBefore
            check("it can be unplugged", DeviceHub.sim_unplug(st.simOld))
        })
        waitFor("the older Studio goes away", function () { return !win.devices.some((d) => d.serial === st.simOld) })

        // Gear the computer keeps locked: the allow button (stage 8).
        step("gear without permission plugged in", function () {
            check("nothing is allowed yet", UsbAccess.installed === "no" && UsbAccess.pretend_rule() === "", UsbAccess.installed)
            st.simLocked = DeviceHub.sim_plug("mixcreate:noperm")
        })
        waitFor("a device without permission says so", function () {
            return win.devices.some((d) => d.error === UsbAccess.permission_problem()) && !DeviceHub.scanning
        }, function () { return JSON.stringify(win.devices) })
        step("the allow button", function () {
            check("the allow panel comes up by itself", shown(find("accesspanel")))
            check("it says why, in plain words", find("accesswhy").text.indexOf("keeps USB devices locked until you let an app use them") >= 0
                  && find("accesswhy").text.indexOf("without running as admin") >= 0)
            check("the button says what it does", shown(find("accessallow")) && find("accessallow").text === "Allow Lantern Audio to use your Beacn gear")
            check("the device points to the button", UsbAccess.permission_problem().indexOf("Allow Lantern Audio to use your Beacn gear") >= 0)
        })
        shot("midnight-devices-allow")
        step("closing the password box", function () {
            UsbAccess.pretend("cancel", false)
            find("accessallow").clicked()
        })
        waitFor("closing the password box changes nothing", function () { return UsbAccess.outcome === "cancelled" })
        step("SteamOS without a password", function () {
            check("it says nothing was changed", find("accessnote").text.indexOf("Nothing was changed") === 0 && UsbAccess.installed === "no", find("accessnote").text)
            UsbAccess.pretend("notallowed", true)
            find("accessallow").clicked()
        })
        waitFor("SteamOS without a password gets plain steps", function () { return UsbAccess.outcome === "notallowed" })
        step("allowing", function () {
            check("SteamOS's steps need no terminal", find("accessnote").text.indexOf("Open System Settings, go to Users, pick your user and choose Change Password") >= 0, find("accessnote").text)
            UsbAccess.pretend("ok", false)
            find("accessallow").clicked()
        })
        waitFor("the rule goes in once the password is given", function () { return UsbAccess.outcome === "done" && UsbAccess.installed === "app" })
        step("the rule", function () {
            var r = UsbAccess.pretend_rule()
            check("the rule file is the fixed Beacn-only rule", r.indexOf('SUBSYSTEM=="usb", ATTRS{idVendor}=="33ae", TAG+="uaccess"') >= 0, r)
            check("it says it worked and what to do if the gear doesn't show", find("accessnote").text.indexOf("Done. Lantern Audio can now use your Beacn gear") === 0, find("accessnote").text)
            DeviceHub.sim_fix(st.simLocked)
            DeviceHub.refresh()
        })
        waitFor("the gear opens once it's allowed", function () {
            return win.devices.some((d) => d.serial === st.simLocked && d.error === "") && !DeviceHub.scanning
        }, function () { return JSON.stringify(win.devices) })
        step("", function () { win.page = 6 })
        wait()
        step("the rule can be removed in Settings", function () {
            check("Settings says the rule is there and can be removed", shown(find("accessremove")) && find("accesssettings").text.indexOf("one small rule file") >= 0)
            find("accessremove").clicked()
        })
        waitFor("removing it asks for the password and takes it out", function () { return !UsbAccess.asking && UsbAccess.installed === "no" && UsbAccess.pretend_rule() === "" })
        step("removed", function () {
            check("Settings says nothing is added now", !shown(find("accessremove")) && find("accesssettings").text.indexOf("hasn't added anything") >= 0)
            check("the locked device can be unplugged", DeviceHub.sim_unplug(st.simLocked))
            win.page = 1
        })
        wait()
        step("", function () {
            check("with the rule removed and no gear locked, the allow panel goes", !shown(find("accesspanel")))
        })
        step("other app closed", function () {
            DeviceHub.sim_fix(st.simMic)
            DeviceHub.refresh()
        })
        waitFor("Look again clears the problem once the other app is closed", function () {
            var mic = win.devices.find((d) => d.kind === "mic"); return mic && mic.error === "" && mic.serial === st.simMic && !DeviceHub.scanning })
        step("simulated devices unplugged", function () {
            check("simulated devices can be unplugged", DeviceHub.sim_unplug(st.simStudio) && DeviceHub.sim_unplug(st.simMic))
        })
        waitFor("unplugged devices go away by themselves", function () { return win.devices.length === 0 })
        step("demo on", function () {
            win.setDemo(true)
            check("demo on brings the pretend devices back", win.devices.length === 3)
            check("demo on starts the pretend Link copies again", LinkHub.running)
        })

        mixChecks()

        // Profiles in demo mode: pretend profiles, kept apart from your own
        step("", function () { win.page = 0; DeviceHub.select(win.devices.find((d) => d.kind === "mic").id) })
        wait(); wait()
        step("profiles in demo mode", function () {
            var names = JSON.parse(DeviceHub.profiles_json)
            check("demo mode has its own pretend profiles", names.length === 3 && names[0] === "Evening stream"
                  && DeviceHub.active_profile === "Evening stream" && names.indexOf("Loud") < 0, DeviceHub.profiles_json)
            check("the profile list shows the active profile", find("profilepick").currentText === "Evening stream", find("profilepick").currentText)
            st.gainBefore = v("mic.gain")
            find("profilepick").activated(1)
            check("picking a profile switches to it", DeviceHub.active_profile === "Quiet work", DeviceHub.active_profile)
            check("a profile changes the device's settings", near(v("mic.gain"), 8), v("mic.gain"))
            check("the profile list follows", find("profilepick").currentText === "Quiet work", find("profilepick").currentText)
            find("profilepick").activated(0)
            check("switching back puts the settings back", near(v("mic.gain"), st.gainBefore), v("mic.gain") + " " + st.gainBefore)
            find("profilemenu").menuPopup.open()
        })
        wait(); wait()
        step("profile menu", function () {
            var m = find("profilemenu").menuPopup
            check("the gear opens the profile menu", m.visible && shown(find("profilemenu:open")))
            var all = ["new", "rename", "delete", "backup", "restore"].every((id) => findIn(m.contentItem, "profilemenu:" + id) !== null)
            check("the menu has new, rename, delete, back up and restore", all)
        })
        shot("midnight-profile-menu", true)
        step("profile menu by keyboard", function () {
            var pm = find("profilemenu"), m = pm.menuPopup
            m.close()
            var gear = find("profilemenu:open")
            gear.forceActiveFocus(Qt.TabFocusReason)
            gear.Keys.spacePressed(null)
        })
        wait()
        step("", function () {
            var pm = find("profilemenu"), m = pm.menuPopup
            var first = findIn(m.contentItem, "profilemenu:new"), second = findIn(m.contentItem, "profilemenu:rename")
            check("the gear opened from the keyboard puts focus on the menu's first item", m.visible && first.activeFocus)
            check("menu items are menu items to screen readers", first.Accessible.role === Accessible.MenuItem && first.Accessible.name === "New profile…")
            pm.moveInMenu(0, 1)
            check("the arrow keys move down the menu", second.activeFocus)
            m.close()
            check("closing it from the keyboard goes back to the gear", find("profilemenu:open").activeFocus)
            find("profilemenu:open").focus = false
            var pick = find("profilepick")
            pick.forceActiveFocus(Qt.TabFocusReason)
            check("a dropdown shows keyboard focus", pick.background.border.width === 2)
            pick.focus = false
            check("and only keyboard focus", pick.background.border.width === 1)
            pm.openMenu(false)
        })
        wait()
        step("new profile", function () {
            var pm = find("profilemenu")
            check("the menu opened with the mouse leaves no item focused", pm.menuPopup.contentItem.activeFocus
                  && !findIn(pm.menuPopup.contentItem, "profilemenu:rename").activeFocus)
            pm.choose("new")
            check("New asks for a name", pm.namePopup.visible && !pm.menuPopup.visible)
            findIn(pm.namePopup.contentItem, "profilename:field").text = "Quiet work"
            findIn(pm.namePopup.contentItem, "profilename:ok").clicked()
            check("a name that's taken says so and keeps the box open", pm.namePopup.visible
                  && findIn(pm.namePopup.contentItem, "profilename:error").text === "There's already a profile with that name.",
                  findIn(pm.namePopup.contentItem, "profilename:error").text)
            findIn(pm.namePopup.contentItem, "profilename:field").text = "  Podcast  "
            findIn(pm.namePopup.contentItem, "profilename:ok").clicked()
            check("a new profile is made and picked", !pm.namePopup.visible && DeviceHub.active_profile === "Podcast", DeviceHub.active_profile)
            check("a new profile starts as a copy", near(v("mic.gain"), st.gainBefore), v("mic.gain"))
            check("names are always shown as plain text, never as formatting", find("profilepick").contentItem.textFormat === Text.PlainText
                  && findIn(pm.namePopup.contentItem, "profilename:error").textFormat === Text.PlainText)
        })
        wait()
        step("rename profile", function () {
            var pm = find("profilemenu")
            pm.choose("rename")
            check("Rename starts with the current name", findIn(pm.namePopup.contentItem, "profilename:field").text === "Podcast")
            // The 40-character limit can cut an emoji in two; the half is dropped.
            findIn(pm.namePopup.contentItem, "profilename:field").text = "x".repeat(39) + "\uD83C\uDFA4"
            findIn(pm.namePopup.contentItem, "profilename:ok").clicked()
            check("a name cut inside an emoji loses the half", DeviceHub.active_profile === "x".repeat(39), DeviceHub.active_profile.length + " " + DeviceHub.active_profile.charCodeAt(DeviceHub.active_profile.length - 1))
            pm.choose("rename")
            findIn(pm.namePopup.contentItem, "profilename:field").text = "Podcast night"
            findIn(pm.namePopup.contentItem, "profilename:ok").clicked()
            check("a profile can be renamed", !pm.namePopup.visible && DeviceHub.active_profile === "Podcast night"
                  && find("profilepick").currentText === "Podcast night", DeviceHub.active_profile)
            pm.choose("delete")
            check("Delete asks first", pm.deletePopup.visible)
        })
        shot("midnight-profile-delete", true)
        step("delete profile", function () {
            var pm = find("profilemenu")
            findIn(pm.deletePopup.contentItem, "profiledelete:ok").clicked()
            check("a profile can be deleted", !pm.deletePopup.visible && JSON.parse(DeviceHub.profiles_json).indexOf("Podcast night") < 0
                  && DeviceHub.active_profile === "Evening stream", DeviceHub.profiles_json + " " + DeviceHub.active_profile)
            pm.choose("backup")
            check("backup is off in demo mode, with a note that says why", pm.notePopup.visible
                  && DeviceHub.profile_message === "Turn off demo mode to back up or restore your own profiles.", DeviceHub.profile_message)
        })
        shot("midnight-profile-demo-note", true)
        step("", function () {
            find("profilemenu").notePopup.close()
            check("demo profiles never reach your own saved profiles", diagnostics.saved_profiles().indexOf("Evening stream") < 0
                  && diagnostics.saved_profiles().indexOf("Podcast") < 0)
        })

        // Snapshots of a profile (profiles.rs).
        step("save a snapshot", function () {
            var pm = find("profilemenu")
            DeviceHub.select(win.devices.find((d) => d.kind === "mic").id)
            check("a profile starts with no snapshots", pm.snaps.length === 0)
            st.gainBefore = v("mic.gain")
            pm.choose("snap")
            check("a snapshot suggests today as its name", pm.namePopup.visible && findIn(pm.namePopup.contentItem, "profilename:field").text.length > 5,
                  findIn(pm.namePopup.contentItem, "profilename:field").text)
            findIn(pm.namePopup.contentItem, "profilename:field").text = "Before trying things"
            findIn(pm.namePopup.contentItem, "profilename:ok").clicked()
            check("the snapshot is saved", !pm.namePopup.visible && pm.snaps.length === 1 && pm.notePopup.visible, JSON.stringify(pm.snaps))
            pm.notePopup.close()
            DeviceHub.set_value("mic.gain", 4)
            pm.choose("back")
        })
        wait()
        shot("profile-snapshots", true)
        step("go back to a snapshot", function () {
            var pm = find("profilemenu")
            check("the snapshots show in a list", pm.snapPopup.visible && pm.snapPopup.rows.count === 1)
            pm.snapPopup.rows.itemAt(0).goButton.clicked()
            check("going back brings the settings back", near(v("mic.gain"), st.gainBefore) && !pm.snapPopup.visible, v("mic.gain"))
            check("what you had is kept too", pm.snaps.length === 2 && pm.snaps[0].name === "Before going back", JSON.stringify(pm.snaps))
            pm.notePopup.close()
            pm.choose("back")
        })
        wait()
        step("", function () {
            var pm = find("profilemenu")
            pm.snapPopup.rows.itemAt(0).goButton.clicked()
            check("and that can be gone back to", near(v("mic.gain"), 4), v("mic.gain"))
            pm.choose("back")
        })
        wait()
        step("", function () {
            var pm = find("profilemenu")
            pm.snapPopup.rows.itemAt(0).deleteButton.clicked()
        })
        wait()
        step("", function () {
            var pm = find("profilemenu")
            check("a snapshot can be deleted, and the list stays open", pm.snaps.length === 1 && pm.snapPopup.visible)
            pm.snapPopup.rows.itemAt(0).deleteButton.clicked()
        })
        wait()
        step("", function () {
            var pm = find("profilemenu")
            check("the list closes with the last one", pm.snaps.length === 0 && !pm.snapPopup.visible)
            pm.notePopup.close()
            DeviceHub.set_value("mic.gain", st.gainBefore)
        })

        // Pretend meters and the light ring stop while the window is hidden
        // in the tray or minimized (the pages themselves stay visible then).
        step("", function () {
            win.trayTestMode = 1; win.page = 3; st.pageItem(3).tab = 1
            find("choice:light.mode").choose(find("lightring").modes.indexOf("Spectrum"))
        })
        wait()
        step("animations while shown", function () {
            check("the light ring moves while the window shows", find("lightring").moving && find("lightring").animating)
            win.page = 0
        })
        wait()
        step("", function () {
            check("pretend meters move while the window shows", st.pageItem(0).animating)
            win.hideToTray()
        })
        wait()
        step("", function () {
            st.clockBefore = st.pageItem(0).clock
            check("pretend meters stop while the window is hidden in the tray", !win.visible && st.pageItem(0).visible && !st.pageItem(0).animating)
            win.page = 3
        })
        wait(); wait()
        step("", function () {
            check("pretend meters really stand still while hidden", st.pageItem(0).clock === st.clockBefore)
            check("the light ring stops while the window is hidden in the tray", find("lightring").visible && !find("lightring").animating)
            win.showFromTray()
        })
        wait()
        step("", function () {
            check("the light ring moves again once the window is back", find("lightring").animating)
            st.pageItem(3).tab = 0
            win.page = 0
        })
        wait()
        step("", function () { check("pretend meters move again once the window is back", st.pageItem(0).animating) })

        // Tray and window buttons
        step("", function () { win.page = 6; win.trayTestMode = 1 })
        wait()
        step("close to tray", function () {
            // KDE Plasma's tray support builds its menu from Qt Widgets and
            // stops the app at launch if it can't (a crash the project owner hit, Dec 15 2026).
            check("KDE's tray support can build its menu", diagnostics.can_make_widget_menu())
            check("close goes to the tray by default", settings.close_action === "tray" && win.closeDecision() === "hide")
            check("minimize goes to the tray by default", settings.minimize_action === "tray" && win.minimizeDecision() === "hide")
            check("our own title bar is on by default", settings.own_title_bar && shown(find("titlebar"))
                  && (win.flags & Qt.FramelessWindowHint) !== 0)
            check("the title bar has minimize, maximize and close", shown(find("tb:min")) && shown(find("tb:max")) && shown(find("tb:close")))
            check("the window can be resized from its edges", shown(findIn(win.contentItem, "grips")))
            check("with our title bar, the extra hide button isn't needed", !shown(find("hidebutton")))
            find("tb:close").clicked()
        })
        wait()
        step("", function () {
            check("our close button hides the window instead of quitting", !win.visible && win.hiddenToTray)
            win.showFromTray()
        })
        wait()
        step("", function () {
            check("the tray brings the window back", win.visible && !win.hiddenToTray)
            find("tb:min").clicked()
        })
        wait()
        step("", function () {
            check("our minimize button hides the window to the tray", !win.visible && win.hiddenToTray)
            win.showFromTray()
        })
        wait()
        step("", function () {
            win.showMinimized()
        })
        wait(); wait()
        step("", function () {
            check("minimizing hides the window to the tray", !win.visible && win.hiddenToTray, "visibility " + win.visibility)
            win.showFromTray()
        })
        wait()
        step("", function () {
            check("shows again after minimize", win.visible)
            win.toggleFromTray()
            check("clicking the tray icon hides the window", !win.visible)
            win.toggleFromTray()
            check("clicking it again shows the window", win.visible)
        })
        wait()
        step("tray options", function () {
            find("closeaction").activated(1)
            check("close can be set to quit", settings.close_action === "quit" && win.closeDecision() === "quit")
            find("minimizeaction").activated(1)
            check("minimize can be set to the taskbar", settings.minimize_action === "taskbar" && win.minimizeDecision() === "taskbar")
            find("startaction").activated(1)
            check("start hidden can be turned on", settings.start_in_tray)
            var saved = diagnostics.saved_settings()
            check("window button choices are saved", saved.indexOf("\"close_action\": \"quit\"") >= 0
                  && saved.indexOf("\"minimize_action\": \"taskbar\"") >= 0 && saved.indexOf("\"start_in_tray\": true") >= 0, saved)
            check("the Settings page shows the choices", find("closeaction").currentIndex === 1 && find("minimizeaction").currentIndex === 1)
        })
        step("light rings at closing", function () {
            win.page = 6
            var lo = find("lightsout")
            check("turning the light ring off at closing is offered, off by default, in Settings",
                  shown(lo) && !lo.checked && !settings.lights_out)
            lo.flip()
            check("it can be turned on, and is saved", settings.lights_out && lo.checked && diagnostics.saved_settings().indexOf("\"lights_out\": true") >= 0)
            lo.flip()
            check("and off again", !settings.lights_out && diagnostics.saved_settings().indexOf("\"lights_out\": false") >= 0)
        })
        shot("midnight-settings-tray-options")
        step("maximize", function () { find("tb:max").clicked() })
        wait(); wait()
        step("", function () {
            check("our maximize button maximizes", win.visibility === Window.Maximized, "visibility " + win.visibility)
            check("maximized, the button turns into restore", find("tb:max").kind === "restore")
            check("maximized, there's no edge to resize", !shown(findIn(win.contentItem, "grips")))
            find("tb:max").clicked()
        })
        wait(); wait()
        step("", function () {
            check("the same button restores the window", win.visibility === Window.Windowed && find("tb:max").kind === "max", "visibility " + win.visibility)
        })
        step("desktop title bar", function () {
            find("closeaction").activated(0); find("minimizeaction").activated(0); find("startaction").activated(0)
            find("titlebaraction").activated(1)
            check("the desktop's title bar can be picked", !settings.own_title_bar && (win.flags & Qt.FramelessWindowHint) === 0)
            check("the title bar choice is saved", diagnostics.saved_settings().indexOf("\"own_title_bar\": false") >= 0)
        })
        wait()
        step("", function () {
            check("with the desktop's title bar, ours is hidden", !shown(find("titlebar")) && !shown(findIn(win.contentItem, "grips")))
            check("with the desktop's title bar, the hide-to-tray button shows", shown(find("hidebutton")))
            check("Simple and Advanced stay at the top", shown(find("viewpick")) && find("area").y >= find("viewpick").y + find("viewpick").height)
            win.close()
        })
        wait()
        step("", function () {
            check("the desktop's close button still goes to the tray", !win.visible && win.hiddenToTray)
            win.showFromTray()
            find("titlebaraction").activated(0)
        })
        wait()
        step("", function () {
            check("our own title bar comes back", settings.own_title_bar && shown(find("titlebar")) && shown(find("viewpick")))
            check("the Settings page shows the title bar choice", find("titlebaraction").currentIndex === 0)
        })
        step("no tray", function () {
            find("closeaction").activated(0); find("minimizeaction").activated(0); find("startaction").activated(0)
            win.trayTestMode = 0
            check("with no tray, close quits so the app can't get lost", win.closeDecision() === "quit")
            check("with no tray, minimize uses the taskbar", win.minimizeDecision() === "taskbar")
            check("with no tray, nothing hides the window", win.hideToTray() === false && win.visible)
        })
        wait()
        step("", function () {
            check("with no tray, the hide button is gone", !shown(find("hidebutton")))
            find("tb:min").clicked()
        })
        wait(); wait()
        step("", function () {
            check("with no tray, our minimize button uses the taskbar", !win.hiddenToTray)
            win.showNormal()
        })
        wait(); wait()
        step("", function () {
            win.trayTestMode = 1
            check("defaults are back", settings.close_action === "tray" && settings.minimize_action === "tray" && !settings.start_in_tray)
            win.hideToTray()
        })
        wait()
        step("tray goes away", function () {
            check("hidden in the tray before the tray goes away", !win.visible && win.hiddenToTray)
            win.trayTestMode = 0
        })
        wait(); wait()
        step("", function () {
            check("the window comes back when the tray goes away while it's hidden", win.visible && !win.hiddenToTray)
            win.trayTestMode = 1
        })
        wait()

        // Start at login: a desktop entry in the person's own autostart folder
        step("start at login", function () {
            check("start at login is off by default", !settings.start_at_login && find("loginaction").currentIndex === 0
                  && diagnostics.saved_login_entry() === "")
            check("this copy wasn't started at login", !settings.started_at_login)
            find("loginaction").activated(1)
            var e = diagnostics.saved_login_entry()
            check("turning it on adds a login entry", settings.start_at_login && find("loginaction").currentIndex === 1
                  && e.indexOf("[Desktop Entry]") === 0, e)
            check("the login entry starts Lantern Audio in the tray", /\nExec="\/[^\n]*" login\n/.test(e) && e.indexOf("Terminal=false") >= 0, e)
            check("no problem is shown", find("loginnote").text.indexOf("couldn't") < 0, find("loginnote").text)
        })
        shot("midnight-settings-login")
        step("start at login off", function () {
            find("loginaction").activated(0)
            check("turning it off removes the login entry", !settings.start_at_login && diagnostics.saved_login_entry() === "")
        })

        // Icons and font (Solar and Manrope, the project owner's picks)
        step("icons and font", function () {
            win.page = 6
            check("the app uses Manrope", Theme.font === "Manrope")
            check("Manrope is installed with the app", Qt.fontFamilies().indexOf("Manrope") >= 0)
            var names = ["mixer", "device", "strip", "mic", "headphones", "route", "gear", "you", "you-off", "stream",
                         "stream-off", "link", "unlink", "lock", "chev", "on", "off", "drag", "tray"]
            var missing = names.filter(function (n) { return !IconPaths.solar.icons[n] })
            check("every icon the app uses is in the Solar set", missing.length === 0, missing.join(", "))
            var credit = find("credits")
            check("Solar's credit line shows in Settings", credit && shown(credit) && credit.text.indexOf("Solar icons by 480 Design, CC BY 4.0") >= 0
                  && credit.text.indexOf("creativecommons.org/licenses/by/4.0") >= 0)
            check("and so do the surround sound's and noise removal's", credit.text.indexOf("Surround sound: the SADIE II Database, University of York, Apache License 2.0.") >= 0
                  && credit.text.indexOf("Noise removal: nnnoiseless, from Xiph's RNNoise, BSD-3-Clause.") >= 0, credit.text)
            check("the icon and font trial choices are gone from Settings", !find("iconset") && !find("fontchoice"))
            var dash = find("settingsdash")
            check("Dash stands beside the credits, not on them", dash && shown(dash) && credit.mapToItem(null, credit.width, 0).x < dash.mapToItem(null, 0, 0).x)
            check("and keeps his hand still while he's out of view", !dash.seen && dash.turn === 0)
            dash.flick.contentY = dash.flick.contentHeight - dash.flick.height
        })
        waitFor("Dash waves at the end of the page", function () { return find("settingsdash").seen && find("settingsdash").turn < -5 })
        step("", function () {
            find("settingsdash").flick.contentY = 0; win.page = 0
            check("and stops when the page is left", find("settingsdash").turn === 0)
        })

        // Device cards are buttons that Tab reaches (the only way to pick a Mix).
        step("", function () { win.page = 1 })
        wait(); wait()
        step("device cards by keyboard", function () {
            var it = win.contentItem, n = 0
            do { it = it.nextItemInFocusChain(true); n++ } while (it && String(it.objectName).indexOf("devicecard:") !== 0 && n < 500)
            check("Tab reaches a device card", it && String(it.objectName).indexOf("devicecard:") === 0, n + " steps")
            if (!it) return
            check("a device card is a button to screen readers", it.Accessible.role === Accessible.Button && it.Accessible.name.indexOf(it.modelData.model) === 0, it.Accessible.name)
            check("no ring on a card before it has keyboard focus", !findIn(it, "focusring").visible)
            it.forceActiveFocus(Qt.TabFocusReason)
            check("a card reached with Tab shows a ring", findIn(it, "focusring").visible)
            it.Keys.spacePressed(null)
            check("Space picks the card's device", DeviceHub.current_id === it.modelData.id, DeviceHub.current_id)
            it.focus = false
            var sc = find("stylecard:daylight")
            check("style cards are reachable by keyboard and say which is picked", sc.activeFocusOnTab && sc.Accessible.role === Accessible.RadioButton && sc.Accessible.checked === false)
            win.page = 0
        })

        // Window sizes
        step("small window", function () { win.width = win.minimumWidth; win.height = win.minimumHeight; win.page = 0 })
        wait(); wait()
        step("", function () {
            check("smallest window size works", root.width === win.minimumWidth && root.height === win.minimumHeight, root.width + "x" + root.height)
            var gear = find("nav:9"), badge = find("demobadge")
            var bottom = gear.mapToItem(root, 0, gear.height).y
            check("the last page button fits the side rail in the smallest window", bottom <= root.height
                  && (!badge.visible || bottom + 4 <= badge.mapToItem(root, 0, 0).y), bottom + " / " + badge.mapToItem(root, 0, 0).y)
            win.page = 2
        })
        wait(); wait()
        step("", function () {
            var sb = find("channelpage:hscroll")
            check("the Channel page scrolls sideways in a narrow window", sb && shown(sb) && sb.size < 1, sb ? sb.size : "none")
            win.page = 7
        })
        wait(); wait()
        step("", function () {
            var sb = find("linkpage:hscroll")
            check("the Link page scrolls sideways in a narrow window", sb && shown(sb) && sb.size < 1, sb ? sb.size : "none")
            win.page = 3
        })
        wait(); wait()
        step("", function () {
            check("Mic page fits the smallest window", st.pageItem(3).width === win.minimumWidth - 76)
            win.width = 1920; win.height = 1080; win.page = 0
        })
        wait(); wait()
        step("", function () {
            check("large window works", root.width === 1920)
            check("a tall window keeps the side rail's full size", find("nav:6").height === 42)
            check("each page's name stands beside its drawing", [0, 1, 2, 3, 4, 5, 6, 7].every((n) => { const t = findIn(find("nav:" + n), "navname"); return t && t.visible && !t.truncated }))
            win.width = 1464; win.height = 840
        })
        wait()

        // The voice graph on the Mic page, with a pretend voice. Last of all,
        // as it takes the graph's level over for good.
        step("", function () { win.page = 3; st.pageItem(3).tab = 0; find("guide").level = 0.3 })
        for (var vg = 0; vg < 45; vg++) step("", (function (n) { return function () { find("guide").level = 0.45 + 0.35 * Math.abs(Math.sin(n / 4)) } })(vg))
        step("the voice graph", function () {
            var g = find("guide")
            check("the voice graph remembers the last seconds", shown(g) && g.past.length > 10, g.past.length)
            check("it shows the loudest moment", /-1[0-9]/.test(find("voicepeak").text), find("voicepeak").text)
            check("and says that's good", g.word === "good", g.word + " " + g.peak)
            check("the EQ shows where parts of a voice are", shown(findIn(find("voiceeq"), "eqzone")))
        })
        shot("midnight-voice-graph")
        step("", function () { var g = find("guide"); g.level = 1; check("too loud is said at once", g.word === "loud") })

        // Let the window finish starting before the first step.
        tick.start()
    }
}
