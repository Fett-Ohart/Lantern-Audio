// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Hear yourself" on the Mic page: record a few seconds of the mic, then
// hear it on this computer's sound, or wherever it's picked to play. The work is in src/mic_test_hub.rs.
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
    Timer { interval: 50; repeat: true; running: mt.active && (mt.recording || mt.playing); onTriggered: { if (mt.playing) mt.level(); MicTest.tick() } }

    // Where it plays: this computer's sound, unless another output is picked.
    readonly property var outputs: {
        try { const a = JSON.parse(SoundHub.outputs_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    property string picked: ""         // a node name, or "" for the computer's sound
    readonly property bool pickedThere: picked !== "" && outputs.some(o => o.name === picked)
    // (The list is read too, so this follows a device that comes or goes.)
    readonly property string computerOn: ({ o: SoundHub.outputs_json, l: SoundHub.listen_on, s: MicTest.state, v: SoundHub.heard_on() }).v
    readonly property string output: pickedThere ? picked : computerOn
    readonly property string outputName: { const o = outputs.find(o => o.name === output); return o ? o.label : "" }
    onPickedChanged: MicTest.play_on(output)

    // A recording is never played louder than the listening volume there.
    function level() { MicTest.listening_level(SoundHub.level_on(output)); MicTest.mixer_level(through ? MixState.micOut : 1) }
    // The Mixer's Mic slider is part of what others hear, so it's in it too.
    // (Another mic than the Mixer's own doesn't go through it.)
    readonly property bool through: DeviceHub.current_id.indexOf("demo:") === 0 || ({ o: SoundHub.mic_from, m: SoundHub.mics_json, v: MixState.micThrough(SoundHub.beacn_mic(DeviceHub.current_serial())) }).v
    Connections { target: MixState; enabled: mt.active && mt.playing; function onMicOutChanged() { mt.level() } }
    function play(which) { mt.level(); MicTest.play_on(mt.output); MicTest.play(which) }
    function record() { mt.level(); gainAt = gainNow; MicTest.record(SoundHub.mic_sound(SoundHub.beacn_mic(DeviceHub.current_serial())), mt.output, DeviceHub.current_id.indexOf("demo:") === 0) }

    Flow {
        width: parent.width; spacing: 8
        PillButton {
            objectName: "mictest:record"
            primary: !mt.playing; enabled: mt.recording || !mt.muted
            text: mt.recording ? qsTr("Stop and listen") : MicTest.takes > 0 ? qsTr("Record again") : qsTr("Record")
            onClicked: mt.recording ? MicTest.stop() : mt.record()
        }
        PillButton {
            objectName: "mictest:new"
            visible: MicTest.takes > 0; enabled: !mt.recording
            readonly property bool on: mt.playing && MicTest.playing === 0
            text: on ? qsTr("Stop") : qsTr("Play")
            onClicked: on ? MicTest.stop() : mt.play(0)
        }
        PillButton {
            objectName: "mictest:old"
            visible: MicTest.takes > 1; enabled: !mt.recording
            readonly property bool on: mt.playing && MicTest.playing === 1
            text: on ? qsTr("Stop") : qsTr("Play the one before")
            onClicked: on ? MicTest.stop() : mt.play(1)
        }
    }
    Row {
        id: playOn
        width: parent.width; spacing: 8
        Txt { id: onWord; text: qsTr("Play it on"); anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 12; color: mt.t.dim }
        Drop {
            objectName: "mictest:output"
            width: Math.min(240, playOn.width - onWord.width - 8); enabled: !mt.recording
            model: [qsTr("This computer's sound")].concat(mt.outputs.map(o => o.label))
            function shownIndex() { return model !== undefined && mt.pickedThere ? 1 + mt.outputs.findIndex(o => o.name === mt.picked) : 0 }
            currentIndex: shownIndex()
            onActivated: (i) => { mt.picked = i > 0 && i <= mt.outputs.length ? mt.outputs[i - 1].name : ""; currentIndex = Qt.binding(shownIndex) }
        }
    }
    Rectangle {
        width: parent.width; height: 4; radius: 2; color: mt.t.panel2
        Rectangle { width: parent.width * MicTest.filled; height: 4; radius: 2; color: mt.t.accent }
    }
    FxSlider {
        objectName: "mictest:slider"
        visible: mt.through
        label: qsTr("Mic slider"); labelWidth: 80
        trackWidth: Math.max(60, Math.min(170, mt.width - labelWidth - 56)); width: mt.width
        from: 0; to: 1; step: 0.01; value: MixState.micOut
        shows: Math.round(MixState.micOut * 100) + "%"
        dim: MixState.micOutMuted
        onMoved: (v) => MixState.setLevel(1, "stream", v)
    }
    // The setup helper: the gain that suits what was just recorded. Up goes
    // 3 dB at a time, as the mic may be heard in the headphones.
    readonly property var gain: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec("mic.gain")) }).v
    readonly property real gainNow: ({ r: DeviceHub.revision, v: DeviceHub.value("mic.gain") }).v
    readonly property real gainNext: Math.max(gain.min, Math.min(gain.max, gainAt + MicTest.suggest))
    property real gainAt: 0             // what it was for the newest recording
    property bool mine: true            // the recording is this page's mic
    property real goal: NaN
    Timer {
        id: easing
        interval: 120; repeat: true; triggeredOnStart: true
        onTriggered: {
            const next = Math.min(mt.goal, mt.gainNow + 3)
            if (isNaN(mt.goal) || !DeviceHub.set_value("mic.gain", next) || next >= mt.goal) { mt.goal = NaN; stop() }
        }
    }
    onGainChanged: { goal = NaN; easing.stop() }
    function setGain() {
        const to = gainNext
        MicTest.stop()
        MicTest.suggest = 0
        gainAt = to
        if (to > gainNow) { goal = to; easing.start() } else DeviceHub.set_value("mic.gain", to)
    }
    PillButton {
        objectName: "mictest:gain"
        visible: mt.mine && !mt.recording && MicTest.takes > 0 && mt.gainNext !== mt.gainNow
        text: qsTr("Set input gain to %1 dB for me").arg(mt.gainNext)
        onClicked: mt.setGain()
    }
    // Three lines are always kept, so the page doesn't move as this changes.
    Txt {
        objectName: "mictest:note"
        width: parent.width; height: 50; wrapMode: Text.WordWrap; font.pixelSize: 12
        color: MicTest.problem !== "" ? mt.t.danger : mt.t.dim
        text: MicTest.problem !== "" ? MicTest.problem
            : mt.recording && MicTest.filled === 0 ? qsTr("Waiting for your mic. Talk once the bar starts to fill.")
            : mt.recording ? qsTr("Recording. Talk the way you normally would, for up to 10 seconds.")
            : mt.muted ? qsTr("Your mic is muted. Unmute it to record.")
            : mt.playing && mt.through && MixState.micOut < 0.15 ? qsTr("The Mic slider is almost all the way down, so there's hardly anything to hear. Move it up.")
            : MicTest.takes > 0 && MicTest.suggest !== 0 && mt.gainNow !== mt.gainAt ? qsTr("You've changed the gain since. Record again to check.")
            : MicTest.suggest > 0 && mt.gainAt >= mt.gain.max && MicTest.level !== "silent" ? qsTr("You're a bit quiet, and the gain is already at its most. Sit closer to the mic, then record again.")
            : MicTest.takes === 0 ? (mt.outputName !== "" ? qsTr("Talk normally for 10 seconds. It then plays on %1, and suggests your input gain.").arg(mt.outputName) : qsTr("Talk normally for 10 seconds. Lantern Audio then plays it back and suggests your input gain."))
            : MicTest.suggest > 0 && MicTest.level !== "silent" ? qsTr("You're a bit quiet. Turn the gain up, then record again to check.")
            : MicTest.level === "loud" && !mt.playing ? qsTr("That's too loud in places. Turn the gain down and record again, or press Play to hear it.")
            : MicTest.suggest < 0 ? qsTr("You're a bit loud. Turn the gain down, then record again to check.")
            : MicTest.level === "silent" ? qsTr("That one is silent. Check that nothing else has muted your mic.")
            : MicTest.level === "quiet" ? qsTr("That's very quiet. Try more input gain, or sit closer to the mic.")
            : MicTest.level === "loud" ? qsTr("That's too loud in places, which can sound harsh. Try less input gain.")
            : mt.playing && mt.through && MixState.micOutMuted ? qsTr("Your mic is muted on the Mixer, so other people don't hear it now. You still hear your recording here.")
            : mt.playing ? (mt.outputName !== "" ? qsTr("Playing on %1, over and over.").arg(mt.outputName) : qsTr("Playing, over and over.")) : qsTr("That's a good level.")
    }
}
