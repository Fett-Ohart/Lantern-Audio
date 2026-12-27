// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Joins the mixer (MixState) to a plugged-in Mix or Mix Create (MixDeck):
// the mixer goes to its screen and lights, and its knobs and buttons come
// back to the mixer. Nothing to see here; Main.qml has one, and it works
// with the window hidden in the tray too.
import QtQuick
import LanternAudio

Item {
    id: bridge
    property bool demo: false
    property bool windowMeters: false
    property var windowLevels: []
    visible: false

    readonly property bool active: DeviceHub.mixes_json !== "[]"
    readonly property var t: Theme.c
    // Where Your mix plays, by its name for people.
    readonly property string listening: {
        if (demo) return MixState.demoListen === 0 ? qsTr("Desk headset") : qsTr("Speakers")
        try {
            var here = JSON.parse(SoundHub.outputs_json).find((o) => o.name === SoundHub.listen_on)
            return here ? String(here.label) : ""
        } catch (e) { return "" }
    }
    readonly property string note: demo || SoundHub.state === "on" ? ""
        : SoundHub.state === "starting" || SoundHub.state === "restarting" ? qsTr("Starting the sound…")
        : qsTr("Turn on sound devices in Lantern Audio's Settings")

    // The mic's own mute shows on its column too. A button that mutes it for
    // everyone or for the stream takes it off; one for a single part (my own
    // ears, chat, recordings) never opens the mic for the others.
    readonly property bool micMuted: !demo && DeviceHub.real_mic_mute === 1
    onMicMutedChanged: later()
    // The mixer as the device shows it (src/mix_surface.rs reads this).
    function mixer() {
        var chans = []
        for (var i = 0; i < MixState.chans.count; i++) {
            var c = MixState.chans.get(i)
            chans.push({ name: c.name, color: String(t.chan[c.colorSlot % t.chan.length]), you: c.you, stream: c.stream,
                         youMuted: c.youMuted, streamMuted: c.streamMuted, quiet: i === 1 && micMuted ? "1" + MixState.quiet[i].substring(1) : MixState.quiet[i], knob: c.knob, press: c.press, locked: MixState.deckLock[i] })
        }
        return { chans: chans, deck: MixState.knobs, listening: listening, note: note,
                 pal: { bg: t.bg, panel: t.panel, border: t.border, text: t.text, dim: t.dim, faint: t.faint, accent: t.accent, accent2: t.accent2,
                        onAccent: t.onAccent, mute: t.mute, track: t.track, meterLo: t.meterLo, meterHi: t.meterHi, font: t.font, radius: Theme.radius } }
    }
    // Once per turn of the event loop, however many things changed.
    function push() { if (active) MixDeck.set_mixer(JSON.stringify(mixer())) }
    function later() { if (active) Qt.callLater(push) }
    onListeningChanged: later()
    onNoteChanged: later()
    onTChanged: later()
    Connections { target: MixState.chans; function onDataChanged() { bridge.later() } }
    Connections {
        target: MixState
        function onQuietChanged() { bridge.later() }
        function onKnobsChanged() { bridge.later() }
        function onDeckLockChanged() { bridge.later() }
    }
    // The mixer first, so a device just plugged in is drawn once, not twice.
    function devices() { push(); MixDeck.set_devices(DeviceHub.mixes_json) }
    Component.onCompleted: devices()
    Connections { target: DeviceHub; function onMixes_jsonChanged() { bridge.devices() } }

    // ---- Knobs and buttons ----------------------------------------------
    function act(text) {
        var acts = JSON.parse(text)
        for (var n = 0; n < acts.length; n++) {
            var a = acts[n]
            if (a.do === "level") {
                var which = a.stream ? "stream" : "you"
                MixState.setLevel(a.chan, which, Math.round(MixState.chans.get(a.chan)[which] * 100 + a.by) / 100)
            }
            else if (a.do === "mute") {
                if (a.chan === 1 && micMuted && a.what < 2) { if (DeviceHub.mute_mics(0) !== 0 || !MixState.mutedIn(1, "stream")) continue }
                MixState.pressMute(a.chan, a.what)
            }
            else if (a.do === "swap") MixState.swapListening(bridge.demo)
        }
        if (acts.length > 0) push()
    }
    function input(id, turn, index, value) { act(MixDeck.input(id, turn, index, value)) }
    Connections {
        target: DeviceHub
        function onMix_input(id, turn, index, value) { bridge.input(id, turn, index, value) }
    }
    Timer { interval: 40; repeat: true; running: MixDeck.holding; onTriggered: bridge.act(MixDeck.tick()) }

    // Which page the screen says it is goes again by itself.
    Timer { interval: 200; repeat: true; running: MixDeck.saying; onTriggered: bridge.act(MixDeck.tick()) }
    // The little scene a device greets you with (src/mix_greeting.rs).
    Timer { interval: 50; repeat: true; running: MixDeck.greeting; onTriggered: bridge.act(MixDeck.tick()) }

    // ---- Level meters ---------------------------------------------------
    // Ten times a second is plenty for a small screen. While a page of the
    // window shows meters its own levels are used, so both read alike.
    readonly property bool metering: active && MixDeck.wants_levels && !demo && SoundHub.state === "on"
    onMeteringChanged: {
        SoundHub.set_mix_metering(metering)
        if (!metering) MixDeck.set_levels("[]")
    }
    property var held: []
    property real clock: 0
    // Demo mode's made-up levels don't stay behind on a real device's screen.
    onDemoChanged: { held = []; MixDeck.set_levels("[]") }
    Timer {
        interval: 100; repeat: true; running: bridge.metering || (bridge.demo && bridge.active && MixDeck.wants_levels)
        onTriggered: {
            var out = [], i
            if (bridge.demo) {
                // The same made-up levels as the mixer page's.
                bridge.clock += 0.1
                for (i = 0; i < MixState.chans.count; i++)
                    out.push(MixState.chans.get(i).activity * (0.55 + 0.45 * (0.5 + 0.25 * Math.sin(bridge.clock * (2.1 + i * 0.7)) + 0.25 * Math.sin(bridge.clock * (5.3 + i * 1.3) + i))))
            }
            else if (bridge.windowMeters) out = bridge.windowLevels.slice(0, 9)
            else {
                var got
                try { got = JSON.parse(SoundHub.levels()) } catch (e) { got = [] }
                for (i = 0; i < 9; i++) out.push(Math.max(0, Number(got[i]) || 0, (bridge.held[i] || 0) - 0.08))
            }
            bridge.held = out
            MixDeck.set_levels(JSON.stringify(out))
        }
    }
}
