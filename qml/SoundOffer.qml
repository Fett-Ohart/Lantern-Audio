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

    Rectangle { anchors.fill: parent; color: Look.c.bg; opacity: 0.8 }
    MouseArea { anchors.fill: parent; hoverEnabled: true; onWheel: (e) => { e.accepted = true } }
    Rectangle {
        id: card
        objectName: "soundoffer:card"
        anchors.centerIn: parent
        width: Math.min(parent.width - 40, Look.px(540)); height: col.height + 56
        radius: Look.px(20); color: Look.c.panel; border.width: 2; border.color: Look.c.accent
        Accessible.role: Accessible.Dialog
        Accessible.name: title.text
        Accessible.description: words.text
        Column {
            id: col
            x: 28; y: 28; width: parent.width - 56; spacing: 14
            EasyIcon { visible: offer.height > Look.px(560); name: "lantern"; size: 48; EasyIcon { name: "flame"; size: 48; color: Look.c.accent } }
            EasyText {
                id: title; objectName: "soundoffer:title"
                width: parent.width; wrapMode: Text.WordWrap; size: 24; font.weight: Font.ExtraBold
                text: offer.stage === "ask" ? qsTr("Let Lantern look after your sound?")
                    : offer.stage === "adding" ? qsTr("Getting your sound ready…")
                    : offer.stage === "done" ? qsTr("Did you hear three notes?") : qsTr("That didn't work")
            }
            EasyText {
                id: words; objectName: "soundoffer:text"
                width: parent.width; wrapMode: Text.WordWrap; lineHeight: 1.15
                text: offer.stage === "ask" ? qsTr("Then every app gets its own volume here, and you decide what your friends or viewers hear. You keep listening on the same headphones, just as loud as before. Your sound stops for a second or two, and Lantern starts with your computer from then on.")
                    : offer.stage === "adding" ? qsTr("This can take up to half a minute, and your sound stops for a moment in between. Leave this open.")
                    : offer.stage === "done" ? qsTr("Then everything works, and your apps now play through Lantern. If you heard nothing, or it sounds wrong, put your sound back the way it was.")
                    : (SoundHub.problem !== "" ? SoundHub.problem : qsTr("The channels didn't show up in time.")) + " " + qsTr("You can put your sound back the way it was, and try again later in Settings.")
            }
            EasyText {
                visible: offer.stage === "ask"
                width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; size: 14
                text: qsTr("You can put it all back with one click in Settings, any time.")
            }
            Flow {
                visible: offer.stage !== "adding"
                width: parent.width; spacing: 10
                EasyButton { id: yesButton; objectName: "soundoffer:yes"; visible: offer.stage === "ask"; kind: "main"; height: Look.px(46); text: qsTr("Yes, set it up"); onClicked: offer.start() }
                EasyButton { objectName: "soundoffer:later"; visible: offer.stage === "ask"; height: Look.px(46); text: qsTr("Not now"); onClicked: offer.finished(false) }
                EasyButton { objectName: "soundoffer:heard"; visible: offer.stage === "done"; kind: "main"; height: Look.px(46); text: qsTr("Yes, I heard them"); onClicked: offer.finished(true) }
                EasyButton { objectName: "soundoffer:again"; visible: offer.stage === "done"; height: Look.px(46); text: qsTr("Play them again"); onClicked: SoundHub.test_sound(6) }
                EasyButton { objectName: "soundoffer:undo"; visible: offer.stage === "done" || offer.stage === "failed"; height: Look.px(46); text: qsTr("Put my sound back"); onClicked: offer.undo() }
            }
        }
    }
}
