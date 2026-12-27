// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A wide slider with a round handle. What is lit up to the handle is the
// setting; the thin line in it is how loud the sound is right now.
import QtQuick
import LanternAudio

Item {
    id: s
    property string says: ""           // what it changes, for screen readers
    property string reads: Math.round(value * 100) + "%"
    property real value: 0             // 0 to 1
    property real level: 0
    property bool off: false           // muted: drawn grey, still moves
    property int thick: 12
    property real step: 0.02
    signal moved(real v)
    signal released()
    implicitWidth: 200; implicitHeight: Look.px(30)
    function to(v) { s.moved(Math.max(0, Math.min(1, v))) }
    activeFocusOnTab: enabled
    Accessible.role: Accessible.Slider
    Accessible.name: says
    Accessible.description: reads
    Accessible.onIncreaseAction: to(value + step)
    Accessible.onDecreaseAction: to(value - step)
    Keys.onRightPressed: to(value + step)
    Keys.onUpPressed: to(value + step)
    Keys.onLeftPressed: to(value - step)
    Keys.onDownPressed: to(value - step)
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_PageUp) { to(value + step * 5); e.accepted = true }
        else if (e.key === Qt.Key_PageDown) { to(value - step * 5); e.accepted = true }
    }
    Rectangle {
        id: slot
        width: parent.width; height: Look.px(s.thick); radius: height / 2; anchors.verticalCenter: parent.verticalCenter; color: Look.c.well
        Rectangle { width: Math.max(parent.height, knob.x + knob.width / 2); height: parent.height; radius: height / 2; color: s.off ? Look.c.line : Look.c.accent
            Rectangle { visible: !s.off && s.level > 0.02; x: Look.px(5); height: Look.px(4); radius: 2; anchors.verticalCenter: parent.verticalCenter; opacity: 0.55; color: Look.c.onAccent
                width: Math.max(0, (parent.width - 2 * x) * Math.min(1, s.level)) } }
    }
    Rectangle {
        id: knob
        width: Look.px(24); height: width; radius: width / 2; anchors.verticalCenter: parent.verticalCenter
        x: (s.width - width) * s.value
        color: Look.c.cap; border.color: Look.c.dim
        EasyRing { on: s.activeFocus }
    }
    MouseArea {
        id: area
        anchors.fill: parent; preventStealing: true; cursorShape: Qt.PointingHandCursor
        property real wheelRest: 0
        property real grip: 0           // where on the handle it was taken
        function go(x) { s.to((x - grip - knob.width / 2) / (s.width - knob.width)) }
        // Taking hold of the handle doesn't move it; a click beside it does.
        onPressed: (e) => { s.forceActiveFocus(Qt.MouseFocusReason); const mid = knob.x + knob.width / 2; grip = Math.abs(e.x - mid) <= knob.width / 2 ? e.x - mid : 0; if (grip === 0) go(e.x) }
        onPositionChanged: (e) => { if (pressed) go(e.x) }
        onReleased: s.released()
        onWheel: (e) => { if (!Look.wheelIsFor(s)) { e.accepted = false; return } const n = Theme.wheelSteps(this, e); if (n !== 0) s.to(s.value + n * s.step) }
    }
}
