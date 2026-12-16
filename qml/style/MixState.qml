// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mixer's channels and routing, shared by the Mixer, Channel and Routing
// pages so a change on one shows on the others at once.
//
// The names, routing, faders, mutes, colours, fader links and knob and
// press choices are saved (sound.json); the sound ones, when
// sound devices are on in Settings, drive PipeWire through SoundHub. The
// meters' "activity" and the demo apps are pretend data for demo mode.
pragma Singleton
import QtQuick
import LanternAudio

QtObject {
    id: mix

    // The channel the Channel page is showing.
    property int selected: 1

    property ListModel chans: ListModel {
        ListElement { name: "Main Out"; you: 0.72; stream: 0.80; youMuted: false; streamMuted: false; linked: true; main: true; colorSlot: 0; knob: 0; press: 0; activity: 0.8 }
        ListElement { name: "Mic"; you: 0.82; stream: 0.82; youMuted: true; streamMuted: false; linked: true; main: false; colorSlot: 1; knob: 0; press: 0; activity: 0.35 }
        ListElement { name: "Chat"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 2; knob: 0; press: 0; activity: 0 }
        ListElement { name: "Music"; you: 0.66; stream: 0.66; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 3; knob: 1; press: 0; activity: 0.7 }
        ListElement { name: "Browser"; you: 0.40; stream: 0.40; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 4; knob: 0; press: 0; activity: 0.5 }
        ListElement { name: "Game"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 5; knob: 0; press: 1; activity: 0.75 }
        ListElement { name: "System"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 6; knob: 0; press: 0; activity: 0.15 }
        ListElement { name: "Extra 1"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 7; knob: 0; press: 0; activity: 0 }
        ListElement { name: "Extra 2"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 8; knob: 0; press: 0; activity: 0 }
    }

    // Apps sending sound to each channel (pretend ones in demo mode).
    property var demoApps: [["Desk headset", "Speakers"], ["Lantern mic", "Webcam mic"], ["Voice chat"], ["Music player"], ["Web browser"], ["Steam game"], ["Notifications"], [], []]
    property var noApps: [[], [], [], [], [], [], [], [], []]

    // Real apps playing sound, from SoundHub: [{id, name, channel}].
    readonly property var liveApps: {
        try { var a = JSON.parse(SoundHub.apps_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    // The real apps' names, per channel (none when sound devices are off).
    readonly property var liveAppNames: {
        var out = [[], [], [], [], [], [], [], [], []]
        for (var i = 0; i < liveApps.length; i++) {
            var a = liveApps[i]
            if (a.channel >= 2 && a.channel <= 8) out[a.channel].push(String(a.name))
        }
        return out
    }
    function appsShown(demo) { return demo ? demoApps : liveAppNames }

    readonly property var knobChoices: ["Knob: mute all", "Knob: mute stream", "Knob: mute yours"]
    readonly property var pressChoices: ["Press: mute stream", "Press: mute all", "Press: mute yours"]
    readonly property var mainKnob: ["Stream mix", "Recording 2", "Recording 3"]
    readonly property var mainPress: ["Your mix", "Stream mix"]

    // Mixes the channels can be sent to, and which channels go to each.
    // One letter per channel after Main Out: 1 = sent, 0 = not.
    property ListModel routes: ListModel {
        ListElement { name: "Your mix"; about: "What you hear"; on: "01111111" }
        ListElement { name: "Stream mix"; about: "What your audience hears"; on: "11111111" }
        ListElement { name: "Voice chat mic"; about: "What voice chat apps hear from you"; on: "10000000" }
        ListElement { name: "Recording 2"; about: "Extra track for recordings"; on: "11011100" }
        ListElement { name: "Recording 3"; about: "Extra track for recordings"; on: "00010000" }
    }

    // Which mixes Lantern Link sends to the paired PC, one letter per mix
    // above: 1 = sent. The Stream mix by default.
    property string linkSends: "01000"
    function linkSent(r) { return linkSends.charAt(r) === "1" }
    function setLinkSent(r, on) { linkSends = linkSends.substring(0, r) + (on ? "1" : "0") + linkSends.substring(r + 1) }

    function clamp(v) { return Math.max(0, Math.min(1, v)) }

    // Move one of a channel's two faders. When linked, the other one moves by
    // the same amount, as on the hardware.
    function setLevel(i, which, v) {
        var c = chans.get(i)
        v = clamp(v)
        var other = which === "you" ? "stream" : "you"
        if (c.linked) chans.setProperty(i, other, clamp(c[other] + v - c[which]))
        chans.setProperty(i, which, v)
    }
    // Move just one fader, whether or not the channel is linked (the
    // Listening volume: only how loud you hear, never the Stream mix).
    function setOneLevel(i, which, v) { chans.setProperty(i, which, clamp(v)) }
    function toggleMute(i, which) {
        var k = which === "you" ? "youMuted" : "streamMuted"
        chans.setProperty(i, k, !chans.get(i)[k])
    }
    function setLinked(i, on) { chans.setProperty(i, "linked", on) }
    function rename(i, name) {
        // Zero-width and text-direction characters are taken out (as
        // SoundHub does), and half an emoji left by the length limit.
        name = String(name).replace(/[\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff\u061c\ufffd]/g, "").replace(/[\ud800-\udbff]$/, "").trim()
        if (name.length > 0 && name.length <= 24 && !/[\u0000-\u001f\u007f-\u009f]/.test(name)) chans.setProperty(i, "name", name)
        return chans.get(i).name
    }
    function routed(r, ch) { return ch >= 1 && routes.get(r).on.charAt(ch - 1) === "1" }
    function setRouted(r, ch, on) {
        if (ch < 1) return
        var s = routes.get(r).on
        routes.setProperty(r, "on", s.substring(0, ch - 1) + (on ? "1" : "0") + s.substring(ch))
    }

    // What SoundHub keeps: the same keys as sound.json's "mixer".
    function snapshot() {
        var o = { names: [], you: [], stream: [], youMuted: [], streamMuted: [], routes: [], colors: [], linked: [], knob: [], press: [] }
        for (var i = 0; i < chans.count; i++) {
            var c = chans.get(i)
            o.names.push(c.name); o.you.push(c.you); o.stream.push(c.stream)
            o.youMuted.push(c.youMuted); o.streamMuted.push(c.streamMuted)
            o.colors.push(c.colorSlot); o.linked.push(c.linked); o.knob.push(c.knob); o.press.push(c.press)
        }
        for (var r = 0; r < routes.count; r++) o.routes.push(routes.get(r).on)
        return o
    }
    // Put back what was saved. SoundHub has already checked every value.
    function load(text) {
        var o
        try { o = JSON.parse(text) } catch (e) { return }
        if (!o) return
        for (var i = 0; i < chans.count; i++) {
            if (o.names && typeof o.names[i] === "string") chans.setProperty(i, "name", o.names[i])
            if (o.you && typeof o.you[i] === "number") chans.setProperty(i, "you", o.you[i])
            if (o.stream && typeof o.stream[i] === "number") chans.setProperty(i, "stream", o.stream[i])
            if (o.youMuted && typeof o.youMuted[i] === "boolean") chans.setProperty(i, "youMuted", o.youMuted[i])
            if (o.streamMuted && typeof o.streamMuted[i] === "boolean") chans.setProperty(i, "streamMuted", o.streamMuted[i])
            if (o.colors && typeof o.colors[i] === "number") chans.setProperty(i, "colorSlot", o.colors[i])
            if (o.linked && typeof o.linked[i] === "boolean") chans.setProperty(i, "linked", o.linked[i])
            if (o.knob && typeof o.knob[i] === "number") chans.setProperty(i, "knob", o.knob[i])
            if (o.press && typeof o.press[i] === "number") chans.setProperty(i, "press", o.press[i])
        }
        for (var r = 0; r < routes.count; r++)
            if (o.routes && typeof o.routes[r] === "string") routes.setProperty(r, "on", o.routes[r])
    }

    // Send changes to SoundHub a moment after the last one, so dragging a
    // fader doesn't flood PipeWire.
    property bool ready: false
    property Timer sender: Timer { interval: 150; onTriggered: SoundHub.update_mixer(JSON.stringify(mix.snapshot())) }
    function changed() { if (ready) sender.restart() }
    property Connections chanWatch: Connections { target: mix.chans; function onDataChanged() { mix.changed() } }
    property Connections routeWatch: Connections { target: mix.routes; function onDataChanged() { mix.changed() } }
    // "Mute the mic" on a real Mic or Studio: the device has no mute of its
    // own, so SoundHub mutes the Beacn mic in PipeWire. It follows
    // DeviceHub.real_mic_mute, which covers every real Mic and Studio
    // plugged in whichever device the pages show (by hand, by a profile,
    // or when a device is read after being plugged in). -1 means none is
    // plugged in, and then SoundHub keeps the last saved choice.
    // Pretend devices only show it.
    function pushMicMute() {
        var m = DeviceHub.real_mic_mute
        if (m < 0) return
        SoundHub.set_mic_muted(m === 1)
    }
    property Connections muteWatch: Connections {
        target: DeviceHub
        function onReal_mic_muteChanged() { mix.pushMicMute() }
    }
    Component.onCompleted: { load(SoundHub.mixer_json); ready = true; sender.restart(); pushMicMute() }
}
