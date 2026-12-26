// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Closing Lantern Audio while the mic is muted: the mute stays in the
// computer's sound, with nothing left on screen that says so. So it asks
// first, and only closes once the mic really is on, if that was picked.
// (Not when logging out or shutting down: then the mic stays muted.)
import QtQuick
import QtQuick.Controls
import LanternAudio

Popup {
    id: p
    property bool really: true         // or only in the mixer
    property bool some: false          // only for voice chat
    property string step: "ask"        // ask, turning or failed
    // Unmute it, and whether it's on in the computer's sound by now.
    property var turnOn: () => {}
    property var isOn: () => SoundHub.mic_open_now()
    property int waited: 0
    property int seen: 0
    property int patience: 6000        // shorter in the self-test
    signal goOn()                      // close Lantern Audio now
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true; focus: true
    width: Math.min(Look.px(520), parent ? parent.width - 24 : 520)
    height: Math.min(col.height + 8 + 2 * padding, parent ? parent.height - 24 : 400)
    padding: Look.px(22)
    closePolicy: Popup.CloseOnEscape
    function begin() { if (visible) return; step = "ask"; open() }
    onOpened: on.forceActiveFocus(Qt.PopupFocusReason)
    function turn() { waited = 0; seen = 0; step = "turning"; no.forceActiveFocus(); turnOn() }
    Timer {
        interval: 200; repeat: true; running: p.visible && p.step === "turning"
        onTriggered: {
            p.waited += interval
            // (Twice in a row: the first look may be from just before.)
            p.seen = p.isOn() ? p.seen + 1 : 0
            if (p.seen >= 2) { p.close(); p.goOn() }
            else if (p.waited >= p.patience) { p.step = "failed"; on.forceActiveFocus() }
        }
    }
    Overlay.modal: Rectangle { color: Qt.alpha("#000000", 0.5) }
    background: Rectangle { radius: Look.px(18); color: Look.c.panel; border.width: 2; border.color: Look.c.accent }
    contentItem: Flickable {
        id: flick
        clip: true; contentWidth: width; contentHeight: col.height + 8; boundsBehavior: Flickable.StopAtBounds
        Column {
            id: col
            x: 4; y: 4; width: flick.width - 8; spacing: Look.px(16)
            EasyText {
                objectName: "micclose:title"
                width: parent.width; wrapMode: Text.WordWrap; size: 20; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text
                text: p.step === "failed" ? qsTr("Your mic didn't turn on") : p.step === "turning" ? qsTr("Turning your mic on…") : p.some ? qsTr("Your mic is muted in voice chat. Turn it back on before Lantern closes?") : qsTr("Your mic is muted. Turn it back on before Lantern closes?")
            }
            EasyText {
                objectName: "micclose:says"
                visible: text !== ""
                width: parent.width; wrapMode: Text.WordWrap; size: 15; color: p.step === "failed" ? Look.c.bad : Look.c.dim
                text: p.step === "failed" ? qsTr("Lantern couldn't turn it on, so it's still open. Look at the mic in your computer's own sound settings, or try again.")
                    : p.step === "ask" ? (p.really ? qsTr("If it stays muted, nobody hears you while Lantern is closed.") : p.some ? qsTr("If it stays muted, your friends in voice chat don't hear you while Lantern is closed.") : qsTr("If it stays muted, apps that use Lantern's mics don't hear you while Lantern is closed.")) : ""
            }
            Flow {
                width: parent.width; spacing: Look.px(10)
                EasyButton { id: on; objectName: "micclose:on"; visible: p.step !== "turning"; width: Math.min(implicitWidth, parent.width); height: Look.px(44); kind: "main"; icon: "mic"
                    text: p.step === "failed" ? qsTr("Try again") : qsTr("Turn it on and close"); onClicked: p.turn() }
                EasyButton { objectName: "micclose:muted"; visible: p.step !== "turning"; width: Math.min(implicitWidth, parent.width); height: Look.px(44); text: qsTr("Close, keep it muted"); onClicked: { p.close(); p.goOn() } }
                EasyButton { id: no; objectName: "micclose:no"; height: Look.px(44); kind: "ghost"; text: qsTr("Cancel"); onClicked: p.close() }
            }
        }
    }
}
