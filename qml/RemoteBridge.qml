// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Does what a shortcut key or another program on this PC asks for (see
// src/remote.rs for the short list, already checked there). Nothing to see;
// Main.qml has one, and it works with the window hidden in the tray.
import QtQuick
import LanternAudio

Item {
    id: bridge
    property bool demo: false
    property var devices: []
    signal showWindow()
    visible: false

    // A channel by its name on the mixer (any capitals), or by number. The
    // name wins, so a channel someone named "2" is still that channel.
    function channel(which) {
        const want = String(which).toLowerCase()
        // "#0" is always the number, whatever the channels are called.
        if (/^#[0-9]$/.test(want)) return Number(want[1]) < MixState.chans.count ? Number(want[1]) : -1
        for (let i = 0; i < MixState.chans.count; i++) if (MixState.chans.get(i).name.toLowerCase() === want) return i
        const n = /^[0-9]$/.test(want) ? Number(want) : -1
        return n >= 0 && n < MixState.chans.count ? n : -1
    }
    function noChannel(which) { return "no There's no channel called " + which + "." }

    function mute(i, how, mix) {
        if (mix === "all") {
            const both = MixState.mutedIn(i, "you") && MixState.mutedIn(i, "stream")
            if (how === "toggle" || (how === "mute") !== both) MixState.pressMute(i, 0)
        }
        else if (how === "toggle" || (how === "mute") !== MixState.mutedIn(i, mix)) MixState.toggleMute(i, mix)
    }

    function status() {
        const chans = []
        for (let i = 0; i < MixState.chans.count; i++) {
            const c = MixState.chans.get(i)
            chans.push({ number: i, name: c.name, you: Math.round(c.you * 100), stream: Math.round(c.stream * 100),
                         youMuted: MixState.mutedIn(i, "you"), streamMuted: MixState.mutedIn(i, "stream") })
        }
        const mic = DeviceHub.real_mic_mute
        return JSON.stringify({ channels: chans, profile: DeviceHub.active_profile, micMuted: mic < 0 ? null : mic === 1, demo: bridge.demo })
    }

    // A key or a program can ask for a lot more volume at once, with nobody
    // watching a fader: louder in Your mix comes a little at a time, as a
    // profile's headphone volume does. Quieter is at once.
    property var rising: ({})
    function setYou(i, to) {
        const now = MixState.chans.get(i).you
        const goals = Object.assign({}, rising)
        delete goals[i]
        if (to > now + 0.05) { goals[i] = to; rising = goals; rise.start(); step(i, now + 0.05) }
        else { rising = goals; step(i, to) }
    }
    property var wrote: ({})
    function step(i, v) {
        // Main Out's own fader is how loud the person hears: it moves
        // alone, so a key for that never changes the stream.
        if (i === 0) MixState.setOneLevel(i, "you", v); else MixState.setLevel(i, "you", v)
        wrote[i] = MixState.chans.get(i).you
    }
    Timer {
        id: rise
        interval: 120; repeat: true
        onTriggered: {
            const goals = Object.assign({}, bridge.rising)
            for (const i in goals) {
                const now = MixState.chans.get(Number(i)).you
                // Moved by hand meanwhile: that wins.
                if (Math.abs(now - bridge.wrote[i]) > 0.001) { delete goals[i]; continue }
                bridge.step(Number(i), Math.min(goals[i], now + 0.05))
                if (now + 0.05 >= goals[i]) delete goals[i]
            }
            bridge.rising = goals
            if (Object.keys(goals).length === 0) stop()
        }
    }

    // Gives "ok", "ok <text>" or "no <why>".
    function act(text) {
        let a
        try { a = JSON.parse(text) } catch (e) { return "no That request couldn't be read." }
        if (a.do === "show") { bridge.showWindow(); return "ok" }
        if (a.do === "status") return "ok " + status()
        if (a.do === "mic") {
            const now = DeviceHub.mute_mics(a.how === "toggle" ? -1 : a.how === "mute" ? 1 : 0)
            // The mute is made in PipeWire: while that doesn't answer, it's
            // remembered and done as soon as it does.
            if (now >= 0 && SoundHub.state === "missing" && bridge.devices.some((d) => !d.demo && (d.kind === "mic" || d.kind === "studio")))
                return "no PipeWire isn't answering yet. The mic will be " + (now === 1 ? "muted" : "unmuted") + " as soon as it does."
            return now < 0 ? "no There's no Beacn mic to mute right now." : now === 1 ? "ok Muted" : "ok Unmuted"
        }
        if (a.do === "swap") return MixState.swapListening(bridge.demo) ? "ok" : "no There's no second listening device to swap to."
        if (a.do === "profile") {
            if (JSON.parse(DeviceHub.profiles_json || "[]").indexOf(a.name) < 0) return "no There's no profile called " + a.name + "."
            if (DeviceHub.active_profile === a.name) return "ok"
            return DeviceHub.switch_profile(a.name) ? "ok" : "no That profile couldn't be switched to right now."
        }
        const i = channel(a.channel)
        if (i < 0) return noChannel(a.channel)
        if (a.do === "mute") { mute(i, a.how, a.mix); return "ok" }
        if (a.do === "volume") {
            const c = MixState.chans.get(i)
            // A second press while it's still rising adds to where it's going.
            const now = a.mix === "you" && rising[i] !== undefined ? rising[i] : c[a.mix]
            const to = MixState.clamp(Math.round(a.by ? now * 100 + a.value : a.value) / 100)
            // The stream's fader moves alone, linked or not: what the
            // stream hears must never make the person's own ears jump.
            if (a.mix === "you") setYou(i, to); else MixState.setOneLevel(i, "stream", to)
            return "ok " + Math.round(to * 100)
        }
        return "no Lantern Audio doesn't know that."
    }
}
