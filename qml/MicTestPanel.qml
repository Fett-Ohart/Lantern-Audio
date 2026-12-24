// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Hear yourself" on the Mic page: record a few seconds of the mic, then
// hear it in the Beacn headphones. The work is in src/mic_test_hub.rs.
import QtQuick
import LanternAudio

Column {
    id: mt
    // Off screen, or another device picked: stop, and wipe the recordings.
    property bool active: false
    readonly property var t: Theme.c
    readonly property bool recording: MicTest.state === "recording"
    readonly property bool playing: MicTest.state === "playing"
    readonly property bool muted: ({ r: DeviceHub.revision, v: DeviceHub.value("mic.mute") === 1 }).v
    spacing: 10

    onActiveChanged: if (!active) MicTest.forget()
    Component.onDestruction: MicTest.forget()
    Connections { target: DeviceHub; function onCurrent_idChanged() { MicTest.forget() } }
    Connections { target: Qt.application; function onAboutToQuit() { MicTest.forget() } }
    Timer { interval: 50; repeat: true; running: mt.recording || mt.playing; onTriggered: { if (mt.playing) mt.level(); MicTest.tick() } }

    // A recording is never played louder than Main Out's listening volume.
    // (Main Out's level on the Beacn's own headphones, where it plays.)
    function level() {
        var l = SoundHub.level_on_beacn(DeviceHub.current_serial())
        MicTest.listening_level(l >= 0 ? l : MixState.chans.get(0).you)
    }
    function play(which) { mt.level(); MicTest.play(which) }
    function record() { mt.level(); MicTest.record(SoundHub.beacn_mic(DeviceHub.current_serial()), SoundHub.beacn_output(DeviceHub.current_serial()), DeviceHub.current_id.indexOf("demo:") === 0) }

    Row {
        spacing: 8
        PillButton {
            objectName: "mictest:record"
            primary: !mt.playing; enabled: mt.recording || !mt.muted
            text: mt.recording ? "Stop and listen" : MicTest.takes > 0 ? "Record again" : "Record"
            onClicked: mt.recording ? MicTest.stop() : mt.record()
        }
        PillButton {
            objectName: "mictest:new"
            visible: MicTest.takes > 0; enabled: !mt.recording
            readonly property bool on: mt.playing && MicTest.playing === 0
            text: on ? "Stop" : "Play"
            onClicked: on ? MicTest.stop() : mt.play(0)
        }
        PillButton {
            objectName: "mictest:old"
            visible: MicTest.takes > 1; enabled: !mt.recording
            readonly property bool on: mt.playing && MicTest.playing === 1
            text: on ? "Stop" : "Play the one before"
            onClicked: on ? MicTest.stop() : mt.play(1)
        }
    }
    Rectangle {
        width: parent.width; height: 4; radius: 2; color: mt.t.panel2
        Rectangle { width: parent.width * MicTest.filled; height: 4; radius: 2; color: mt.t.accent }
    }
    // Two lines are always kept, so the page doesn't move as this changes.
    Txt {
        objectName: "mictest:note"
        width: parent.width; height: 34; wrapMode: Text.WordWrap; font.pixelSize: 12
        color: MicTest.problem !== "" ? mt.t.danger : mt.t.dim
        text: MicTest.problem !== "" ? MicTest.problem
            : mt.recording && MicTest.filled === 0 ? "Waiting for your mic. Talk once the bar starts to fill."
            : mt.recording ? "Recording. Talk the way you normally would, for up to 10 seconds."
            : mt.muted ? "Your mic is muted. Unmute it to record."
            : MicTest.takes === 0 ? "Say something and hear how you sound to others."
            : MicTest.level === "silent" ? "That one is silent. Check that nothing else has muted your mic."
            : MicTest.level === "quiet" ? "That's very quiet. Try more input gain, or sit closer to the mic."
            : MicTest.level === "loud" && !mt.playing ? "That's too loud in places, which can sound harsh. Try less input gain and record again, or press Play to hear it."
            : MicTest.level === "loud" ? "That's too loud in places, which can sound harsh. Try less input gain."
            : mt.playing ? "Playing in your Beacn headphones, over and over." : "That's a good level."
    }
}
