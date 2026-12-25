// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The first time the app opens: "Let Lantern look after your sound?" Yes adds
// the channels, restarts the computer's sound, makes the System channel the
// usual output and plays a test sound. Everything stays as loud and on the
// same headphones as it was, and one button puts it all back.
import QtQuick
import LanternAudio

Item {
    id: offer
    objectName: "soundoffer"
    readonly property var t: Theme.c
    // "ask", "adding" (being added), "done", or "failed"
    property string stage: "ask"
    signal yes()                        // start with the computer too
    signal finished(bool on)
    readonly property string state_: SoundHub.state
    onState_Changed: Qt.callLater(offer.look)
    onVisibleChanged: if (visible) { stage = "ask"; yesButton.forceActiveFocus() }
    function start() {
        stage = "adding"
        if (!SoundHub.set_enabled_by_user(true)) { stage = "failed"; return }
        offer.yes()
        SoundHub.restart_sound()
        patience.restart()
    }
    function look() {
        if (stage !== "adding") return
        if (SoundHub.state === "on") {
            patience.stop()
            SoundHub.set_default_outputs_by_user(true)
            stage = "done"
            chime.restart()
        } else if (!SoundHub.enabled) { patience.stop(); stage = "failed" }
    }
    function undo() { SoundHub.put_back(); offer.finished(false) }
    // (The apps are on the new output a moment after it's there.)
    Timer { id: chime; interval: 1200; onTriggered: SoundHub.test_sound(6) }
    Timer { id: patience; interval: 40000; onTriggered: if (offer.stage === "adding") offer.stage = "failed" }

    Rectangle { anchors.fill: parent; color: offer.t.bg; opacity: 0.8 }
    MouseArea { anchors.fill: parent; hoverEnabled: true; onWheel: (e) => { e.accepted = true } }
    Rectangle {
        id: card
        anchors.centerIn: parent
        width: Math.min(parent.width - 40, 520); height: col.height + 56
        radius: Math.min(offer.t.radius + 4, 20); color: offer.t.popup; border.color: offer.t.accent
        Accessible.role: Accessible.Dialog
        Accessible.name: title.text
        Accessible.description: words.text
        Column {
            id: col
            x: 28; y: 28; width: parent.width - 56; spacing: 14
            Icon { name: "lantern"; width: 44; height: 44; color: offer.t.accent }
            Txt {
                id: title; objectName: "soundoffer:title"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 22; font.weight: Font.Bold
                text: offer.stage === "ask" ? qsTr("Let Lantern look after your sound?")
                    : offer.stage === "adding" ? qsTr("Getting your sound ready…")
                    : offer.stage === "done" ? qsTr("Did you hear three notes?") : qsTr("That didn't work")
            }
            Txt {
                id: words; objectName: "soundoffer:text"
                width: parent.width; wrapMode: Text.WordWrap; color: offer.t.dim; lineHeight: 1.15
                text: offer.stage === "ask" ? qsTr("Then every app gets its own volume here, and you decide what your friends or viewers hear. You keep listening on the same headphones, just as loud as before. Your sound stops for a second or two, and Lantern starts with your computer from then on.")
                    : offer.stage === "adding" ? qsTr("Your sound stops for a second or two. Leave this open.")
                    : offer.stage === "done" ? qsTr("Then everything works, and your apps now play through Lantern. If you heard nothing, or it sounds wrong, put your sound back the way it was.")
                    : (SoundHub.problem !== "" ? SoundHub.problem : qsTr("The channels didn't show up in time.")) + " " + qsTr("You can put your sound back the way it was, and try again later in Settings.")
            }
            Txt {
                visible: offer.stage === "ask"
                width: parent.width; wrapMode: Text.WordWrap; color: offer.t.faint; font.pixelSize: 12
                text: qsTr("You can put it all back with one click in Settings, any time.")
            }
            Flow {
                visible: offer.stage !== "adding"
                width: parent.width; spacing: 10
                PillButton { id: yesButton; objectName: "soundoffer:yes"; visible: offer.stage === "ask"; primary: true; height: 44; text: qsTr("Yes, set it up"); onClicked: offer.start() }
                PillButton { objectName: "soundoffer:later"; visible: offer.stage === "ask"; height: 44; text: qsTr("Not now"); onClicked: offer.finished(false) }
                PillButton { objectName: "soundoffer:heard"; visible: offer.stage === "done"; primary: true; height: 44; text: qsTr("Yes, I heard them"); onClicked: offer.finished(true) }
                PillButton { objectName: "soundoffer:again"; visible: offer.stage === "done"; height: 44; text: qsTr("Play them again"); onClicked: SoundHub.test_sound(6) }
                PillButton { objectName: "soundoffer:undo"; visible: offer.stage === "done" || offer.stage === "failed"; height: 44; text: qsTr("Put my sound back"); onClicked: offer.undo() }
            }
        }
    }
}
