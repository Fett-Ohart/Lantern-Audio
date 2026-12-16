// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mixer's channels and routing, shared by the Mixer, Channel and Routing
// pages so a change on one shows on the others at once.
//
// For the foundation this is pretend data. Later it is filled from PipeWire,
// and the pages stay the same.
pragma Singleton
import QtQuick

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
    function toggleMute(i, which) {
        var k = which === "you" ? "youMuted" : "streamMuted"
        chans.setProperty(i, k, !chans.get(i)[k])
    }
    function setLinked(i, on) { chans.setProperty(i, "linked", on) }
    function rename(i, name) {
        name = String(name).trim()
        if (name.length > 0 && name.length <= 24) chans.setProperty(i, "name", name)
        return chans.get(i).name
    }
    function routed(r, ch) { return ch >= 1 && routes.get(r).on.charAt(ch - 1) === "1" }
    function setRouted(r, ch, on) {
        if (ch < 1) return
        var s = routes.get(r).on
        routes.setProperty(r, "on", s.substring(0, ch - 1) + (on ? "1" : "0") + s.substring(ch))
    }
}
