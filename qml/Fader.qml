// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One channel fader: track, twin level meters, a draggable cap and the
// mute button under it. Drag, click the track, or scroll to change it.
import QtQuick
import LanternAudio

Item {
    id: f
    property real value: 0.5
    property real level: 0
    property string icon: "you"
    property bool muted: false
    property bool selected: true
    property color chan: Theme.c.accent
    property string label: ""
    property string caption: ""        // a word under the button ("You")
    property string buttonTip: ""      // what the button does, and is doing
    signal moved(real v)
    signal muteToggled()
    readonly property var t: Theme.c
    width: 54; height: 220

    Rectangle {
        id: well
        anchors.top: parent.top; anchors.horizontalCenter: parent.horizontalCenter
        width: 50; height: 168; radius: f.t.radius
        color: f.t.well
        border.width: f.selected && f.t.glow ? 1.5 : 1
        border.color: f.selected ? (f.t.metal ? "#5c6068" : Qt.rgba(f.chan.r, f.chan.g, f.chan.b, f.t.light ? 0.55 : 0.7)) : f.t.border
        Rectangle {
            visible: f.t.glow && f.selected
            anchors.fill: parent; anchors.margins: -4; radius: parent.radius + 4
            color: "transparent"; border.width: 3; border.color: Qt.rgba(f.chan.r, f.chan.g, f.chan.b, 0.18)
        }
        Rectangle {
            id: slot
            anchors.horizontalCenter: parent.horizontalCenter; anchors.top: parent.top; anchors.topMargin: 14
            width: f.t.metal ? 4 : 6; height: 140; radius: 3; color: f.t.track
            border.color: f.t.metal ? "#000000" : "transparent"
        }
        Meter { level: f.muted ? 0 : f.level; anchors.right: slot.left; anchors.rightMargin: 5; anchors.top: slot.top; height: slot.height }
        Meter { level: f.muted ? 0 : f.level * 0.94; anchors.left: slot.right; anchors.leftMargin: 5; anchors.top: slot.top; height: slot.height }
        Rectangle {
            visible: !f.t.metal
            anchors.horizontalCenter: slot.horizontalCenter; anchors.bottom: slot.bottom
            width: slot.width; height: slot.height * f.value; radius: 3
            color: Qt.rgba(f.chan.r, f.chan.g, f.chan.b, f.t.light ? 0.85 : 0.75)
        }
        Rectangle {
            id: cap
            anchors.horizontalCenter: slot.horizontalCenter
            y: slot.y + slot.height * (1 - f.value) - height / 2
            width: f.t.metal ? 34 : (f.t.glow ? 22 : 30)
            height: f.t.metal ? 18 : (f.t.glow ? 22 : 10)
            radius: f.t.capRadius
            color: f.t.cap
            border.color: f.t.light ? f.t.border : (f.t.metal ? "#8d8a83" : "transparent")
            gradient: f.t.metal ? capGrad : null
            scale: drag.pressed ? 1.08 : 1
            Behavior on scale { NumberAnimation { duration: 90 } }
            Gradient {
                id: capGrad
                GradientStop { position: 0; color: "#f2efe8" }
                GradientStop { position: 0.45; color: "#c9c5bc" }
                GradientStop { position: 0.5; color: "#3a3a3a" }
                GradientStop { position: 0.55; color: "#c9c5bc" }
                GradientStop { position: 1; color: "#9c988f" }
            }
            Rectangle { visible: f.t.glow; anchors.centerIn: parent; width: 8; height: 8; radius: 4; color: f.chan }
            Rectangle { visible: !f.t.metal && !f.t.glow; anchors.centerIn: parent; width: parent.width - 10; height: 2; radius: 1
                color: Qt.rgba(f.chan.r, f.chan.g, f.chan.b, 0.9) }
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
            visible: well.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: well.radius + 3
            color: "transparent"; border.width: 1; border.color: f.t.accent
        }
    }
    Rectangle {
        id: btn
        anchors.top: well.bottom; anchors.topMargin: 8; anchors.horizontalCenter: parent.horizontalCenter
        width: 44; height: 44
        radius: f.t.metal ? 22 : f.t.radius
        color: f.muted ? Qt.alpha(f.t.mute, f.t.light ? 0.12 : 0.18) : f.t.panel2
        border.color: f.muted ? f.t.mute : (btnArea.containsMouse ? f.t.accent : f.t.border)
        border.width: f.muted ? 1.5 : 1
        gradient: f.t.metal && !f.muted ? btnGrad : null
        Gradient { id: btnGrad; GradientStop { position: 0; color: "#55595f" } GradientStop { position: 1; color: "#2b2d31" } }
        Icon { anchors.centerIn: parent; width: 26; height: 26; name: f.muted ? f.icon + "-off" : f.icon; color: f.muted ? f.t.mute : (f.selected ? f.t.text : f.t.dim) }
        Rectangle { visible: f.t.metal; width: 6; height: 6; radius: 3; anchors.top: parent.top; anchors.right: parent.right; anchors.margins: 4
            color: f.muted ? f.t.mute : f.t.accent }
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
            color: "transparent"; border.width: 1; border.color: f.t.accent
        }
    }
    Txt {
        visible: f.caption !== ""
        anchors.top: btn.bottom; anchors.topMargin: 1; anchors.horizontalCenter: parent.horizontalCenter
        text: f.caption; font.pixelSize: 10; color: f.muted ? f.t.mute : f.t.dim
    }
}
