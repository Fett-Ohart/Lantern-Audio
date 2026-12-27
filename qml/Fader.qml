// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One channel fader: a slot that lights up, a draggable cap and the
// mute button under it. Drag, click the track, or scroll to change it.
import QtQuick
import LanternAudio

Item {
    id: f
    property real value: 0.5
    property real level: 0
    property string icon: "you"
    property bool muted: false
    property string label: ""
    // Yours and the stream's have a colour and a word each, the same everywhere.
    readonly property color ink: icon === "you" ? t.accent : t.accent2
    readonly property string caption: icon === "you" ? qsTr("You") : qsTr("Stream")
    property string buttonTip: ""      // what the button does, and is doing
    signal moved(real v)
    signal muteToggled()
    readonly property var t: Theme.c
    width: 54; height: 232

    Item {
        id: well
        anchors.top: parent.top; anchors.horizontalCenter: parent.horizontalCenter
        width: 50; height: 168
        // The light in the slot is what's heard: how loud the sound is, as
        // far up as the fader lets it.
        Rectangle {
            id: slot
            anchors.horizontalCenter: parent.horizontalCenter; anchors.top: parent.top; anchors.topMargin: 14
            width: 14; height: 140; radius: 7; color: f.t.track
            border.width: f.t.light ? 1 : 0; border.color: f.t.border
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: Math.max(width, parent.height * f.value); radius: 7; color: Qt.alpha(f.muted ? f.t.faint : f.ink, 0.4) }
            Rectangle { visible: height > 1 && !f.muted; anchors.bottom: parent.bottom; width: parent.width; height: parent.height * f.value * Math.max(0, Math.min(1, f.level)); radius: 7; color: f.ink }
        }
        Rectangle {
            id: cap
            anchors.horizontalCenter: slot.horizontalCenter
            y: slot.y + slot.height * (1 - f.value) - height / 2
            width: 34; height: 18; radius: 9
            color: f.t.cap
            border.width: f.t.light ? 1 : 0; border.color: f.t.dim
            scale: drag.pressed ? 1.08 : 1
            Behavior on scale { NumberAnimation { duration: 90 } }
        }
        MouseArea {
            id: drag
            anchors.fill: parent
            cursorShape: Qt.SizeVerCursor
            preventStealing: true
            property real wheelRest: 0
            function setFrom(y) { f.moved(Math.max(0, Math.min(1, 1 - (y - slot.y) / slot.height))) }
            onPressed: (e) => setFrom(e.y)
            onPositionChanged: (e) => { if (pressed) setFrom(e.y) }
            onWheel: (e) => { var n = Theme.wheelSteps(this, e); if (n !== 0) f.moved(Math.max(0, Math.min(1, f.value + n * 0.02))) }
        }
        // Keyboard and screen readers: Up/Down (and Page Up/Down) move it
        // like the wheel does. The ring shows only with keyboard focus.
        function nudge(n) { f.moved(Math.max(0, Math.min(1, f.value + n * 0.02))) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Slider
        Accessible.name: f.label !== "" ? f.label : qsTr("Level")
        Accessible.description: Math.round(f.value * 100) + "%"
        Accessible.onIncreaseAction: well.nudge(1)
        Accessible.onDecreaseAction: well.nudge(-1)
        Keys.onUpPressed: well.nudge(1)
        Keys.onDownPressed: well.nudge(-1)
        Keys.onRightPressed: well.nudge(1)
        Keys.onLeftPressed: well.nudge(-1)
        Keys.onPressed: (e) => {
            if (e.key === Qt.Key_PageUp) { well.nudge(5); e.accepted = true }
            else if (e.key === Qt.Key_PageDown) { well.nudge(-5); e.accepted = true }
        }
        Rectangle {
            visible: well.activeFocus; anchors.fill: parent; radius: 12
            color: "transparent"; border.width: 2; border.color: f.t.accent
        }
    }
    Txt { anchors.horizontalCenter: parent.horizontalCenter; y: 167; text: Math.round(f.value * 100); font.pixelSize: 13; font.weight: Font.Bold }
    Rectangle {
        id: btn
        y: 187; anchors.horizontalCenter: parent.horizontalCenter
        width: 54; height: 44; radius: 12
        color: f.muted ? Qt.alpha(f.t.danger, 0.12) : f.t.navOn
        border.width: f.muted ? 1.5 : 1
        border.color: f.muted ? f.t.danger : btnArea.containsMouse ? f.t.dim : f.t.border
        EasyIcon { anchors.horizontalCenter: parent.horizontalCenter; y: 6; width: 18; height: 18; name: f.muted ? "mute" : f.icon === "you" ? "ear" : "stream"; color: f.muted ? f.t.danger : f.ink }
        Txt { anchors.horizontalCenter: parent.horizontalCenter; y: 25; text: f.caption; font.pixelSize: 12; font.weight: Font.Bold; font.strikeout: f.muted; color: f.muted ? f.t.danger : f.t.text }
        MouseArea { id: btnArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: f.muteToggled() }
        Tip { objectName: f.objectName + ":tip"; area: btnArea; text: f.buttonTip }
        activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox
        Accessible.name: qsTr("Mute") + (f.label !== "" ? " " + f.label : "")
        Accessible.checkable: true
        Accessible.checked: f.muted
        Accessible.onPressAction: f.muteToggled()
        Accessible.onToggleAction: f.muteToggled()
        Keys.onSpacePressed: f.muteToggled()
        Keys.onReturnPressed: f.muteToggled()
        Keys.onEnterPressed: f.muteToggled()
        Rectangle {
            visible: btn.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: btn.radius + 3
            color: "transparent"; border.width: 2; border.color: f.t.accent
        }
    }
}
